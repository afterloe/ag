//! 城防建设（第四章「城防系统」）：逐行移植 Java `DefenseController` / `DefenseService`。
//!
//! - 城防空间 = floor(10,000 × 城墙等级 × (1 + 0.15 × 城防空间科技等级))，城墙 0 级为 0；
//! - 5 类武器按单座成本（矿/油/稀，不含粮/黄金/人口）与建设时间串行排队；
//! - 取消全额返还；建成后一次性入 `city_defense` 存量。

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::Json;
use serde_json::{json, Value};
use sqlx::Row;

use crate::error::{self, ApiError};
use crate::{calc, db, AppState};

type Ctx = Arc<AppState>;

const TECH_DEF_SPACE: i64 = 19;
const TYPE_WALL: i64 = 8;

pub fn routes() -> axum::Router<std::sync::Arc<crate::AppState>> {
    axum::Router::<std::sync::Arc<crate::AppState>>::new()
        .route("/api/defense", get(view))
        .route("/api/defense/build", post(build))
        .route("/api/defense/orders/{id}/cancel", post(cancel))
}

// ---------------------------------------------------------------- handlers

/// 城防页视图：武器目录 + 存量 + 队列 + 空间账。
async fn view(
    State(state): State<Ctx>,
    player: crate::auth::Player,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let city_id = q
        .get("cityId")
        .and_then(|s| s.parse::<i64>().ok())
        .ok_or_else(|| ApiError::param("缺少 cityId 参数"))?;
    let city = load_owned(&state, player.id, city_id).await?;
    complete_finished(&state, city_id).await?;

    let wall = db::max_building_level(&state.pool, city_id, TYPE_WALL).await?;
    let tech_lv = calc::effective_level(&state, &city, TECH_DEF_SPACE).await;
    let space = defense_space(wall, tech_lv);
    let used = used_space(&state, city_id).await?;

    let stock: HashMap<i64, i64> = sqlx::query(
        "SELECT weapon::bigint AS weapon, count::bigint AS count FROM city_defense WHERE city_id = $1",
    )
    .bind(city_id)
    .fetch_all(&state.pool)
    .await?
    .iter()
    .map(|r| (r.get::<i64, _>("weapon"), r.get::<i64, _>("count")))
    .collect();

    let mut weapons: Vec<Value> = Vec::new();
    for d in state.cfg.defenses.iter() {
        let id = d["id"].as_i64().unwrap_or(0);
        weapons.push(json!({
            "id": id,
            "name": d["name"].clone(),
            "desc": d["desc"].clone(),
            "space": d["space"].clone(),
            "hp": d["hp"].clone(),
            "armor": d["armor"].clone(),
            "atk": d["atk"].clone(),
            "range": d["range"].clone(),
            "vsAir": d["vsAir"].clone(),
            "vsGround": d["vsGround"].clone(),
            "vsSea": d["vsSea"].clone(),
            "buildSec": d["buildSec"].clone(),
            "cost": d["cost"].clone(),
            "count": stock.get(&id).copied().unwrap_or(0),
        }));
    }

    let orders: Vec<Value> = active_orders(&state, city_id)
        .await?
        .iter()
        .map(|o| {
            json!({
                "id": o.id,
                "weapon": o.weapon,
                "name": weapon_name(&state, o.weapon),
                "count": o.count,
                "finishAt": o.finish_at.timestamp_millis(),
            })
        })
        .collect();

    Ok(error::ok(json!({
        "wallLevel": wall,
        "space": space,
        "used": used,
        "weapons": weapons,
        "orders": orders,
        "resources": { "stone": city.stone, "oil": city.oil, "rare": city.rare },
    })))
}

