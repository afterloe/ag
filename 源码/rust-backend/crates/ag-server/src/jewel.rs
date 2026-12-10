//! 珠宝栏（12-珠宝与官职系统）：对齐 Java `JewelService` / `JewelMapper` / `CollectJewelLogMapper`。
//!
//! - 珠宝独立于五种资源，不占负重/仓库；`player_jewel.count` 为持有量，只下发 count>0 的类别；
//! - 采集摇奖记录 `collect_jewel_log`：一次采集结算一行，detail 为 jsonb 原文（前端自行解析逐次判定）；
//! - 12.2 口径：每满 8h 一次独立 p=20% 判定、最多 3 次，t<8h 不判；满 24h 且 3 次全不中才补 1 颗随机兜底。

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};
use sqlx::Row;

use crate::auth::Player;
use crate::error::{self, ApiError};

pub fn routes() -> Router<Arc<crate::AppState>> {
    Router::new()
        .route("/api/jewels", get(my_jewels))
        .route("/api/jewels/collect-logs", get(collect_logs))
}

/// 发放珠宝（采集结算、活动奖励等复用）：`count` 为本次增量。
pub async fn grant(
    pool: &sqlx::PgPool,
    player_id: i64,
    jewel_type: i64,
    count: i64,
) -> sqlx::Result<u64> {
    let affected = sqlx::query(
        "INSERT INTO player_jewel(player_id, jewel_type, count) VALUES($1, $2, $3) \
         ON CONFLICT (player_id, jewel_type) DO UPDATE SET count = player_jewel.count + EXCLUDED.count",
    )
    .bind(player_id)
    .bind(jewel_type as i16)
    .bind(count as i32)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(affected)
}

fn jewel_def(cfg: &crate::config::Config, t: i64) -> Option<&Value> {
    cfg.jewels.iter().find(|j| j["id"].as_i64() == Some(t))
}

/// `GET /api/jewels`：当前玩家珠宝栏（只返回持有量 > 0 的类别）。
async fn my_jewels(
    State(state): State<Arc<crate::AppState>>,
    player: Player,
) -> Result<Json<Value>, ApiError> {
    let cfg = state.cfg.as_ref();
    let rows = sqlx::query(
        "SELECT jewel_type::bigint AS jewel_type, count::bigint AS cnt \
         FROM player_jewel WHERE player_id = $1 AND count > 0 ORDER BY jewel_type",
    )
    .bind(player.id)
    .fetch_all(&state.pool)
    .await?;

    let mut list = Vec::new();
    for r in &rows {
        let t = r.get::<i64, _>("jewel_type");
        // 配置里已下架的珠宝类型直接跳过（Java 侧会 NPE，这里容错）。
        if let Some(def) = jewel_def(cfg, t) {
            list.push(json!({
                "type": def["id"].as_i64().unwrap_or(t),
                "name": def["name"].as_str().unwrap_or(""),
                "icon": def["icon"].as_str().unwrap_or(""),
                "desc": def["desc"].as_str().unwrap_or(""),
                "price": def["price"].as_i64().unwrap_or(0),
                "count": r.get::<i64, _>("cnt"),
            }));
        }
    }
    Ok(error::ok(Value::Array(list)))
}

/// `GET /api/jewels/collect-logs?limit=`：采集摇奖记录（倒序，默认 20，clamp 1~50）。
async fn collect_logs(
    State(state): State<Arc<crate::AppState>>,
    player: Player,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let limit = q
        .get("limit")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(20)
        .clamp(1, 50);

    let rows = sqlx::query(
        "SELECT id::bigint AS id, tile_id::bigint AS tile_id, terrain::bigint AS terrain, \
         start_at, end_at, elapsed_hours::bigint AS elapsed_hours, roll_count::bigint AS roll_count, \
         hit_count::bigint AS hit_count, guaranteed, detail::text AS detail \
         FROM collect_jewel_log WHERE player_id = $1 ORDER BY id DESC LIMIT $2",
    )
    .bind(player.id)
    .bind(limit)
    .fetch_all(&state.pool)
    .await?;

    let mut list = Vec::new();
    for r in &rows {
        let start_at = r.get::<Option<chrono::DateTime<chrono::Utc>>, _>("start_at");
        let end_at = r.get::<Option<chrono::DateTime<chrono::Utc>>, _>("end_at");
        let detail_text = r.get::<Option<String>, _>("detail");
        let detail = detail_text
            .as_deref()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .unwrap_or_else(|| json!({}));
        list.push(json!({
            "id": r.get::<i64, _>("id"),
            "tileId": r.get::<i64, _>("tile_id"),
            "terrain": r.get::<i64, _>("terrain"),
            "startAt": start_at.map(|t| t.timestamp_millis()),
            "endAt": end_at.map(|t| t.timestamp_millis()),
            "elapsedHours": r.get::<i64, _>("elapsed_hours"),
            "rollCount": r.get::<i64, _>("roll_count"),
            "hitCount": r.get::<i64, _>("hit_count"),
            "guaranteed": r.get::<bool, _>("guaranteed"),
            "detail": detail,
        }));
    }
    Ok(error::ok(Value::Array(list)))
}
