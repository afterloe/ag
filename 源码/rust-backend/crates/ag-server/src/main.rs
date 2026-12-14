//! AG 后端 Rust 版（axum + sqlx）：连接同一 PostgreSQL/Redis 实例，复刻 Java 版的路由契约、
//! 响应封装、JWT/RSA/验证码与核心产速结算；战斗引擎由 crates/ag-domain 提供。

mod auth;
mod calc;
mod config;
mod db;
mod defense;
mod error;
mod expedition;
mod expedition_ops;
mod formation;
mod hospital;
mod item;
mod jewel;
mod leaderboard;
mod live;
mod officer;
mod phantom;
mod power;
mod production;
mod race;
mod rank;
mod report;
mod signin;
mod tech;
mod trade;
mod wildland;
mod wildland_ops;

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};

use auth::{CaptchaStore, Jwt, PasswordCipher, Player};
use config::*;
use error::ApiError;

pub struct AppState {
    pub pool: sqlx::PgPool,
    pub cfg: Arc<Config>,
    pub jwt: Jwt,
    pub cipher: PasswordCipher,
    pub captcha: CaptchaStore,
    /// 战报推送（/ws/report）：结算出军报时广播 {id,type}，前端据此拉列表
    pub ws_tx: tokio::sync::broadcast::Sender<String>,
    /// 实时战斗（10s 准备 / 30s 回合 / 同地块排队），对齐 Java `LiveBattleService`
    pub live: crate::live::LiveState,
    /// 域外黑洞实时竞技场（30s 准备 / 30s 回合 / 每场独立不排队）
    pub phantom_arena: crate::phantom::PhantomArena,
}

type Ctx = Arc<AppState>;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "ag_server=info".into()))
        .init();

    let db_url = std::env::var("AG_DB_URL")
        .unwrap_or_else(|_| "postgres://ag:ag123456@127.0.0.1:5432/aggame".to_string());
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(32)
        .connect(&db_url)
        .await
        .expect("连接数据库失败");

    let config_dir = std::env::var("AG_CONFIG_DIR").unwrap_or_else(|_| {
        let base = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        base.join("../../../backend/config/src/main/resources/config").to_string_lossy().to_string()
    });
    let cfg = Arc::new(Config::load(&std::path::PathBuf::from(&config_dir)).expect("加载配置失败"));

    let (ws_tx, _) = tokio::sync::broadcast::channel::<String>(256);

    let state = Arc::new(AppState {
        pool,
        cfg,
        jwt: Jwt {
            secret: std::env::var("AG_JWT_SECRET")
                .unwrap_or_else(|_| "change-me-in-prod-32bytes-minimum!!".to_string()),
            ttl_hours: std::env::var("AG_JWT_TTL_HOURS").ok().and_then(|v| v.parse().ok()).unwrap_or(72),
        },
        cipher: PasswordCipher::generate(),
        captcha: CaptchaStore::new(),
        ws_tx,
        live: live::LiveState::new(),
        phantom_arena: phantom::PhantomArena::new(),
    });

    // 启动恢复（对齐 Java LiveBattleService.recoverOnStartup）：崩溃/重启后把 FIGHTING 出征与
    // 进行中的战报标记为中断，避免永久卡死。
    if let Err(e) = live::recover_on_startup(&state).await {
        tracing::warn!("live recover failed: {e:?}");
    }
    // 域外黑洞：无快照的 PENDING 标 VOID 走返程；有快照的重放到断点后立即续战。
    if let Err(e) = phantom::recover_phantom_on_startup(&state).await {
        tracing::warn!("phantom recover failed: {e:?}");
    }

    // 实时战斗推进：每 1s 检查一次准备/回合到点（Java 为 5s 调度，粒度更细不影响行为）。
    {
        let bg = state.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                live::tick(&bg).await;
            }
        });
    }

    // 域外黑洞推进：独立任务（与出征实时战斗解耦，互不阻塞），每秒检查准备/回合到点。
    {
        let bg = state.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                phantom::tick_phantom(&bg).await;
            }
        });
    }

    // 域外黑洞返程结算：每 60s 把到点的场次还兵 + 发参与奖（对齐 Java PhantomScheduler）。
    {
        let bg = state.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                match phantom::settle_returns(&bg, 50).await {
                    Ok(n) if n > 0 => tracing::info!("schedule: phantom returns settled {n}"),
                    Ok(_) => {}
                    Err(e) => tracing::warn!("phantom settle returns failed: {}", e.message),
                }
            }
        });
    }

    // 后台调度：每 5s 结算到点的出征（对齐 Java ExpeditionScheduler），保证离线也能出军报
    {
        let bg = state.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(5));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                match expedition::settle_due(&bg, 50).await {
                    Ok(n) if n > 0 => tracing::info!("schedule: settled {n} expedition(s)"),
                    Ok(_) => {}
                    Err(e) => tracing::warn!("schedule settle failed: {e:?}"),
                }
            }
        });
    }

    // 寇重刷：Java KouRespawnTask 每 5 分钟扫描到期寇（首次延迟 30s），整体替换快照并满血。
    {
        let bg = state.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(300));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                match expedition::respawn_due(&bg, 100).await {
                    Ok(n) if n > 0 => tracing::info!("schedule: respawned {n} kou(s)"),
                    Ok(_) => {}
                    Err(e) => tracing::warn!("schedule kou respawn failed: {e:?}"),
                }
            }
        });
    }

    // 周三寇刷新（Java KouWeeklyTask：cron `0 0 8 * * WED` UTC）：每 60s 检查窗口，窗口内只跑一次。
    {
        let bg = state.clone();
        tokio::spawn(async move {
            let mut last_day: Option<chrono::NaiveDate> = None;
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                use chrono::{Datelike, Timelike, Utc};
                let now = Utc::now();
                if now.weekday() != chrono::Weekday::Wed || now.hour() != 8 || now.minute() >= 10 {
                    continue;
                }
                if last_day == Some(now.date_naive()) {
                    continue;
                }
                last_day = Some(now.date_naive());
                match expedition::refresh_weekly(&bg).await {
                    Ok(n) => tracing::info!("schedule: weekly kou refresh spawned {n} kou"),
                    Err(e) => tracing::warn!("schedule weekly kou refresh failed: {e:?}"),
                }
            }
        });
    }

    // 野地掉级：Java WildlandDecayTask（fixedDelay 300s、initialDelay 45s，limit 100）。
    {
        let bg = state.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(45)).await;
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(300));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                match wildland::decay_due(&bg, 100).await {
                    Ok(n) if n > 0 => tracing::info!("schedule: decayed {n} wildland(s)"),
                    Ok(_) => {}
                    Err(e) => tracing::warn!("schedule wildland decay failed: {e:?}"),
                }
            }
        });
    }

    // 手动触发一次「周三寇刷新」（运维/测试用，等价 GM 立即重建寇）：启动时带 AG_KOU_WEEKLY_NOW=1。
    if std::env::var("AG_KOU_WEEKLY_NOW").is_ok() {
        let bg = state.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(10)).await;
            match expedition::refresh_weekly(&bg).await {
                Ok(n) => tracing::info!("manual: weekly kou refresh spawned {n} kou"),
                Err(e) => tracing::warn!("manual weekly kou refresh failed: {e:?}"),
            }
        });
    }

    let app = Router::new()
        .route("/api/health", get(health))
        .route("/api/openapi.json", get(openapi_spec))
        .route("/docs", get(docs_page))
        .route("/api/auth/captcha", get(captcha))
        .route("/api/auth/public-key", get(public_key))
        .route("/api/auth/login", post(login))
        .route("/api/auth/register", post(register))
        .route("/api/auth/logout", post(logout))
        .route("/api/cities", get(cities))
        .route("/api/cities/{id}/detail", get(city_detail))
        .route("/api/cities/{id}/tax", post(set_tax))
        .route("/api/cities/{id}/buildings", post(building_build))
        .route("/api/cities/{id}/buildings/{bid}/upgrade", post(building_upgrade))
        .route("/api/cities/{id}/buildings/{bid}/downgrade", post(building_downgrade))
        .route("/api/cities/{id}/buildings/{bid}/workers", post(set_workers))
        .route("/api/cities/{id}/townhall/upgrade", post(townhall_upgrade))
        .route("/api/cities/{id}/storage-ratio", post(storage_ratio))
        .route("/api/expeditions/preview", post(expedition_preview))
        .route("/api/expeditions", post(expedition_create))
        .route("/api/expeditions/active", get(expedition_active))
        .route("/api/map/tiles", get(map_tiles))        .route("/api/map/cities", get(map_cities))
        .route("/api/wildlands", get(wildlands))
        .route("/api/reports", get(reports))
        .route("/api/reports/{id}/live", get(report_live))
        .route("/api/leaderboard/power", get(leaderboard_power))
        .route("/api/announcements", get(announcements))
        .route("/api/announcements/unread", get(announcements_unread))
        .route("/api/announcements/{id}/read", post(announcement_read))
        .route("/api/announcements/{id}/claim", post(announcement_claim))
        .merge(production::routes())
        .merge(signin::routes())
        .merge(rank::routes())
        .merge(race::routes())
        .merge(jewel::routes())
        .merge(leaderboard::routes())
        .merge(defense::routes())
        .merge(expedition_ops::routes())
        .merge(formation::routes())
        .merge(hospital::routes())
        .merge(item::routes())
        .merge(officer::routes())
        .merge(phantom::routes())
        .merge(tech::routes())
        .merge(trade::routes())
        .merge(wildland_ops::routes())
        .route("/ws/report", get(ws_keepalive))
        .route("/ws/notice", get(ws_keepalive))
        .fallback(not_found)
        .layer(axum::middleware::from_fn(catch_panic))
        .with_state(state.clone());

    let addr = std::env::var("AG_BIND").unwrap_or_else(|_| "127.0.0.1:8081".to_string());
    let listener = tokio::net::TcpListener::bind(&addr).await.expect("端口绑定失败");
    tracing::info!("ag-server (rust) listening on http://{addr}, configVersion={CONFIG_VERSION}");
    axum::serve(listener, app).await.expect("服务退出");
}

