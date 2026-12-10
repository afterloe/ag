//! 道具系统：背包、队列面板、使用道具。
//!
//! 逐行对齐 Java `ItemController` / `ItemService` / `ItemMapper`：
//! - 道具定义来自 `config/items.json`（id/category/name/icon/desc）；
//! - `use` 先校验持有数量与定义，再结算城市（`calc::settle_and_load`）并校验城市归属；
//! - 宝箱 8~20、人口令 23、迁城令 24/25、施工队扩编 26、加速券 27~32、完工令 33、换族令 34 全量移植；
//! - 队列面板按结束时间升序，字段 `targetType/targetId/label/finishAt/remainingSec`。

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Duration, Utc};
use rand::Rng;
use serde_json::{json, Map, Value};
use sqlx::Row;

use crate::auth::Player;
use crate::calc;
use crate::db;
use crate::error::{self, ApiError};
use crate::AppState;

const POPULATION_TOKEN: i64 = 23;
const RANDOM_RELOCATE: i64 = 24;
const ADVANCED_RELOCATE: i64 = 25;
const BUILDER_BOOST: i64 = 26;
const SPEED_30: i64 = 27;
const SPEED_10_MIN: i64 = 28;
const INSTANT_FINISH: i64 = 29;
const SPEED_1_HOUR: i64 = 30;
const SPEED_3_HOUR: i64 = 31;
const SPEED_5_HOUR: i64 = 32;
const COMPLETE_BUILDINGS: i64 = 33;
const RACE_CHANGE: i64 = 34;

const BUILDER_BOOST_HOURS: i64 = 72;
const BUILDER_BOOST_TOTAL: i64 = 10;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/items", get(list_items))
        .route("/api/items/queues", get(list_queues))
        .route("/api/items/use", post(use_item))
}

// ---------------------------------------------------------------- handlers

async fn list_items(
    State(state): State<Arc<AppState>>,
    player: Player,
) -> Result<Json<Value>, ApiError> {
    let rows = sqlx::query(
        "SELECT item_type::bigint AS item_type, count::bigint AS count \
         FROM player_item WHERE player_id = $1 AND count > 0 ORDER BY item_type",
    )
    .bind(player.id)
    .fetch_all(&state.pool)
    .await?;

    let mut out: Vec<Value> = Vec::new();
    for r in &rows {
        let item_type: i64 = r.get("item_type");
        let Some(def) = state
            .cfg
            .items
            .iter()
            .find(|i| i["id"].as_i64() == Some(item_type))
        else {
            continue;
        };
        out.push(json!({
            "type": item_type,
            "category": def["category"],
            "name": def["name"],
            "icon": def["icon"],
            "desc": def["desc"],
            "count": r.get::<i64, _>("count"),
        }));
    }
    Ok(error::ok(Value::Array(out)))
}

async fn list_queues(
    State(state): State<Arc<AppState>>,
    player: Player,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let city_id = q
        .get("cityId")
        .and_then(|s| s.parse::<i64>().ok())
        .ok_or_else(|| ApiError::new(error::PARAM_ERROR, "参数错误: 缺少 cityId"))?;
    Ok(error::ok(queues_impl(&state, player.id, city_id).await?))
}

async fn use_item(
    State(state): State<Arc<AppState>>,
    player: Player,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    Ok(error::ok(use_impl(&state, player.id, &body).await?))
}

// ---------------------------------------------------------------- 队列面板

