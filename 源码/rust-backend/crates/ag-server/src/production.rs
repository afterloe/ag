//! 征兵：兵工厂订单队列与部队存量（对齐 Java `ProductionService`：下单拆分/队列容量/
//! 快速暴兵/重新调配/取消返还/解散返还人口，训练时长受「快速动员」科技影响）。

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use sqlx::Row;

use crate::auth::Player;
use crate::calc;
use crate::db;
use crate::error::{self, ApiError};

const TYPE_FACTORY: i64 = 11;
const TYPE_LIGHT: i64 = 9;
const TYPE_HEAVY: i64 = 10;
const TYPE_AIRPORT: i64 = 12;
const TYPE_DOCK: i64 = 13;
const TYPE_HQ: i64 = 16;
const TECH_FAST_TRAIN: i64 = 21;
const TECH_WARTIME_ORG: i64 = 12;
const TRAIN_REDUCE: [i64; 11] = [0, 10, 18, 26, 34, 42, 50, 58, 66, 73, 80];
const HQ_SLOTS: [i64; 10] = [1, 1, 2, 2, 3, 4, 5, 6, 7, 8];
const HQ_UNIT_CAP: [i64; 10] = [2500, 4500, 7500, 12000, 18000, 25000, 35000, 55000, 80000, 120000];

pub fn routes() -> Router<Arc<crate::AppState>> {
    Router::new()
        .route(
            "/api/cities/{id}/production",
            get(production_view).post(production_create),
        )
        .route("/api/cities/{id}/production/rapid", post(production_rapid))
        .route("/api/cities/{id}/production/reallocate", post(production_reallocate))
        .route("/api/production/orders/{id}/cancel", post(production_cancel))
        .route("/api/cities/{id}/production/disband", post(production_disband))
}

#[derive(Clone, Copy)]
struct Factory {
    id: i64,
    level: i64,
}

struct ActiveOrder {
    id: i64,
    factory_id: i64,
    unit_type: i64,
    unit_count: i64,
    finish_at: chrono::DateTime<chrono::Utc>,
}

async fn owned(state: &Arc<crate::AppState>, player_id: i64, city_id: i64) -> Result<db::CityRow, ApiError> {
    let city = calc::settle_and_load(state, city_id).await.map_err(ApiError::internal)?;
    if city.player_id != player_id {
        return Err(ApiError::forbidden());
    }
    Ok(city)
}

async fn active_factories(pool: &sqlx::PgPool, city_id: i64) -> Result<Vec<Factory>, ApiError> {
    let rows = sqlx::query(
        "SELECT id, level::bigint AS level FROM building \
         WHERE city_id = $1 AND building_type = 11 AND level >= 1 \
         ORDER BY slot_kind, slot_no, id",
    )
    .bind(city_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| Factory { id: r.get("id"), level: r.get("level") })
        .collect())
}

async fn count_active(pool: &sqlx::PgPool, factory_id: i64) -> Result<i64, ApiError> {
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM unit_order WHERE factory_id = $1 AND status = 1",
    )
    .bind(factory_id)
    .fetch_one(pool)
    .await?;
    Ok(n)
}

async fn queue_end(
    pool: &sqlx::PgPool,
    factory_id: i64,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<chrono::DateTime<chrono::Utc>, ApiError> {
    let end: Option<chrono::DateTime<chrono::Utc>> = sqlx::query_scalar(
        "SELECT MAX(finish_at) FROM unit_order WHERE factory_id = $1 AND status = 1",
    )
    .bind(factory_id)
    .fetch_one(pool)
    .await?;
    Ok(end.unwrap_or(now))
}

async fn active_orders(pool: &sqlx::PgPool, city_id: i64) -> Result<Vec<ActiveOrder>, ApiError> {
    let rows = sqlx::query(
        "SELECT id, factory_id, unit_type::bigint AS unit_type, unit_count::bigint AS unit_count, finish_at \
         FROM unit_order WHERE city_id = $1 AND status = 1 ORDER BY finish_at",
    )
    .bind(city_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| ActiveOrder {
            id: r.get("id"),
            factory_id: r.get("factory_id"),
            unit_type: r.get("unit_type"),
            unit_count: r.get("unit_count"),
            finish_at: r.get("finish_at"),
        })
        .collect())
}

