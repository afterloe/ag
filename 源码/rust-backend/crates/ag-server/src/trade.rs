//! 资源交易中心：资源买入/卖出 + 珠宝卖出 + 挂单/配送队列。
//!
//! 逐行对齐 Java `TradeController` / `TradeService` / `TradeMapper`：
//! - 挂单即支付：买入扣黄金、卖资源扣资源、卖珠宝扣珠宝；
//! - 挂单槽 = 资源交易中心等级（建筑 15），配送线同样按等级，当前实现不再限流（`unlimitedDelivery`）；
//! - 订单创建即进入 DELIVERING，随机 30~1000 秒送达；到点结算进资源/黄金；
//! - QUEUED 订单 24 小时未排出则自动撤单并全额退款；
//! - 珠宝卖出手续费 5%（到手 95%），资源买入价上浮 15%，资源卖出到手 85%。

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Duration, Utc};
use rand::Rng;
use serde_json::{json, Map, Value};
use sqlx::Row;

use crate::auth::Player;
use crate::db;
use crate::error::{self, ApiError};
use crate::AppState;

/// 资源交易中心建筑类型（config/buildings.json）
const TRADE_BUILDING: i64 = 15;
/// 挂单槽/配送线口径：等级即条数
const FEE_PERCENT: i64 = 95;
const BUY_MARKUP_PERCENT: i64 = 115;
const SELL_RATE_PERCENT: i64 = 85;
/// Java ErrorCode.SLOT_OCCUPIED（3002）
const SLOT_OCCUPIED: i32 = 3002;

/// 资源名/图标/系统价（每 1,000 单位折算黄金）。
fn resource_meta(resource_type: i64) -> Option<(&'static str, &'static str, i64)> {
    match resource_type {
        1 => Some(("粮食", "🌾", 40)),
        2 => Some(("矿产", "⛏️", 60)),
        3 => Some(("石油", "🛢️", 100)),
        4 => Some(("稀土", "💎", 160)),
        _ => None,
    }
}

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/cities/{id}/trade", get(view))
        .route("/api/cities/{id}/trade/orders", post(create))
        .route("/api/trade/orders/{id}/cancel", post(cancel))
}

// ---------------------------------------------------------------- handlers