/// 下单建设：城墙 ≥1、剩余空间够、三资源够；单城 1 条串行线（完成时间累加）。
async fn build(
    State(state): State<Ctx>,
    player: crate::auth::Player,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let city_id = body_i64(&body, "cityId")?;
    let weapon = body_i64(&body, "weapon")?;
    let count = body_i64(&body, "count")?;
    let city = load_owned(&state, player.id, city_id).await?;
    let def = weapon_def(&state, weapon).ok_or_else(|| ApiError::param("城防武器配置不存在"))?;

    let wall = db::max_building_level(&state.pool, city_id, TYPE_WALL).await?;
    if wall < 1 {
        return Err(ApiError::param("尚未建造城墙，无法建设城防武器"));
    }
    if count < 1 {
        return Err(ApiError::param("建设座数至少 1 座"));
    }
    let per_space = def["space"].as_i64().unwrap_or(0);
    let need_space = per_space * count;
    let tech_lv = calc::effective_level(&state, &city, TECH_DEF_SPACE).await;
    let free = defense_space(wall, tech_lv) - used_space(&state, city_id).await? - queued_space(&state, city_id).await?;
    if need_space > free {
        return Err(biz_slot(format!(
            "城防空间不足：还需 {need_space}，剩余 {}（基础空间 = 10,000 × 城墙等级，可研究城防空间科技提升）",
            free.max(0)
        )));
    }

    let stone = def["cost"]["stone"].as_i64().unwrap_or(0) * count;
    let oil = def["cost"]["oil"].as_i64().unwrap_or(0) * count;
    let rare = def["cost"]["rare"].as_i64().unwrap_or(0) * count;
    if city.stone < stone || city.oil < oil || city.rare < rare {
        return Err(ApiError::new(
            error::RESOURCE_SHORTAGE,
            format!("资源不足: 资源不足：需 矿 {stone} / 油 {oil} / 稀 {rare}"),
        ));
    }

    let build_sec = def["buildSec"].as_i64().unwrap_or(0);
    let mut finish = chrono::Utc::now() + chrono::Duration::seconds(build_sec * count);
    if let Some(last) = active_orders(&state, city_id).await?.last() {
        finish = last.finish_at + chrono::Duration::seconds(build_sec * count);
    }

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "UPDATE city SET stone = $2, oil = $3, rare = $4, last_calc_time = now() WHERE id = $1",
    )
    .bind(city.id)
    .bind(city.stone - stone)
    .bind(city.oil - oil)
    .bind(city.rare - rare)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO defense_order(city_id, weapon, count, finish_at, status) VALUES($1, $2, $3, $4, 1)",
    )
    .bind(city.id)
    .bind(weapon as i16)
    .bind(count as i32)
    .bind(finish)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(error::ok(Value::Null))
}