/// 前端 WebSocket（/ws/report、/ws/notice）：握手后转发战报推送（{id,type}），
/// 无实时战斗时保持长连接（前端 5s 重连机制因此不会频繁触发）。
async fn ws_keepalive(State(state): State<Ctx>, ws: axum::extract::WebSocketUpgrade) -> impl axum::response::IntoResponse {
    ws.on_upgrade(move |mut socket| async move {
        let mut rx = state.ws_tx.subscribe();
        loop {
            tokio::select! {
                incoming = socket.recv() => match incoming {
                    Some(Ok(_)) => {}
                    _ => break,
                },
                pushed = rx.recv() => match pushed {
                    Ok(frame) => {
                        if socket.send(axum::extract::ws::Message::Text(frame.into())).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => break,
                },
            }
        }
    })
}

/// GET /api/openapi.json：OpenAPI 3.0.3 规范（`assets/openapi.json`，由 `tools/gen_openapi.py` 生成）。
async fn openapi_spec() -> impl axum::response::IntoResponse {
    (
        [(axum::http::header::CONTENT_TYPE, "application/json; charset=utf-8")],
        include_str!("../../../assets/openapi.json"),
    )
}

/// GET /docs：零依赖的 Swagger 风格文档页（`assets/docs.html`，同源 Try it）。
async fn docs_page() -> impl axum::response::IntoResponse {
    (
        [(axum::http::header::CONTENT_TYPE, "text/html; charset=utf-8")],
        include_str!("../../../assets/docs.html"),
    )
}

async fn health(State(state): State<Ctx>) -> Json<Value> {
    let db_ok = sqlx::query("SELECT 1").fetch_one(&state.pool).await.is_ok();
    Json(json!({
        "status": if db_ok { "UP" } else { "DEGRADED" },
        "db": db_ok,
        "engine": "rust",
        "configVersion": CONFIG_VERSION,
        "serverTime": chrono::Utc::now().timestamp_millis(),
    }))
}

/// 对齐 Java `GlobalExceptionHandler.noResource`：未匹配路由返回 HTTP 404 + 统一信封（code 1004）。
async fn not_found(uri: axum::http::Uri) -> impl axum::response::IntoResponse {
    let path = uri.path().trim_start_matches('/').to_string();
    (
        axum::http::StatusCode::NOT_FOUND,
        Json(json!({
            "code": 1004,
            "message": format!("接口不存在：{path}（请确认后端已部署最新版本）"),
            "data": null,
            "serverTime": chrono::Utc::now().timestamp_millis(),
            "configVersion": CONFIG_VERSION
        })),
    )
}

/// 兜底：任何 handler panic 都按 Java 未捕获异常返回 HTTP 500 + code 5001「系统错误」，
/// 避免 axum 直接断开连接导致 nginx 502。
async fn catch_panic(req: axum::extract::Request, next: axum::middleware::Next) -> axum::response::Response {
    use futures_util::FutureExt;
    match std::panic::AssertUnwindSafe(next.run(req)).catch_unwind().await {
        Ok(resp) => resp,
        Err(payload) => {
            let msg = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "未知 panic".to_string());
            tracing::error!("handler panic: {msg}");
            ApiError::system().into_response()
        }
    }
}

async fn captcha(State(state): State<Ctx>) -> Json<Value> {
    let (id, target) = state.captcha.issue();
    let (bg, piece) = auth::captcha_svgs(target);
    Json(json!({ "code": 0, "message": "ok", "data": { "id": id, "bg": bg, "piece": piece, "expiresIn": 120 }, "serverTime": chrono::Utc::now().timestamp_millis(), "configVersion": CONFIG_VERSION }))
}

async fn public_key(State(state): State<Ctx>) -> Json<Value> {
    Json(json!({
        "code": 0, "message": "ok",
        "data": {
            "algorithm": "RSA-OAEP-256",
            "publicKey": state.cipher.public_key_b64(),
            "modulus": state.cipher.modulus_b64(),
            "exponent": state.cipher.exponent_b64(),
        },
        "serverTime": chrono::Utc::now().timestamp_millis(), "configVersion": CONFIG_VERSION
    }))
}

fn body_str(v: &Value, key: &str) -> String {
    match &v[key] {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn captcha_offset(v: &Value) -> f64 {
    v["captchaOffset"].as_f64().or_else(|| body_str(v, "captchaOffset").parse().ok()).unwrap_or(-999.0)
}

async fn login(State(state): State<Ctx>, Json(body): Json<Value>) -> Result<Json<Value>, ApiError> {
    let username = body_str(&body, "username");
    if !state.captcha.check(&body_str(&body, "captchaId"), captcha_offset(&body)) {
        return Err(ApiError::param("滑块验证失败，请重新拖动验证"));
    }
    // 对齐 Java：先解密密码（失败即 1001「登录失败，请重试」），再查账号。
    let plain = match state.cipher.decrypt(&body_str(&body, "passwordCipher")) {
        Ok(p) => p,
        Err(e) => {
            // 密码密文解不开：多半是页面缓存了上一个后端进程的 RSA 公钥（重启后失效），强刷即可。
            tracing::warn!(target: "ag_server::auth", username = %username, "登录失败：密码密文解密失败（公钥可能已过期，需刷新页面）: {}", e.message);
            return Err(e);
        }
    };
    let row: Option<(i64, String)> =
        sqlx::query_as("SELECT id, password_hash FROM player WHERE username = $1")
            .bind(&username)
            .fetch_optional(&state.pool)
            .await?;
    let Some((player_id, hash)) = row else {
        tracing::warn!(target: "ag_server::auth", username = %username, "登录失败：账号不存在");
        return Err(ApiError::new(error::UNAUTHORIZED, "未登录: 账号或密码错误"));
    };
    let valid = bcrypt::verify(&plain, &hash).unwrap_or(false);
    if !valid {
        tracing::warn!(target: "ag_server::auth", username = %username, player_id, "登录失败：密码不匹配（password_hash 前缀 {}）", &hash[..7.min(hash.len())]);
        return Err(ApiError::new(error::UNAUTHORIZED, "未登录: 账号或密码错误"));
    }
    tracing::info!(target: "ag_server::auth", username = %username, player_id, "登录成功");
    let token = state.jwt.issue(player_id);
    Ok(error::ok(json!({ "token": token, "playerId": player_id })))
}

async fn register(State(state): State<Ctx>, Json(body): Json<Value>) -> Result<Json<Value>, ApiError> {
    // 对齐 Java `AuthController.register`：先校验滑块，再解密密码，最后才做参数校验。
    if !state.captcha.check(&body_str(&body, "captchaId"), captcha_offset(&body)) {
        return Err(ApiError::param("滑块验证失败，请重新拖动验证"));
    }
    let username = body_str(&body, "username");
    let plain = state.cipher.decrypt(&body_str(&body, "passwordCipher"))?;
    // Java `AuthService.register`：长度不合法抛 PARAM_INVALID（无 detail）→ 1001「参数错误」
    if username.chars().count() < 3 || plain.chars().count() < 6 {
        return Err(ApiError::new(error::PARAM_ERROR, "参数错误"));
    }
    if sqlx::query_scalar::<_, i64>("SELECT id FROM player WHERE username = $1")
        .bind(&username)
        .fetch_optional(&state.pool)
        .await?
        .is_some()
    {
        return Err(ApiError::new(error::STATE_ERROR, "状态冲突: 账号已存在"));
    }
    let hash = bcrypt::hash(&plain, 10)
        .map_err(|_| ApiError::new(error::SYSTEM_ERROR, "系统错误: 密码加密失败"))?;

    let mut tx = state.pool.begin().await?;
    let player_id: i64 = sqlx::query_scalar(
        "INSERT INTO player (username, password_hash) VALUES ($1, $2) RETURNING id",
    )
    .bind(&username)
    .bind(&hash)
    .fetch_one(&mut *tx)
    .await?;
    let tile_id: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM tile WHERE status = 1 AND terrain = 1 ORDER BY random() LIMIT 1 FOR UPDATE SKIP LOCKED",
    )
    .fetch_optional(&mut *tx)
    .await?;
    let tile_id = tile_id
        .ok_or_else(|| ApiError::new(error::STATE_ERROR, "状态冲突: 无可用出生平原"))?;
    let city_name = if body_str(&body, "cityName").is_empty() { "新城".to_string() } else { body_str(&body, "cityName") };
    let troop_abbr = if body_str(&body, "troopAbbr").is_empty() { "部".to_string() } else { body_str(&body, "troopAbbr") };
    // 对齐 Java `CityMapper.insert`：五项资源各 5 万、人口 300、税率 5、current_flag=true；不插 building 行（市政厅虚拟）。
    let _city_id: i64 = sqlx::query_scalar(
        "INSERT INTO city (player_id, name, troop_abbr, tile_id, townhall_level, tax_rate, \
         food, stone, oil, rare, gold, population, working_pop, idle_pop, last_calc_time, current_flag) \
         VALUES ($1, $2, $3, $4, 1, 5, 50000, 50000, 50000, 50000, 50000, 300, 0, 300, now(), true) RETURNING id",
    )
    .bind(player_id)
    .bind(&city_name)
    .bind(&troop_abbr)
    .bind(tile_id)
    .fetch_one(&mut *tx)
    .await?;
    // 对齐 Java `tileMapper.updateStatus(plain.id, 2, null, now)`：owner_city_id 置空，仅记 captured_at。
    sqlx::query("UPDATE tile SET status = 2, owner_city_id = NULL, captured_at = now() WHERE id = $1")
        .bind(tile_id)
        .execute(&mut *tx)
        .await?;
    signin::grant_registration(&mut tx, state.cfg.as_ref(), player_id).await?;
    tx.commit().await?;
    let token = state.jwt.issue(player_id);
    // 对齐 Java `AuthController.register` 返回结构：只有 playerId / token。
    Ok(error::ok(json!({ "playerId": player_id, "token": token })))
}

async fn logout() -> Json<Value> {
    error::ok(json!({ "ok": true }))
}

async fn cities(State(state): State<Ctx>, player: Player) -> Result<Json<Value>, ApiError> {
    let rows = db::cities_of_player(&state.pool, player.id).await?;
    let mut out = Vec::new();
    for c in rows {
        let c = match calc::settle_and_load(&state, c.id).await {
            Ok(settled) => settled,
            Err(_) => c,
        };
        let factory: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(level),0)::bigint FROM building WHERE city_id = $1 AND building_type = 11",
        )
        .bind(c.id)
        .fetch_one(&state.pool)
        .await?;
        let lab: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(level),0)::bigint FROM building WHERE city_id = $1 AND building_type = 19",
        )
        .bind(c.id)
        .fetch_one(&state.pool)
        .await?;
        out.push(json!({
            "id": c.id, "name": c.name, "tileId": c.tile_id, "tileX": c.tile_x, "tileY": c.tile_y,
            "townhallLevel": c.townhall_level, "factoryLevel": factory, "labLevel": lab,
        }));
    }
    Ok(error::ok(Value::Array(out)))
}

