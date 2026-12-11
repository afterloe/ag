//! 出征撤退 + 战报实时指挥。
//!
//! 语义对齐 Java：
//! - `ExpeditionService.retreat`（17-决议2 / US-7-3）：MOVING/ARRIVED 可撤，往返石油全额返还，
//!   召回在采驻军时先补齐采集尾数（含珠宝判定）再走返程；
//! - `ReportController.command`：先按战报归属做权限校验，再把 `commands` 交给
//!   `LiveBattleService.command` 的 Rust 实现（`crate::live::command`）：战斗不在内存 →
//!   `{ok:false,reason:"战斗已结束或不存在"}`；非进攻方 → `{ok:false,reason:"不是你的战斗"}`。

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{json, Map, Value};
use sqlx::Row;

use crate::auth::Player;
use crate::config;
use crate::db::{self, CityRow};
use crate::error::{self, ApiError};
use crate::expedition::tile_info;
use crate::AppState;

const COLLECT_CAP_SEC: i64 = 8 * 3600;
const COLLECT_SCALE: f64 = 0.3;
const JEWEL_ROLL_HOURS: i64 = 8;
const JEWEL_ROLL_CHANCE: f64 = 0.20;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/reports/{id}/command", post(command))
        .route("/api/expeditions/{id}/retreat", post(retreat))
}

// ---------------------------------------------------------------- 数据读取

struct Exp {
    id: i64,
    city_id: i64,
    from_tile_id: i64,
    to_tile_id: i64,
    composition: String,
    carrying: String,
    status: String,
}

async fn load_exp(state: &Arc<AppState>, id: i64) -> Result<Option<Exp>, ApiError> {
    let row = sqlx::query(
        "SELECT id::bigint AS id, city_id::bigint AS city_id, from_tile_id::bigint AS from_tile_id, \
         to_tile_id::bigint AS to_tile_id, COALESCE(composition_snapshot::text, '{}') AS composition, \
         COALESCE(carrying::text, '{}') AS carrying, status FROM expedition WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?;
    Ok(row.map(|r| Exp {
        id: r.get("id"),
        city_id: r.get("city_id"),
        from_tile_id: r.get("from_tile_id"),
        to_tile_id: r.get("to_tile_id"),
        composition: r.get("composition"),
        carrying: r.get("carrying"),
        status: r.get("status"),
    }))
}

async fn update_carrying(
    state: &Arc<AppState>,
    expedition_id: i64,
    carrying: &Map<String, Value>,
) -> Result<(), ApiError> {
    let text = Value::Object(carrying.clone()).to_string();
    sqlx::query("UPDATE expedition SET carrying = $2::jsonb WHERE id = $1")
        .bind(expedition_id)
        .bind(text)
        .execute(&state.pool)
        .await?;
    Ok(())
}

fn parse_obj(text: &str) -> Map<String, Value> {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(m)) => m,
        _ => Map::new(),
    }
}

fn units_vec(composition: &str) -> Vec<(i64, i64)> {
    let root = parse_obj(composition);
    let Some(arr) = root.get("attacker").and_then(|a| a.get("units")).and_then(|u| u.as_array())
    else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|u| {
            let ty = u.get("troopType").and_then(Value::as_i64).unwrap_or(0);
            let count = u.get("count").and_then(Value::as_i64).unwrap_or(0);
            if count > 0 {
                Some((ty, count))
            } else {
                None
            }
        })
        .collect()
}

fn units_map(composition: &str) -> HashMap<i64, i64> {
    let mut out = HashMap::new();
    for (ty, count) in units_vec(composition) {
        if ty > 0 {
            *out.entry(ty).or_insert(0) += count;
        }
    }
    out
}

fn total_load(cfg: &config::Config, composition: &str) -> i64 {
    units_vec(composition)
        .iter()
        .map(|(ty, count)| cfg.troop(*ty)["load"].as_i64().unwrap_or(0) * *count)
        .sum()
}