/// 取消：全额返还（矿/油/稀）。
async fn cancel(
    State(state): State<Ctx>,
    player: crate::auth::Player,
    Path(order_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let row = sqlx::query(
        "SELECT id, city_id, weapon::bigint AS weapon, count::bigint AS count, status::bigint AS status \
         FROM defense_order WHERE id = $1",
    )
    .bind(order_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some(row) = row else {
        return Err(ApiError::param("订单不存在或已完工"));
    };
    if row.get::<i64, _>("status") != 1 {
        return Err(ApiError::param("订单不存在或已完工"));
    }
    let city_id: i64 = row.get("city_id");
    let weapon: i64 = row.get("weapon");
    let count: i64 = row.get("count");
    let city = load_owned(&state, player.id, city_id).await?;
    let def = weapon_def(&state, weapon).ok_or_else(|| ApiError::param("城防武器配置不存在"))?;
    let stone = def["cost"]["stone"].as_i64().unwrap_or(0) * count;
    let oil = def["cost"]["oil"].as_i64().unwrap_or(0) * count;
    let rare = def["cost"]["rare"].as_i64().unwrap_or(0) * count;

    let mut tx = state.pool.begin().await?;
    let affected = sqlx::query("UPDATE defense_order SET status = 3 WHERE id = $1 AND status = 1")
        .bind(order_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if affected == 0 {
        return Err(ApiError::param("订单不存在或已完工"));
    }
    sqlx::query(
        "UPDATE city SET stone = $2, oil = $3, rare = $4, last_calc_time = now() WHERE id = $1",
    )
    .bind(city.id)
    .bind(city.stone + stone)
    .bind(city.oil + oil)
    .bind(city.rare + rare)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(error::ok(Value::Null))
}

// ---------------------------------------------------------------- 惰性完工

/// 到点订单一次性入存量。
async fn complete_finished(state: &Ctx, city_id: i64) -> Result<(), ApiError> {
    let mut tx = state.pool.begin().await?;
    let rows = sqlx::query(
        "SELECT id, weapon::bigint AS weapon, count::bigint AS count, finish_at FROM defense_order \
         WHERE city_id = $1 AND status = 1 ORDER BY finish_at FOR UPDATE",
    )
    .bind(city_id)
    .fetch_all(&mut *tx)
    .await?;
    let now = chrono::Utc::now();
    for row in rows.iter() {
        let finish_at: chrono::DateTime<chrono::Utc> = row.get("finish_at");
        if finish_at > now {
            break;
        }
        let id: i64 = row.get("id");
        let weapon: i64 = row.get("weapon");
        let count: i64 = row.get("count");
        sqlx::query(
            "INSERT INTO city_defense(city_id, weapon, count) VALUES($1, $2, $3) \
             ON CONFLICT (city_id, weapon) DO UPDATE SET count = city_defense.count + $3",
        )
        .bind(city_id)
        .bind(weapon as i16)
        .bind(count)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE defense_order SET status = 2 WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

// ---------------------------------------------------------------- 工具

struct OrderRow {
    id: i64,
    weapon: i64,
    count: i64,
    finish_at: chrono::DateTime<chrono::Utc>,
}

async fn active_orders(state: &Ctx, city_id: i64) -> Result<Vec<OrderRow>, ApiError> {
    let rows = sqlx::query(
        "SELECT id, weapon::bigint AS weapon, count::bigint AS count, finish_at FROM defense_order \
         WHERE city_id = $1 AND status = 1 ORDER BY finish_at",
    )
    .bind(city_id)
    .fetch_all(&state.pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| OrderRow {
            id: r.get("id"),
            weapon: r.get("weapon"),
            count: r.get("count"),
            finish_at: r.get("finish_at"),
        })
        .collect())
}

/// 城防空间上限：floor(10,000 × 城墙等级 × (1 + 0.15 × 科技等级))。
fn defense_space(wall_lv: i64, tech_lv: i64) -> i64 {
    if wall_lv < 1 {
        return 0;
    }
    (10_000.0 * wall_lv as f64 * (1.0 + 0.15 * tech_lv as f64)).floor() as i64
}

fn weapon_def<'a>(state: &'a Ctx, id: i64) -> Option<&'a Value> {
    state.cfg.defenses.iter().find(|d| d["id"].as_i64() == Some(id))
}

fn weapon_name(state: &Ctx, id: i64) -> String {
    weapon_def(state, id)
        .and_then(|d| d["name"].as_str())
        .unwrap_or("")
        .to_string()
}

/// 已占用空间：Σ 在场座数 × 单座占空间。
async fn used_space(state: &Ctx, city_id: i64) -> Result<i64, ApiError> {
    let rows = sqlx::query(
        "SELECT weapon::bigint AS weapon, count::bigint AS count FROM city_defense WHERE city_id = $1",
    )
    .bind(city_id)
    .fetch_all(&state.pool)
    .await?;
    let mut used = 0;
    for r in rows.iter() {
        let weapon: i64 = r.get("weapon");
        let count: i64 = r.get("count");
        if let Some(d) = weapon_def(state, weapon) {
            used += count * d["space"].as_i64().unwrap_or(0);
        }
    }
    Ok(used)
}

/// 排队订单占用空间（空间校验含未完工队列）。
async fn queued_space(state: &Ctx, city_id: i64) -> Result<i64, ApiError> {
    let mut used = 0;
    for o in active_orders(state, city_id).await? {
        if let Some(d) = weapon_def(state, o.weapon) {
            used += d["space"].as_i64().unwrap_or(0) * o.count;
        }
    }
    Ok(used)
}

fn body_i64(body: &Value, key: &str) -> Result<i64, ApiError> {
    body[key]
        .as_i64()
        .or_else(|| body[key].as_f64().map(|v| v as i64))
        .or_else(|| body[key].as_str().and_then(|s| s.trim().parse().ok()))
        .ok_or_else(|| ApiError::param(format!("缺少或非法的 {key}")))
}

async fn load_owned(state: &Ctx, player_id: i64, city_id: i64) -> Result<db::CityRow, ApiError> {
    // 对齐 Java `owned()`：城市不存在或不属于该玩家，一律 4002「无权限」
    let Some(city) = db::find_city(&state.pool, city_id).await? else {
        return Err(ApiError::new(error::FORBIDDEN, "无权限"));
    };
    if city.player_id != player_id {
        return Err(ApiError::new(error::FORBIDDEN, "无权限"));
    }
    Ok(calc::settle_and_load(state, city_id).await?)
}

fn biz_slot(detail: impl Into<String>) -> ApiError {
    ApiError::new(
        error::IDEMPOTENT_CONFLICT,
        format!("卡槽/槽位已占用: {}", detail.into()),
    )
}