fn pct_or_at_cap(current: i64, rate: i64, cap: i64) -> i64 {
    if current >= cap { 0 } else { rate }
}

async fn city_detail(State(state): State<Ctx>, player: Player, Path(city_id): Path<i64>) -> Result<Json<Value>, ApiError> {
    let city = load_owned(&state, player.id, city_id).await?;
    let prod = calc::compute(&state, &city).await?;
    let cfg = &state.cfg;
    let buildings = db::buildings_of_city(&state.pool, city.id).await?;

    let food_net = {
        let raw = prod.food_rate - prod.food_consumption;
        if city.food >= prod.food_cap {
            raw.min(0)
        } else if raw >= 0 {
            raw.min(prod.food_cap - city.food)
        } else {
            raw
        }
    };

    let mut list = Vec::new();
    for b in &buildings {
        let def = cfg.building(b.building_type);
        let kind = def["kind"].as_str().unwrap_or("");
        // 对齐 Java `BuildingService.detail`：市政中心由 city 行虚拟衍生，跳过 townhall 建筑行。
        if kind == "townhall" {
            continue;
        }
        let mut dto = serde_json::Map::new();
        dto.insert("id".into(), json!(b.id));
        dto.insert("type".into(), json!(b.building_type));
        dto.insert("name".into(), def["name"].clone());
        dto.insert("kind".into(), def["kind"].clone());
        dto.insert("desc".into(), def["desc"].clone());
        dto.insert("level".into(), json!(b.level));
        if kind == "res" {
            let wb = def["workerBase"].as_i64().unwrap_or(0);
            let wp = def["workerPer"].as_i64().unwrap_or(0);
            let needed = wb + wp * (b.level - 1);
            let rb = def["rateBase"].as_i64().unwrap_or(0);
            let rp = def["ratePer"].as_i64().unwrap_or(0);
            let full = ((rb as f64 + rp as f64 * (b.level - 1) as f64) * resource_rate_factor(b.level)).round() as i64;
            let next_full = if b.level < 10 {
                ((rb as f64 + rp as f64 * b.level as f64) * resource_rate_factor(b.level + 1)).round() as i64
            } else {
                full
            };
            dto.insert("workPop".into(), json!(needed));
            dto.insert("neededPop".into(), json!(needed));
            dto.insert("fullRate".into(), json!(full));
            dto.insert("nextFullRate".into(), json!(next_full));
            dto.insert("rate".into(), json!((full as f64 * prod.labor_ratio).round() as i64));
        } else {
            dto.insert("workPop".into(), json!(b.work_pop));
        }
        for field in ["rateBase", "ratePer", "capBase", "capPer", "workerBase", "workerPer"] {
            dto.insert(field.into(), def[field].clone());
        }
        if let Some(up) = b.upgrading_to {
            dto.insert("upgradingTo".into(), json!(up));
            dto.insert("finishAt".into(), json!(b.finish_at.map(|t| t.timestamp_millis())));
        } else {
            for (k, v) in preview_json(cfg, &city, def, b.level + 1, prod.race_build_cost_mult) {
                dto.insert(k, v);
            }
        }
        list.push(Value::Object(dto));
    }

    let th_def = cfg.building(1);
    let mut th = serde_json::Map::new();
    th.insert("level".into(), json!(city.townhall_level));
    if let Some(up) = city.townhall_upgrading_to {
        th.insert("upgradingTo".into(), json!(up));
        th.insert("finishAt".into(), json!(city.townhall_finish_at.map(|t| t.timestamp_millis())));
    } else {
        for (k, v) in preview_json(cfg, &city, th_def, city.townhall_level + 1, prod.race_build_cost_mult) {
            th.insert(k, v);
        }
        let reason = townhall_block_reason(&state, &city).await?;
        th.insert("reason".into(), json!(reason));
        th.insert("canUpgrade".into(), json!(reason.is_none()));
    }

    let free_used: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM building WHERE city_id = $1 AND slot_kind = 1")
        .bind(city.id).fetch_one(&state.pool).await?;
    let res_used: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM building WHERE city_id = $1 AND slot_kind = 2")
        .bind(city.id).fetch_one(&state.pool).await?;
    let upgrading: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM building WHERE city_id = $1 AND upgrading_to IS NOT NULL")
        .bind(city.id).fetch_one(&state.pool).await?;
    let used_slots = upgrading + if city.townhall_upgrading_to.is_some() { 1 } else { 0 };

    let mut buildable = Vec::new();
    for def in cfg.buildings.iter() {
        if def["kind"].as_str() == Some("townhall") {
            continue;
        }
        let btype = def["id"].as_i64().unwrap_or(0);
        let kind = def["kind"].as_str().unwrap_or("");
        let (reason, can) = build_block_reason(&state, &city, def, res_used, free_used).await?;
        let cost = if kind == "wall" {
            let mut m = serde_json::Map::new();
            for (k, v) in WALL_BUILD_COST.iter() {
                m.insert((*k).into(), json!(((*v as f64) * 1.25).round() as i64));
            }
            Value::Object(m)
        } else {
            scale_cost(def["cost"].clone(), 0.6 * 1.25)
        };
        let cost = with_race_cost(cost, prod.race_build_cost_mult);
        buildable.push(json!({
            "type": btype, "name": def["name"], "kind": def["kind"], "desc": def["desc"],
            "cost": cost, "raceBuildCostMult": prod.race_build_cost_mult,
            "timeSec": if kind == "wall" { 375 } else { (def["baseTime"].as_f64().unwrap_or(0.0) * 0.6 * 1.25).round() as i64 },
            "workerNeed": def["workerBase"],
            "canBuild": can, "reason": reason,
        }));
    }

    // 对齐 Java：施工队扩编（builder_boost_until 未过期 → +5 卡槽，全部城市生效）。
    let boost_until: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT builder_boost_until FROM player WHERE id = $1")
            .bind(city.player_id)
            .fetch_one(&state.pool)
            .await?;
    let boosted = boost_until.map(|t| t > chrono::Utc::now()).unwrap_or(false);
    let boost_until_ms = if boosted { boost_until.map(|t| t.timestamp_millis()) } else { None };
    let build_slot_total = if boosted { BUILD_SLOTS + 5 } else { BUILD_SLOTS };

    let data = json!({
        "id": city.id, "name": city.name, "tileId": city.tile_id, "tileX": city.tile_x, "tileY": city.tile_y,
        "townhallLevel": city.townhall_level, "taxRate": city.tax_rate,
        "resources": { "food": city.food, "stone": city.stone, "oil": city.oil, "rare": city.rare, "gold": city.gold },
        "caps": { "food": prod.food_cap, "stone": prod.stone_cap, "oil": prod.oil_cap, "rare": prod.rare_cap, "gold": prod.gold_cap },
        "rates": {
            "food": food_net,
            "stone": pct_or_at_cap(city.stone, prod.stone_rate, prod.stone_cap),
            "oil": pct_or_at_cap(city.oil, prod.oil_rate, prod.oil_cap),
            "rare": pct_or_at_cap(city.rare, prod.rare_rate, prod.rare_cap),
            "gold": pct_or_at_cap(city.gold, prod.gold_rate, prod.gold_cap) - prod.officer_gold,
            "foodProduce": prod.food_rate, "foodConsumption": prod.food_consumption,
        },
        "ratesDetail": {
            "base": { "food": prod.food_base, "stone": prod.stone_base, "oil": prod.oil_base, "rare": prod.rare_base },
            "mayorFactor": prod.mayor_factor,
            "raceFactor": prod.race_production_mult,
            "raceName": prod.race_name,
            "tech": { "food": prod.tech_food, "stone": prod.tech_stone, "oil": prod.tech_oil, "rare": prod.tech_rare },
            "wild": { "food": (prod.wild[0] * 100.0).round() as i64, "stone": (prod.wild[1] * 100.0).round() as i64,
                      "oil": (prod.wild[2] * 100.0).round() as i64, "rare": (prod.wild[3] * 100.0).round() as i64 },
            "atCap": {
                "food": city.food >= prod.food_cap, "stone": city.stone >= prod.stone_cap,
                "oil": city.oil >= prod.oil_cap, "rare": city.rare >= prod.rare_cap, "gold": city.gold >= prod.gold_cap
            },
            "storageTech": prod.storage_tech,
            "foodConsume": prod.food_consumption,
            "popFood": prod.pop_food,
            "cityGarrisonFood": prod.city_garrison_food,
            "cityGarrisonUnits": prod.city_garrison_units.iter().map(|(ut, name, count, food)| json!({
                "unitType": ut, "name": name, "count": count, "food": food
            })).collect::<Vec<_>>(),
            "trainingQueue": prod.training_queue.iter().map(|(ut, name, count, finish)| json!({
                "unitType": ut, "name": name, "count": count, "finishAt": finish.map(|t| t.timestamp_millis())
            })).collect::<Vec<_>>(),
            "fieldGarrisonFood": prod.field_garrison_food,
            "fieldGarrisonUnits": prod.field_garrison_units.iter().map(|(ut, name, count, food)| json!({
                "unitType": ut, "name": name, "count": count, "food": food
            })).collect::<Vec<_>>(),
            "officerGold": prod.officer_gold,
        },
        "population": city.population, "workingPop": prod.working_pop, "idlePop": city.idle_pop,
        "laborRatio": prod.labor_ratio,
        "storeFoodPct": city.store_food_pct, "storeStonePct": city.store_stone_pct,
        "storeOilPct": city.store_oil_pct, "storeRarePct": city.store_rare_pct,
        "popCap": prod.pop_cap, "popGrowthPct": prod.pop_growth_pct, "wallBroken": city.wall_broken,
        "buildings": list,
        "townhall": Value::Object(th),
        "slots": { "free": { "used": free_used, "total": FREE_SLOTS },
                   "res": { "used": res_used, "total": 8 + city.townhall_level * 4 } },
        "buildSlots": { "used": used_slots, "total": build_slot_total, "base": BUILD_SLOTS,
                        "boost": if boosted { 5 } else { 0 }, "boostUntil": boost_until_ms },
        "buildable": buildable,
    });
    Ok(error::ok(data))
}

