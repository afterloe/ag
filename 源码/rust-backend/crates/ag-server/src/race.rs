//! 账号级种族（12-珠宝与官职系统配套）：对齐 Java `RaceService` / `RaceMapper`（V32）。
//!
//! - 账号下任意城市市政中心达到 4 级（含正在升 4）即解锁首次选择；
//! - 首次选择免费且只做一次，改族只能消耗「换族令」（道具 id 由 races.json 配置）；
//! - 种族加成文案与数值全部走 `config/races.json`，这里只做原样下发。

use std::sync::Arc;

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Map, Value};

use crate::auth::Player;
use crate::error::{self, ApiError};

pub fn routes() -> Router<Arc<crate::AppState>> {
    Router::new()
        .route("/api/race", get(view_handler))
        .route("/api/race/choose", post(choose))
}

fn field(r: &Value, key: &str) -> Value {
    r.get(key).cloned().unwrap_or(Value::Null)
}

async fn race_of(pool: &sqlx::PgPool, player_id: i64) -> sqlx::Result<Option<i64>> {
    sqlx::query_scalar("SELECT race_id::bigint FROM player_race WHERE player_id = $1")
        .bind(player_id)
        .fetch_optional(pool)
        .await
}

/// 账号下任意城市达到解锁等级（含正在升级到该等级）即视为已解锁。
async fn is_eligible(state: &Arc<crate::AppState>, player_id: i64) -> sqlx::Result<bool> {
    let unlock = state.cfg.race_unlock_townhall as i32;
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM city WHERE player_id = $1 \
         AND (townhall_level >= $2 OR COALESCE(townhall_upgrading_to, 0) >= $2))",
    )
    .bind(player_id)
    .bind(unlock)
    .fetch_one(&state.pool)
    .await
}

/// 三族资料、是否可选、是否已选择（前端顶栏/强制弹窗统一读取）。
async fn view(state: &Arc<crate::AppState>, player_id: i64) -> Result<Value, ApiError> {
    let mine = race_of(&state.pool, player_id).await?;
    let eligible = is_eligible(state, player_id).await?;
    let races: Vec<Value> = state
        .cfg
        .races
        .iter()
        .map(|r| {
            let id = r["id"].as_i64().unwrap_or(0);
            json!({
                "id": id,
                "key": field(r, "key"),
                "name": field(r, "name"),
                "color": field(r, "color"),
                "desc": field(r, "desc"),
                "counters": field(r, "counters"),
                "counterName": field(r, "counterName"),
                "branch": field(r, "branch"),
                "branchName": field(r, "branchName"),
                "bonusTexts": field(r, "bonusTexts"),
                "selected": mine == Some(id),
            })
        })
        .collect();

    let mut m = Map::new();
    m.insert("races".into(), Value::Array(races));
    m.insert(
        "selectedId".into(),
        match mine {
            Some(id) => json!(id),
            None => Value::Null,
        },
    );
    m.insert("eligible".into(), json!(eligible));
    m.insert("needChoice".into(), json!(eligible && mine.is_none()));
    m.insert("changeItemId".into(), json!(state.cfg.race_change_item_id));
    m.insert(
        "unlockTownhallLevel".into(),
        json!(state.cfg.race_unlock_townhall),
    );
    Ok(Value::Object(m))
}

/// `GET /api/race`：种族资料与选择状态。
async fn view_handler(
    State(state): State<Arc<crate::AppState>>,
    player: Player,
) -> Result<Json<Value>, ApiError> {
    Ok(error::ok(view(&state, player.id).await?))
}

/// `POST /api/race/choose`：首次选择（免费、仅一次）。
async fn choose(
    State(state): State<Arc<crate::AppState>>,
    player: Player,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let race_id = body
        .get("raceId")
        .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
        .ok_or_else(|| ApiError::new(error::PARAM_ERROR, "参数错误: 请选择种族"))?;
    if state.cfg.race(race_id).is_none() {
        return Err(ApiError::new(error::PARAM_ERROR, "参数错误: 未知种族"));
    }
    if race_of(&state.pool, player.id).await?.is_some() {
        return Err(ApiError::new(
            error::STATE_ERROR,
            "状态冲突: 已选择种族，如需更改请使用换族令",
        ));
    }
    if !is_eligible(&state, player.id).await? {
        return Err(ApiError::new(
            error::STATE_ERROR,
            format!(
                "状态冲突: 市政中心达到 {} 级后才可选择种族",
                state.cfg.race_unlock_townhall
            ),
        ));
    }
    let affected = sqlx::query(
        "INSERT INTO player_race(player_id, race_id, chosen_at, changed_at) \
         VALUES($1, $2, now(), NULL) ON CONFLICT (player_id) DO NOTHING",
    )
    .bind(player.id)
    .bind(race_id as i32)
    .execute(&state.pool)
    .await?
    .rows_affected();
    if affected == 0 {
        return Err(ApiError::new(
            error::STATE_ERROR,
            "状态冲突: 种族选择失败，请重试",
        ));
    }
    Ok(error::ok(view(&state, player.id).await?))
}

/// 使用换族令改族（对齐 Java `RaceService.change`，由道具接口调用，非独立路由）。
///
/// 注意：换族令的持有校验与扣减由调用方在同一事务内完成（对齐 Java 的 `ItemService`），
/// 这里只校验持有量 > 0 并写入新种族，返回 RaceView + message。
pub async fn change(
    state: &Arc<crate::AppState>,
    player_id: i64,
    race_id: i64,
) -> Result<Value, ApiError> {
    let Some(race) = state.cfg.race(race_id) else {
        return Err(ApiError::new(error::PARAM_ERROR, "参数错误: 未知种族"));
    };
    let item_id = state.cfg.race_change_item_id;
    let held: i64 = sqlx::query_scalar(
        "SELECT COALESCE(count, 0)::bigint FROM player_item WHERE player_id = $1 AND item_type = $2",
    )
    .bind(player_id)
    .bind(item_id as i16)
    .fetch_optional(&state.pool)
    .await?
    .unwrap_or(0);
    if held <= 0 {
        return Err(ApiError::new(error::PARAM_ERROR, "参数错误: 换族令数量不足"));
    }

    let existing = race_of(&state.pool, player_id).await?;
    let affected = if existing.is_none() {
        sqlx::query(
            "INSERT INTO player_race(player_id, race_id, chosen_at, changed_at) \
             VALUES($1, $2, now(), NULL) ON CONFLICT (player_id) DO NOTHING",
        )
        .bind(player_id)
        .bind(race_id as i32)
        .execute(&state.pool)
        .await?
        .rows_affected()
    } else {
        sqlx::query(
            "UPDATE player_race SET race_id = $2, chosen_at = now(), changed_at = now() \
             WHERE player_id = $1",
        )
        .bind(player_id)
        .bind(race_id as i32)
        .execute(&state.pool)
        .await?
        .rows_affected()
    };
    if affected == 0 {
        return Err(ApiError::new(
            error::STATE_ERROR,
            "状态冲突: 改族失败，请重试",
        ));
    }

    let mut data = view(state, player_id).await?;
    if let Value::Object(m) = &mut data {
        let name = race["name"].as_str().unwrap_or("");
        m.insert(
            "message".into(),
            json!(format!("已改为「{}」，进行中的队列与战斗不受影响", name)),
        );
    }
    Ok(data)
}