async fn view(
    State(state): State<Arc<AppState>>,
    player: Player,
    Path(city_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    Ok(error::ok(view_impl(&state, player.id, city_id).await?))
}

async fn create(
    State(state): State<Arc<AppState>>,
    player: Player,
    Path(city_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    Ok(error::ok(create_impl(&state, player.id, city_id, &body).await?))
}

async fn cancel(
    State(state): State<Arc<AppState>>,
    player: Player,
    Path(order_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    Ok(error::ok(cancel_impl(&state, player.id, order_id).await?))
}

// ---------------------------------------------------------------- 面板

async fn view_impl(state: &Arc<AppState>, player_id: i64, city_id: i64) -> Result<Value, ApiError> {
    load_owned(state, player_id, city_id).await?;
    settle_city(state, city_id).await?;
    let city = db::find_city(&state.pool, city_id)
        .await?
        .ok_or_else(|| ApiError::internal("城市不存在"))?;
    let level = db::max_building_level(&state.pool, city_id, TRADE_BUILDING).await?;
    let orders = active_orders(state, city_id).await?;
    let delivering = count_delivering(state, city_id).await?;

    let mut resources: Vec<Value> = Vec::new();
    for t in 1..=4i64 {
        let (name, icon, price) = resource_meta(t).expect("1..=4");
        resources.push(json!({
            "type": t,
            "name": name,
            "icon": icon,
            "amount": res_of(&city).amount(t),
            "price": price,
            "buyPrice": price * BUY_MARKUP_PERCENT / 100,
            "sellPrice": price * SELL_RATE_PERCENT / 100,
            "netPrice": price * SELL_RATE_PERCENT / 100,
        }));
    }

    let rows = sqlx::query(
        "SELECT jewel_type::bigint AS jewel_type, count::bigint AS count FROM player_jewel \
         WHERE player_id = $1 AND count > 0 ORDER BY jewel_type",
    )
    .bind(player_id)
    .fetch_all(&state.pool)
    .await?;
    let mut jewels: Vec<Value> = Vec::new();
    for r in &rows {
        let jewel_type: i64 = r.get("jewel_type");
        let count: i64 = r.get("count");
        let Some(def) = state
            .cfg
            .jewels
            .iter()
            .find(|j| j["id"].as_i64() == Some(jewel_type))
        else {
            continue;
        };
        let price = def["price"].as_i64().unwrap_or(0);
        jewels.push(json!({
            "type": jewel_type,
            "name": def["name"],
            "icon": def["icon"],
            "count": count,
            "price": price,
            "netPrice": price * FEE_PERCENT / 100,
        }));
    }

    let order_views: Vec<Value> = orders
        .iter()
        .map(|o| order_view(state, o))
        .collect();

    Ok(json!({
        "level": level,
        "slots": level,
        "used": orders.len() as i64,
        "deliveryLines": level,
        "unlimitedDelivery": true,
        "delivering": delivering,
        "gold": city.gold,
        "food": city.food,
        "stone": city.stone,
        "oil": city.oil,
        "rare": city.rare,
        "resources": resources,
        "jewels": jewels,
        "orders": order_views,
        "now": Utc::now().timestamp_millis(),
    }))
}

// ---------------------------------------------------------------- 下单

async fn create_impl(
    state: &Arc<AppState>,
    player_id: i64,
    city_id: i64,
    body: &Value,
) -> Result<Value, ApiError> {
    load_owned(state, player_id, city_id).await?;
    settle_city(state, city_id).await?;
    let level = db::max_building_level(&state.pool, city_id, TRADE_BUILDING).await?;
    if level < 1 {
        return Err(ApiError::new(
            error::STATE_ERROR,
            "状态冲突: 资源交易中心尚未建造",
        ));
    }

    let order_type: String;
    let mut resource_type: Option<i32> = None;
    let mut jewel_type: Option<i32> = None;
    let gold_amount: i64;

    // 行锁：资源/黄金与订单计数在同一事务内串行化。
    let mut tx = state.pool.begin().await?;
    let row = sqlx::query(
        "SELECT food::bigint AS food, stone::bigint AS stone, oil::bigint AS oil, \
         rare::bigint AS rare, gold::bigint AS gold FROM city WHERE id = $1 FOR UPDATE",
    )
    .bind(city_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::internal("城市不存在"))?;
    let mut res = Res {
        food: row.get("food"),
        stone: row.get("stone"),
        oil: row.get("oil"),
        rare: row.get("rare"),
        gold: row.get("gold"),
    };

    let active: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM trade_order WHERE city_id = $1 AND status IN ('QUEUED','DELIVERING')",
    )
    .bind(city_id)
    .fetch_one(&mut *tx)
    .await?;
    if active >= level {
        return Err(ApiError::new(
            SLOT_OCCUPIED,
            format!("卡槽/槽位已占用: 挂单槽已满（{active}/{level}），等待订单送达或撤单"),
        ));
    }

    // 与 Java 一致：挂单槽校验通过后才解析 side/quantity。
    let side = body["side"].as_str().unwrap_or("").to_uppercase();
    let quantity = number(&body["quantity"])?;

    if side == "BUY" || side == "RESOURCE_BUY" {
        let rt = resource_type_of(body["resource"].as_str().unwrap_or(""))?;
        validate_resource_qty(quantity)?;
        let price = resource_meta(rt).expect("1..=4").2;
        let cost = (price as i128 * quantity as i128 * BUY_MARKUP_PERCENT as i128 / 100_000) as i64;
        if res.gold < cost {
            return Err(ApiError::new(
                error::RESOURCE_SHORTAGE,
                format!("资源不足: 黄金不足，买入需要 {cost}"),
            ));
        }
        res.gold -= cost;
        order_type = "RESOURCE_BUY".to_string();
        resource_type = Some(rt as i32);
        gold_amount = cost;
    } else if side == "SELL" || side == "RESOURCE_SELL" {
        let rt = resource_type_of(body["resource"].as_str().unwrap_or(""))?;
        validate_resource_qty(quantity)?;
        if res.amount(rt) < quantity {
            let name = resource_meta(rt).expect("1..=4").0;
            return Err(ApiError::new(
                error::RESOURCE_SHORTAGE,
                format!("资源不足: {name}不足"),
            ));
        }
        let price = resource_meta(rt).expect("1..=4").2;
        let gross = (price as i128 * quantity as i128 / 1000) as i64;
        gold_amount = gross * SELL_RATE_PERCENT / 100;
        res.set(rt, res.amount(rt) - quantity);
        order_type = "RESOURCE_SELL".to_string();
        resource_type = Some(rt as i32);
    } else if side == "JEWEL_SELL" || side == "JEWEL" {
        let jt = number(&body["jewelType"])?;
        if !(1..=5).contains(&jt) {
            return Err(ApiError::new(error::PARAM_ERROR, "参数错误: 未知珠宝类型"));
        }
        if !(1..=10).contains(&quantity) {
            return Err(ApiError::new(
                error::PARAM_AMOUNT_INVALID,
                "数量不符合规则: 珠宝单笔数量为 1~10 颗",
            ));
        }
        let Some(def) = state.cfg.jewels.iter().find(|j| j["id"].as_i64() == Some(jt)) else {
            return Err(ApiError::new(error::PARAM_ERROR, "参数错误: 未知珠宝类型"));
        };
        let price = def["price"].as_i64().unwrap_or(0);
        let consumed = sqlx::query(
            "UPDATE player_jewel SET count = count - $3 \
             WHERE player_id = $1 AND jewel_type = $2 AND count >= $3",
        )
        .bind(player_id)
        .bind(jt as i16)
        .bind(quantity as i32)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if consumed == 0 {
            return Err(ApiError::new(error::RESOURCE_SHORTAGE, "资源不足: 珠宝数量不足"));
        }
        order_type = "JEWEL_SELL".to_string();
        jewel_type = Some(jt as i32);
        gold_amount = (price as i128 * quantity as i128) as i64 * FEE_PERCENT / 100;
    } else {
        return Err(ApiError::new(error::PARAM_ERROR, "参数错误: 未知交易类型"));
    }

    // 写回资源：买入扣黄金、卖出扣资源（珠宝走 player_jewel，城市资源不变）。
    sqlx::query(
        "UPDATE city SET food = $2, stone = $3, oil = $4, rare = $5, gold = $6 WHERE id = $1",
    )
    .bind(city_id)
    .bind(res.food)
    .bind(res.stone)
    .bind(res.oil)
    .bind(res.rare)
    .bind(res.gold)
    .execute(&mut *tx)
    .await?;

    let now = Utc::now();
    let deliver_at = now + Duration::seconds(rand::thread_rng().gen_range(30..=1000));
    sqlx::query(
        "INSERT INTO trade_order(city_id, order_type, resource_type, jewel_type, quantity, \
         gold_amount, status, deliver_at) VALUES($1, $2, $3, $4, $5, $6, 'DELIVERING', $7)",
    )
    .bind(city_id)
    .bind(&order_type)
    .bind(resource_type)
    .bind(jewel_type)
    .bind(quantity)
    .bind(gold_amount)
    .bind(deliver_at)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    view_impl(state, player_id, city_id).await
}

// ---------------------------------------------------------------- 撤单

async fn cancel_impl(state: &Arc<AppState>, player_id: i64, order_id: i64) -> Result<Value, ApiError> {
    let order = {
        let row = sqlx::query(
            "SELECT id, city_id, order_type, resource_type::bigint AS resource_type, \
             jewel_type::bigint AS jewel_type, quantity::bigint AS quantity, \
             gold_amount::bigint AS gold_amount, status, created_at, deliver_at \
             FROM trade_order WHERE id = $1",
        )
        .bind(order_id)
        .fetch_optional(&state.pool)
        .await?;
        row.map(|r| order_of(&r))
    };
    let Some(order) = order else {
        return Err(ApiError::new(error::PARAM_ERROR, "参数错误: 订单不存在"));
    };

    load_owned(state, player_id, order.city_id).await?;

    let mut tx = state.pool.begin().await?;
    let locked = sqlx::query(
        "SELECT id, city_id, order_type, resource_type::bigint AS resource_type, \
         jewel_type::bigint AS jewel_type, quantity::bigint AS quantity, \
         gold_amount::bigint AS gold_amount, status, created_at, deliver_at \
         FROM trade_order WHERE id = $1 FOR UPDATE",
    )
    .bind(order_id)
    .fetch_one(&mut *tx)
    .await?;
    let order = order_of(&locked);
    let city_row = sqlx::query(
        "SELECT player_id, food::bigint AS food, stone::bigint AS stone, oil::bigint AS oil, \
         rare::bigint AS rare, gold::bigint AS gold FROM city WHERE id = $1 FOR UPDATE",
    )
    .bind(order.city_id)
    .fetch_one(&mut *tx)
    .await?;
    let mut res = Res {
        food: city_row.get("food"),
        stone: city_row.get("stone"),
        oil: city_row.get("oil"),
        rare: city_row.get("rare"),
        gold: city_row.get("gold"),
    };
    if order.status != "QUEUED" {
        return Err(ApiError::new(
            error::STATE_ERROR,
            "状态冲突: 订单已进入配送，不能撤单",
        ));
    }
    let now = Utc::now();
    let cancelled = sqlx::query(
        "UPDATE trade_order SET status = 'CANCELLED', finished_at = $2 \
         WHERE id = $1 AND status = 'QUEUED'",
    )
    .bind(order.id)
    .bind(now)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if cancelled == 0 {
        return Err(ApiError::new(
            error::STATE_ERROR,
            "状态冲突: 订单状态已变化，不能撤单",
        ));
    }
    refund(state, player_id, &mut res, &order).await?;
    sqlx::query(
        "UPDATE city SET food = $2, stone = $3, oil = $4, rare = $5, gold = $6 WHERE id = $1",
    )
    .bind(order.city_id)
    .bind(res.food)
    .bind(res.stone)
    .bind(res.oil)
    .bind(res.rare)
    .bind(res.gold)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    view_impl(state, player_id, order.city_id).await
}

// ---------------------------------------------------------------- 到点结算/配送调度

/// 对齐 TradeService.settleCity：完成到点订单、24h 未排队撤单、补位配送线。
async fn settle_city(state: &Arc<AppState>, city_id: i64) -> Result<(), ApiError> {
    let level = db::max_building_level(&state.pool, city_id, TRADE_BUILDING).await?;
    if level < 1 {
        return Ok(());
    }
    let Some(city) = db::find_city(&state.pool, city_id).await? else {
        return Ok(());
    };
    let mut res = res_of(&city);
    let now = Utc::now();
    let mut changed = false;

    let due = sqlx::query(
        "SELECT id, city_id, order_type, resource_type::bigint AS resource_type, \
         jewel_type::bigint AS jewel_type, quantity::bigint AS quantity, \
         gold_amount::bigint AS gold_amount, status, created_at, deliver_at \
         FROM trade_order WHERE city_id = $1 AND status = 'DELIVERING' AND deliver_at <= $2 \
         ORDER BY deliver_at, id LIMIT 100",
    )
    .bind(city_id)
    .bind(now)
    .fetch_all(&state.pool)
    .await?;
    for r in &due {
        let o = order_of(r);
        let finished = sqlx::query(
            "UPDATE trade_order SET status = 'DONE', finished_at = $2 \
             WHERE id = $1 AND status = 'DELIVERING'",
        )
        .bind(o.id)
        .bind(now)
        .execute(&state.pool)
        .await?
        .rows_affected();
        if finished == 0 {
            continue;
        }
        credit(&mut res, &o);
        changed = true;
    }

    let expired = sqlx::query(
        "SELECT id, city_id, order_type, resource_type::bigint AS resource_type, \
         jewel_type::bigint AS jewel_type, quantity::bigint AS quantity, \
         gold_amount::bigint AS gold_amount, status, created_at, deliver_at \
         FROM trade_order WHERE city_id = $1 AND status = 'QUEUED' AND created_at <= $2 \
         ORDER BY created_at, id LIMIT 100",
    )
    .bind(city_id)
    .bind(now - Duration::hours(24))
    .fetch_all(&state.pool)
    .await?;
    for r in &expired {
        let o = order_of(r);
        let cancelled = sqlx::query(
            "UPDATE trade_order SET status = 'CANCELLED', finished_at = $2 \
             WHERE id = $1 AND status = 'QUEUED'",
        )
        .bind(o.id)
        .bind(now)
        .execute(&state.pool)
        .await?
        .rows_affected();
        if cancelled == 0 {
            continue;
        }
        refund(state, city.player_id, &mut res, &o).await?;
        changed = true;
    }

    if changed {
        write_resources(state, city_id, &res).await?;
    }

    // 完成/撤单释放配送线后，按队列顺序补位。
    let mut delivering = count_delivering(state, city_id).await?;
    while delivering < level {
        let next = sqlx::query(
            "SELECT id FROM trade_order WHERE city_id = $1 AND status = 'QUEUED' \
             ORDER BY created_at, id LIMIT 1",
        )
        .bind(city_id)
        .fetch_optional(&state.pool)
        .await?;
        let Some(next) = next else { break };
        let id: i64 = next.get("id");
        let deliver_at = now + Duration::seconds(rand::thread_rng().gen_range(30..=1000));
        let started = sqlx::query(
            "UPDATE trade_order SET status = 'DELIVERING', deliver_at = $2 \
             WHERE id = $1 AND status = 'QUEUED'",
        )
        .bind(id)
        .bind(deliver_at)
        .execute(&state.pool)
        .await?
        .rows_affected();
        if started == 0 {
            break;
        }
        delivering += 1;
    }
    Ok(())
}

fn credit(res: &mut Res, o: &Order) {
    if o.order_type == "RESOURCE_BUY" {
        if let Some(t) = o.resource_type {
            res.set(t, res.amount(t) + o.quantity);
        }
    } else {
        res.gold += o.gold_amount;
    }
}

async fn refund(
    state: &Arc<AppState>,
    player_id: i64,
    res: &mut Res,
    o: &Order,
) -> Result<(), ApiError> {
    match o.order_type.as_str() {
        "RESOURCE_BUY" => res.gold += o.gold_amount,
        "RESOURCE_SELL" => {
            if let Some(t) = o.resource_type {
                res.set(t, res.amount(t) + o.quantity);
            }
        }
        "JEWEL_SELL" => {
            if let Some(j) = o.jewel_type {
                grant_jewel(state, player_id, j, o.quantity).await?;
            }
        }
        _ => {}
    }
    Ok(())
}

// ---------------------------------------------------------------- 数据模型/工具

struct Order {
    id: i64,
    city_id: i64,
    order_type: String,
    resource_type: Option<i64>,
    jewel_type: Option<i64>,
    quantity: i64,
    gold_amount: i64,
    status: String,
    created_at: Option<DateTime<Utc>>,
    deliver_at: Option<DateTime<Utc>>,
}

fn order_of(r: &sqlx::postgres::PgRow) -> Order {
    Order {
        id: r.get("id"),
        city_id: r.get("city_id"),
        order_type: r.get("order_type"),
        resource_type: r.get("resource_type"),
        jewel_type: r.get("jewel_type"),
        quantity: r.get("quantity"),
        gold_amount: r.get("gold_amount"),
        status: r.get("status"),
        created_at: r.get("created_at"),
        deliver_at: r.get("deliver_at"),
    }
}

fn order_view(state: &Arc<AppState>, o: &Order) -> Value {
    let mut m = Map::new();
    m.insert("id".into(), json!(o.id));
    m.insert("orderType".into(), json!(o.order_type));
    m.insert(
        "resourceType".into(),
        match o.resource_type {
            Some(t) => json!(t),
            None => Value::Null,
        },
    );
    m.insert(
        "jewelType".into(),
        match o.jewel_type {
            Some(t) => json!(t),
            None => Value::Null,
        },
    );
    m.insert("quantity".into(), json!(o.quantity));
    m.insert("goldAmount".into(), json!(o.gold_amount));
    m.insert("status".into(), json!(o.status));
    m.insert(
        "createdAt".into(),
        match o.created_at {
            Some(t) => json!(t.timestamp_millis()),
            None => Value::Null,
        },
    );
    m.insert(
        "deliverAt".into(),
        match o.deliver_at {
            Some(t) => json!(t.timestamp_millis()),
            None => Value::Null,
        },
    );
    if let Some(t) = o.resource_type {
        if let Some((name, icon, _)) = resource_meta(t) {
            m.insert("name".into(), json!(name));
            m.insert("icon".into(), json!(icon));
        }
    } else if let Some(j) = o.jewel_type {
        if let Some(def) = state.cfg.jewels.iter().find(|x| x["id"].as_i64() == Some(j)) {
            m.insert("name".into(), def["name"].clone());
            m.insert("icon".into(), def["icon"].clone());
        }
    }
    Value::Object(m)
}

#[derive(Clone, Copy)]
struct Res {
    food: i64,
    stone: i64,
    oil: i64,
    rare: i64,
    gold: i64,
}

fn res_of(city: &db::CityRow) -> Res {
    Res {
        food: city.food,
        stone: city.stone,
        oil: city.oil,
        rare: city.rare,
        gold: city.gold,
    }
}

impl Res {
    fn amount(&self, resource_type: i64) -> i64 {
        match resource_type {
            1 => self.food,
            2 => self.stone,
            3 => self.oil,
            4 => self.rare,
            _ => 0,
        }
    }

    fn set(&mut self, resource_type: i64, value: i64) {
        match resource_type {
            1 => self.food = value,
            2 => self.stone = value,
            3 => self.oil = value,
            4 => self.rare = value,
            _ => {}
        }
    }
}

fn resource_type_of(name: &str) -> Result<i64, ApiError> {
    match name {
        "food" => Ok(1),
        "stone" => Ok(2),
        "oil" => Ok(3),
        "rare" => Ok(4),
        _ => Err(ApiError::new(
            error::PARAM_ERROR,
            format!("参数错误: 未知资源：{name}"),
        )),
    }
}

fn validate_resource_qty(qty: i64) -> Result<(), ApiError> {
    if qty < 1 {
        return Err(ApiError::new(
            error::PARAM_AMOUNT_INVALID,
            "数量不符合规则: 资源数量必须大于 0",
        ));
    }
    Ok(())
}

fn number(v: &Value) -> Result<i64, ApiError> {
    if let Some(n) = v.as_i64() {
        return Ok(n);
    }
    if let Some(f) = v.as_f64() {
        return Ok(f as i64);
    }
    if let Some(s) = v.as_str() {
        if let Ok(n) = s.parse::<i64>() {
            return Ok(n);
        }
    }
    Err(ApiError::new(error::PARAM_ERROR, "参数错误: 数量格式错误"))
}

async fn load_owned(state: &Arc<AppState>, player_id: i64, city_id: i64) -> Result<db::CityRow, ApiError> {
    let city = crate::calc::settle_and_load(state, city_id).await?;
    if city.player_id != player_id {
        return Err(ApiError::new(error::FORBIDDEN, "无权限"));
    }
    Ok(city)
}

async fn active_orders(state: &Arc<AppState>, city_id: i64) -> Result<Vec<Order>, ApiError> {
    let rows = sqlx::query(
        "SELECT id, city_id, order_type, resource_type::bigint AS resource_type, \
         jewel_type::bigint AS jewel_type, quantity::bigint AS quantity, \
         gold_amount::bigint AS gold_amount, status, created_at, deliver_at \
         FROM trade_order WHERE city_id = $1 AND status IN ('QUEUED','DELIVERING') \
         ORDER BY created_at, id",
    )
    .bind(city_id)
    .fetch_all(&state.pool)
    .await?;
    Ok(rows.iter().map(|r| order_of(r)).collect())
}

async fn count_delivering(state: &Arc<AppState>, city_id: i64) -> Result<i64, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM trade_order WHERE city_id = $1 AND status = 'DELIVERING'",
    )
    .bind(city_id)
    .fetch_one(&state.pool)
    .await?)
}

async fn grant_jewel(
    state: &Arc<AppState>,
    player_id: i64,
    jewel_type: i64,
    count: i64,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO player_jewel(player_id, jewel_type, count) VALUES($1, $2, $3) \
         ON CONFLICT (player_id, jewel_type) DO UPDATE SET count = player_jewel.count + EXCLUDED.count",
    )
    .bind(player_id)
    .bind(jewel_type as i16)
    .bind(count as i32)
    .execute(&state.pool)
    .await?;
    Ok(())
}

async fn write_resources(state: &Arc<AppState>, city_id: i64, res: &Res) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE city SET food = $2, stone = $3, oil = $4, rare = $5, gold = $6 WHERE id = $1",
    )
    .bind(city_id)
    .bind(res.food)
    .bind(res.stone)
    .bind(res.oil)
    .bind(res.rare)
    .bind(res.gold)
    .execute(&state.pool)
    .await?;
    Ok(())
}