fn scale_cost(cost: Value, mult: f64) -> Value {
    let mut out = serde_json::Map::new();
    if let Some(obj) = cost.as_object() {
        for (k, v) in obj {
            let n = v.as_f64().unwrap_or(0.0);
            out.insert(k.clone(), json!((n * mult).round() as i64));
        }
    }
    out.into()
}

/// 夜兔等种族：新建/升级成本 × 种族系数（非零成本取上限，最低 1）。
fn with_race_cost(cost: Value, mult: f64) -> Value {
    if (mult - 1.0).abs() < f64::EPSILON {
        return cost;
    }
    let mut out = serde_json::Map::new();
    if let Some(obj) = cost.as_object() {
        for (k, v) in obj {
            let n = v.as_i64().unwrap_or(0);
            out.insert(k.clone(), json!(if n <= 0 { 0 } else { ((n as f64) * mult).ceil().max(1.0) as i64 }));
        }
    }
    out.into()
}

fn preview_json(cfg: &Config, city: &db::CityRow, def: &Value, target: i64, race_mult: f64) -> Vec<(String, Value)> {
    let _ = cfg;
    let kind = def["kind"].as_str().unwrap_or("");
    let max_level = if kind == "wall" { 11 } else { 10 };
    let mut out: Vec<(String, Value)> = Vec::new();
    if target > max_level {
        out.push(("nextCost".into(), Value::Null));
        out.push(("nextTimeSec".into(), json!(0)));
        out.push(("reason".into(), json!("已达到最高等级")));
        return out;
    }
    let cost = if target == 1 {
        if kind == "wall" {
            let mut m = serde_json::Map::new();
            for (k, v) in WALL_BUILD_COST.iter() {
                m.insert((*k).into(), json!(((*v as f64) * 1.25).round() as i64));
            }
            Value::Object(m)
        } else {
            scale_cost(def["cost"].clone(), 0.6 * 1.25)
        }
    } else {
        let extra = build_cost_factor(target) * 1.25 * high_cost_extra(target) * if (7..=10).contains(&target) { 2.0 } else { 1.0 };
        scale_cost(def["cost"].clone(), extra)
    };
    let secs = time_for(def, target);
    out.push(("nextCost".into(), with_race_cost(cost, race_mult)));
    out.push(("raceBuildCostMult".into(), json!(race_mult)));
    out.push(("nextTimeSec".into(), json!(secs)));
    if target > 1 {
        let reason = if kind == "townhall" {
            None
        } else if (kind == "res" || def["id"].as_i64() == Some(2)) && city.townhall_level < (target - 1).max(1) {
            Some(format!("升 {target} 级需要市政中心 ≥ {} 级", (target - 1).max(1)))
        } else {
            None
        };
        out.push(("reason".into(), json!(reason)));
    }
    out
}

fn time_for(def: &Value, target: i64) -> i64 {
    let base = def["baseTime"].as_f64().unwrap_or(0.0);
    match target {
        7 => ((base * 30.0).round() as i64).max(7200),
        8 => ((base * 45.0).round() as i64).clamp(10_800, 36_000),
        9 => ((base * 60.0).round() as i64).clamp(10_800, 36_000),
        t if t >= 10 => ((base * 120.0).round() as i64).max(86_400),
        t => (base * cost_factor(t) * 1.25).round() as i64,
    }
}

async fn townhall_block_reason(state: &Ctx, city: &db::CityRow) -> Result<Option<String>, ApiError> {
    let target = city.townhall_level + 1;
    if target > 10 {
        return Ok(Some("城市已达 10 级上限".into()));
    }
    let pool = &state.pool;
    let wall: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(level),0)::bigint FROM building WHERE city_id = $1 AND building_type = 8")
        .bind(city.id).fetch_one(pool).await?;
    if target >= 6 {
        if wall < target - 1 {
            return Ok(Some(format!("需要城墙 ≥ {} 级", target - 1)));
        }
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)::bigint FROM building WHERE city_id = $1 AND building_type <> 1 AND level >= $2")
            .bind(city.id).bind(target as i16).fetch_one(pool).await?;
        if count < target {
            return Ok(Some(format!("需要 {target} 座 ≥{target} 级建筑（当前 {count} 座）")));
        }
        return Ok(None);
    }
    if wall < target / 2 {
        return Ok(Some(format!("需要城墙 ≥ {} 级", target / 2)));
    }
    let produced: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM building WHERE city_id = $1 AND building_type IN (4,5,6,7) AND level >= $2")
        .bind(city.id).bind((target - 1).max(1) as i16).fetch_one(pool).await?;
    if produced < target {
        return Ok(Some(format!("需要生产建筑 ≥ {target} 座（每座 ≥ {} 级）", (target - 1).max(1))));
    }
    let houses: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM building WHERE city_id = $1 AND building_type = 2 AND level >= $2")
        .bind(city.id).bind(target as i16).fetch_one(pool).await?;
    if houses < target {
        return Ok(Some(format!("需要住宅 ≥ {target} 座（每座 ≥ {target} 级）")));
    }
    Ok(None)
}

