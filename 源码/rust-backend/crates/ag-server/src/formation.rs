//! 阵法系统（09-战斗系统）：逐行移植 Java `FormationController` / `FormationService`。
//!
//! - 残卷（item 21）：随机 1~8 阵法；随机到已掌握不升级、不消耗；满 4 个随机忘掉一个；
//! - 秘典（item 22）：消耗 1 残卷 + 1 秘典，可指定学习未掌握阵法（满 4 时需指定遗忘），
//!   或指定已掌握阵法 +1 级（上限 5 级）；
//! - 阵法等级是账号级，与城市/部队无关。

use std::sync::Arc;

use axum::extract::State;
use axum::routing::{get, post};
use axum::Json;
use rand::Rng;
use serde_json::{json, Value};
use sqlx::Row;

use crate::error::{self, ApiError};
use crate::AppState;

type Ctx = Arc<AppState>;

const ITEM_SCROLL: i64 = 21;
const ITEM_BOOK: i64 = 22;
const MAX_SLOTS: usize = 4;
const MAX_LEVEL: i64 = 5;
/// 效果文案输出顺序（对齐 config/formations.json 的键序：闪避在暴击之前）。
const EFFECT_ORDER: [&str; 8] = ["atk", "def", "speed", "hp", "range", "initiative", "dodge", "crit"];

pub fn routes() -> axum::Router<std::sync::Arc<crate::AppState>> {
    axum::Router::<std::sync::Arc<crate::AppState>>::new()
        .route("/api/formations", get(view))
        .route("/api/formations/learn", post(learn))
        .route("/api/formations/learn-specific", post(learn_specific))
        .route("/api/formations/upgrade", post(upgrade))
}

// ---------------------------------------------------------------- handlers

/// 阵法页：已学 / 全部（含 bigNames / smallNames / 效果 / 下一级效果 / 速度修正）。
async fn view(
    State(state): State<Ctx>,
    player: crate::auth::Player,
) -> Result<Json<Value>, ApiError> {
    let rows = formation_rows(&state, player.id).await?;
    let levels: std::collections::HashMap<i64, i64> = rows.iter().cloned().collect();

    let mut all: Vec<Value> = Vec::new();
    for f in state.cfg.formations.iter() {
        let id = f["id"].as_i64().unwrap_or(0);
        if id <= 0 {
            continue;
        }
        let lv = levels.get(&id).copied().unwrap_or(0);
        let next_effect = if lv > 0 && lv < MAX_LEVEL {
            Value::String(effect_text(f, lv + 1))
        } else {
            Value::Null
        };
        all.push(json!({
            "id": id,
            "name": f["name"].clone(),
            "learned": lv > 0,
            "level": lv,
            "maxLevel": MAX_LEVEL,
            "effect": effect_text(f, lv.max(1)),
            "nextEffect": next_effect,
            "bigNames": names(&state, &f["bigCounter"]),
            "smallNames": names(&state, &f["smallCounter"]),
            "speedMod": f["speedMod"].clone(),
        }));
    }
    let learned: Vec<Value> = all
        .iter()
        .filter(|m| m["learned"].as_bool() == Some(true))
        .cloned()
        .collect();

    Ok(error::ok(json!({
        "learned": learned,
        "all": all,
        "slots": MAX_SLOTS,
        "used": learned.len(),
        "maxLevel": MAX_LEVEL,
        "scroll": item_count(&state, player.id, ITEM_SCROLL).await?,
        "book": item_count(&state, player.id, ITEM_BOOK).await?,
    })))
}

/// 残卷随机学：随机 1~8；已掌握则本次不变且不消耗残卷。
async fn learn(
    State(state): State<Ctx>,
    player: crate::auth::Player,
) -> Result<Json<Value>, ApiError> {
    let scroll = item_count(&state, player.id, ITEM_SCROLL).await?;
    if scroll <= 0 {
        return Err(ApiError::new(error::RESOURCE_SHORTAGE, "资源不足: 没有阵法残卷"));
    }
    let rows = formation_rows(&state, player.id).await?;
    let picked = rand::thread_rng().gen_range(1..=8);
    let def = formation_def(&state, picked).ok_or_else(|| ApiError::param("阵法配置不存在"))?;
    let name = def["name"].as_str().unwrap_or("").to_string();

    if let Some((_, level)) = rows.iter().find(|(id, _)| *id == picked) {
        return Ok(result(
            &format!("随机到已掌握的「{name}」，本次不变，残卷未消耗"),
            &json!({ "id": picked, "name": name, "level": level }),
            Value::Null,
        ));
    }

    let mut forgotten: Value = Value::Null;
    let mut tx = state.pool.begin().await?;
    if rows.len() >= MAX_SLOTS {
        let idx = rand::thread_rng().gen_range(0..rows.len());
        let (drop_id, _) = rows[idx];
        sqlx::query("DELETE FROM player_formation WHERE player_id = $1 AND formation_id = $2")
            .bind(player.id)
            .bind(drop_id as i16)
            .execute(&mut *tx)
            .await?;
        forgotten = json!({ "id": drop_id, "name": formation_name(&state, drop_id) });
    }
    sqlx::query(
        "INSERT INTO player_formation(player_id, formation_id, level) VALUES($1, $2, 1) \
         ON CONFLICT (player_id, formation_id) DO UPDATE SET level = 1",
    )
    .bind(player.id)
    .bind(picked as i16)
    .execute(&mut *tx)
    .await?;
    consume_one(&mut tx, player.id, ITEM_SCROLL).await?;
    tx.commit().await?;

    let mut msg = format!("习得「{name}」1 级");
    if forgotten["name"].is_string() {
        msg.push_str(&format!(
            "；阵法已满 4 个，随机忘掉「{}」",
            forgotten["name"].as_str().unwrap_or("")
        ));
    }
    Ok(result(
        &msg,
        &json!({ "id": picked, "name": name, "level": 1 }),
        forgotten,
    ))
}

