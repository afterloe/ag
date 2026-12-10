//! 医院（近 24 小时战损池 + 黄金全治）。
//!
//! 逐行对齐 Java `HospitalController` / `HospitalService` / `HospitalMapper`：
//! - 战损池只保存近 24 小时可治疗损失，按兵种汇总（损失时间取该兵种最近一次）；
//! - 进入医院的比例 = 基础 10% + 伤病治愈科技 ×5%（上限 100%），医院等级本身不限制池容量；
//! - 治疗黄金 = 兵种生产资源（矿/油/稀）按系统市场价折算后的 30%，最少 1 金/兵；
//! - `healAll` 在行锁事务内扣黄金、伤兵入 `city_unit`、删除已治疗行并清理过期行。

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Map, Value};
use sqlx::Row;

use crate::auth::Player;
use crate::config::Config;
use crate::db;
use crate::error::{self, ApiError};
use crate::AppState;

/// 医院建筑类型（config/buildings.json）
const TYPE_HOSPITAL: i64 = 20;
/// 伤病治愈科技（config/techs.json，10-科技系统）
const TYPE_HEALING_TECH: i64 = 23;
const BASE_RATE: f64 = 0.10;
const RATE_PER_TECH: f64 = 0.05;
const WINDOW_HOURS: i64 = 24;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/cities/{id}/hospital", get(view))
        .route("/api/cities/{id}/hospital/heal", post(heal_all))
}

// ---------------------------------------------------------------- handlers