async fn build_block_reason(
    state: &Ctx,
    city: &db::CityRow,
    def: &Value,
    res_used: i64,
    free_used: i64,
) -> Result<(Option<String>, bool), ApiError> {
    let kind = def["kind"].as_str().unwrap_or("");
    let btype = def["id"].as_i64().unwrap_or(0);
    match kind {
        "res" => {
            let total = 8 + city.townhall_level * 4;
            if res_used >= total {
                Ok((Some(format!("资源地块已满（{total} 块）")), false))
            } else {
                Ok((None, true))
            }
        }
        "free" => {
            if free_used >= FREE_SLOTS {
                return Ok((Some(format!("自由地块已满（{FREE_SLOTS} 块）")), false));
            }
            let max_count = def["maxCount"].as_i64().unwrap_or(99);
            let count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*)::bigint FROM building WHERE city_id = $1 AND building_type = $2")
                .bind(city.id).bind(btype as i16).fetch_one(&state.pool).await?;
            if count >= max_count {
                return Ok((Some(format!("{} 达到可建数量上限（{max_count}）", def["name"].as_str().unwrap_or(""))), false));
            }
            // 对齐 Java `buildBlockReason` free 分支：船坞需周边海洋 + 重工业科技，医院需市政/轻工厂/住宅前置。
            if btype == 13 {
                let sea: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM tile WHERE terrain IN (3,7,8) \
                     AND abs(x - $1) <= 2 AND abs(y - $2) <= 2)",
                )
                .bind(city.tile_x)
                .bind(city.tile_y)
                .fetch_one(&state.pool)
                .await?;
                if !sea {
                    return Ok((Some("城市周边 2 格内没有海洋地块，无法建造船坞（需海洋/海底森林/海底油田）".into()), false));
                }
                if let Some(reason) = shipyard_block(state, city, 1).await? {
                    return Ok((Some(reason), false));
                }
            }
            if btype == 20 {
                let light = db::max_building_level(&state.pool, city.id, 9).await?;
                let houses: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*)::bigint FROM building WHERE city_id = $1 AND building_type = 2 AND level >= 2",
                )
                .bind(city.id)
                .fetch_one(&state.pool)
                .await?;
                if city.townhall_level < 2 {
                    return Ok((Some("建造医院需要市政中心 ≥2 级".into()), false));
                }
                if light < 3 {
                    return Ok((Some(format!("建造医院需要轻工厂 ≥3 级（当前 {light}）")), false));
                }
                if houses < 2 {
                    return Ok((Some(format!("建造医院需要至少 2 座 ≥2 级住宅（当前 {houses} 座）")), false));
                }
            }
            Ok((None, true))
        }
        "wall" => {
            let count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*)::bigint FROM building WHERE city_id = $1 AND building_type = 8")
                .bind(city.id).fetch_one(&state.pool).await?;
            if count > 0 {
                Ok((Some("城墙已建造".into()), false))
            } else {
                Ok((None, true))
            }
        }
        _ => Ok((None, true)),
    }
}

async fn load_owned(state: &Ctx, player_id: i64, city_id: i64) -> Result<db::CityRow, ApiError> {
    if city_id <= 0 {
        return Err(ApiError::param("缺少城市ID"));
    }
    if db::find_city(&state.pool, city_id).await?.is_none() {
        return Err(ApiError::param("城市不存在"));
    }
    let city = calc::settle_and_load(state, city_id).await?;
    if city.player_id != player_id {
        return Err(ApiError::forbidden());
    }
    Ok(city)
}

async fn set_tax(State(state): State<Ctx>, player: Player, Path(city_id): Path<i64>, Json(body): Json<Value>) -> Result<Json<Value>, ApiError> {
    let mut city = load_owned(&state, player.id, city_id).await?;
    let rate = body["taxRate"].as_i64().unwrap_or(-1);
    if !(0..=25).contains(&rate) || rate % 5 != 0 {
        return Err(ApiError::new(error::PARAM_AMOUNT_INVALID, "税率档位为 0/5/10/15/20/25"));
    }
    sqlx::query("UPDATE city SET tax_rate = $2 WHERE id = $1")
        .bind(city.id).bind(rate as i16).execute(&state.pool).await?;
    city.tax_rate = rate;
    let growth = 10 + TAX_POP_EFFECT[(rate / 5).clamp(0, 5) as usize];
    Ok(error::ok(json!({
        "id": city.id, "taxRate": rate, "goldPerHour": 1000 * rate / 100, "popGrowthPct": growth
    })))
}

// ---------------------------------------------------------------- 建筑（写）

const KIND_FREE: i64 = 1;
const KIND_RES: i64 = 2;
const KIND_WALL: i64 = 3;
const TYPE_TOWNHALL: i64 = 1;
const TYPE_HOUSE: i64 = 2;
const TYPE_WALL: i64 = 8;
const TYPE_SHIPYARD: i64 = 13;
const TECH_HEAVY_INDUSTRY: i64 = 5;
const SLOT_OCCUPIED: i32 = 3002;

fn biz_slot(detail: impl Into<String>) -> ApiError {
    ApiError::new(SLOT_OCCUPIED, format!("卡槽/槽位已占用: {}", detail.into()))
}
fn biz_state(detail: impl Into<String>) -> ApiError {
    ApiError::new(error::STATE_ERROR, format!("状态冲突: {}", detail.into()))
}
fn biz_resource() -> ApiError {
    ApiError::new(error::RESOURCE_SHORTAGE, "资源不足")
}

async fn count_kind(state: &Ctx, city_id: i64, kind: i64) -> Result<i64, ApiError> {
    Ok(sqlx::query_scalar("SELECT COUNT(*)::bigint FROM building WHERE city_id = $1 AND slot_kind = $2")
        .bind(city_id).bind(kind as i16).fetch_one(&state.pool).await?)
}

async fn build_slots_used(state: &Ctx, city: &db::CityRow) -> Result<i64, ApiError> {
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM building WHERE city_id = $1 AND upgrading_to IS NOT NULL")
        .bind(city.id).fetch_one(&state.pool).await?;
    Ok(count + if city.townhall_upgrading_to.is_some() { 1 } else { 0 })
}

async fn build_slot_limit(state: &Ctx, city: &db::CityRow) -> Result<(i64, Option<chrono::DateTime<chrono::Utc>>, bool), ApiError> {
    let until: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT builder_boost_until FROM player WHERE id = $1")
            .bind(city.player_id).fetch_one(&state.pool).await?;
    let now = chrono::Utc::now();
    match until {
        Some(u) if u > now => Ok((BUILD_SLOTS + 5, Some(u), true)),
        _ => Ok((BUILD_SLOTS, None, false)),
    }
}

async fn check_build_slot(state: &Ctx, city: &db::CityRow) -> Result<(), ApiError> {
    let (limit, _, _) = build_slot_limit(state, city).await?;
    if build_slots_used(state, city).await? >= limit {
        return Err(biz_slot(format!("建筑卡槽已满（{limit} 个施工队），等待其中一个完工后再操作")));
    }
    Ok(())
}

/// 0→1 建造成本（城墙特例）
fn build_cost0(def: &Value) -> Value {
    let kind = def["kind"].as_str().unwrap_or("");
    if kind == "wall" {
        let mut m = serde_json::Map::new();
        for (k, v) in WALL_BUILD_COST.iter() {
            m.insert((*k).into(), json!(((*v as f64) * 1.25).round() as i64));
        }
        return Value::Object(m);
    }
    scale_cost(def["cost"].clone(), 0.6 * 1.25)
}

/// 0→1 建造时间（城墙 375 秒特例）
fn build_time0(def: &Value) -> i64 {
    if def["kind"].as_str() == Some("wall") {
        375
    } else {
        (def["baseTime"].as_f64().unwrap_or(0.0) * 0.6 * 1.25).round() as i64
    }
}

/// 扣资源（含种族成本系数）；不校验/不扣人口（Java 建造不再消耗空闲人口）。
async fn deduct(state: &Ctx, city: &db::CityRow, raw_cost: Value, race_mult: f64) -> Result<(), ApiError> {
    let cost = with_race_cost(raw_cost, race_mult);
    let food = cost["food"].as_i64().unwrap_or(0);
    let stone = cost["stone"].as_i64().unwrap_or(0);
    let oil = cost["oil"].as_i64().unwrap_or(0);
    let rare = cost["rare"].as_i64().unwrap_or(0);
    if city.food < food || city.stone < stone || city.oil < oil || city.rare < rare {
        return Err(biz_resource());
    }
    db::update_city_settle(
        &state.pool,
        city.id,
        city.food - food,
        city.stone - stone,
        city.oil - oil,
        city.rare - rare,
        city.gold,
        city.population,
        city.working_pop,
        city.idle_pop,
    )
    .await?;
    Ok(())
}

/// 船坞等级受本城重工业技术生效等级限制：建造 1 级需 ≥1，升 N 级需 ≥N。
async fn shipyard_block(state: &Ctx, city: &db::CityRow, target: i64) -> Result<Option<String>, ApiError> {
    let lvl = calc::effective_level(state, city, TECH_HEAVY_INDUSTRY).await;
    if lvl >= target {
        return Ok(None);
    }
    let action = if target <= 1 {
        "建造船坞".to_string()
    } else {
        format!("船坞升 {target} 级")
    };
    Ok(Some(format!("{action}需要重工业技术本城生效 ≥ {target} 级（当前 {lvl} 级）")))
}

async fn next_free_slot(state: &Ctx, city_id: i64, slot_kind: i64) -> Result<i64, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(MIN(g), 0)::bigint FROM generate_series(1, 100) g \
         WHERE NOT EXISTS (SELECT 1 FROM building b WHERE b.city_id = $1 AND b.slot_kind = $2 AND b.slot_no = g)",
    )
    .bind(city_id).bind(slot_kind as i16).fetch_one(&state.pool).await?)
}