/// 当前城所有可加速队列（对齐 `ItemService.queues`，不触发资源结算）。
async fn queues_impl(
    state: &Arc<AppState>,
    player_id: i64,
    city_id: i64,
) -> Result<Value, ApiError> {
    let Some(city) = db::find_city(&state.pool, city_id).await? else {
        return Err(ApiError::new(
            error::FORBIDDEN,
            "无权限: 城市不属于当前玩家",
        ));
    };
    if city.player_id != player_id {
        return Err(ApiError::new(
            error::FORBIDDEN,
            "无权限: 城市不属于当前玩家",
        ));
    }

    let now = Utc::now();
    let mut list: Vec<(DateTime<Utc>, Value)> = Vec::new();

    // 建筑升级
    let rows = sqlx::query(
        "SELECT id, building_type::bigint AS building_type, upgrading_to::bigint AS upgrading_to, finish_at \
         FROM building WHERE city_id = $1 AND upgrading_to IS NOT NULL AND finish_at IS NOT NULL",
    )
    .bind(city_id)
    .fetch_all(&state.pool)
    .await?;
    for r in &rows {
        let finish: DateTime<Utc> = r.get("finish_at");
        let building_type: i64 = r.get("building_type");
        let target: i64 = r.get("upgrading_to");
        list.push((
            finish,
            queue_json(
                "building",
                r.get::<i64, _>("id"),
                format!("建筑 · {} 升级至 Lv{target}", building_name(state, building_type)),
                finish,
                now,
            ),
        ));
    }

    // 市政中心升级
    if let (Some(target), Some(finish)) = (city.townhall_upgrading_to, city.townhall_finish_at) {
        list.push((
            finish,
            queue_json(
                "townhall",
                city.id,
                format!("市政中心 升级至 Lv{target}"),
                finish,
                now,
            ),
        ));
    }

    // 征兵队列
    let rows = sqlx::query(
        "SELECT id, unit_type::bigint AS unit_type, unit_count::bigint AS unit_count, finish_at \
         FROM unit_order WHERE city_id = $1 AND status = 1 AND finish_at IS NOT NULL",
    )
    .bind(city_id)
    .fetch_all(&state.pool)
    .await?;
    for r in &rows {
        let finish: DateTime<Utc> = r.get("finish_at");
        let unit_type: i64 = r.get("unit_type");
        let count: i64 = r.get("unit_count");
        list.push((
            finish,
            queue_json(
                "production",
                r.get::<i64, _>("id"),
                format!("征兵 · {} ×{count}", troop_name(state, unit_type)),
                finish,
                now,
            ),
        ));
    }

    // 科技研究
    let rows = sqlx::query(
        "SELECT id, tech_id::bigint AS tech_id, target_level::bigint AS target_level, finish_at \
         FROM tech_project WHERE city_id = $1 AND status = 1 AND finish_at IS NOT NULL",
    )
    .bind(city_id)
    .fetch_all(&state.pool)
    .await?;
    for r in &rows {
        let finish: DateTime<Utc> = r.get("finish_at");
        let tech_id: i64 = r.get("tech_id");
        let target: i64 = r.get("target_level");
        list.push((
            finish,
            queue_json(
                "tech",
                r.get::<i64, _>("id"),
                format!("科技 · {} 升 {target} 级", tech_name(state, tech_id)),
                finish,
                now,
            ),
        ));
    }

    // 城防建设
    let rows = sqlx::query(
        "SELECT id, weapon::bigint AS weapon, count::bigint AS count, finish_at \
         FROM defense_order WHERE city_id = $1 AND status = 1 AND finish_at IS NOT NULL",
    )
    .bind(city_id)
    .fetch_all(&state.pool)
    .await?;
    for r in &rows {
        let finish: DateTime<Utc> = r.get("finish_at");
        let weapon: i64 = r.get("weapon");
        let count: i64 = r.get("count");
        list.push((
            finish,
            queue_json(
                "defense",
                r.get::<i64, _>("id"),
                format!("城防 · {} ×{count}", defense_name(state, weapon)),
                finish,
                now,
            ),
        ));
    }

    // 出征行军（去程 / 返程）
    let rows = sqlx::query(
        "SELECT id, type::bigint AS etype, status::text AS status, arrive_at, return_at \
         FROM expedition WHERE city_id = $1 \
         AND status IN ('MOVING','FIGHTING','RETURNING','RETREATING','ARRIVED') ORDER BY id DESC",
    )
    .bind(city_id)
    .fetch_all(&state.pool)
    .await?;
    for r in &rows {
        let status: String = r.get("status");
        let etype: i64 = r.get("etype");
        let id: i64 = r.get("id");
        if status == "MOVING" {
            if let Some(finish) = r.get::<Option<DateTime<Utc>>, _>("arrive_at") {
                list.push((
                    finish,
                    queue_json(
                        "expedition",
                        id,
                        format!("出征 · {} 去程", expedition_label(etype)),
                        finish,
                        now,
                    ),
                ));
            }
        } else if status == "RETURNING" || status == "RETREATING" {
            if let Some(finish) = r.get::<Option<DateTime<Utc>>, _>("return_at") {
                list.push((
                    finish,
                    queue_json(
                        "expedition",
                        id,
                        format!("出征 · {} 返程", expedition_label(etype)),
                        finish,
                        now,
                    ),
                ));
            }
        }
    }

    list.sort_by(|a, b| a.0.cmp(&b.0));
    let out: Vec<Value> = list.into_iter().map(|(_, v)| v).collect();
    Ok(Value::Array(out))
}