fn has_collect(exp: &Exp) -> bool {
    parse_obj(&exp.carrying)
        .get("collect")
        .map(Value::is_object)
        .unwrap_or(false)
}

fn collect_start_at(exp: &Exp) -> i64 {
    parse_obj(&exp.carrying)
        .get("collect")
        .and_then(|c| c.get("startAt"))
        .and_then(Value::as_i64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------- 采集尾数结算

/// Java `settleCollect`：把采集进度结算到当前时刻，返回带 `collect` 的携带物（无则 None）。
fn settle_collect(state: &AppState, exp: &Exp, now_ms: i64) -> Option<Map<String, Value>> {
    let mut root = parse_obj(&exp.carrying);
    let collect = match root.get("collect") {
        Some(v) if v.is_object() => v.clone(),
        _ => return None,
    };
    let start_at = collect.get("startAt").and_then(Value::as_i64).unwrap_or(0);
    if start_at <= 0 {
        return None;
    }
    let keys: Vec<String> = collect
        .get("keys")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    if keys.is_empty() {
        return Some(root);
    }

    let actual_w = total_load(&state.cfg, &exp.composition);
    let mut w = collect.get("W").and_then(Value::as_i64).unwrap_or(0).max(0);
    if w <= 100_000 && actual_w > w {
        w = actual_w;
        if let Some(Value::Object(c)) = root.get_mut("collect") {
            c.insert("W".to_string(), json!(w));
        }
    }

    let l = collect.get("L").and_then(Value::as_i64).unwrap_or(1);
    let lg = collect.get("Lg").and_then(Value::as_f64).unwrap_or(0.0);
    let r = collect.get("R").and_then(Value::as_f64).unwrap_or(0.0);
    let credited = collect.get("credited").and_then(Value::as_i64).unwrap_or(0);

    let elapsed_sec = ((now_ms - start_at).max(0)) as f64 / 1000.0;
    let hours = elapsed_sec.min(COLLECT_CAP_SEC as f64) / 3600.0;
    let total =
        (0.01 * hours * w as f64 * l as f64 * (1.0 + lg * 0.02) * r * COLLECT_SCALE).floor() as i64;
    let delta = total - credited;
    let n = keys.len() as i64;

    if delta > 0 {
        let per = delta / n;
        if per > 0 {
            let loot = root.entry("loot".to_string()).or_insert_with(|| json!({}));
            if !loot.is_object() {
                *loot = json!({});
            }
            if let Some(obj) = loot.as_object_mut() {
                for key in &keys {
                    let cur = obj.get(key).and_then(Value::as_i64).unwrap_or(0);
                    obj.insert(key.clone(), json!(cur + per));
                }
            }
            if let Some(Value::Object(c)) = root.get_mut("collect") {
                c.insert("credited".to_string(), json!(credited + per * n));
                c.insert("lastSettle".to_string(), json!(now_ms));
            }
        }
    }
    Some(root)
}

// ---------------------------------------------------------------- 珠宝判定（召回采集时）

fn jewel_dto(def: &Value) -> Value {
    json!({
        "type": def.get("id").cloned().unwrap_or(Value::Null),
        "name": def.get("name").cloned().unwrap_or(Value::Null),
        "icon": def.get("icon").cloned().unwrap_or(Value::Null),
        "price": def.get("price").cloned().unwrap_or(Value::Null),
    })
}

fn jewel_candidates(cfg: &config::Config, terrain: i64) -> Vec<Value> {
    cfg.jewels
        .iter()
        .filter(|j| {
            j.get("terrain")
                .and_then(Value::as_array)
                .map(|a| a.iter().any(|v| v.as_i64() == Some(terrain)))
                .unwrap_or(false)
        })
        .cloned()
        .collect()
}

fn pick_jewel(candidates: &[Value]) -> Value {
    if candidates.is_empty() {
        return Value::Null;
    }
    let idx = (rand::random::<f64>() * candidates.len() as f64).floor() as usize;
    candidates[idx.min(candidates.len() - 1)].clone()
}

/// Java `JewelService.grantForCollect`：每满 8h 判定 20%、最多 3 次，满 24h 全不中兜底 1 颗。
async fn grant_for_collect(
    state: &Arc<AppState>,
    player_id: i64,
    tile_id: i64,
    terrain: i64,
    start_at: i64,
    now_ms: i64,
) -> Result<Value, ApiError> {
    let mut rolls: Vec<Value> = Vec::new();
    let mut won: Vec<(i64, Value, i64)> = Vec::new();
    let mut elapsed_hours = 0i64;
    let mut roll_count = 0i64;
    let mut hit_count = 0i64;
    let mut guaranteed = false;
    let mut guaranteed_jewel = Value::Null;

    if start_at > 0 {
        let t = ((now_ms - start_at).max(0)) / 1000 / 3600;
        elapsed_hours = t;
        let candidates = jewel_candidates(&state.cfg, terrain);
        if t >= JEWEL_ROLL_HOURS && !candidates.is_empty() {
            roll_count = (t / JEWEL_ROLL_HOURS).min(3);
            for i in 0..roll_count {
                let hit = rand::random::<f64>() < JEWEL_ROLL_CHANCE;
                let jewel = if hit {
                    let def = pick_jewel(&candidates);
                    let dto = jewel_dto(&def);
                    let id = def.get("id").and_then(Value::as_i64).unwrap_or(0);
                    if let Some(entry) = won.iter_mut().find(|(k, _, _)| *k == id) {
                        entry.2 += 1;
                    } else {
                        won.push((id, dto.clone(), 1));
                    }
                    hit_count += 1;
                    dto
                } else {
                    Value::Null
                };
                rolls.push(json!({ "index": i + 1, "hours": (i + 1) * JEWEL_ROLL_HOURS, "hit": hit, "jewel": jewel }));
            }
            if t >= 24 && hit_count == 0 {
                let def = pick_jewel(&candidates);
                let dto = jewel_dto(&def);
                let id = def.get("id").and_then(Value::as_i64).unwrap_or(0);
                if let Some(entry) = won.iter_mut().find(|(k, _, _)| *k == id) {
                    entry.2 += 1;
                } else {
                    won.push((id, dto.clone(), 1));
                }
                guaranteed = true;
                guaranteed_jewel = dto;
            }
        }
    }

    let mut jewels: Vec<Value> = Vec::new();
    for (id, dto, count) in &won {
        if *count <= 0 {
            continue;
        }
        sqlx::query(
            "INSERT INTO player_jewel(player_id, jewel_type, count) VALUES($1, $2, $3) \
             ON CONFLICT (player_id, jewel_type) DO UPDATE SET count = player_jewel.count + EXCLUDED.count",
        )
        .bind(player_id)
        .bind(*id as i16)
        .bind(*count as i32)
        .execute(&state.pool)
        .await?;
        let mut m = match dto {
            Value::Object(m) => m.clone(),
            _ => Map::new(),
        };
        m.insert("count".to_string(), json!(count));
        jewels.push(Value::Object(m));
    }

    // 审计日志（Java `saveLog`）：写失败不阻断发放。
    let detail = json!({ "rolls": &rolls, "guaranteedJewel": &guaranteed_jewel, "jewels": &jewels });
    let start_dt = if start_at > 0 {
        chrono::DateTime::<chrono::Utc>::from_timestamp_millis(start_at)
    } else {
        None
    };
    let _ = sqlx::query(
        "INSERT INTO collect_jewel_log(player_id, tile_id, terrain, start_at, end_at, elapsed_hours, \
         roll_count, hit_count, guaranteed, detail) \
         VALUES($1, $2, $3, $4, now(), $5, $6, $7, $8, $9::jsonb)",
    )
    .bind(player_id)
    .bind(tile_id)
    .bind(terrain as i16)
    .bind(start_dt)
    .bind(elapsed_hours)
    .bind(roll_count as i16)
    .bind(hit_count as i16)
    .bind(guaranteed)
    .bind(detail.to_string())
    .execute(&state.pool)
    .await;

    Ok(Value::Array(jewels))
}

// ---------------------------------------------------------------- 撤回用工具

/// Java `writeReturnCarrying`：冻结当前幸存数与返程物资，清采集标记，cargo 并入 loot。
fn return_carrying(exp: &Exp) -> Map<String, Value> {
    let mut root = parse_obj(&exp.carrying);
    if !root.get("survived").map(Value::is_object).unwrap_or(false) {
        let mut survived = Map::new();
        for (ty, count) in units_vec(&exp.composition) {
            survived.insert(ty.to_string(), json!(count));
        }
        root.insert("survived".to_string(), Value::Object(survived));
    }
    if !root.get("loot").map(Value::is_object).unwrap_or(false) {
        root.insert("loot".to_string(), json!({}));
    }
    root.remove("collect");
    if let Some(Value::Object(cargo)) = root.remove("cargo") {
        if let Some(loot) = root.get_mut("loot").and_then(Value::as_object_mut) {
            for (k, v) in cargo {
                let add = v.as_i64().unwrap_or(0);
                let cur = loot.get(&k).and_then(Value::as_i64).unwrap_or(0);
                loot.insert(k, json!(cur + add));
            }
        }
    }
    root
}

/// Java `cancelCollectForExpedition`：召回在采驻军前补齐尾数、发珠宝、清采集标记。
async fn cancel_collect_for_expedition(
    state: &Arc<AppState>,
    expedition_id: i64,
) -> Result<(), ApiError> {
    let Some(exp) = load_exp(state, expedition_id).await? else {
        return Ok(());
    };
    if !has_collect(&exp) {
        return Ok(());
    }
    let now = chrono::Utc::now().timestamp_millis();
    let start_at = collect_start_at(&exp);
    let settled = settle_collect(state, &exp, now);

    let Some(city) = db::find_city(&state.pool, exp.city_id).await? else {
        return Ok(());
    };
    if start_at > 0 {
        if let Some(tile) = tile_info(state, exp.to_tile_id).await? {
            grant_for_collect(state, city.player_id, exp.to_tile_id, tile.terrain, start_at, now)
                .await?;
        }
    }
    if let Some(root) = settled {
        let mut root = root;
        root.remove("collect");
        update_carrying(state, exp.id, &root).await?;
    }
    Ok(())
}

/// Java `isOwnTarget`：目的地是己方城市或己方已占领野地（用于驻地间石油与时间减半）。
async fn is_own_target(
    state: &Arc<AppState>,
    city: &CityRow,
    to: &crate::expedition::TileInfo,
) -> Result<bool, ApiError> {
    if to.status == 3 {
        if let Some(owner_id) = to.owner_city_id {
            let owner = db::find_city(&state.pool, owner_id).await?;
            return Ok(owner.map(|c| c.player_id == city.player_id).unwrap_or(false));
        }
        return Ok(false);
    }
    if to.status == 2 {
        if to.id == city.tile_id {
            return Ok(true);
        }
        let n: i64 =
            sqlx::query_scalar("SELECT COUNT(*)::bigint FROM city WHERE player_id = $1 AND tile_id = $2")
                .bind(city.player_id)
                .bind(to.id)
                .fetch_one(&state.pool)
                .await?;
        return Ok(n > 0);
    }
    Ok(false)
}

// ---------------------------------------------------------------- handlers

/// POST /api/expeditions/{id}/retreat
/// Java 返回 `ApiResponse.ok(null, ...)`，此处同构返回 `data: null`。
async fn retreat(
    State(state): State<Arc<AppState>>,
    player: Player,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let exp = load_exp(&state, id).await?.ok_or_else(|| ApiError::param("出征不存在"))?;
    let city = db::find_city(&state.pool, exp.city_id).await?;
    let Some(city) = city else {
        return Err(ApiError::forbidden());
    };
    if city.player_id != player.id {
        return Err(ApiError::forbidden());
    }
    if exp.status != "MOVING" && exp.status != "ARRIVED" {
        return Err(ApiError::new(
            error::STATE_ERROR,
            "状态冲突: 当前状态不可撤回（重复撤回/已战斗/已返程）",
        ));
    }

    // ARRIVED：先补齐采集尾数（含珠宝）并清 collect，再重新读取最新 carrying。
    if exp.status == "ARRIVED" {
        cancel_collect_for_expedition(&state, id).await?;
    }
    let exp = load_exp(&state, id).await?.ok_or_else(|| {
        ApiError::new(error::SYSTEM_ERROR, "系统错误: 召回时找不到出征记录")
    })?;

    let carrying = return_carrying(&exp);
    update_carrying(&state, exp.id, &carrying).await?;

    // 返程时间按剩余路程 = 原行军时间（去程未抵达，故仍以目的地测算）。
    let units = units_map(&exp.composition);
    let back_sec = match crate::expedition::march_calc(&state, &city, exp.to_tile_id, &units, None, false).await {
        Ok(m) => m.march_sec,
        Err(_) => 60,
    };
    let return_at = chrono::Utc::now() + chrono::Duration::seconds(back_sec);
    sqlx::query("UPDATE expedition SET status = 'RETREATING', return_at = $2 WHERE id = $1")
        .bind(exp.id)
        .bind(return_at)
        .execute(&state.pool)
        .await?;

    // 往返石油全额返还：按快照兵种×耗油×D×2 重算（不乘种族系数，Java 口径）。
    let from = tile_info(&state, exp.from_tile_id).await?;
    let to = tile_info(&state, exp.to_tile_id).await?;
    let distance = match (&from, &to) {
        (Some(f), Some(t)) => {
            let dx = (t.x - f.x) as f64;
            let dy = (t.y - f.y) as f64;
            (dx * dx + dy * dy).sqrt()
        }
        _ => 0.0,
    };
    let mut oil_per_grid = 0.0;
    for (ty, count) in &units {
        oil_per_grid += state.cfg.troop(*ty)["oilPerKm"].as_f64().unwrap_or(0.0) * *count as f64;
    }
    let own = match &to {
        Some(t) => is_own_target(&state, &city, t).await?,
        None => false,
    };
    let refund = (oil_per_grid * distance * 2.0 * if own { 0.5 } else { 1.0 }).floor() as i64;
    let refund = refund.max(0);

    // Java 此处用 lockById 的原始值写回（不结算产速），仅石油 + 退款、last_calc_time=now。
    db::update_city_settle(
        &state.pool,
        city.id,
        city.food,
        city.stone,
        city.oil + refund,
        city.rare,
        city.gold,
        city.population,
        city.working_pop,
        city.idle_pop,
    )
    .await?;

    Ok(error::ok(Value::Null))
}

/// POST /api/reports/{id}/command
/// body: `{ commands: [{ troopType, action, targetType? }] }`
///
/// 权限沿 Java `ownedReport`：战报归属城必须属于当前玩家；随后交由 [`crate::live::command`]。
async fn command(
    State(state): State<Arc<AppState>>,
    player: Player,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let row = sqlx::query("SELECT city_id::bigint AS city_id FROM battle_report WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?;
    let Some(row) = row else {
        return Err(ApiError::param("战报不存在"));
    };
    let city_id: i64 = row.get("city_id");
    let city = db::find_city(&state.pool, city_id).await?;
    match city {
        Some(c) if c.player_id == player.id => {}
        _ => return Err(ApiError::forbidden()),
    }
    let commands = body["commands"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    // 域外黑洞：战报绑的是城市不是地块，先查 phantom 竞技场；不在其中再走出征实时战斗。
    if let Some(out) = crate::phantom::command_phantom(&state, id, player.id, &commands).await {
        return Ok(error::ok(out));
    }
    let out = crate::live::command(&state, id, player.id, &commands).await;
    Ok(error::ok(out))
}