/// 惰性完工：到点订单入城（Java `completeFinished`）。
async fn complete_orders(pool: &sqlx::PgPool, city_id: i64) -> Result<(), ApiError> {
    let rows = sqlx::query(
        "SELECT id, unit_type::bigint AS unit_type, unit_count::bigint AS unit_count \
         FROM unit_order WHERE city_id = $1 AND status = 1 AND finish_at <= now()",
    )
    .bind(city_id)
    .fetch_all(pool)
    .await?;
    for r in rows {
        let id: i64 = r.get("id");
        let ut: i64 = r.get("unit_type");
        let cnt: i64 = r.get("unit_count");
        sqlx::query(
            "INSERT INTO city_unit(city_id, unit_type, unit_count) VALUES($1,$2,$3) \
             ON CONFLICT (city_id, unit_type) DO UPDATE SET unit_count = city_unit.unit_count + EXCLUDED.unit_count",
        )
        .bind(city_id)
        .bind(ut as i16)
        .bind(cnt)
        .execute(pool)
        .await?;
        sqlx::query("UPDATE unit_order SET status = 2 WHERE id = $1")
            .bind(id)
            .execute(pool)
            .await?;
    }
    Ok(())
}

async fn building_levels(pool: &sqlx::PgPool, city_id: i64) -> Result<HashMap<&'static str, i64>, ApiError> {
    let rows = sqlx::query(
        "SELECT building_type::bigint AS t, level::bigint AS lv FROM building WHERE city_id = $1 AND level >= 1",
    )
    .bind(city_id)
    .fetch_all(pool)
    .await?;
    let mut m: HashMap<&'static str, i64> = HashMap::new();
    for r in rows {
        let t: i64 = r.get("t");
        let lv: i64 = r.get("lv");
        let key = match t {
            TYPE_FACTORY => "factory",
            TYPE_LIGHT => "light",
            TYPE_HEAVY => "heavy",
            TYPE_AIRPORT => "airport",
            TYPE_DOCK => "dock",
            TYPE_HQ => "hq",
            _ => continue,
        };
        let e = m.entry(key).or_insert(0);
        if lv > *e {
            *e = lv;
        }
    }
    Ok(m)
}

async fn tech_effective(state: &Arc<crate::AppState>, city: &db::CityRow) -> Result<HashMap<i64, i64>, ApiError> {
    let mut m = HashMap::new();
    for t in &state.cfg.techs {
        if let Some(id) = t["id"].as_i64() {
            let lv = calc::effective_level(state, city, id).await;
            m.insert(id, lv);
        }
    }
    Ok(m)
}

fn unlock_reason(
    cfg: &crate::config::Config,
    def: &Value,
    b: &HashMap<&'static str, i64>,
    techs: &HashMap<i64, i64>,
) -> Option<String> {
    let u = &def["unlock"];
    let checks: [(&str, &str); 6] = [
        ("factory", "兵工厂"),
        ("light", "轻工厂"),
        ("heavy", "重工厂"),
        ("airport", "机场"),
        ("dock", "船坞"),
        ("hq", "指挥部"),
    ];
    for (key, label) in checks {
        let need = u[key].as_i64().unwrap_or(0);
        if need > 0 && b.get(key).copied().unwrap_or(0) < need {
            return Some(format!("需{label} {need} 级"));
        }
    }
    if let Some(map) = u.get("techs").and_then(|v| v.as_object()) {
        for td in &cfg.techs {
            let name = td["name"].as_str().unwrap_or("");
            let mut best: Option<i64> = None;
            for (k, v) in map {
                if name.starts_with(k.as_str()) {
                    best = v.as_i64();
                }
            }
            if let Some(need) = best {
                let have = td["id"]
                    .as_i64()
                    .and_then(|id| techs.get(&id).copied())
                    .unwrap_or(0);
                if have < need {
                    return Some(format!("需科技「{name}」{need} 级"));
                }
            }
        }
    }
    None
}

async fn training_seconds(
    state: &Arc<crate::AppState>,
    city: &db::CityRow,
    def: &Value,
    count: i64,
) -> i64 {
    let lv = calc::effective_level(state, city, TECH_FAST_TRAIN)
        .await
        .clamp(0, 10) as usize;
    let base = def["buildSec"].as_i64().unwrap_or(1) * count.max(1);
    ((base as f64 * (100 - TRAIN_REDUCE[lv]) as f64 / 100.0).round() as i64).max(1)
}

