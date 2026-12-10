//! 官职与品级（12.3 / 12.4）：对齐 Java `RankService`。
//!
//! - 从九品 `rank_code=1` → 正一品 `rank_code=18`，逐级提交珠宝，不可跳级、不可回退、无失败；
//! - 升品只消耗珠宝，不消耗黄金/资源/人口；品级只解锁「可拥有城市名额」，不加成产出/战斗；
//! - 数值表（官名、名额、升级珠宝）与 Java 常量逐项一致。

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Map, Value};
use sqlx::Row;

use crate::auth::Player;
use crate::error::{self, ApiError};

pub fn routes() -> Router<Arc<crate::AppState>> {
    Router::new()
        .route("/api/rank", get(view_handler))
        .route("/api/rank/promote", post(promote))
}

const NAMES: [&str; 18] = [
    "从九品", "正九品", "从八品", "正八品", "从七品", "正七品", "从六品", "正六品", "从五品",
    "正五品", "从四品", "正四品", "从三品", "正三品", "从二品", "正二品", "从一品", "正一品",
];

/// 与品级一一对应的可拥有城市名额：从品不增，正品 +1。
const CITY_SLOTS: [i64; 18] = [1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10];

/// 升到下一品所需珠宝：type, count 交替；最后一级为空。
const NEXT_COSTS: [&[i64]; 18] = [
    &[1, 10],
    &[2, 5],
    &[1, 3, 2, 2],
    &[3, 6, 1, 4],
    &[2, 6, 3, 4],
    &[1, 12, 2, 8],
    &[3, 12, 1, 8],
    &[4, 20, 2, 20],
    &[5, 20, 3, 20],
    &[1, 30, 2, 30, 3, 20],
    &[4, 30, 5, 30, 2, 20],
    &[3, 100, 1, 80, 4, 60],
    &[5, 100, 2, 80, 3, 60],
    &[4, 250, 5, 200, 1, 150],
    &[3, 250, 4, 200, 2, 150],
    &[5, 600, 3, 500, 1, 400],
    &[1, 300, 2, 300, 3, 300, 4, 300, 5, 300],
    &[],
];

/// 官名查询（官职榜等外部展示复用）；越界按 1~18 收敛。
pub fn rank_name(code: i64) -> &'static str {
    NAMES[(code.clamp(1, NAMES.len() as i64) - 1) as usize]
}

fn clamp_code(code: i64) -> i64 {
    code.clamp(1, NAMES.len() as i64)
}

fn owned_of(owned: &HashMap<i64, i64>, t: i64) -> i64 {
    *owned.get(&t).unwrap_or(&0)
}

fn cost_dtos(
    cfg: &crate::config::Config,
    pairs: &[i64],
    owned: &HashMap<i64, i64>,
) -> Vec<Value> {
    let mut sorted = std::collections::BTreeMap::new();
    let mut i = 0;
    while i + 1 < pairs.len() {
        sorted.insert(pairs[i], pairs[i + 1]);
        i += 2;
    }
    sorted
        .into_iter()
        .map(|(t, need)| {
            let def = cfg.jewels.iter().find(|j| j["id"].as_i64() == Some(t));
            let name = def.and_then(|d| d["name"].as_str()).unwrap_or("珠宝");
            let icon = def.and_then(|d| d["icon"].as_str()).unwrap_or("");
            let have = owned_of(owned, t);
            json!({
                "type": t,
                "name": name,
                "icon": icon,
                "need": need,
                "owned": have,
                "enough": have >= need,
            })
        })
        .collect()
}

async fn owned_jewels(pool: &sqlx::PgPool, player_id: i64) -> sqlx::Result<HashMap<i64, i64>> {
    let rows = sqlx::query(
        "SELECT jewel_type::bigint AS jewel_type, count::bigint AS cnt \
         FROM player_jewel WHERE player_id = $1",
    )
    .bind(player_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| (r.get::<i64, _>("jewel_type"), r.get::<i64, _>("cnt")))
        .collect())
}