async fn building_build(
    State(state): State<Ctx>,
    player: Player,
    Path(city_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let city = load_owned(&state, player.id, city_id).await?;
    let btype = body["buildingType"].as_i64().unwrap_or(0);
    if state.cfg.buildings.iter().all(|b| b["id"].as_i64() != Some(btype)) {
        return Err(ApiError::param("未知的建筑类型"));
    }
    check_build_slot(&state, &city).await?;
    let def = state.cfg.building(btype);
    let kind = def["kind"].as_str().unwrap_or("");
    if kind == "townhall" {
        return Err(ApiError::param("市政中心随城市创建，不可新建"));
    }
    let res_used = count_kind(&state, city.id, KIND_RES).await?;
    let free_used = count_kind(&state, city.id, KIND_FREE).await?;
    if let (Some(reason), _) = build_block_reason(&state, &city, def, res_used, free_used).await? {
        return Err(biz_slot(reason));
    }
    let prod = calc::compute(&state, &city).await?;
    deduct(&state, &city, build_cost0(def), prod.race_build_cost_mult).await?;
    let slot_kind = match kind {
        "res" => KIND_RES,
        "wall" => KIND_WALL,
        _ => KIND_FREE,
    };
    let slot_no = next_free_slot(&state, city.id, slot_kind).await?;
    if slot_no <= 0 {
        return Err(biz_slot("该分区没有空闲地块，无法建造"));
    }
    let secs = build_time0(def);
    let finish_at = chrono::Utc::now() + chrono::Duration::seconds(secs);
    let worker = if kind == "res" { def["workerBase"].as_i64().unwrap_or(0) } else { 0 };
    sqlx::query(
        "INSERT INTO building(city_id, slot_no, slot_kind, building_type, level, work_pop, upgrading_to, finish_at) \
         VALUES($1,$2,$3,$4,0,$5,1,$6)",
    )
    .bind(city.id)
    .bind(slot_no as i16)
    .bind(slot_kind as i16)
    .bind(btype as i16)
    .bind(worker as i32)
    .bind(finish_at)
    .execute(&state.pool)
    .await?;
    Ok(error::ok(json!({ "finishAt": finish_at.timestamp_millis() })))
}

async fn building_upgrade(
    State(state): State<Ctx>,
    player: Player,
    Path((city_id, building_id)): Path<(i64, i64)>,
) -> Result<Json<Value>, ApiError> {
    let city = load_owned(&state, player.id, city_id).await?;
    let buildings = db::buildings_of_city(&state.pool, city.id).await?;
    let b = buildings.iter().find(|b| b.id == building_id);
    let Some(b) = b else {
        return Err(ApiError::param("建筑不存在"));
    };
    if b.upgrading_to.is_some() {
        return Err(biz_slot("该建筑升级进行中"));
    }
    check_build_slot(&state, &city).await?;
    let def = state.cfg.building(b.building_type);
    let kind = def["kind"].as_str().unwrap_or("");
    let max_level = if kind == "wall" { 11 } else { 10 };
    if b.level >= max_level {
        return Err(biz_state(if kind == "wall" { "城墙已达 11 级上限" } else { "建筑已达 10 级上限" }));
    }
    let target = b.level + 1;
    if b.building_type == TYPE_SHIPYARD {
        if let Some(reason) = shipyard_block(&state, &city, target).await? {
            return Err(biz_state(reason));
        }
    }
    if (kind == "res" || b.building_type == TYPE_HOUSE) && city.townhall_level < (target - 1).max(1) {
        return Err(biz_state(format!("升 {target} 级需要市政中心 ≥ {} 级", (target - 1).max(1))));
    }
    let extra = build_cost_factor(target) * 1.25 * high_cost_extra(target) * if (7..=10).contains(&target) { 2.0 } else { 1.0 };
    let prod = calc::compute(&state, &city).await?;
    deduct(&state, &city, scale_cost(def["cost"].clone(), extra), prod.race_build_cost_mult).await?;
    let secs = time_for(def, target);
    let finish_at = chrono::Utc::now() + chrono::Duration::seconds(secs);
    let worker = if kind == "res" {
        def["workerBase"].as_i64().unwrap_or(0) + def["workerPer"].as_i64().unwrap_or(0) * (target - 1)
    } else {
        0
    };
    sqlx::query("UPDATE building SET work_pop = $2, upgrading_to = $3, finish_at = $4 WHERE id = $1")
        .bind(b.id).bind(worker as i32).bind(target as i16).bind(finish_at)
        .execute(&state.pool).await?;
    Ok(error::ok(json!({ "finishAt": finish_at.timestamp_millis() })))
}

async fn building_downgrade(
    State(state): State<Ctx>,
    player: Player,
    Path((city_id, building_id)): Path<(i64, i64)>,
) -> Result<Json<Value>, ApiError> {
    let city = load_owned(&state, player.id, city_id).await?;
    let buildings = db::buildings_of_city(&state.pool, city.id).await?;
    let Some(b) = buildings.iter().find(|b| b.id == building_id) else {
        return Err(ApiError::param("建筑不存在"));
    };
    let def = state.cfg.building(b.building_type);
    let kind = def["kind"].as_str().unwrap_or("");
    if kind == "townhall" {
        return Err(biz_state("市政中心不能降级或拆除"));
    }
    if b.upgrading_to.is_some() {
        return Err(biz_slot("该建筑升级进行中，完工后再操作"));
    }
    if b.level <= 0 {
        return Err(biz_state("建筑尚未完成，不能降级"));
    }
    if b.level == 1 {
        let active: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)::bigint FROM unit_order WHERE factory_id = $1 AND status = 1")
            .bind(b.id).fetch_one(&state.pool).await?;
        if active > 0 {
            return Err(biz_slot("该兵工厂还有训练队列，请等完成或取消后再拆除"));
        }
    }
    let target = b.level - 1;
    let demolished = target <= 0;
    let mut work_pop = b.work_pop;
    if kind == "res" {
        let needed = def["workerBase"].as_i64().unwrap_or(0)
            + def["workerPer"].as_i64().unwrap_or(0) * (target.max(1) - 1);
        work_pop = work_pop.min(needed.max(0));
    }
    if demolished {
        sqlx::query("DELETE FROM building WHERE id = $1").bind(b.id).execute(&state.pool).await?;
    } else {
        sqlx::query("UPDATE building SET level = $2, work_pop = $3 WHERE id = $1")
            .bind(b.id).bind(target as i16).bind(work_pop as i32).execute(&state.pool).await?;
    }
    let name = def["name"].as_str().unwrap_or("");
    Ok(error::ok(json!({
        "id": b.id,
        "name": name,
        "level": target,
        "demolished": demolished,
        "message": if demolished { format!("{name} 已拆除，地块已释放") } else { format!("{name} 已降级到 {target} 级") }
    })))
}

async fn townhall_upgrade(State(state): State<Ctx>, player: Player, Path(city_id): Path<i64>) -> Result<Json<Value>, ApiError> {
    let city = load_owned(&state, player.id, city_id).await?;
    if city.townhall_upgrading_to.is_some() {
        return Err(biz_slot("市政中心升级进行中"));
    }
    check_build_slot(&state, &city).await?;
    let target = city.townhall_level + 1;
    if target == state.cfg.race_unlock_townhall {
        let race = db::player_race(&state.pool, player.id).await?;
        if race.is_none() {
            return Err(ApiError::new(error::STATE_ERROR, "状态冲突: 市政中心首次升 4 级前必须先选择种族"));
        }
    }
    if target > 10 {
        return Err(biz_state("城市已达 10 级上限"));
    }
    if let Some(block) = townhall_block_reason(&state, &city).await? {
        return Err(biz_state(block));
    }
    let def = state.cfg.building(TYPE_TOWNHALL);
    let extra = build_cost_factor(target) * 1.25 * high_cost_extra(target) * if (7..=10).contains(&target) { 2.0 } else { 1.0 };
    let prod = calc::compute(&state, &city).await?;
    deduct(&state, &city, scale_cost(def["cost"].clone(), extra), prod.race_build_cost_mult).await?;
    let secs = time_for(def, target);
    let finish_at = chrono::Utc::now() + chrono::Duration::seconds(secs);
    sqlx::query("UPDATE city SET townhall_upgrading_to = $2, townhall_finish_at = $3 WHERE id = $1")
        .bind(city.id).bind(target as i16).bind(finish_at)
        .execute(&state.pool).await?;
    Ok(error::ok(json!({ "finishAt": finish_at.timestamp_millis() })))
}