async fn unit_cap(state: &Arc<crate::AppState>, city: &db::CityRow, hq_level: i64) -> Result<i64, ApiError> {
    if hq_level < 1 {
        return Ok(0);
    }
    let cap = HQ_UNIT_CAP[(hq_level.min(10) - 1) as usize];
    let tech = calc::effective_level(state, city, TECH_WARTIME_ORG)
        .await
        .clamp(0, 10);
    let race_mult = match db::player_race(&state.pool, city.player_id).await? {
        Some(rid) => state
            .cfg
            .race(rid)
            .and_then(|r| r["marchUnitCapMult"].as_f64())
            .unwrap_or(1.0),
        None => 1.0,
    };
    Ok(((cap as f64) * (1.0 + 0.10 * tech as f64) * race_mult).round().max(1.0) as i64)
}

async fn production_view(
    State(state): State<Arc<crate::AppState>>,
    player: Player,
    Path(city_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let city = owned(&state, player.id, city_id).await?;
    let cfg = &state.cfg;
    let factories = active_factories(&state.pool, city.id).await?;
    if factories.is_empty() {
        return Err(ApiError::param("兵工厂尚未建造（城市内政 → 建造）"));
    }
    let factory_level = factories.iter().map(|f| f.level).max().unwrap_or(0);
    complete_orders(&state.pool, city.id).await?;

    let orders = active_orders(&state.pool, city.id).await?;
    let mut by_factory: HashMap<i64, Vec<&ActiveOrder>> = HashMap::new();
    for o in &orders {
        by_factory.entry(o.factory_id).or_default().push(o);
    }
    let mut factory_list = Vec::new();
    for f in &factories {
        let list = by_factory.get(&f.id).cloned().unwrap_or_default();
        let order_dtos: Vec<Value> = list
            .iter()
            .map(|o| {
                json!({
                    "id": o.id,
                    "name": crate::config::troop_name(cfg, o.unit_type),
                    "unitType": o.unit_type,
                    "count": o.unit_count,
                    "finishAt": o.finish_at.timestamp_millis(),
                })
            })
            .collect();
        factory_list.push(json!({
            "id": f.id, "level": f.level, "cap": f.level + 1,
            "used": order_dtos.len(), "orders": order_dtos,
        }));
    }

    let b = building_levels(&state.pool, city.id).await?;
    let techs = tech_effective(&state, &city).await?;
    let race_key = db::player_race(&state.pool, city.player_id).await?.map(|r| r.to_string());
    let mut troops = Vec::new();
    for def in &cfg.troops {
        if def["retired"].as_bool() == Some(true) {
            continue;
        }
        let reason = unlock_reason(cfg, def, &b, &techs);
        let alias = race_key
            .as_ref()
            .and_then(|k| def["aliases"].get(k).and_then(|v| v.as_str()).map(|s| s.to_string()))
            .unwrap_or_else(|| def["alias"].as_str().unwrap_or("").to_string());
        let lore = race_key
            .as_ref()
            .and_then(|k| def["lores"].get(k).cloned())
            .unwrap_or(Value::Null);
        let build_sec = training_seconds(&state, &city, def, 1).await;
        let cost = &def["cost"];
        troops.push(json!({
            "id": def["id"], "name": def["name"], "alias": alias, "lore": lore,
            "desc": def["desc"], "category": def["category"],
            "hp": def["hp"], "armor": def["armor"], "atk": def["atk"],
            "speed": def["speed"], "range": def["range"], "load": def["load"],
            "foodPerUnit": def["foodPerUnit"], "buildSec": build_sec,
            "vsAir": def["vsAir"], "vsGround": def["vsGround"],
            "vsSea": def["vsSea"], "vsFort": def["vsFort"],
            "cost": {
                "stone": cost["stone"].as_i64().unwrap_or(0),
                "oil": cost["oil"].as_i64().unwrap_or(0),
                "rare": cost["rare"].as_i64().unwrap_or(0),
                "pop": cost["pop"].as_i64().unwrap_or(0),
            },
            "unlocked": reason.is_none(),
            "reason": reason,
            "factoryReq": def["unlock"]["factory"],
        }));
    }

    let units = db::city_units(&state.pool, city.id).await.unwrap_or_default();
    let hq_level = b.get("hq").copied().unwrap_or(0);
    let unit_cap_v = unit_cap(&state, &city, hq_level).await?;
    Ok(error::ok(json!({
        "factoryLevel": factory_level,
        "factories": factory_list,
        "troops": troops,
        "units": units.iter().map(|(t, c)| json!({ "unittype": t, "unitcount": c })).collect::<Vec<_>>(),
        "idlePop": city.idle_pop,
        "hqLevel": hq_level,
        "unitCap": unit_cap_v,
        "resources": {
            "food": city.food, "stone": city.stone, "oil": city.oil,
            "rare": city.rare, "gold": city.gold,
        },
    })))
}

async fn production_create(
    State(state): State<Arc<crate::AppState>>,
    player: Player,
    Path(city_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let city = owned(&state, player.id, city_id).await?;
    let unit_type = body["unitType"]
        .as_i64()
        .ok_or_else(|| ApiError::param("缺少兵种"))?;
    let count = body["count"].as_i64().unwrap_or(0);
    if count <= 0 {
        return Err(ApiError::param("每槽数量必须大于 0"));
    }
    let factory_id_body = body["factoryId"].as_i64();
    let def = state.cfg.troop(unit_type).clone();
    if def["retired"].as_bool() == Some(true) {
        return Err(ApiError::param("该兵种已退役，无法招募"));
    }
    let b = building_levels(&state.pool, city.id).await?;
    let techs = tech_effective(&state, &city).await?;
    if let Some(reason) = unlock_reason(&state.cfg, &def, &b, &techs) {
        return Err(ApiError::param(format!("兵种未解锁：{reason}")));
    }
    let all = active_factories(&state.pool, city.id).await?;
    if all.is_empty() {
        return Err(ApiError::param("兵工厂尚未建造"));
    }
    let need = def["unlock"]["factory"].as_i64().unwrap_or(0).max(1);
    let eligible: Vec<Factory> = all.iter().filter(|f| f.level >= need).copied().collect();
    if eligible.is_empty() {
        return Err(ApiError::param(format!(
            "没有达到 {need} 级的兵工厂，无法生产{}",
            def["name"].as_str().unwrap_or("")
        )));
    }
    if let Some(fid) = factory_id_body {
        if !all.iter().any(|f| f.id == fid) {
            return Err(ApiError::param("指定兵工厂不存在"));
        }
        if !eligible.iter().any(|f| f.id == fid) {
            return Err(ApiError::param(format!(
                "该兵工厂等级不足，生产{}需要兵工厂 {need} 级",
                def["name"].as_str().unwrap_or("")
            )));
        }
    }

    // 拆分：手动指定整单进该厂；自动模式尽量平均、余数给编号靠前的厂
    let targets: Vec<Factory> = match factory_id_body {
        Some(fid) => vec![*eligible.iter().find(|f| f.id == fid).unwrap()],
        None => eligible.clone(),
    };
    let mut portions: Vec<i64> = Vec::new();
    if factory_id_body.is_some() {
        portions.push(count);
    } else {
        let base = count / targets.len() as i64;
        let rem = count % targets.len() as i64;
        for (i, _) in targets.iter().enumerate() {
            portions.push(base + if (i as i64) < rem { 1 } else { 0 });
        }
    }

    for (i, f) in targets.iter().enumerate() {
        if portions[i] > 0 {
            let used = count_active(&state.pool, f.id).await?;
            if used + 1 > f.level + 1 {
                return Err(ApiError::new(
                    error::SLOT_FULL,
                    "卡槽/槽位已占用: 产能已满，不能招兵（队列容量 = 兵工厂等级 + 1）",
                ));
            }
        }
    }

    let cost = &def["cost"];
    let c_stone = cost["stone"].as_i64().unwrap_or(0);
    let c_oil = cost["oil"].as_i64().unwrap_or(0);
    let c_rare = cost["rare"].as_i64().unwrap_or(0);
    let c_pop = cost["pop"].as_i64().unwrap_or(0);
    let stone = c_stone * count;
    let oil = c_oil * count;
    let rare = c_rare * count;
    let pop_cost = c_pop * count;
    if city.stone < stone || city.oil < oil || city.rare < rare {
        return Err(ApiError::new(
            error::RESOURCE_SHORTAGE,
            format!("资源不足（需 矿{stone} / 油{oil} / 稀{rare}）"),
        ));
    }
    if city.idle_pop < pop_cost {
        return Err(ApiError::new(
            error::POP_SHORTAGE,
            format!(
                "空闲人口不足（当前 {}，需 {pop_cost}），请等待人口恢复",
                city.idle_pop
            ),
        ));
    }

    let now = chrono::Utc::now();
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "UPDATE city SET stone = stone - $2, oil = oil - $3, rare = rare - $4, \
         population = population - $5, idle_pop = idle_pop - $5, last_calc_time = now() WHERE id = $1",
    )
    .bind(city.id)
    .bind(stone)
    .bind(oil)
    .bind(rare)
    .bind(pop_cost)
    .execute(&mut *tx)
    .await?;

    for (i, f) in targets.iter().enumerate() {
        let portion = portions[i];
        if portion <= 0 {
            continue;
        }
        let end = queue_end(&state.pool, f.id, now).await?
            + chrono::Duration::seconds(training_seconds(&state, &city, &def, portion).await);
        let snap = json!({
            "stone": c_stone * portion,
            "oil": c_oil * portion,
            "rare": c_rare * portion,
            "pop": c_pop * portion,
        });
        sqlx::query(
            "INSERT INTO unit_order(city_id, factory_id, unit_type, unit_count, cost_snapshot, finish_at) \
             VALUES($1,$2,$3,$4,$5::jsonb,$6)",
        )
        .bind(city.id)
        .bind(f.id)
        .bind(unit_type as i16)
        .bind(portion)
        .bind(snap.to_string())
        .bind(end)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(error::ok(Value::Null))
}

async fn production_rapid(
    State(state): State<Arc<crate::AppState>>,
    player: Player,
    Path(city_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let count = body["count"].as_i64().unwrap_or(0);
    if count <= 0 {
        return Err(ApiError::param("每槽数量必须大于 0"));
    }
    let city = owned(&state, player.id, city_id).await?;
    let unit_type = body["unitType"].as_i64().unwrap_or(0);
    if state.cfg.troops.iter().all(|t| t["id"].as_i64() != Some(unit_type)) {
        return Err(ApiError::param("未知兵种"));
    }
    let def = state.cfg.troop(unit_type).clone();
    if def["retired"].as_bool() == Some(true) {
        return Err(ApiError::param("该兵种已退役，无法招募"));
    }
    let b = building_levels(&state.pool, city.id).await?;
    let techs = tech_effective(&state, &city).await?;
    if let Some(reason) = unlock_reason(&state.cfg, &def, &b, &techs) {
        return Err(ApiError::param(format!("兵种未解锁：{reason}")));
    }
    let all = active_factories(&state.pool, city.id).await?;
    if all.is_empty() {
        return Err(ApiError::param("兵工厂尚未建造"));
    }
    let need = def["unlock"]["factory"].as_i64().unwrap_or(0).max(1);
    let eligible: Vec<Factory> = all.iter().filter(|f| f.level >= need).copied().collect();
    if eligible.is_empty() {
        return Err(ApiError::param(format!(
            "没有达到 {need} 级的兵工厂，无法快速暴兵"
        )));
    }
    complete_orders(&state.pool, city.id).await?;

    let mut slots: Vec<Factory> = Vec::new();
    for f in &eligible {
        let used = count_active(&state.pool, f.id).await?;
        let free = (f.level + 1 - used).max(0);
        for _ in 0..free {
            slots.push(*f);
        }
    }
    if slots.is_empty() {
        return Err(ApiError::new(
            error::SLOT_FULL,
            "卡槽/槽位已占用: 所有兵工厂队列已满，无法快速暴兵（新订单直接拒绝）",
        ));
    }
    let cost = &def["cost"];
    let c_stone = cost["stone"].as_i64().unwrap_or(0);
    let c_oil = cost["oil"].as_i64().unwrap_or(0);
    let c_rare = cost["rare"].as_i64().unwrap_or(0);
    let c_pop = cost["pop"].as_i64().unwrap_or(0);
    let total = count * slots.len() as i64;
    let stone = c_stone * total;
    let oil = c_oil * total;
    let rare = c_rare * total;
    let pop_cost = c_pop * total;
    if city.stone < stone || city.oil < oil || city.rare < rare {
        return Err(ApiError::new(
            error::RESOURCE_SHORTAGE,
            format!("资源不足（需 矿{stone} / 油{oil} / 稀{rare}）"),
        ));
    }
    if city.idle_pop < pop_cost {
        return Err(ApiError::new(
            error::POP_SHORTAGE,
            format!(
                "空闲人口不足（当前 {}，需 {pop_cost}），请等待人口恢复",
                city.idle_pop
            ),
        ));
    }

    let now = chrono::Utc::now();
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "UPDATE city SET stone = stone - $2, oil = oil - $3, rare = rare - $4, \
         population = population - $5, idle_pop = idle_pop - $5, last_calc_time = now() WHERE id = $1",
    )
    .bind(city.id)
    .bind(stone)
    .bind(oil)
    .bind(rare)
    .bind(pop_cost)
    .execute(&mut *tx)
    .await?;
    for f in &slots {
        let end = queue_end(&state.pool, f.id, now).await?
            + chrono::Duration::seconds(training_seconds(&state, &city, &def, count).await);
        let snap = json!({
            "stone": c_stone * count,
            "oil": c_oil * count,
            "rare": c_rare * count,
            "pop": c_pop * count,
        });
        sqlx::query(
            "INSERT INTO unit_order(city_id, factory_id, unit_type, unit_count, cost_snapshot, finish_at) \
             VALUES($1,$2,$3,$4,$5::jsonb,$6)",
        )
        .bind(city.id)
        .bind(f.id)
        .bind(unit_type as i16)
        .bind(count)
        .bind(snap.to_string())
        .bind(end)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(error::ok(json!({
        "orders": slots.len(), "totalCount": total, "perSlot": count,
    })))
}

async fn production_reallocate(
    State(state): State<Arc<crate::AppState>>,
    player: Player,
    Path(city_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let _city = owned(&state, player.id, city_id).await?;
    complete_orders(&state.pool, city_id).await?;
    let orders = active_orders(&state.pool, city_id).await?;
    let factories = active_factories(&state.pool, city_id).await?;
    if orders.is_empty() {
        return Err(ApiError::param("当前没有进行中的训练订单"));
    }
    if factories.is_empty() {
        return Err(ApiError::param("兵工厂尚未建造"));
    }
    let now = chrono::Utc::now();

    // Work：订单 + 剩余进度（不超过完整生产时长）
    struct Work {
        id: i64,
        need: i64,
        remain: i64,
    }
    let mut work: Vec<Work> = Vec::new();
    for o in &orders {
        let def = state.cfg.troop(o.unit_type);
        if def.is_null() {
            return Err(ApiError::param("订单兵种不存在，无法重新调配"));
        }
        let need = def["unlock"]["factory"].as_i64().unwrap_or(0).max(1);
        if !factories.iter().any(|f| f.level >= need) {
            return Err(ApiError::param(format!(
                "订单「{}」没有达到 {need} 级的兵工厂，无法重新调配",
                def["name"].as_str().unwrap_or("")
            )));
        }
        let full = (def["buildSec"].as_i64().unwrap_or(1) * o.unit_count.max(1)).max(1);
        let remain = (o.finish_at - now).num_seconds().max(1);
        work.push(Work { id: o.id, need, remain: full.min(remain) });
    }
    work.sort_by(|a, b| b.remain.cmp(&a.remain));

    let mut cursor: HashMap<i64, chrono::DateTime<chrono::Utc>> = HashMap::new();
    let mut used: HashMap<i64, i64> = HashMap::new();
    for f in &factories {
        cursor.insert(f.id, now);
        used.insert(f.id, 0);
    }
    let mut placed: Vec<(i64, i64, chrono::DateTime<chrono::Utc>)> = Vec::new();
    for w in &work {
        let mut best: Option<i64> = None;
        for f in &factories {
            if f.level < w.need {
                continue;
            }
            if used.get(&f.id).copied().unwrap_or(0) >= f.level + 1 {
                continue;
            }
            match best {
                None => best = Some(f.id),
                Some(bid) => {
                    if cursor[&f.id] < cursor[&bid] {
                        best = Some(f.id);
                    }
                }
            }
        }
        let bid = best.ok_or_else(|| {
            ApiError::new(
                error::SLOT_FULL,
                "卡槽/槽位已占用: 达标兵工厂的队列卡槽不足，无法重新调配全部订单",
            )
        })?;
        let finish = cursor[&bid] + chrono::Duration::seconds(w.remain);
        cursor.insert(bid, finish);
        *used.entry(bid).or_insert(0) += 1;
        placed.push((w.id, bid, finish));
    }
    for (oid, fid, finish) in &placed {
        sqlx::query("UPDATE unit_order SET factory_id = $2, finish_at = $3 WHERE id = $1 AND status = 1")
            .bind(oid)
            .bind(fid)
            .bind(finish)
            .execute(&state.pool)
            .await?;
    }
    Ok(error::ok(json!({
        "moved": placed.len(),
        "factories": factories.len(),
        "message": format!("已重新调配 {} 个订单，达标兵工厂已并行生产", placed.len()),
    })))
}

async fn production_disband(
    State(state): State<Arc<crate::AppState>>,
    player: Player,
    Path(city_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let count = body["count"].as_i64().unwrap_or(0);
    if count <= 0 {
        return Err(ApiError::param("解散数量必须大于 0"));
    }
    let city = owned(&state, player.id, city_id).await?;
    let unit_type = body["unitType"].as_i64().unwrap_or(0);
    if state.cfg.troops.iter().all(|t| t["id"].as_i64() != Some(unit_type)) {
        return Err(ApiError::param("未知兵种"));
    }
    let def = state.cfg.troop(unit_type).clone();
    let affected = sqlx::query(
        "UPDATE city_unit SET unit_count = unit_count - $3 \
         WHERE city_id = $1 AND unit_type = $2 AND unit_count >= $3",
    )
    .bind(city.id)
    .bind(unit_type as i16)
    .bind(count)
    .execute(&state.pool)
    .await?
    .rows_affected();
    if affected == 0 {
        return Err(ApiError::param(format!(
            "存量不足，无法解散 {count} 个 {}",
            def["name"].as_str().unwrap_or("")
        )));
    }
    sqlx::query("DELETE FROM city_unit WHERE city_id = $1 AND unit_count <= 0")
        .bind(city.id)
        .execute(&state.pool)
        .await?;
    let pop = def["cost"]["pop"].as_i64().unwrap_or(0) * count;
    db::update_city_settle(
        &state.pool,
        city.id,
        city.food,
        city.stone,
        city.oil,
        city.rare,
        city.gold,
        city.population + pop,
        city.working_pop,
        city.idle_pop + pop,
    )
    .await?;
    Ok(error::ok(json!({
        "unitType": unit_type, "count": count, "popReturned": pop,
    })))
}

async fn production_cancel(
    State(state): State<Arc<crate::AppState>>,
    player: Player,
    Path(order_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let row: Option<(i64, i64, String)> = sqlx::query_as(
        "SELECT city_id, status::bigint, cost_snapshot::text FROM unit_order WHERE id = $1",
    )
    .bind(order_id)
    .fetch_optional(&state.pool)
    .await?;
    let (city_id, status, snap) = row.ok_or_else(|| ApiError::param("订单不存在"))?;
    let city = owned(&state, player.id, city_id).await?;
    if status != 1 {
        return Err(ApiError::new(error::STATE_ERROR, "状态冲突: 订单已完成，无法取消"));
    }
    let affected = sqlx::query("UPDATE unit_order SET status = 3 WHERE id = $1 AND status = 1")
        .bind(order_id)
        .execute(&state.pool)
        .await?
        .rows_affected();
    if affected == 0 {
        return Err(ApiError::new(error::STATE_ERROR, "状态冲突: 订单已完成，无法取消"));
    }
    let cost: Value = serde_json::from_str(&snap).unwrap_or(json!({}));
    let stone = cost["stone"].as_i64().unwrap_or(0);
    let oil = cost["oil"].as_i64().unwrap_or(0);
    let rare = cost["rare"].as_i64().unwrap_or(0);
    let pop = cost["pop"].as_i64().unwrap_or(0);
    db::update_city_settle(
        &state.pool,
        city.id,
        city.food,
        city.stone + stone,
        city.oil + oil,
        city.rare + rare,
        city.gold,
        city.population + pop,
        city.working_pop,
        city.idle_pop + pop,
    )
    .await?;
    Ok(error::ok(Value::Null))
}