/// 当前官职、下一级奖励、升品消耗与持有量（`GET /api/rank` 与 `POST /api/rank/promote` 共用）。
async fn view(state: &Arc<crate::AppState>, player_id: i64) -> Result<Value, ApiError> {
    let player: Option<(i64, i16)> =
        sqlx::query_as("SELECT id, rank_code FROM player WHERE id = $1")
            .bind(player_id)
            .fetch_optional(&state.pool)
            .await?;
    let Some((_, rank_code)) = player else {
        return Err(ApiError::new(error::UNAUTHORIZED, "未登录"));
    };
    let code = clamp_code(rank_code as i64);
    let city_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM city WHERE player_id = $1")
            .bind(player_id)
            .fetch_one(&state.pool)
            .await?;
    let owned = owned_jewels(&state.pool, player_id).await?;

    let mut m = Map::new();
    m.insert("rankCode".into(), json!(code));
    m.insert("rankName".into(), json!(NAMES[(code - 1) as usize]));
    m.insert("citySlots".into(), json!(CITY_SLOTS[(code - 1) as usize]));
    m.insert("cityCount".into(), json!(city_count));
    m.insert("maxRank".into(), json!(code >= NAMES.len() as i64));

    if code < NAMES.len() as i64 {
        let next_code = code + 1;
        let next_slots = CITY_SLOTS[(next_code - 1) as usize];
        let gain = next_slots - CITY_SLOTS[(code - 1) as usize];
        let costs = cost_dtos(state.cfg.as_ref(), NEXT_COSTS[(code - 1) as usize], &owned);
        let can_promote = costs
            .iter()
            .all(|c| c["enough"].as_bool().unwrap_or(false));
        let mut missing = Vec::new();
        for c in &costs {
            if !c["enough"].as_bool().unwrap_or(false) {
                let need = c["need"].as_i64().unwrap_or(0);
                let have = c["owned"].as_i64().unwrap_or(0);
                missing.push(format!(
                    "{} 缺 {} 颗",
                    c["name"].as_str().unwrap_or("珠宝"),
                    need - have
                ));
            }
        }
        m.insert("nextRankCode".into(), json!(next_code));
        m.insert("nextRankName".into(), json!(NAMES[(next_code - 1) as usize]));
        m.insert("nextCitySlots".into(), json!(next_slots));
        m.insert("citySlotGain".into(), json!(gain));
        m.insert(
            "rewardText".into(),
            if gain > 0 {
                json!(format!("可拥有城市名额 +{}（最多 {} 座）", gain, next_slots))
            } else {
                json!(format!("可拥有城市名额不变（仍为 {} 座）", next_slots))
            },
        );
        m.insert("cost".into(), Value::Array(costs));
        m.insert("canPromote".into(), json!(can_promote));
        m.insert(
            "reason".into(),
            if can_promote {
                Value::Null
            } else {
                json!(format!("珠宝不足：{}", missing.join("、")))
            },
        );
    } else {
        m.insert("rewardText".into(), Value::Null);
        m.insert("cost".into(), json!([]));
        m.insert("canPromote".into(), json!(false));
        m.insert(
            "reason".into(),
            json!("已至正一品（最高官职），无法继续晋升"),
        );
    }

    let ranks: Vec<Value> = NAMES
        .iter()
        .enumerate()
        .map(|(i, name)| json!({ "code": i as i64 + 1, "name": name, "citySlots": CITY_SLOTS[i] }))
        .collect();
    m.insert("ranks".into(), Value::Array(ranks));
    Ok(Value::Object(m))
}

/// `GET /api/rank`：当前官职 + 下一级预览。
async fn view_handler(
    State(state): State<Arc<crate::AppState>>,
    player: Player,
) -> Result<Json<Value>, ApiError> {
    Ok(error::ok(view(&state, player.id).await?))
}

/// `POST /api/rank/promote`：扣当前品级所需珠宝并升一品，返回新的 RankView。
async fn promote(
    State(state): State<Arc<crate::AppState>>,
    player: Player,
) -> Result<Json<Value>, ApiError> {
    let cfg = state.cfg.as_ref();
    let mut tx = state.pool.begin().await?;

    let row: Option<i16> = sqlx::query_scalar("SELECT rank_code FROM player WHERE id = $1 FOR UPDATE")
        .bind(player.id)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(rank_code) = row else {
        return Err(ApiError::new(error::UNAUTHORIZED, "未登录"));
    };
    let code = clamp_code(rank_code as i64);
    if code >= NAMES.len() as i64 {
        return Err(ApiError::new(
            error::STATE_ERROR,
            "状态冲突: 已至正一品，无法继续晋升",
        ));
    }

    let owned_rows = sqlx::query(
        "SELECT jewel_type::bigint AS jewel_type, count::bigint AS cnt \
         FROM player_jewel WHERE player_id = $1",
    )
    .bind(player.id)
    .fetch_all(&mut *tx)
    .await?;
    let owned: HashMap<i64, i64> = owned_rows
        .iter()
        .map(|r| (r.get::<i64, _>("jewel_type"), r.get::<i64, _>("cnt")))
        .collect();

    let costs = cost_dtos(cfg, NEXT_COSTS[(code - 1) as usize], &owned);
    let mut missing = Vec::new();
    for c in &costs {
        if !c["enough"].as_bool().unwrap_or(false) {
            let need = c["need"].as_i64().unwrap_or(0);
            let have = c["owned"].as_i64().unwrap_or(0);
            missing.push(format!(
                "{} 缺 {} 颗",
                c["name"].as_str().unwrap_or("珠宝"),
                need - have
            ));
        }
    }
    if !missing.is_empty() {
        return Err(ApiError::new(
            error::RESOURCE_SHORTAGE,
            format!("资源不足: 升品珠宝不足：{}", missing.join("、")),
        ));
    }

    for c in &costs {
        let t = c["type"].as_i64().unwrap_or(0);
        let need = c["need"].as_i64().unwrap_or(0);
        let affected = sqlx::query(
            "UPDATE player_jewel SET count = count - $3 \
             WHERE player_id = $1 AND jewel_type = $2 AND count >= $3",
        )
        .bind(player.id)
        .bind(t as i16)
        .bind(need as i32)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if affected == 0 {
            let name = c["name"].as_str().unwrap_or("珠宝");
            return Err(ApiError::new(
                error::RESOURCE_SHORTAGE,
                format!("资源不足: 升品珠宝不足：{}", name),
            ));
        }
    }

    sqlx::query("UPDATE player SET rank_code = $2, updated_at = now() WHERE id = $1")
        .bind(player.id)
        .bind((code + 1) as i16)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    Ok(error::ok(view(&state, player.id).await?))
}
