//! 全区排行榜补充接口：官职榜 + 我的战绩，对齐 Java `LeaderboardService` / `PowerSnapshotMapper`。
//!
//! - 官职榜 `official`：品级降序，同品级按战力快照降序（战力并列按注册先后）；口径与
//!   `PowerSnapshotMapper.officialPage` 完全一致；
//! - 我的战绩 `me`：`{live, rank, power}`，`live` 复用 `power::live` 的实时战力明细，
//!   `rank`/`power` 取战力快照（`player_power_snapshot`）名次，无快照时为 null；
//! - 战力榜 `/api/leaderboard/power` 已在 `main.rs` 直连 `power::leaderboard_power`，本模块不重复注册。

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Map, Value};
use sqlx::Row;

use crate::auth::Player;
use crate::error::{self, ApiError};

pub fn routes() -> Router<Arc<crate::AppState>> {
    Router::new()
        .route("/api/leaderboard/official", get(official))
        .route("/api/leaderboard/me", get(me))
}

const MAX_PAGE_SIZE: i64 = 100;

fn normalize_page(q: &HashMap<String, String>) -> i64 {
    q.get("page")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(1)
        .max(1)
}

fn normalize_size(q: &HashMap<String, String>) -> i64 {
    q.get("size")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(30)
        .clamp(1, MAX_PAGE_SIZE)
}

async fn require_player(pool: &sqlx::PgPool, player_id: i64) -> Result<(), ApiError> {
    let found: Option<i64> = sqlx::query_scalar("SELECT id FROM player WHERE id = $1")
        .bind(player_id)
        .fetch_optional(pool)
        .await?;
    if found.is_none() {
        return Err(ApiError::new(error::UNAUTHORIZED, "未登录"));
    }
    Ok(())
}

/// 官职榜分页（page 从 1 起；size 1~100）。
async fn official_page(
    state: &Arc<crate::AppState>,
    player_id: i64,
    page: i64,
    size: i64,
) -> Result<Value, ApiError> {
    require_player(&state.pool, player_id).await?;
    let p = page.max(1);
    let s = size.clamp(1, MAX_PAGE_SIZE);
    let offset = (p - 1) * s;

    let rows = sqlx::query(
        "SELECT ROW_NUMBER() OVER (ORDER BY p.rank_code DESC, COALESCE(s.power, 0) DESC, p.id) AS rank_no, \
         p.id AS player_id, p.username, COALESCE(pr.race_id, 0)::bigint AS race_id, \
         (SELECT COUNT(*) FROM city c WHERE c.player_id = p.id)::bigint AS city_count, \
         p.rank_code::bigint AS rank_code, COALESCE(s.power, 0)::bigint AS power \
         FROM player p LEFT JOIN player_power_snapshot s ON s.player_id = p.id \
         LEFT JOIN player_race pr ON pr.player_id = p.id \
         ORDER BY p.rank_code DESC, COALESCE(s.power, 0) DESC, p.id LIMIT $1 OFFSET $2",
    )
    .bind(s)
    .bind(offset)
    .fetch_all(&state.pool)
    .await?;

    let cfg = state.cfg.as_ref();
    let mut list = Vec::new();
    for r in &rows {
        let race_id = r.get::<i64, _>("race_id");
        let rank_code = r.get::<i64, _>("rank_code");
        let race = cfg.race(race_id);
        let mut m = Map::new();
        m.insert("rank".into(), json!(r.get::<i64, _>("rank_no")));
        m.insert("playerId".into(), json!(r.get::<i64, _>("player_id")));
        m.insert("username".into(), json!(r.get::<String, _>("username")));
        m.insert("raceId".into(), json!(race.map(|x| x["id"].as_i64().unwrap_or(0)).unwrap_or(0)));
        m.insert(
            "raceName".into(),
            json!(race.and_then(|x| x["name"].as_str()).unwrap_or("未选择")),
        );
        m.insert(
            "raceKey".into(),
            match race.and_then(|x| x["key"].as_str()) {
                Some(k) => json!(k),
                None => Value::Null,
            },
        );
        m.insert("cityCount".into(), json!(r.get::<i64, _>("city_count")));
        m.insert("rankCode".into(), json!(rank_code));
        m.insert("rankName".into(), json!(crate::rank::rank_name(rank_code)));
        m.insert("power".into(), json!(r.get::<i64, _>("power")));
        m.insert(
            "me".into(),
            json!(r.get::<i64, _>("player_id") == player_id),
        );
        list.push(Value::Object(m));
    }

    let total: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM player")
        .fetch_one(&state.pool)
        .await?;
    let official_rank: Option<i64> = sqlx::query_scalar(
        "SELECT t.rank_no FROM ( \
           SELECT ROW_NUMBER() OVER (ORDER BY p.rank_code DESC, COALESCE(s.power, 0) DESC, p.id) AS rank_no, \
           p.id AS pid FROM player p LEFT JOIN player_power_snapshot s ON s.player_id = p.id) t \
         WHERE t.pid = $1",
    )
    .bind(player_id)
    .fetch_optional(&state.pool)
    .await?;
    let power_of_player: i64 = sqlx::query_scalar(
        "SELECT COALESCE(s.power, 0)::bigint FROM player p \
         LEFT JOIN player_power_snapshot s ON s.player_id = p.id WHERE p.id = $1",
    )
    .bind(player_id)
    .fetch_one(&state.pool)
    .await?;

    let mut data = Map::new();
    data.insert("page".into(), json!(p));
    data.insert("size".into(), json!(s));
    data.insert("total".into(), json!(total));
    data.insert("list".into(), Value::Array(list));
    data.insert(
        "me".into(),
        json!({
            "rank": official_rank,
            "power": power_of_player,
            "live": Value::Null,
        }),
    );
    Ok(Value::Object(data))
}

/// 我的战绩：实时战力明细 + 战力榜名次/快照值。
async fn me_view(
    state: &Arc<crate::AppState>,
    player_id: i64,
) -> Result<Value, ApiError> {
    require_player(&state.pool, player_id).await?;
    let live = crate::power::live(state, player_id)
        .await
        .map_err(ApiError::internal)?;
    let mine: Option<(i64, i64)> = sqlx::query_as(
        "SELECT t.rank_no, t.power FROM ( \
           SELECT ROW_NUMBER() OVER (ORDER BY power DESC, player_id) AS rank_no, player_id, power \
           FROM player_power_snapshot) t WHERE t.player_id = $1",
    )
    .bind(player_id)
    .fetch_optional(&state.pool)
    .await?;

    let (rank, power) = match mine {
        Some((r, p)) => (json!(r), json!(p)),
        None => (Value::Null, Value::Null),
    };
    Ok(json!({ "live": live, "rank": rank, "power": power }))
}

/// `GET /api/leaderboard/official?page=&size=`：官职榜分页。
async fn official(
    State(state): State<Arc<crate::AppState>>,
    player: Player,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let page = normalize_page(&q);
    let size = normalize_size(&q);
    Ok(error::ok(official_page(&state, player.id, page, size).await?))
}

/// `GET /api/leaderboard/me`：我的实时战力 + 战力榜名次。
async fn me(
    State(state): State<Arc<crate::AppState>>,
    player: Player,
) -> Result<Json<Value>, ApiError> {
    Ok(error::ok(me_view(&state, player.id).await?))
}