/// 指定学习：消耗 1 残卷 + 1 秘典；满 4 时需指定遗忘（replaceId）。
async fn learn_specific(
    State(state): State<Ctx>,
    player: crate::auth::Player,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let formation_id = body_id(&body, "formationId");
    let replace_id = body_id(&body, "replaceId");
    let def = formation_def(&state, formation_id)
        .filter(|_| formation_id > 0)
        .ok_or_else(|| ApiError::param("阵法配置不存在"))?;
    let name = def["name"].as_str().unwrap_or("").to_string();

    let rows = formation_rows(&state, player.id).await?;
    if rows.iter().any(|(id, _)| *id == formation_id) {
        return Err(ApiError::param("已掌握该阵法，升级请使用阵法秘典"));
    }
    if item_count(&state, player.id, ITEM_SCROLL).await? <= 0 {
        return Err(ApiError::new(error::RESOURCE_SHORTAGE, "资源不足: 没有阵法残卷"));
    }
    if item_count(&state, player.id, ITEM_BOOK).await? <= 0 {
        return Err(ApiError::new(error::RESOURCE_SHORTAGE, "资源不足: 没有阵法秘典"));
    }

    let mut forgotten: Value = Value::Null;
    let mut tx = state.pool.begin().await?;
    if rows.len() >= MAX_SLOTS {
        if replace_id <= 0 {
            return Err(ApiError::param("阵法已满 4 个，请选择要遗忘的阵法"));
        }
        let drop = rows
            .iter()
            .find(|(id, _)| *id == replace_id)
            .ok_or_else(|| ApiError::param("要遗忘的阵法尚未掌握"))?;
        sqlx::query("DELETE FROM player_formation WHERE player_id = $1 AND formation_id = $2")
            .bind(player.id)
            .bind(drop.0 as i16)
            .execute(&mut *tx)
            .await?;
        forgotten = json!({ "id": drop.0, "name": formation_name(&state, drop.0) });
    }

    let a = consume_one(&mut tx, player.id, ITEM_SCROLL).await?;
    let b = consume_one(&mut tx, player.id, ITEM_BOOK).await?;
    if a == 0 || b == 0 {
        return Err(ApiError::new(error::RESOURCE_SHORTAGE, "资源不足: 阵法材料不足"));
    }
    sqlx::query(
        "INSERT INTO player_formation(player_id, formation_id, level) VALUES($1, $2, 1) \
         ON CONFLICT (player_id, formation_id) DO UPDATE SET level = 1",
    )
    .bind(player.id)
    .bind(formation_id as i16)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    let mut msg = format!("指定习得「{name}」1 级");
    if forgotten["name"].is_string() {
        msg.push_str(&format!("；已遗忘「{}」", forgotten["name"].as_str().unwrap_or("")));
    }
    Ok(result(
        &msg,
        &json!({ "id": formation_id, "name": name, "level": 1 }),
        forgotten,
    ))
}

/// 升级：消耗 1 残卷 + 1 秘典，等级 +1（上限 5）。
async fn upgrade(
    State(state): State<Ctx>,
    player: crate::auth::Player,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let formation_id = body_id(&body, "formationId");
    let rows = formation_rows(&state, player.id).await?;
    let level = rows
        .iter()
        .find(|(id, _)| *id == formation_id)
        .map(|(_, lv)| *lv)
        .ok_or_else(|| ApiError::param("尚未掌握该阵法"))?;
    if level >= MAX_LEVEL {
        return Err(ApiError::param("阵法已达 5 级"));
    }
    if item_count(&state, player.id, ITEM_SCROLL).await? <= 0 {
        return Err(ApiError::new(
            error::RESOURCE_SHORTAGE,
            "资源不足: 阵法秘典需要 1 个阵法残卷作材料",
        ));
    }
    if item_count(&state, player.id, ITEM_BOOK).await? <= 0 {
        return Err(ApiError::new(error::RESOURCE_SHORTAGE, "资源不足: 没有阵法秘典"));
    }

    let mut tx = state.pool.begin().await?;
    let a = consume_one(&mut tx, player.id, ITEM_SCROLL).await?;
    let b = consume_one(&mut tx, player.id, ITEM_BOOK).await?;
    if a == 0 || b == 0 {
        return Err(ApiError::new(error::RESOURCE_SHORTAGE, "资源不足: 阵法材料不足"));
    }
    let next_level = level + 1;
    sqlx::query(
        "INSERT INTO player_formation(player_id, formation_id, level) VALUES($1, $2, $3) \
         ON CONFLICT (player_id, formation_id) DO UPDATE SET level = $3",
    )
    .bind(player.id)
    .bind(formation_id as i16)
    .bind(next_level as i16)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    let name = formation_name(&state, formation_id);
    Ok(result(
        &format!("「{name}」升至 {next_level} 级"),
        &json!({ "id": formation_id, "name": name, "level": next_level }),
        Value::Null,
    ))
}