fn queue_json(
    target_type: &str,
    target_id: i64,
    label: String,
    finish: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Value {
    json!({
        "targetType": target_type,
        "targetId": target_id,
        "label": label,
        "finishAt": finish.timestamp_millis(),
        "remainingSec": (finish - now).num_seconds().max(0),
    })
}

// ---------------------------------------------------------------- 使用道具

async fn use_impl(
    state: &Arc<AppState>,
    player_id: i64,
    body: &Value,
) -> Result<Value, ApiError> {
    let city_id = body.get("cityId").and_then(as_num).unwrap_or(0);
    let item_type = body.get("itemType").and_then(as_num).unwrap_or(0);

    let Some(def) = state
        .cfg
        .items
        .iter()
        .find(|i| i["id"].as_i64() == Some(item_type))
    else {
        return Err(ApiError::new(error::PARAM_ERROR, "参数错误: 道具不存在"));
    };

    let city = calc::settle_and_load(state, city_id).await?;
    if city.player_id != player_id {
        return Err(ApiError::new(
            error::FORBIDDEN,
            "无权限: 城市不属于当前玩家",
        ));
    }

    // 对齐 Java `ItemService.use` 的 @Transactional：先原子扣 1 个（并发下即为数量校验），
    // 效果失败则把道具加回去，保证「效果成功才真正消耗」。
    let remaining: i64 = match sqlx::query_scalar::<_, i64>(
        "UPDATE player_item SET count = count - 1 \
         WHERE player_id = $1 AND item_type = $2 AND count > 0 RETURNING count::bigint",
    )
    .bind(player_id)
    .bind(item_type as i16)
    .fetch_optional(&state.pool)
    .await?
    {
        Some(n) => n,
        None => return Err(ApiError::new(error::PARAM_ERROR, "参数错误: 道具数量不足")),
    };

    let effect: Result<(String, Value), ApiError> = async {
        let out = if (8..=20).contains(&item_type) {
            open_box(state, &city, item_type, body).await?
        } else if item_type == POPULATION_TOKEN {
            fill_population(state, &city).await?
        } else if item_type == RANDOM_RELOCATE {
            relocate(state, &city, true, body).await?
        } else if item_type == ADVANCED_RELOCATE {
            relocate(state, &city, false, body).await?
        } else if item_type == BUILDER_BOOST {
            builder_boost(state, player_id).await?
        } else if item_type == COMPLETE_BUILDINGS {
            complete_construction(state, &city).await?
        } else if item_type == RACE_CHANGE {
            race_change(state, player_id, body).await?
        } else if matches!(
            item_type,
            SPEED_30 | SPEED_10_MIN | INSTANT_FINISH | SPEED_1_HOUR | SPEED_3_HOUR | SPEED_5_HOUR
        ) {
            accelerate(state, &city, item_type, body).await?
        } else {
            return Err(ApiError::new(
                error::PARAM_ERROR,
                "参数错误: 该道具请在军官/阵法界面使用",
            ));
        };
        Ok(out)
    }
    .await;

    let (message, extra) = match effect {
        Ok(v) => v,
        Err(e) => {
            // 回滚扣减（Java 事务回滚的等价处理）
            let _ = sqlx::query(
                "UPDATE player_item SET count = count + 1 WHERE player_id = $1 AND item_type = $2",
            )
            .bind(player_id)
            .bind(item_type as i16)
            .execute(&state.pool)
            .await;
            return Err(e);
        }
    };
    let mut out = match extra {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    out.insert("message".to_string(), json!(message));
    out.insert("itemName".to_string(), def["name"].clone());
    out.insert("remaining".to_string(), json!(remaining));
    Ok(Value::Object(out))
}

/// 宝箱 8~20：资源包 / 黄金包 / 指定资源包 / 随机珠宝 / 指定珠宝。
async fn open_box(
    state: &Arc<AppState>,
    city: &db::CityRow,
    item_type: i64,
    body: &Value,
) -> Result<(String, Value), ApiError> {
    match item_type {
        8 | 9 | 10 => {
            let add = if item_type == 8 {
                30_000
            } else if item_type == 9 {
                80_000
            } else {
                200_000
            };
            add_resources(&state.pool, city.id, [add, add, add, add]).await?;
            Ok((format!("四类资源各 +{add}"), json!({})))
        }
        11 | 12 | 13 => {
            let add = if item_type == 11 {
                30_000
            } else if item_type == 12 {
                80_000
            } else {
                200_000
            };
            sqlx::query("UPDATE city SET gold = gold + $2 WHERE id = $1")
                .bind(city.id)
                .bind(add)
                .execute(&state.pool)
                .await?;
            Ok((format!("黄金 +{add}"), json!({})))
        }
        14 => {
            let resource = body
                .get("resourceType")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let idx = match resource {
                "food" => 0usize,
                "stone" => 1usize,
                "oil" => 2usize,
                "rare" => 3usize,
                _ => {
                    return Err(ApiError::new(
                        error::PARAM_ERROR,
                        "参数错误: 请选择粮/矿/油/稀之一",
                    ))
                }
            };
            let mut add = [0i64; 4];
            add[idx] = 50_000;
            add_resources(&state.pool, city.id, add).await?;
            Ok(("指定资源 +50000".to_string(), json!({})))
        }
        15 | 16 | 17 => {
            let count = if item_type == 15 {
                1
            } else if item_type == 16 {
                3
            } else {
                5
            };
            let jewel = rand::thread_rng().gen_range(1..=5);
            grant_jewel(&state.pool, city.player_id, jewel, count).await?;
            Ok((
                format!("{} ×{count}", jewel_name(state, jewel)),
                json!({}),
            ))
        }
        18 | 19 | 20 => {
            let jewel = arg(body, "jewelType", 0);
            if !(1..=5).contains(&jewel) {
                return Err(ApiError::new(
                    error::PARAM_ERROR,
                    "参数错误: 请选择珠宝类别（1~5）",
                ));
            }
            let count = if item_type == 18 {
                1
            } else if item_type == 19 {
                3
            } else {
                5
            };
            grant_jewel(&state.pool, city.player_id, jewel, count).await?;
            Ok((
                format!("{} ×{count}", jewel_name(state, jewel)),
                json!({}),
            ))
        }
        _ => Err(ApiError::new(error::PARAM_ERROR, "参数错误: 未知宝箱")),
    }
}

/// 人口令：把人口补到「岗位需求与人口上限的较大者」，空闲人口重算。
async fn fill_population(
    state: &Arc<AppState>,
    city: &db::CityRow,
) -> Result<(String, Value), ApiError> {
    let prod = calc::compute(state, city).await?;
    let population = prod.pop_cap.max(prod.working_pop);
    let idle = (population - prod.working_pop).max(0);
    sqlx::query("UPDATE city SET population = $2, working_pop = $3, idle_pop = $4 WHERE id = $1")
        .bind(city.id)
        .bind(population)
        .bind(prod.working_pop)
        .bind(idle)
        .execute(&state.pool)
        .await?;
    Ok((
        format!("人口已补满至 {population}，空闲 {idle}"),
        json!({"population": population, "idlePop": idle}),
    ))
}

/// 迁城令 24/25：放弃当前格，迁到随机 / 最近的无主平原（离海 4 格内不可）。
async fn relocate(
    state: &Arc<AppState>,
    city: &db::CityRow,
    random: bool,
    body: &Value,
) -> Result<(String, Value), ApiError> {
    let (x, y) = if random {
        (0i64, 0i64)
    } else {
        let x = arg(body, "x", -1);
        let y = arg(body, "y", -1);
        if x < 0 || y < 0 {
            return Err(ApiError::new(error::PARAM_ERROR, "参数错误: 请输入迁城坐标"));
        }
        (x, y)
    };

    let mut tx = state.pool.begin().await?;

    // 行锁城市：归属 + 剩余野地校验在同一事务内完成。
    let row = sqlx::query("SELECT player_id FROM city WHERE id = $1 FOR UPDATE")
        .bind(city.id)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(row) = row else {
        return Err(ApiError::new(
            error::FORBIDDEN,
            "无权限: 城市不属于当前玩家",
        ));
    };
    if row.get::<i64, _>("player_id") != city.player_id {
        return Err(ApiError::new(
            error::FORBIDDEN,
            "无权限: 城市不属于当前玩家",
        ));
    }

    let owned: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM tile WHERE status = 3 AND owner_city_id = $1")
            .bind(city.id)
            .fetch_one(&mut *tx)
            .await?;
    if owned > 0 {
        return Err(ApiError::new(
            error::STATE_ERROR,
            "状态冲突: 请先放弃当前城市的全部野地，再使用迁城道具",
        ));
    }

    let target = if random {
        sqlx::query(
            "SELECT t.id, t.x::bigint AS x, t.y::bigint AS y FROM tile t \
             WHERE t.status = 1 AND t.terrain = 1 AND NOT EXISTS ( \
                 SELECT 1 FROM tile s WHERE s.terrain IN (3, 7, 8) \
                 AND abs(s.x - t.x) <= 4 AND abs(s.y - t.y) <= 4) \
             ORDER BY random() LIMIT 1",
        )
        .fetch_optional(&mut *tx)
        .await?
    } else {
        sqlx::query(
            "SELECT id, x::bigint AS x, y::bigint AS y FROM tile \
             WHERE status = 1 AND terrain = 1 \
             ORDER BY (x - $1) * (x - $1) + (y - $2) * (y - $2), id LIMIT 1",
        )
        .bind(x)
        .bind(y)
        .fetch_optional(&mut *tx)
        .await?
    };
    let Some(target) = target else {
        return Err(ApiError::new(
            error::STATE_ERROR,
            if random {
                "状态冲突: 找不到符合离海 5 格条件的无主平原"
            } else {
                "状态冲突: 找不到可迁入的无主平原"
            },
        ));
    };
    let target_id: i64 = target.get("id");
    let tx_x: i64 = target.get("x");
    let tx_y: i64 = target.get("y");

    sqlx::query(
        "UPDATE tile SET status = 1, owner_city_id = NULL, captured_at = NULL, next_decay_at = NULL \
         WHERE id = $1",
    )
    .bind(city.tile_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE tile SET status = 2, owner_city_id = NULL, captured_at = $2, next_decay_at = NULL \
         WHERE id = $1",
    )
    .bind(target_id)
    .bind(Utc::now())
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE city SET tile_id = $2 WHERE id = $1")
        .bind(city.id)
        .bind(target_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    Ok((
        format!("城市已迁至 ({tx_x}, {tx_y})"),
        json!({"x": tx_x, "y": tx_y, "tileId": target_id}),
    ))
}

/// 施工队扩编（26）：账号级 72 小时，所有城市施工队上限 10。
async fn builder_boost(
    state: &Arc<AppState>,
    player_id: i64,
) -> Result<(String, Value), ApiError> {
    let current: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT builder_boost_until FROM player WHERE id = $1")
            .bind(player_id)
            .fetch_optional(&state.pool)
            .await?
            .flatten();
    let now = Utc::now();
    let base = match current {
        Some(c) if c > now => c,
        _ => now,
    };
    let until = base + Duration::hours(BUILDER_BOOST_HOURS);
    sqlx::query("UPDATE player SET builder_boost_until = $2 WHERE id = $1")
        .bind(player_id)
        .bind(until)
        .execute(&state.pool)
        .await?;
    Ok((
        format!(
            "所有城市施工队上限提升到 {BUILDER_BOOST_TOTAL}，持续到 {}",
            cn_time(until)
        ),
        json!({"until": until.timestamp_millis(), "total": BUILDER_BOOST_TOTAL}),
    ))
}

/// 施工队完工令（33）：市政中心 + 所有建筑立即完工，再走正常结算链路。
async fn complete_construction(
    state: &Arc<AppState>,
    city: &db::CityRow,
) -> Result<(String, Value), ApiError> {
    let now = Utc::now();
    let townhall = city.townhall_upgrading_to.is_some();
    let buildings = sqlx::query(
        "UPDATE building SET finish_at = $2 WHERE city_id = $1 AND upgrading_to IS NOT NULL",
    )
    .bind(city.id)
    .bind(now)
    .execute(&state.pool)
    .await?
    .rows_affected() as i64;
    if buildings == 0 && !townhall {
        return Err(ApiError::new(
            error::STATE_ERROR,
            "状态冲突: 当前没有正在施工的建筑或市政中心升级",
        ));
    }
    if townhall {
        sqlx::query(
            "UPDATE city SET townhall_finish_at = $2 \
             WHERE id = $1 AND townhall_upgrading_to IS NOT NULL",
        )
        .bind(city.id)
        .bind(now)
        .execute(&state.pool)
        .await?;
    }
    // 正常完工链路：写入等级、资源与人口结算。
    let done = calc::settle_and_load(state, city.id).await?;
    let mut msg = format!("施工队完工令：已完成 {buildings} 座建筑");
    if townhall {
        msg.push_str(&format!("，市政中心已升级至 Lv{}", done.townhall_level));
    }
    Ok((
        msg,
        json!({
            "buildings": buildings,
            "townhall": townhall,
            "townhallLevel": done.townhall_level,
        }),
    ))
}

/// 换族令（34）：写入/更新 `player_race`，返回 RaceService.view 同构数据。
async fn race_change(
    state: &Arc<AppState>,
    player_id: i64,
    body: &Value,
) -> Result<(String, Value), ApiError> {
    let Some(race_id) = body.get("raceId").and_then(as_num) else {
        return Err(ApiError::new(
            error::PARAM_ERROR,
            "参数错误: 请选择要更换的种族",
        ));
    };
    let Some(def) = state.cfg.race(race_id) else {
        return Err(ApiError::new(error::PARAM_ERROR, "参数错误: 未知种族"));
    };
    let change_item = state.cfg.race_change_item_id;
    if change_item <= 0 || count_of(state, player_id, change_item).await? <= 0 {
        return Err(ApiError::new(
            error::PARAM_ERROR,
            "参数错误: 换族令数量不足",
        ));
    }

    let existing: Option<i64> =
        sqlx::query_scalar("SELECT race_id::bigint FROM player_race WHERE player_id = $1")
            .bind(player_id)
            .fetch_optional(&state.pool)
            .await?;
    if existing.is_some() {
        sqlx::query(
            "UPDATE player_race SET race_id = $2, chosen_at = now(), changed_at = now() \
             WHERE player_id = $1",
        )
        .bind(player_id)
        .bind(race_id as i32)
        .execute(&state.pool)
        .await?;
    } else {
        sqlx::query(
            "INSERT INTO player_race(player_id, race_id, chosen_at, changed_at) \
             VALUES($1, $2, now(), NULL)",
        )
        .bind(player_id)
        .bind(race_id as i32)
        .execute(&state.pool)
        .await?;
    }

    let unlock = state.cfg.race_unlock_townhall;
    let eligible: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM city WHERE player_id = $1 \
         AND (townhall_level >= $2 OR townhall_upgrading_to >= $2)",
    )
    .bind(player_id)
    .bind(unlock as i16)
    .fetch_one(&state.pool)
    .await?;

    let mut races: Vec<Value> = Vec::new();
    for r in &state.cfg.races {
        races.push(json!({
            "id": r["id"],
            "key": r["key"],
            "name": r["name"],
            "color": r["color"],
            "desc": r["desc"],
            "counters": r["counters"],
            "counterName": r["counterName"],
            "branch": r["branch"],
            "branchName": r["branchName"],
            "bonusTexts": r["bonusTexts"],
            "selected": r["id"].as_i64() == Some(race_id),
        }));
    }

    let name = def["name"].as_str().unwrap_or("").to_string();
    Ok((
        format!("已改为「{name}」，进行中的队列与战斗不受影响"),
        json!({
            "races": races,
            "selectedId": race_id,
            "eligible": eligible > 0,
            // 刚改完必然已有选择，与 RaceService 一致。
            "needChoice": false,
            "changeItemId": change_item,
            "unlockTownhallLevel": unlock,
        }),
    ))
}

/// 加速券 27~32：缩短目标队列剩余时间。
async fn accelerate(
    state: &Arc<AppState>,
    city: &db::CityRow,
    item_type: i64,
    body: &Value,
) -> Result<(String, Value), ApiError> {
    // Java `String.valueOf(body.getOrDefault(...))`：缺失/null 得到 "null"，空串才是 isBlank。
    let target_type = match body.get("targetType") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => "null".to_string(),
        Some(other) => other.to_string(),
    };
    let target_id = arg(body, "targetId", -1);
    if target_id < 0 || target_type.trim().is_empty() {
        return Err(ApiError::new(
            error::PARAM_ERROR,
            "参数错误: 请选择要加速的队列",
        ));
    }

    let now = Utc::now();
    let (finish, sql): (Option<DateTime<Utc>>, &'static str) = match target_type.as_str() {
        "building" => {
            let row = sqlx::query(
                "SELECT city_id::bigint AS city_id, upgrading_to::bigint AS upgrading_to, finish_at \
                 FROM building WHERE id = $1",
            )
            .bind(target_id)
            .fetch_optional(&state.pool)
            .await?;
            match row {
                Some(r)
                    if r.get::<Option<i64>, _>("upgrading_to").is_some()
                        && r.get::<i64, _>("city_id") == city.id =>
                {
                    (
                        r.get::<Option<DateTime<Utc>>, _>("finish_at"),
                        "UPDATE building SET finish_at = $2 WHERE id = $1 AND upgrading_to IS NOT NULL",
                    )
                }
                _ => {
                    return Err(ApiError::new(
                        error::PARAM_ERROR,
                        "参数错误: 建筑升级队列不存在",
                    ))
                }
            }
        }
        "townhall" => {
            if city.townhall_upgrading_to.is_none() {
                return Err(ApiError::new(
                    error::PARAM_ERROR,
                    "参数错误: 市政中心升级队列不存在",
                ));
            }
            (
                city.townhall_finish_at,
                "UPDATE city SET townhall_finish_at = $2 \
                 WHERE id = $1 AND townhall_upgrading_to IS NOT NULL",
            )
        }
        "production" => {
            let row = sqlx::query(
                "SELECT city_id::bigint AS city_id, status::bigint AS status, finish_at \
                 FROM unit_order WHERE id = $1",
            )
            .bind(target_id)
            .fetch_optional(&state.pool)
            .await?;
            match row {
                Some(r)
                    if r.get::<i64, _>("status") == 1 && r.get::<i64, _>("city_id") == city.id =>
                {
                    (
                        r.get::<Option<DateTime<Utc>>, _>("finish_at"),
                        "UPDATE unit_order SET finish_at = $2 WHERE id = $1 AND status = 1",
                    )
                }
                _ => {
                    return Err(ApiError::new(error::PARAM_ERROR, "参数错误: 征兵队列不存在"))
                }
            }
        }
        "tech" => {
            let row = sqlx::query(
                "SELECT finish_at FROM tech_project WHERE id = $1 AND city_id = $2 AND status = 1",
            )
            .bind(target_id)
            .bind(city.id)
            .fetch_optional(&state.pool)
            .await?;
            let Some(r) = row else {
                return Err(ApiError::new(error::PARAM_ERROR, "参数错误: 科技队列不存在"));
            };
            (
                r.get::<Option<DateTime<Utc>>, _>("finish_at"),
                "UPDATE tech_project SET finish_at = $2 WHERE id = $1 AND status = 1",
            )
        }
        "defense" => {
            let row = sqlx::query(
                "SELECT city_id::bigint AS city_id, status::bigint AS status, finish_at \
                 FROM defense_order WHERE id = $1",
            )
            .bind(target_id)
            .fetch_optional(&state.pool)
            .await?;
            match row {
                Some(r)
                    if r.get::<i64, _>("status") == 1 && r.get::<i64, _>("city_id") == city.id =>
                {
                    (
                        r.get::<Option<DateTime<Utc>>, _>("finish_at"),
                        "UPDATE defense_order SET finish_at = $2 WHERE id = $1 AND status = 1",
                    )
                }
                _ => {
                    return Err(ApiError::new(error::PARAM_ERROR, "参数错误: 城防队列不存在"))
                }
            }
        }
        "expedition" => {
            let row = sqlx::query(
                "SELECT status::text AS status, arrive_at, return_at FROM expedition \
                 WHERE id = $1 AND city_id = $2 \
                 AND status IN ('MOVING','FIGHTING','RETURNING','RETREATING','ARRIVED')",
            )
            .bind(target_id)
            .bind(city.id)
            .fetch_optional(&state.pool)
            .await?;
            let Some(r) = row else {
                return Err(ApiError::new(error::PARAM_ERROR, "参数错误: 出征队列不存在"));
            };
            match r.get::<String, _>("status").as_str() {
                "MOVING" => (
                    r.get::<Option<DateTime<Utc>>, _>("arrive_at"),
                    "UPDATE expedition SET arrive_at = $2 WHERE id = $1 AND status = 'MOVING'",
                ),
                "RETURNING" | "RETREATING" => (
                    r.get::<Option<DateTime<Utc>>, _>("return_at"),
                    "UPDATE expedition SET return_at = $2 \
                     WHERE id = $1 AND status IN ('RETURNING','RETREATING')",
                ),
                _ => {
                    return Err(ApiError::new(
                        error::PARAM_ERROR,
                        "参数错误: 该出征当前不在行军队列",
                    ))
                }
            }
        }
        _ => {
            return Err(ApiError::new(error::PARAM_ERROR, "参数错误: 未知队列类型"))
        }
    };

    let Some(finish) = finish else {
        return Err(ApiError::new(
            error::PARAM_ERROR,
            "参数错误: 该队列没有可加速的完成时间",
        ));
    };

    let remaining_ms = (finish - now).num_milliseconds().max(0);
    let reduce_ms = match item_type {
        SPEED_30 => ((remaining_ms as f64) * 0.30).round() as i64,
        SPEED_10_MIN => remaining_ms.min(10 * 60 * 1000),
        SPEED_1_HOUR => remaining_ms.min(60 * 60 * 1000),
        SPEED_3_HOUR => remaining_ms.min(3 * 60 * 60 * 1000),
        SPEED_5_HOUR => remaining_ms.min(5 * 60 * 60 * 1000),
        _ => remaining_ms,
    };
    let mut new_finish = finish - Duration::milliseconds(reduce_ms);
    if new_finish < now {
        new_finish = now;
    }

    // 市政中心用 city.id 作为 $1，其余队列用 targetId。
    let bind_id = if target_type == "townhall" {
        city.id
    } else {
        target_id
    };
    let affected = sqlx::query(sql)
        .bind(bind_id)
        .bind(new_finish)
        .execute(&state.pool)
        .await?
        .rows_affected();
    if affected == 0 {
        return Err(ApiError::new(
            error::STATE_ERROR,
            "状态冲突: 队列已结束或无法加速",
        ));
    }

    let reduced_sec = (finish - new_finish).num_seconds().max(0);
    Ok((
        format!("已缩短 {reduced_sec} 秒"),
        json!({
            "finishAt": new_finish.timestamp_millis(),
            "reducedSec": reduced_sec,
        }),
    ))
}

// ---------------------------------------------------------------- 工具

fn as_num(v: &Value) -> Option<i64> {
    if let Some(i) = v.as_i64() {
        Some(i)
    } else if let Some(f) = v.as_f64() {
        Some(f as i64)
    } else {
        None
    }
}

/// 对齐 Java `intArg` / `longArg`：Number 直接取值；非空字符串尝试解析，失败用默认值。
fn arg(body: &Value, key: &str, default: i64) -> i64 {
    match body.get(key) {
        Some(v) if v.is_number() => as_num(v).unwrap_or(default),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                default
            } else {
                t.parse::<i64>().unwrap_or(default)
            }
        }
        _ => default,
    }
}