async fn view(
    State(state): State<Arc<AppState>>,
    player: Player,
    Path(city_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    Ok(error::ok(view_impl(&state, player.id, city_id).await?))
}

async fn heal_all(
    State(state): State<Arc<AppState>>,
    player: Player,
    Path(city_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    Ok(error::ok(heal_all_impl(&state, player.id, city_id).await?))
}

// ---------------------------------------------------------------- 业务实现

struct Loss {
    id: i64,
    troop_type: i64,
    count: i64,
    lost_at: DateTime<Utc>,
}

/// 医院面板：近 24 小时战损（对齐 HospitalService.view，注意这里不触发资源结算）。
async fn view_impl(state: &Arc<AppState>, player_id: i64, city_id: i64) -> Result<Value, ApiError> {
    let city = owned(state, player_id, city_id).await?;
    let hospital = db::max_building_level(&state.pool, city_id, TYPE_HOSPITAL).await?;
    if hospital < 1 {
        return Err(ApiError::new(error::PARAM_ERROR, "参数错误: 医院尚未建造"));
    }
    let tech_level = healing_tech_level(state, player_id).await?;
    let rate = heal_rate(tech_level);
    let since = Utc::now() - Duration::hours(WINDOW_HOURS);
    let rows = recent_losses(state, city_id, since).await?;

    // 按首次出现顺序汇总（Java LinkedHashMap），时间取该兵种最近一次损失。
    let mut order: Vec<i64> = Vec::new();
    let mut counts: HashMap<i64, (i64, DateTime<Utc>)> = HashMap::new();
    for r in &rows {
        if !counts.contains_key(&r.troop_type) {
            order.push(r.troop_type);
            counts.insert(r.troop_type, (0, r.lost_at));
        }
        let e = counts.get_mut(&r.troop_type).expect("刚插入");
        e.0 += r.count;
        if r.lost_at > e.1 {
            e.1 = r.lost_at;
        }
    }

    let mut losses: Vec<Value> = Vec::new();
    let mut total_gold: i64 = 0;
    for troop_type in &order {
        let Some(def) = state.cfg.troops.iter().find(|t| t["id"].as_i64() == Some(*troop_type)) else {
            continue;
        };
        let (count, last_lost_at) = *counts.get(troop_type).expect("存在");
        let gold_per_unit = gold_per_unit(&state.cfg, *troop_type);
        let gold = count * gold_per_unit;
        total_gold += gold;
        losses.push(json!({
            "troopType": troop_type,
            "name": def["name"],
            "count": count,
            "goldPerUnit": gold_per_unit,
            "gold": gold,
            "lastLostAt": last_lost_at.timestamp_millis(),
        }));
    }
    // 治疗费用从高到低（稳定排序，同价保持首次出现顺序）。
    losses.sort_by(|a, b| {
        b["gold"]
            .as_i64()
            .unwrap_or(0)
            .cmp(&a["gold"].as_i64().unwrap_or(0))
    });

    let reason = if losses.is_empty() {
        Some("近24小时没有可治疗部队".to_string())
    } else if city.gold < total_gold {
        Some(format!("黄金不足，还需要 {}", total_gold - city.gold))
    } else {
        None
    };

    Ok(json!({
        "cityId": city.id,
        "hospitalLevel": hospital,
        "techLevel": tech_level,
        "ratePct": (rate * 100.0).round() as i64,
        "windowHours": WINDOW_HOURS,
        "losses": losses,
        "totalGold": total_gold,
        "gold": city.gold,
        "canHeal": !losses.is_empty() && city.gold >= total_gold,
        "reason": reason,
    }))
}

/// 治疗全部近 24 小时战损：扣黄金 → 按兵种加回城市 → 删除已治疗行 → 清理过期行。
async fn heal_all_impl(state: &Arc<AppState>, player_id: i64, city_id: i64) -> Result<Value, ApiError> {
    let mut tx = state.pool.begin().await?;
    let row = sqlx::query(
        "SELECT player_id, gold::bigint AS gold FROM city WHERE id = $1 FOR UPDATE",
    )
    .bind(city_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        return Err(ApiError::new(error::FORBIDDEN, "无权限"));
    };
    let owner: i64 = row.get("player_id");
    if owner != player_id {
        return Err(ApiError::new(error::FORBIDDEN, "无权限"));
    }
    let gold: i64 = row.get("gold");

    let hospital = db::max_building_level(&state.pool, city_id, TYPE_HOSPITAL).await?;
    if hospital < 1 {
        return Err(ApiError::new(error::PARAM_ERROR, "参数错误: 医院尚未建造"));
    }

    let now = Utc::now();
    let since = now - Duration::hours(WINDOW_HOURS);
    // 战损行在同一事务内读取，避免与并发 heal 重复治疗。
    let rows: Vec<Loss> = sqlx::query(
        "SELECT id, troop_type::bigint AS troop_type, count::bigint AS count, lost_at \
         FROM hospital_loss WHERE city_id = $1 AND lost_at >= $2 ORDER BY lost_at, id",
    )
    .bind(city_id)
    .bind(since)
    .fetch_all(&mut *tx)
    .await?
    .iter()
    .map(|r| Loss {
        id: r.get("id"),
        troop_type: r.get("troop_type"),
        count: r.get("count"),
        lost_at: r.get("lost_at"),
    })
    .collect();
    if rows.is_empty() {
        return Err(ApiError::new(
            error::STATE_ERROR,
            "状态冲突: 近24小时没有可治疗部队",
        ));
    }

    let mut heal: Vec<(i64, i64)> = Vec::new();
    let mut total_gold: i64 = 0;
    for r in &rows {
        if state
            .cfg
            .troops
            .iter()
            .find(|t| t["id"].as_i64() == Some(r.troop_type))
            .is_none()
        {
            continue;
        }
        total_gold += r.count * gold_per_unit(&state.cfg, r.troop_type);
        match heal.iter_mut().find(|(t, _)| *t == r.troop_type) {
            Some(e) => e.1 += r.count,
            None => heal.push((r.troop_type, r.count)),
        }
    }

    if gold < total_gold {
        return Err(ApiError::new(
            error::RESOURCE_SHORTAGE,
            format!("资源不足: 黄金不足（需 {total_gold}，当前 {gold}）"),
        ));
    }

    // Java CityMapper.settle：只改黄金，同时刷新 last_calc_time。
    sqlx::query("UPDATE city SET gold = $2, last_calc_time = $3 WHERE id = $1")
        .bind(city_id)
        .bind(gold - total_gold)
        .bind(now)
        .execute(&mut *tx)
        .await?;

    for (troop_type, count) in &heal {
        sqlx::query(
            "INSERT INTO city_unit(city_id, unit_type, unit_count) VALUES($1, $2, $3) \
             ON CONFLICT (city_id, unit_type) DO UPDATE SET unit_count = city_unit.unit_count + $3",
        )
        .bind(city_id)
        .bind(*troop_type as i16)
        .bind(*count)
        .execute(&mut *tx)
        .await?;
    }

    for r in &rows {
        sqlx::query("DELETE FROM hospital_loss WHERE id = $1")
            .bind(r.id)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("DELETE FROM hospital_loss WHERE lost_at < $1")
        .bind(since)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    let mut healed = Map::new();
    for (troop_type, count) in &heal {
        healed.insert(troop_type.to_string(), json!(count));
    }

    Ok(json!({
        "healed": Value::Object(healed),
        "gold": total_gold,
        "goldLeft": gold - total_gold,
    }))
}

/// 战斗结束后调用：按医院科技比例把损失写入战损池；没医院则不记录。
/// （对齐 HospitalService.recordLosses，控制器不暴露，供战斗结算接线。）
#[allow(dead_code)]
pub async fn record_losses(
    state: &Arc<AppState>,
    city_id: i64,
    losses: &[(i64, i64)],
    at: DateTime<Utc>,
) -> Result<(), ApiError> {
    if losses.is_empty() {
        return Ok(());
    }
    let Some(city) = db::find_city(&state.pool, city_id).await? else {
        return Ok(());
    };
    let hospital = db::max_building_level(&state.pool, city_id, TYPE_HOSPITAL).await?;
    if hospital < 1 {
        return Ok(());
    }
    let rate = heal_rate(healing_tech_level(state, city.player_id).await?);
    if rate <= 0.0 {
        return Ok(());
    }
    for (troop_type, loss) in losses {
        if *loss <= 0 {
            continue;
        }
        if state
            .cfg
            .troops
            .iter()
            .find(|t| t["id"].as_i64() == Some(*troop_type))
            .is_none()
        {
            continue;
        }
        let wounded = ((*loss as f64 * rate).round() as i64).max(1).min(*loss);
        sqlx::query(
            "INSERT INTO hospital_loss(city_id, player_id, troop_type, count, lost_at) \
             VALUES($1, $2, $3, $4, $5)",
        )
        .bind(city_id)
        .bind(city.player_id)
        .bind(*troop_type as i32)
        .bind(wounded)
        .bind(at)
        .execute(&state.pool)
        .await?;
    }
    Ok(())
}

// ---------------------------------------------------------------- 工具

async fn owned(state: &Arc<AppState>, player_id: i64, city_id: i64) -> Result<db::CityRow, ApiError> {
    match db::find_city(&state.pool, city_id).await? {
        Some(city) if city.player_id == player_id => Ok(city),
        _ => Err(ApiError::new(error::FORBIDDEN, "无权限")),
    }
}

async fn healing_tech_level(state: &Arc<AppState>, player_id: i64) -> Result<i64, ApiError> {
    let levels = db::tech_levels(&state.pool, player_id).await?;
    Ok(*levels.get(&TYPE_HEALING_TECH).unwrap_or(&0))
}

fn heal_rate(tech_level: i64) -> f64 {
    (BASE_RATE + RATE_PER_TECH * tech_level.max(0) as f64).min(1.0)
}

fn gold_per_unit(cfg: &Config, troop_type: i64) -> i64 {
    let Some(def) = cfg.troops.iter().find(|t| t["id"].as_i64() == Some(troop_type)) else {
        return 1;
    };
    let cost = &def["cost"];
    let stone = cost["stone"].as_f64().unwrap_or(0.0);
    let oil = cost["oil"].as_f64().unwrap_or(0.0);
    let rare = cost["rare"].as_f64().unwrap_or(0.0);
    let resource_gold = (stone * 60.0 + oil * 100.0 + rare * 160.0) / 1000.0;
    ((resource_gold * 0.30).round() as i64).max(1)
}

async fn recent_losses(
    state: &Arc<AppState>,
    city_id: i64,
    since: DateTime<Utc>,
) -> Result<Vec<Loss>, ApiError> {
    let rows = sqlx::query(
        "SELECT id, troop_type::bigint AS troop_type, count::bigint AS count, lost_at \
         FROM hospital_loss WHERE city_id = $1 AND lost_at >= $2 ORDER BY lost_at, id",
    )
    .bind(city_id)
    .bind(since)
    .fetch_all(&state.pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| Loss {
            id: r.get("id"),
            troop_type: r.get("troop_type"),
            count: r.get("count"),
            lost_at: r.get("lost_at"),
        })
        .collect())
}