// ---------------------------------------------------------------- 工具

fn result(message: &str, learned: &Value, forgotten: Value) -> Json<Value> {
    error::ok(json!({
        "message": message,
        "learned": learned,
        "forgotten": forgotten,
    }))
}

fn formation_def<'a>(state: &'a Ctx, id: i64) -> Option<&'a Value> {
    // 对齐 Java `GameConfigHolder.formation(id)`：id=0 是「普通」基础阵，也要能查到名字。
    state.cfg.formations.iter().find(|f| f["id"].as_i64() == Some(id))
}

fn formation_name(state: &Ctx, id: i64) -> String {
    formation_def(state, id)
        .and_then(|f| f["name"].as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("阵法{id}"))
}

fn names(state: &Ctx, ids: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(arr) = ids.as_array() {
        for id in arr {
            if let Some(id) = id.as_i64() {
                if let Some(f) = formation_def(state, id) {
                    if let Some(n) = f["name"].as_str() {
                        out.push(n.to_string());
                    }
                }
            }
        }
    }
    out
}

fn effect_name(key: &str) -> &str {
    match key {
        "atk" => "攻击",
        "def" => "防御",
        "speed" => "速度",
        "hp" => "血量",
        "range" => "射程",
        "initiative" => "出手",
        "dodge" => "闪避",
        "crit" => "暴击",
        other => other,
    }
}

/// 效果文案：`攻击 +20% · 速度 +20%`，阵法自身速度修正追加 `速度 -15%`。
fn effect_text(f: &Value, level: i64) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(levels) = f["levels"].as_array() {
        if level >= 1 && (level as usize) <= levels.len() {
            if let Some(obj) = levels[(level - 1) as usize].as_object() {
                let mut push = |key: &str, v: &Value| {
                    if key == "range" {
                        let n = v.as_i64().unwrap_or(v.as_f64().unwrap_or(0.0) as i64);
                        parts.push(format!("{} +{}", effect_name(key), n));
                    } else {
                        let pct = (v.as_f64().unwrap_or(0.0) * 100.0).round() as i64;
                        parts.push(format!("{} +{}%", effect_name(key), pct));
                    }
                };
                for key in EFFECT_ORDER {
                    if let Some(v) = obj.get(key) {
                        push(key, v);
                    }
                }
                for (key, v) in obj.iter() {
                    if !EFFECT_ORDER.contains(&key.as_str()) {
                        push(key, v);
                    }
                }
            }
        }
    }
    if let Some(sm) = f["speedMod"].as_f64() {
        parts.push(format!("速度 {}%", (sm * 100.0).round() as i64));
    }
    parts.join(" · ")
}

async fn formation_rows(state: &Ctx, player_id: i64) -> Result<Vec<(i64, i64)>, ApiError> {
    let rows = sqlx::query(
        "SELECT formation_id::bigint AS formation_id, level::bigint AS level \
         FROM player_formation WHERE player_id = $1 ORDER BY formation_id",
    )
    .bind(player_id)
    .fetch_all(&state.pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| (r.get::<i64, _>("formation_id"), r.get::<i64, _>("level")))
        .collect())
}

async fn item_count(state: &Ctx, player_id: i64, item_type: i64) -> Result<i64, ApiError> {
    let v: Option<i64> = sqlx::query_scalar(
        "SELECT COALESCE(MAX(count), 0)::bigint FROM player_item WHERE player_id = $1 AND item_type = $2",
    )
    .bind(player_id)
    .bind(item_type as i16)
    .fetch_optional(&state.pool)
    .await?;
    Ok(v.unwrap_or(0))
}

/// 消耗 1 个道具：返回影响行数（0 = 没有可消耗的道具）。
async fn consume_one(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    player_id: i64,
    item_type: i64,
) -> Result<u64, ApiError> {
    let n = sqlx::query(
        "UPDATE player_item SET count = count - 1 WHERE player_id = $1 AND item_type = $2 AND count > 0",
    )
    .bind(player_id)
    .bind(item_type as i16)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    Ok(n)
}

fn body_id(body: &Value, key: &str) -> i64 {
    body[key]
        .as_i64()
        .or_else(|| body[key].as_str().and_then(|s| s.trim().parse().ok()))
        .unwrap_or(0)
}