async fn count_of(
    state: &Arc<AppState>,
    player_id: i64,
    item_type: i64,
) -> Result<i64, ApiError> {
    let v: Option<i64> = sqlx::query_scalar(
        "SELECT count::bigint FROM player_item WHERE player_id = $1 AND item_type = $2",
    )
    .bind(player_id)
    .bind(item_type as i16)
    .fetch_optional(&state.pool)
    .await?;
    Ok(v.unwrap_or(0))
}

async fn add_resources(pool: &sqlx::PgPool, city_id: i64, add: [i64; 4]) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE city SET food = food + $2, stone = stone + $3, oil = oil + $4, rare = rare + $5 \
         WHERE id = $1",
    )
    .bind(city_id)
    .bind(add[0])
    .bind(add[1])
    .bind(add[2])
    .bind(add[3])
    .execute(pool)
    .await?;
    Ok(())
}

async fn grant_jewel(
    pool: &sqlx::PgPool,
    player_id: i64,
    jewel_type: i64,
    count: i64,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO player_jewel(player_id, jewel_type, count) VALUES($1, $2, $3) \
         ON CONFLICT (player_id, jewel_type) \
         DO UPDATE SET count = player_jewel.count + EXCLUDED.count",
    )
    .bind(player_id)
    .bind(jewel_type as i16)
    .bind(count as i32)
    .execute(pool)
    .await?;
    Ok(())
}