async fn storage_ratio(
    State(state): State<Ctx>,
    player: Player,
    Path(city_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let city = load_owned(&state, player.id, city_id).await?;
    let food = body["food"].as_i64().unwrap_or(-1);
    let stone = body["stone"].as_i64().unwrap_or(-1);
    let oil = body["oil"].as_i64().unwrap_or(-1);
    let rare = body["rare"].as_i64().unwrap_or(-1);
    if food < 0 || stone < 0 || oil < 0 || rare < 0 || food + stone + oil + rare != 100 {
        return Err(ApiError::param("四项存储比例必须为 0~100，且总和为 100"));
    }
    sqlx::query("UPDATE city SET store_food_pct = $2, store_stone_pct = $3, store_oil_pct = $4, store_rare_pct = $5 WHERE id = $1")
        .bind(city.id).bind(food as i16).bind(stone as i16).bind(oil as i16).bind(rare as i16)
        .execute(&state.pool).await?;
    Ok(error::ok(json!({
        "message": "存储配比已更新",
        "storeFoodPct": food, "storeStonePct": stone, "storeOilPct": oil, "storeRarePct": rare
    })))
}

async fn set_workers(
    State(state): State<Ctx>,
    player: Player,
    Path((city_id, _building_id)): Path<(i64, i64)>,
    Json(_body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    load_owned(&state, player.id, city_id).await?;
    Err(biz_state("工作人口由生产建筑满编自动占用，产率随全城人口自动调节，无需手动调整"))
}

async fn map_tiles(State(state): State<Ctx>, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, ApiError> {
    let min_x: i64 = q.get("minX").and_then(|v| v.parse().ok()).unwrap_or(0).max(0);
    let min_y: i64 = q.get("minY").and_then(|v| v.parse().ok()).unwrap_or(0).max(0);
    let max_x: i64 = q.get("maxX").and_then(|v| v.parse().ok()).unwrap_or(99).min(99);
    let max_y: i64 = q.get("maxY").and_then(|v| v.parse().ok()).unwrap_or(99).min(99);
    let rows = sqlx::query(
        "SELECT t.id, t.x::bigint AS x, t.y::bigint AS y, t.terrain::bigint AS terrain, t.level::bigint AS level, \
         t.status::bigint AS status, COALESCE(t.owner_city_id, c.id) AS owner_city_id, t.next_decay_at, \
         c.name AS city_name, c.player_id, c.townhall_level::bigint AS townhall_level, p.username, \
         COALESCE(s.power, 0)::bigint AS power \
         FROM tile t LEFT JOIN city c ON c.tile_id = t.id OR c.id = t.owner_city_id \
         LEFT JOIN player p ON p.id = c.player_id \
         LEFT JOIN player_power_snapshot s ON s.player_id = c.player_id \
         WHERE t.x BETWEEN $1 AND $2 AND t.y BETWEEN $3 AND $4 ORDER BY t.y, t.x",
    )
    .bind(min_x).bind(max_x).bind(min_y).bind(max_y)
    .fetch_all(&state.pool).await?;
    use sqlx::Row;
    let mut out = Vec::new();
    for r in rows {
        let terrain: i64 = r.get("terrain");
        let level: i64 = r.get("level");
        let status: i64 = r.get("status");
        let b = wildland_bonus(terrain, level);
        let (bonus, jewels) = if status == 1 || status == 3 {
            let j: Vec<Value> = state.cfg.jewels.iter()
                .filter(|j| j["terrain"].as_array().map(|a| a.iter().any(|v| v.as_i64() == Some(terrain))).unwrap_or(false))
                .map(|j| json!({ "type": j["id"], "name": j["name"], "icon": j["icon"], "price": j["price"] }))
                .collect();
            (json!({ "food": (b[0] * 100.0).round() as i64, "stone": (b[1] * 100.0).round() as i64,
                     "oil": (b[2] * 100.0).round() as i64, "rare": (b[3] * 100.0).round() as i64 }), Value::Array(j))
        } else {
            (Value::Null, Value::Null)
        };
        let (dtech, dtypes, dmin, dmax) = if status == 1 {
            let (lo, hi) = crate::expedition::wildland_troop_range(level);
            (
                json!(crate::expedition::wildland_tech_level(level)),
                json!(if level >= 6 { 4 } else { 2 }),
                json!(lo),
                json!(hi),
            )
        } else {
            (Value::Null, Value::Null, Value::Null, Value::Null)
        };
        out.push(json!({
            "id": r.get::<i64, _>("id"), "x": r.get::<i64, _>("x"), "y": r.get::<i64, _>("y"),
            "terrain": terrain, "level": level, "status": status,
            "ownerCityId": r.get::<Option<i64>, _>("owner_city_id"),
            "cityName": r.get::<Option<String>, _>("city_name"),
            "playerId": r.get::<Option<i64>, _>("player_id"),
            "playerName": r.get::<Option<String>, _>("username"),
            "townhallLevel": r.get::<Option<i64>, _>("townhall_level"),
            "power": r.get::<i64, _>("power"),
            "nextDecayAt": r.get::<Option<chrono::DateTime<chrono::Utc>>, _>("next_decay_at").map(error::iso_offset),
            "bonus": bonus, "jewelCandidates": jewels,
            "defenderTech": dtech, "defenderMaxTypes": dtypes,
            "defenderMinCount": dmin, "defenderMaxCount": dmax,
        }));
    }
    Ok(error::ok(Value::Array(out)))
}

async fn map_cities(State(state): State<Ctx>) -> Result<Json<Value>, ApiError> {
    let rows = sqlx::query(
        "SELECT c.id, c.name, c.player_id, p.username, c.tile_id, t.x::bigint AS x, t.y::bigint AS y, \
         c.townhall_level::bigint AS townhall_level, COALESCE(s.power, 0)::bigint AS power \
         FROM city c JOIN player p ON p.id = c.player_id JOIN tile t ON t.id = c.tile_id \
         LEFT JOIN player_power_snapshot s ON s.player_id = c.player_id \
         ORDER BY COALESCE(s.power, 0) DESC, c.id",
    )
    .fetch_all(&state.pool).await?;
    use sqlx::Row;
    let out: Vec<Value> = rows.iter().map(|r| json!({
        "cityId": r.get::<i64, _>("id"), "cityName": r.get::<String, _>("name"),
        "playerId": r.get::<i64, _>("player_id"), "playerName": r.get::<String, _>("username"),
        "tileId": r.get::<i64, _>("tile_id"), "x": r.get::<i64, _>("x"), "y": r.get::<i64, _>("y"),
        "townhallLevel": r.get::<i64, _>("townhall_level"), "power": r.get::<i64, _>("power"),
    })).collect();
    Ok(error::ok(Value::Array(out)))
}

async fn wildlands(State(state): State<Ctx>, player: Player) -> Result<Json<Value>, ApiError> {
    let v = wildland::list(&state, player.id).await.map_err(ApiError::internal)?;
    Ok(error::ok(v))
}

async fn reports(State(state): State<Ctx>, player: Player, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, ApiError> {
    let city_id: i64 = q.get("cityId").and_then(|v| v.parse().ok())
        .ok_or_else(|| ApiError::param("缺少城市ID"))?;
    let limit: i64 = q.get("limit").and_then(|v| v.parse().ok()).unwrap_or(50).clamp(1, 100);
    let v = report::list(&state, player.id, city_id, limit).await?;
    Ok(error::ok(v))
}

async fn report_live(State(state): State<Ctx>, player: Player, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    let v = report::live(&state, player.id, id).await?;
    Ok(error::ok(v))
}

async fn leaderboard_power(State(state): State<Ctx>, player: Player, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, ApiError> {
    let page: i64 = q.get("page").and_then(|v| v.parse().ok()).unwrap_or(1);
    let size: i64 = q.get("size").and_then(|v| v.parse().ok()).unwrap_or(30);
    let v = power::leaderboard_power(&state, player.id, page, size).await.map_err(ApiError::internal)?;
    Ok(error::ok(v))
}

const RESOURCE_NAMES: [(&str, &str, i64); 5] = [
    ("food", "粮食", 1),
    ("stone", "矿产", 2),
    ("oil", "石油", 3),
    ("rare", "稀土", 4),
    ("gold", "黄金", 5),
];

/// 公告附件视图（对齐 Java `AnnouncementService.attachmentViews`）。
fn attachment_views(cfg: &Config, raw: &str) -> Vec<Value> {
    let arr: Vec<Value> = serde_json::from_str::<Value>(if raw.trim().is_empty() { "[]" } else { raw })
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    let mut out = Vec::new();
    for n in arr {
        let ty = n["type"].as_str().unwrap_or("").to_string();
        let count = n["amount"].as_i64().or_else(|| n["count"].as_i64()).unwrap_or(0);
        if count <= 0 {
            continue;
        }
        let mut m = serde_json::Map::new();
        m.insert("type".into(), json!(ty));
        m.insert("count".into(), json!(count));
        match ty.as_str() {
            "resource" => {
                let key = n["key"].as_str().unwrap_or("").to_string();
                let (_, name, icon) = RESOURCE_NAMES
                    .iter()
                    .find(|(k, _, _)| *k == key)
                    .copied()
                    .unwrap_or((key.as_str(), key.as_str(), 1));
                m.insert("key".into(), json!(key));
                m.insert("name".into(), json!(name));
                m.insert("iconKind".into(), json!("resources"));
                m.insert("iconId".into(), json!(icon));
            }
            "item" => {
                let item_type = n["itemType"].as_i64().unwrap_or(0);
                let name = cfg
                    .items
                    .iter()
                    .find(|i| i["id"].as_i64() == Some(item_type))
                    .map(|i| i["name"].clone())
                    .unwrap_or(json!(format!("道具 {item_type}")));
                m.insert("itemType".into(), json!(item_type));
                m.insert("name".into(), name);
                m.insert("iconKind".into(), json!("items"));
                m.insert("iconId".into(), json!(item_type));
            }
            "jewel" => {
                let jewel_type = n["jewelType"].as_i64().unwrap_or(0);
                let name = cfg
                    .jewels
                    .iter()
                    .find(|j| j["id"].as_i64() == Some(jewel_type))
                    .map(|j| j["name"].clone())
                    .unwrap_or(json!(format!("珠宝 {jewel_type}")));
                m.insert("jewelType".into(), json!(jewel_type));
                m.insert("name".into(), name);
                m.insert("iconKind".into(), json!("jewels"));
                m.insert("iconId".into(), json!(jewel_type));
            }
            _ => continue,
        }
        out.push(Value::Object(m));
    }
    out
}

async fn announcements(State(state): State<Ctx>, player: Player) -> Result<Json<Value>, ApiError> {
    ensure_announcements(&state, player.id).await?;
    let rows = sqlx::query(
        "SELECT pa.id, pa.announcement_id, a.title, a.body, pa.attachments::text AS attachments, a.publish_at, a.expire_at, \
         pa.read_at, pa.claimed_at FROM player_announcement pa JOIN announcement a ON a.id = pa.announcement_id \
         WHERE pa.player_id = $1 AND a.status = 1 ORDER BY a.publish_at DESC, pa.id DESC",
    )
    .bind(player.id)
    .fetch_all(&state.pool)
    .await?;
    use sqlx::Row;
    let now = chrono::Utc::now();
    let mut items = Vec::new();
    for r in &rows {
        let attachments_raw: Option<String> = r.get("attachments");
        let attachments = attachment_views(&state.cfg, attachments_raw.as_deref().unwrap_or("[]"));
        let expire_at: chrono::DateTime<chrono::Utc> = r.get("expire_at");
        let claimed_at: Option<chrono::DateTime<chrono::Utc>> = r.get("claimed_at");
        let read_at: Option<chrono::DateTime<chrono::Utc>> = r.get("read_at");
        let publish_at: chrono::DateTime<chrono::Utc> = r.get("publish_at");
        let expired = expire_at <= now;
        let claimed = claimed_at.is_some();
        let claimable = !claimed && !expired && !attachments.is_empty();
        items.push(json!({
            "id": r.get::<i64, _>("id"),
            "announcementId": r.get::<i64, _>("announcement_id"),
            "title": r.get::<String, _>("title"),
            "body": r.get::<String, _>("body"),
            "attachments": attachments,
            "publishAt": publish_at.timestamp_millis(),
            "expireAt": expire_at.timestamp_millis(),
            "read": read_at.is_some(),
            "claimed": claimed,
            "expired": expired,
            "claimable": claimable,
            "claimedAt": claimed_at.map(|t| t.timestamp_millis()),
        }));
    }
    let unread: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM player_announcement pa JOIN announcement a ON a.id = pa.announcement_id \
         WHERE pa.player_id = $1 AND pa.read_at IS NULL AND a.status = 1",
    )
    .bind(player.id)
    .fetch_one(&state.pool)
    .await?;
    Ok(error::ok(json!({ "items": items, "unread": unread })))
}

/// 补齐当前有效公告（Java `AnnouncementMapper.ensureForPlayer`）。
async fn ensure_announcements(state: &Ctx, player_id: i64) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO player_announcement(announcement_id, player_id, attachments) \
         SELECT a.id, $1, a.default_attachments FROM announcement a \
         WHERE a.status = 1 AND a.publish_at <= now() AND a.expire_at > now() \
         ON CONFLICT (announcement_id, player_id) DO NOTHING",
    )
    .bind(player_id)
    .execute(&state.pool)
    .await?;
    Ok(())
}

async fn announcements_unread(State(state): State<Ctx>, player: Player) -> Result<Json<Value>, ApiError> {
    ensure_announcements(&state, player.id).await?;
    let unread: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM player_announcement pa JOIN announcement a ON a.id = pa.announcement_id \
         WHERE pa.player_id = $1 AND pa.read_at IS NULL AND a.status = 1",
    )
    .bind(player.id).fetch_one(&state.pool).await?;
    Ok(error::ok(json!({ "unread": unread })))
}

async fn announcement_read(State(state): State<Ctx>, player: Player, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    ensure_announcements(&state, player.id).await?;
    sqlx::query(
        "UPDATE player_announcement SET read_at = now() WHERE player_id = $1 AND id = $2 AND read_at IS NULL",
    )
    .bind(player.id).bind(id).execute(&state.pool).await?;
    Ok(error::ok(json!({ "ok": true })))
}

/// 领取公告附件：资源入城，道具/珠宝入背包（对齐 Java `AnnouncementService.claim`）。
async fn announcement_claim(
    State(state): State<Ctx>,
    player: Player,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    ensure_announcements(&state, player.id).await?;
    let row: Option<(String, Option<chrono::DateTime<chrono::Utc>>, chrono::DateTime<chrono::Utc>)> =
        sqlx::query_as(
            "SELECT pa.attachments::text, pa.claimed_at, a.expire_at \
             FROM player_announcement pa JOIN announcement a ON a.id = pa.announcement_id \
             WHERE pa.player_id = $1 AND pa.id = $2 AND a.status = 1",
        )
        .bind(player.id)
        .bind(id)
        .fetch_optional(&state.pool)
        .await?;
    let (att_text, claimed_at, expire_at) =
        row.ok_or_else(|| ApiError::new(error::PARAM_ERROR, "参数错误: 公告不存在"))?;
    if claimed_at.is_some() {
        return Err(ApiError::new(error::STATE_ERROR, "状态冲突: 该公告奖励已领取"));
    }
    if expire_at <= chrono::Utc::now() {
        return Err(ApiError::new(error::STATE_ERROR, "状态冲突: 该公告奖励已过期"));
    }
    let rewards = attachment_views(&state.cfg, &att_text);
    if rewards.is_empty() {
        return Err(ApiError::new(error::PARAM_ERROR, "参数错误: 该公告没有可领取奖励"));
    }
    let city: Option<(i64, i64, i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT id, food::bigint, stone::bigint, oil::bigint, rare::bigint, gold::bigint \
         FROM city WHERE player_id = $1 ORDER BY id LIMIT 1",
    )
    .bind(player.id)
    .fetch_optional(&state.pool)
    .await?;
    let (city_id, mut food, mut stone, mut oil, mut rare, mut gold) =
        city.ok_or_else(|| ApiError::new(error::STATE_ERROR, "状态冲突: 请先建立城市后再领取"))?;
    let parsed: Value = serde_json::from_str(&att_text).unwrap_or(json!([]));
    let nodes = parsed.as_array().cloned().unwrap_or_default();
    for node in &nodes {
        let kind = node.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let count = node
            .get("amount")
            .and_then(|v| v.as_i64())
            .or_else(|| node.get("count").and_then(|v| v.as_i64()))
            .unwrap_or(0);
        if count <= 0 {
            continue;
        }
        match kind {
            "resource" => {
                let key = node.get("key").and_then(|v| v.as_str()).unwrap_or("");
                match key {
                    "food" => food += count,
                    "stone" => stone += count,
                    "oil" => oil += count,
                    "rare" => rare += count,
                    "gold" => gold += count,
                    other => {
                        return Err(ApiError::new(error::PARAM_ERROR, format!("参数错误: 未知资源类型: {other}")))
                    }
                }
            }
            "item" => {
                let t = node.get("itemType").and_then(|v| v.as_i64()).unwrap_or(0);
                sqlx::query(
                    "INSERT INTO player_item(player_id, item_type, count) VALUES($1,$2,$3) \
                     ON CONFLICT (player_id, item_type) DO UPDATE SET count = player_item.count + EXCLUDED.count",
                )
                .bind(player.id).bind(t).bind(count.min(i32::MAX as i64)).execute(&state.pool).await?;
            }
            "jewel" => {
                let t = node.get("jewelType").and_then(|v| v.as_i64()).unwrap_or(0);
                sqlx::query(
                    "INSERT INTO player_jewel(player_id, jewel_type, count) VALUES($1,$2,$3) \
                     ON CONFLICT (player_id, jewel_type) DO UPDATE SET count = player_jewel.count + EXCLUDED.count",
                )
                .bind(player.id).bind(t).bind(count.min(i32::MAX as i64)).execute(&state.pool).await?;
            }
            other => {
                return Err(ApiError::new(error::PARAM_ERROR, format!("参数错误: 未知附件类型: {other}")))
            }
        }
    }
    sqlx::query("UPDATE city SET food=$2, stone=$3, oil=$4, rare=$5, gold=$6 WHERE id=$1")
        .bind(city_id).bind(food).bind(stone).bind(oil).bind(rare).bind(gold)
        .execute(&state.pool).await?;
    let affected = sqlx::query(
        "UPDATE player_announcement SET claimed_at = now(), read_at = COALESCE(read_at, now()) \
         WHERE player_id = $1 AND id = $2 AND claimed_at IS NULL",
    )
    .bind(player.id).bind(id).execute(&state.pool).await?.rows_affected();
    if affected == 0 {
        return Err(ApiError::new(error::STATE_ERROR, "状态冲突: 该公告奖励已领取"));
    }
    Ok(error::ok(json!({
        "id": id, "cityId": city_id, "rewards": rewards,
        "food": food, "stone": stone, "oil": oil, "rare": rare, "gold": gold,
        "claimedAt": chrono::Utc::now().timestamp_millis(),
    })))
}

async fn expedition_preview(State(state): State<Ctx>, player: Player, Json(body): Json<Value>) -> Result<Json<Value>, ApiError> {
    let out = expedition::preview(&state, player.id, &body).await?;
    Ok(error::ok(out))
}

async fn expedition_create(State(state): State<Ctx>, player: Player, Json(body): Json<Value>) -> Result<Json<Value>, ApiError> {
    let out = expedition::create(&state, player.id, &body).await?;
    Ok(error::ok(out))
}

async fn expedition_active(State(state): State<Ctx>, player: Player, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, ApiError> {
    let city_id: i64 = q.get("cityId").and_then(|s| s.parse().ok()).unwrap_or(0);
    expedition::settle_due(&state, 20).await?;
    let out = expedition::hq_view(&state, player.id, city_id).await?;
    Ok(error::ok(out))
}