fn building_name(state: &Arc<AppState>, id: i64) -> String {
    state
        .cfg
        .buildings
        .iter()
        .find(|b| b["id"].as_i64() == Some(id))
        .and_then(|b| b["name"].as_str())
        .unwrap_or("未知建筑")
        .to_string()
}

fn tech_name(state: &Arc<AppState>, id: i64) -> String {
    state
        .cfg
        .techs
        .iter()
        .find(|t| t["id"].as_i64() == Some(id))
        .and_then(|t| t["name"].as_str())
        .unwrap_or("未知科技")
        .to_string()
}

fn troop_name(state: &Arc<AppState>, id: i64) -> String {
    state
        .cfg
        .troops
        .iter()
        .find(|t| t["id"].as_i64() == Some(id))
        .and_then(|t| t["name"].as_str())
        .unwrap_or("未知兵种")
        .to_string()
}

fn defense_name(state: &Arc<AppState>, id: i64) -> String {
    state
        .cfg
        .defenses
        .iter()
        .find(|d| d["id"].as_i64() == Some(id))
        .and_then(|d| d["name"].as_str())
        .unwrap_or("未知城防")
        .to_string()
}

fn jewel_name(state: &Arc<AppState>, id: i64) -> String {
    state
        .cfg
        .jewels
        .iter()
        .find(|j| j["id"].as_i64() == Some(id))
        .and_then(|j| j["name"].as_str())
        .unwrap_or("珠宝")
        .to_string()
}

fn expedition_label(etype: i64) -> &'static str {
    match etype {
        1 => "侦查",
        2 => "掠夺",
        3 => "征服",
        4 => "派遣",
        5 => "运输",
        6 => "采集",
        7 => "调动",
        8 => "资源运输",
        _ => "行动",
    }
}

/// Java `OffsetDateTime.toString()` 近似：固定 +08:00、微秒 6 位。
fn cn_time(t: DateTime<Utc>) -> String {
    let tz = chrono::FixedOffset::east_opt(8 * 3600).expect("+08:00");
    t.with_timezone(&tz)
        .format("%Y-%m-%dT%H:%M:%S%.6f+08:00")
        .to_string()
}
