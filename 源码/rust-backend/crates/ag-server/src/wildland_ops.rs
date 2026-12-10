//! 野地操作（12.1~12.5）：放弃 / 采集开始 / 采集停止 / 建城。
//!
//! 语义严格对齐 Java `WildlandService`（`src/main/java/com/ag/application/WildlandService.java`）：
//! - 地块必须是 `tile.status = 3` 且 `owner_city_id` 属于该玩家城市（否则 3004 TILE_OCCUPIED）；
//! - 驻军 = 同一城市在该地块的 `status = 'ARRIVED'` 远征（当前版本没有独立驻军表）；
//! - 采集产量公式与 `wildland.rs::settle_collect` 完全同源：
//!   `floor(0.01 * hours * W * L * (1+Lg*0.02) * R * 0.3)`，hours 上限 8h；
//! - 采集资源留在驻军携带池（`carrying.loot`），不直接入城（Java 口径）；
//! - 建城需要驻军自带粮食/矿产/石油/稀土/黄金各 5000（含黄金），剩余资源随新城带入。

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{json, Map, Value};
use sqlx::Row;

use crate::auth::Player;
use crate::config;
use crate::db::{self, CityRow};
use crate::error::{self, ApiError};
use crate::AppState;

/// Java `ErrorCode.TILE_OCCUPIED`：目标地块状态不满足。
const TILE_OCCUPIED: i32 = 3004;
/// 采集时长上限（8h），与 Java `COLLECT_CAP_SEC` 一致。
const COLLECT_CAP_SEC: i64 = 8 * 3600;
/// 采集产量系数，与 Java `COLLECT_SCALE` 一致。
const COLLECT_SCALE: f64 = 0.3;
/// 珠宝逐次判定：每满 8h 一次，20% 命中，最多 3 次。
const JEWEL_ROLL_HOURS: i64 = 8;
const JEWEL_ROLL_CHANCE: f64 = 0.20;
/// 官职（rank_code=1..18）对应的可拥有城市名额，与 Java `RankService.CITY_SLOTS` 一致。
const CITY_SLOTS: [i64; 18] = [1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10];

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/wildlands/{tileId}/abandon", post(abandon))
        .route("/api/wildlands/{tileId}/collect/start", post(collect_start))
        .route("/api/wildlands/{tileId}/collect/stop", post(collect_stop))
        .route("/api/wildlands/{tileId}/found-city", post(found_city))
}

// ---------------------------------------------------------------- 数据读取

struct Tile {
    id: i64,
    x: i64,
    y: i64,
    terrain: i64,
    level: i64,
    status: i64,
    owner_city_id: Option<i64>,
}

struct Exp {
    id: i64,
    city_id: i64,
    to_tile_id: i64,
    composition: String,
    carrying: String,
    status: String,
}

struct Officer {
    id: i64,
    name: String,
    logi: i64,
}

async fn load_tile(state: &Arc<AppState>, tile_id: i64) -> Result<Option<Tile>, ApiError> {
    let row = sqlx::query(
        "SELECT id::bigint AS id, x::bigint AS x, y::bigint AS y, terrain::bigint AS terrain, \
         level::bigint AS level, status::bigint AS status, owner_city_id \
         FROM tile WHERE id = $1",
    )
    .bind(tile_id)
    .fetch_optional(&state.pool)
    .await?;
    Ok(row.map(|r| Tile {
        id: r.get("id"),
        x: r.get("x"),
        y: r.get("y"),
        terrain: r.get("terrain"),
        level: r.get("level"),
        status: r.get("status"),
        owner_city_id: r.get("owner_city_id"),
    }))
}

/// `requireOwned`：地块已占领且归属该玩家城市；城市缺失/不属于该玩家 → FORBIDDEN。
async fn require_owned(
    state: &Arc<AppState>,
    player_id: i64,
    tile_id: i64,
) -> Result<(Tile, CityRow), ApiError> {
    let tile = load_tile(state, tile_id).await?.ok_or_else(|| {
        ApiError::new(TILE_OCCUPIED, "目标地块状态不满足: 该地块不是你的已占领野地")
    })?;
    if tile.status != 3 || tile.owner_city_id.is_none() {
        return Err(ApiError::new(
            TILE_OCCUPIED,
            "目标地块状态不满足: 该地块不是你的已占领野地",
        ));
    }
    let owner_city_id = tile.owner_city_id.unwrap_or(0);
    let city = db::find_city(&state.pool, owner_city_id).await?;
    let Some(city) = city else {
        return Err(ApiError::forbidden());
    };
    if city.player_id != player_id {
        return Err(ApiError::forbidden());
    }
    Ok((tile, city))
}

/// 该城市在该地块的 ARRIVED 驻军（Java `ExpeditionMapper.findArrivedAt`）。
async fn arrived_at(
    state: &Arc<AppState>,
    city_id: i64,
    tile_id: i64,
) -> Result<Vec<Exp>, ApiError> {
    let rows = sqlx::query(
        "SELECT id::bigint AS id, city_id::bigint AS city_id, to_tile_id::bigint AS to_tile_id, \
         COALESCE(composition_snapshot::text, '{}') AS composition, \
         COALESCE(carrying::text, '{}') AS carrying, status \
         FROM expedition WHERE city_id = $1 AND to_tile_id = $2 AND status = 'ARRIVED' ORDER BY id",
    )
    .bind(city_id)
    .bind(tile_id)
    .fetch_all(&state.pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| Exp {
            id: r.get("id"),
            city_id: r.get("city_id"),
            to_tile_id: r.get("to_tile_id"),
            composition: r.get("composition"),
            carrying: r.get("carrying"),
            status: r.get("status"),
        })
        .collect())
}

async fn load_officer(state: &Arc<AppState>, id: i64) -> Result<Option<Officer>, ApiError> {
    let row = sqlx::query(
        "SELECT id::bigint AS id, name, COALESCE(nickname, '') AS nickname, \
         COALESCE(logi, 0)::bigint AS logi FROM officer WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?;
    Ok(row.map(|r| {
        let name: String = r.get("name");
        let nickname: String = r.get("nickname");
        let display = if nickname.trim().is_empty() { name } else { nickname };
        Officer { id: r.get("id"), name: display, logi: r.get("logi") }
    }))
}

async fn update_carrying(
    state: &Arc<AppState>,
    expedition_id: i64,
    carrying: &Map<String, Value>,
) -> Result<(), ApiError> {
    let text = Value::Object(carrying.clone()).to_string();
    sqlx::query("UPDATE expedition SET carrying = $2::jsonb WHERE id = $1")
        .bind(expedition_id)
        .bind(text)
        .execute(&state.pool)
        .await?;
    Ok(())
}

// ---------------------------------------------------------------- 编成解析

fn parse_obj(text: &str) -> Map<String, Value> {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(m)) => m,
        _ => Map::new(),
    }
}

/// 编成里的幸存部队（`attacker.units`，只保留 count > 0）。
fn units(composition: &str) -> Vec<(i64, i64)> {
    let root = parse_obj(composition);
    let Some(arr) = root.get("attacker").and_then(|a| a.get("units")).and_then(|u| u.as_array())
    else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|u| {
            let ty = u.get("troopType").and_then(Value::as_i64).unwrap_or(0);
            let count = u.get("count").and_then(Value::as_i64).unwrap_or(0);
            if count > 0 {
                Some((ty, count))
            } else {
                None
            }
        })
        .collect()
}

/// 驻军总负重 W（采集公式里只作为产量乘数）。
fn total_load(cfg: &config::Config, composition: &str) -> i64 {
    units(composition)
        .iter()
        .map(|(ty, count)| cfg.troop(*ty)["load"].as_i64().unwrap_or(0) * *count)
        .sum()
}

/// 驻扎军官：优先 `attackerOfficerId`；Rust 版出征快照未写该字段时回退 `attacker.officer.id`。
fn stationed_officer_id(composition: &str) -> Option<i64> {
    let root = parse_obj(composition);
    let direct = root.get("attackerOfficerId").and_then(Value::as_i64).unwrap_or(0);
    if direct > 0 {
        return Some(direct);
    }
    let nested = root
        .get("attacker")
        .and_then(|a| a.get("officer"))
        .and_then(|o| o.get("id"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if nested > 0 {
        Some(nested)
    } else {
        None
    }
}

fn has_collect(exp: &Exp) -> bool {
    parse_obj(&exp.carrying)
        .get("collect")
        .map(Value::is_object)
        .unwrap_or(false)
}

fn resources_of(carrying: &Map<String, Value>) -> Map<String, Value> {
    let loot = carrying.get("loot");
    let mut out = Map::new();
    for key in ["food", "stone", "oil", "rare", "gold"] {
        let v = loot.and_then(|l| l.get(key)).and_then(Value::as_i64).unwrap_or(0);
        out.insert(key.to_string(), json!(v));
    }
    out
}

fn collect_dto(collect: &Value, now_ms: i64, known_load: i64) -> Value {
    let start_at = collect.get("startAt").and_then(Value::as_i64).unwrap_or(0);
    let elapsed = if start_at <= 0 { 0 } else { ((now_ms - start_at).max(0)) / 1000 };
    let mut w = collect.get("W").and_then(Value::as_i64).unwrap_or(0).max(0);
    if w <= 100_000 && known_load > w {
        w = known_load;
    }
    let l = collect.get("L").and_then(Value::as_i64).unwrap_or(1);
    let n = collect.get("N").and_then(Value::as_i64).unwrap_or(1);
    let r = collect.get("R").and_then(Value::as_f64).unwrap_or(0.0);
    let lg = collect.get("Lg").and_then(Value::as_f64).unwrap_or(0.0);
    let projected_total =
        (0.01 * 8.0 * w as f64 * l as f64 * (1.0 + lg * 0.02) * r * COLLECT_SCALE).floor() as i64;
    json!({
        "startAt": start_at,
        "elapsedSec": elapsed,
        "credited": collect.get("credited").and_then(Value::as_i64).unwrap_or(0),
        "W": w,
        "L": l,
        "N": n,
        "R": r,
        "Lg": lg,
        "keys": collect.get("keys").cloned().unwrap_or_else(|| json!([])),
        "projectedTotal": projected_total,
        "projectedPer": if n > 0 { projected_total / n } else { 0 },
        "officerId": collect.get("officerId").cloned().unwrap_or(Value::Null),
        "officerName": collect.get("officerName").cloned().unwrap_or(Value::Null),
        "capped": elapsed >= COLLECT_CAP_SEC,
    })
}

// ---------------------------------------------------------------- 采集结算

/// 把采集进度结算到当前时刻（Java `settleCollect`）；返回带 `collect` 的携带物，无可结算则 None。
fn settle_collect(state: &AppState, exp: &Exp, now_ms: i64) -> Option<Map<String, Value>> {
    let mut root = parse_obj(&exp.carrying);
    let collect = match root.get("collect") {
        Some(v) if v.is_object() => v.clone(),
        _ => return None,
    };
    let start_at = collect.get("startAt").and_then(Value::as_i64).unwrap_or(0);
    if start_at <= 0 {
        return None;
    }
    let keys: Vec<String> = collect
        .get("keys")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    if keys.is_empty() {
        return Some(root);
    }

    let actual_w = total_load(&state.cfg, &exp.composition);
    let mut w = collect.get("W").and_then(Value::as_i64).unwrap_or(0).max(0);
    let corrected = w <= 100_000 && actual_w > w;
    if corrected {
        w = actual_w;
        if let Some(Value::Object(c)) = root.get_mut("collect") {
            c.insert("W".to_string(), json!(w));
        }
    }

    let l = collect.get("L").and_then(Value::as_i64).unwrap_or(1);
    let lg = collect.get("Lg").and_then(Value::as_f64).unwrap_or(0.0);
    let r = collect.get("R").and_then(Value::as_f64).unwrap_or(0.0);
    let credited = collect.get("credited").and_then(Value::as_i64).unwrap_or(0);

    let elapsed_sec = ((now_ms - start_at).max(0)) as f64 / 1000.0;
    let hours = elapsed_sec.min(COLLECT_CAP_SEC as f64) / 3600.0;
    let total =
        (0.01 * hours * w as f64 * l as f64 * (1.0 + lg * 0.02) * r * COLLECT_SCALE).floor() as i64;
    let delta = total - credited;
    let n = keys.len() as i64;

    if delta > 0 {
        let per = delta / n;
        if per > 0 {
            let loot = root.entry("loot".to_string()).or_insert_with(|| json!({}));
            if !loot.is_object() {
                *loot = json!({});
            }
            if let Some(obj) = loot.as_object_mut() {
                for key in &keys {
                    let cur = obj.get(key).and_then(Value::as_i64).unwrap_or(0);
                    obj.insert(key.clone(), json!(cur + per));
                }
            }
            if let Some(Value::Object(c)) = root.get_mut("collect") {
                c.insert("credited".to_string(), json!(credited + per * n));
                c.insert("lastSettle".to_string(), json!(now_ms));
            }
        }
    }
    Some(root)
}

// ---------------------------------------------------------------- 珠宝判定

struct JewelRoll {
    index: i64,
    hours: i64,
    hit: bool,
    jewel: Value,
}

fn jewel_dto(def: &Value) -> Value {
    json!({
        "type": def.get("id").cloned().unwrap_or(Value::Null),
        "name": def.get("name").cloned().unwrap_or(Value::Null),
        "icon": def.get("icon").cloned().unwrap_or(Value::Null),
        "price": def.get("price").cloned().unwrap_or(Value::Null),
    })
}

/// 采集档位：平原/海洋为少量档，其余资源地形（山脉/草原/森林/沼泽/海底森林/海底油田）为大量档。
fn large_collection_tier(terrain: i64) -> bool {
    matches!(terrain, 2 | 4 | 5 | 6 | 7 | 8)
}

fn jewel_candidates(cfg: &config::Config, terrain: i64) -> Vec<Value> {
    cfg.jewels
        .iter()
        .filter(|j| {
            j.get("terrain")
                .and_then(Value::as_array)
                .map(|a| a.iter().any(|v| v.as_i64() == Some(terrain)))
                .unwrap_or(false)
        })
        .cloned()
        .collect()
}

fn pick_jewel(candidates: &[Value]) -> Value {
    if candidates.is_empty() {
        return Value::Null;
    }
    let idx = (rand::random::<f64>() * candidates.len() as f64).floor() as usize;
    candidates[idx.min(candidates.len() - 1)].clone()
}

/// 采集取消/召回时的一次性珠宝判定（Java `JewelService.grantForCollect`）。
/// 返回 `{elapsedHours, rollCount, hitCount, guaranteed, guaranteedJewel, rolls, jewels}`。
async fn grant_for_collect(
    state: &Arc<AppState>,
    player_id: i64,
    tile_id: i64,
    terrain: i64,
    start_at: i64,
    now_ms: i64,
) -> Result<Value, ApiError> {
    let mut elapsed_hours = 0i64;
    let mut roll_count = 0i64;
    let mut hit_count = 0i64;
    let mut guaranteed = false;
    let mut guaranteed_jewel = Value::Null;
    let mut rolls: Vec<JewelRoll> = Vec::new();
    // 首次命中的顺序 + 累计数量（Java 用 LinkedHashMap）。
    let mut won: Vec<(i64, Value, i64)> = Vec::new();

    // 对齐 Java：startAt<=0 直接返回默认结果（不判定、不发放、**不写审计日志**）。
    if start_at <= 0 {
        return Ok(json!({
            "elapsedHours": 0,
            "rollCount": 0,
            "hitCount": 0,
            "guaranteed": false,
            "guaranteedJewel": Value::Null,
            "rolls": [],
            "jewels": [],
        }));
    }

    if start_at > 0 {
        let t = ((now_ms - start_at).max(0)) / 1000 / 3600;
        elapsed_hours = t;
        let candidates = jewel_candidates(&state.cfg, terrain);
        if t >= JEWEL_ROLL_HOURS && !candidates.is_empty() {
            roll_count = (t / JEWEL_ROLL_HOURS).min(3);
            for i in 0..roll_count {
                let hit = rand::random::<f64>() < JEWEL_ROLL_CHANCE;
                let jewel = if hit {
                    let def = pick_jewel(&candidates);
                    let dto = jewel_dto(&def);
                    let id = def.get("id").and_then(Value::as_i64).unwrap_or(0);
                    if let Some(entry) = won.iter_mut().find(|(k, _, _)| *k == id) {
                        entry.2 += 1;
                    } else {
                        won.push((id, dto.clone(), 1));
                    }
                    hit_count += 1;
                    dto
                } else {
                    Value::Null
                };
                rolls.push(JewelRoll {
                    index: i + 1,
                    hours: (i + 1) * JEWEL_ROLL_HOURS,
                    hit,
                    jewel,
                });
            }
            if t >= 24 && hit_count == 0 {
                let def = pick_jewel(&candidates);
                let dto = jewel_dto(&def);
                let id = def.get("id").and_then(Value::as_i64).unwrap_or(0);
                if let Some(entry) = won.iter_mut().find(|(k, _, _)| *k == id) {
                    entry.2 += 1;
                } else {
                    won.push((id, dto.clone(), 1));
                }
                guaranteed = true;
                guaranteed_jewel = dto;
            }
        }
    }

    let mut jewels: Vec<Value> = Vec::new();
    for (id, dto, count) in &won {
        if *count <= 0 {
            continue;
        }
        sqlx::query(
            "INSERT INTO player_jewel(player_id, jewel_type, count) VALUES($1, $2, $3) \
             ON CONFLICT (player_id, jewel_type) DO UPDATE SET count = player_jewel.count + EXCLUDED.count",
        )
        .bind(player_id)
        .bind(*id as i16)
        .bind(*count as i32)
        .execute(&state.pool)
        .await?;
        let mut m = match dto {
            Value::Object(m) => m.clone(),
            _ => Map::new(),
        };
        m.insert("count".to_string(), json!(count));
        jewels.push(Value::Object(m));
    }

    let rolls_json: Vec<Value> = rolls
        .iter()
        .map(|r| json!({ "index": r.index, "hours": r.hours, "hit": r.hit, "jewel": r.jewel }))
        .collect();

    // 审计日志（Java `saveLog`）：一次采集结算落一行，写失败不阻断发放。
    let detail = json!({ "rolls": &rolls_json, "guaranteedJewel": &guaranteed_jewel, "jewels": &jewels });
    let start_dt = if start_at > 0 {
        chrono::DateTime::<chrono::Utc>::from_timestamp_millis(start_at)
    } else {
        None
    };
    let _ = sqlx::query(
        "INSERT INTO collect_jewel_log(player_id, tile_id, terrain, start_at, end_at, elapsed_hours, \
         roll_count, hit_count, guaranteed, detail) \
         VALUES($1, $2, $3, $4, now(), $5, $6, $7, $8, $9::jsonb)",
    )
    .bind(player_id)
    .bind(tile_id)
    .bind(terrain as i16)
    .bind(start_dt)
    .bind(elapsed_hours)
    .bind(roll_count as i16)
    .bind(hit_count as i16)
    .bind(guaranteed)
    .bind(detail.to_string())
    .execute(&state.pool)
    .await;

    Ok(json!({
        "elapsedHours": elapsed_hours,
        "rollCount": roll_count,
        "hitCount": hit_count,
        "guaranteed": guaranteed,
        "guaranteedJewel": guaranteed_jewel,
        "rolls": rolls_json,
        "jewels": jewels,
    }))
}

// ---------------------------------------------------------------- handlers

/// POST /api/wildlands/{tileId}/abandon
async fn abandon(
    State(state): State<Arc<AppState>>,
    player: Player,
    Path(tile_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let (tile, city) = require_owned(&state, player.id, tile_id).await?;

    // 仍有驻军（有部队的 ARRIVED）时拒绝放弃，避免出现无归属驻军。
    let garrisons = arrived_at(&state, city.id, tile_id).await?;
    if garrisons.iter().any(|g| !units(&g.composition).is_empty()) {
        return Err(ApiError::new(
            error::STATE_ERROR,
            "状态冲突: 该野地仍有驻军，请先在「我的野地」召回驻军后再放弃",
        ));
    }

    // 结算到放弃前，避免按新归属回溯旧产出。
    crate::calc::settle_and_load(&state, city.id).await?;

    sqlx::query(
        "UPDATE tile SET status = 1, owner_city_id = NULL, captured_at = now(), next_decay_at = NULL \
         WHERE id = $1",
    )
    .bind(tile_id)
    .execute(&state.pool)
    .await?;

    Ok(error::ok(json!({ "tileId": tile.id, "released": true })))
}

/// POST /api/wildlands/{tileId}/collect/start
/// body: `{ expeditionId?: number, officerId?: number }`
async fn collect_start(
    State(state): State<Arc<AppState>>,
    player: Player,
    Path(tile_id): Path<i64>,
    body: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    let body = json_body(&body);
    let (tile, city) = require_owned(&state, player.id, tile_id).await?;
    let spec_expedition = opt_i64(&body["expeditionId"]);
    let spec_officer = opt_i64(&body["officerId"]);

    let garrisons = arrived_at(&state, city.id, tile_id).await?;
    let mut target: Option<Exp> = None;
    for g in garrisons {
        if units(&g.composition).is_empty() {
            continue;
        }
        if has_collect(&g) {
            return Err(ApiError::new(
                error::STATE_ERROR,
                "状态冲突: 该野地已经在采集中，请先停止当前采集",
            ));
        }
        if target.is_none() || spec_expedition == Some(g.id) {
            target = Some(g);
        }
    }
    let Some(target) = target else {
        return Err(ApiError::new(
            error::STATE_ERROR,
            "状态冲突: 该野地没有可采集的驻军，请先派遣部队",
        ));
    };
    if let Some(want) = spec_expedition {
        if target.id != want {
            return Err(ApiError::param("指定的驻军不在该野地"));
        }
    }

    // 采集负责军官必须来自该驻军的驻扎军官；有驻扎军官时必须指定，不能远程空降。
    let stationed = stationed_officer_id(&target.composition);
    match (stationed, spec_officer) {
        (Some(_), None) => {
            return Err(ApiError::param("该驻军有驻扎军官，请勾选该军官后再开始采集"))
        }
        (None, Some(_)) => {
            return Err(ApiError::param("该驻军没有驻扎军官，不能从参谋部远程指定采集军官"))
        }
        (Some(s), Some(o)) if s != o => {
            return Err(ApiError::param("采集军官必须是该驻军的驻扎军官"))
        }
        _ => {}
    }
    let collect_officer = match spec_officer {
        Some(oid) => match load_officer(&state, oid).await? {
            Some(o) => Some(o),
            None => return Err(ApiError::param("采集军官不存在")),
        },
        None => None,
    };

    let bonus = config::wildland_bonus(tile.terrain, tile.level);
    let mut keys: Vec<&str> = Vec::new();
    if bonus[0] > 0.0 {
        keys.push("food");
    }
    if bonus[1] > 0.0 {
        keys.push("stone");
    }
    if bonus[2] > 0.0 {
        keys.push("oil");
    }
    if bonus[3] > 0.0 {
        keys.push("rare");
    }
    if keys.is_empty() {
        return Err(ApiError::new(
            error::STATE_ERROR,
            "状态冲突: 该地形没有可采集的资源",
        ));
    }
    let w = total_load(&state.cfg, &target.composition);
    if w <= 0 {
        return Err(ApiError::new(
            error::STATE_ERROR,
            "状态冲突: 驻军没有可计算采集产量的负重",
        ));
    }

    // 档位随机：平原/海洋=少量 0.10~0.35；其余资源地形=大量 0.80~0.90（不能跨档）。
    let r = if large_collection_tier(tile.terrain) {
        0.80 + rand::random::<f64>() * 0.10
    } else {
        0.10 + rand::random::<f64>() * 0.25
    };
    let now = chrono::Utc::now().timestamp_millis();

    let mut collect = Map::new();
    collect.insert("startAt".to_string(), json!(now));
    collect.insert("lastSettle".to_string(), json!(now));
    collect.insert("credited".to_string(), json!(0));
    collect.insert("W".to_string(), json!(w));
    collect.insert("L".to_string(), json!(tile.level));
    collect.insert(
        "Lg".to_string(),
        json!(collect_officer.as_ref().map(|o| o.logi).unwrap_or(0)),
    );
    match &collect_officer {
        Some(o) => {
            collect.insert("officerId".to_string(), json!(o.id));
            collect.insert("officerName".to_string(), json!(o.name));
        }
        None => {
            collect.insert("officerId".to_string(), Value::Null);
            collect.insert("officerName".to_string(), Value::Null);
        }
    }
    collect.insert("N".to_string(), json!(keys.len()));
    collect.insert("R".to_string(), json!(r));
    collect.insert(
        "keys".to_string(),
        Value::Array(keys.iter().map(|k| json!(k)).collect()),
    );
    let collect_value = Value::Object(collect);

    let mut root = parse_obj(&target.carrying);
    root.insert("collect".to_string(), collect_value.clone());
    if !root.get("loot").map(Value::is_object).unwrap_or(false) {
        root.insert("loot".to_string(), json!({}));
    }
    update_carrying(&state, target.id, &root).await?;

    Ok(error::ok(json!({
        "tileId": tile_id,
        "expeditionId": target.id,
        "collecting": true,
        "collect": collect_dto(&collect_value, now, w),
    })))
}

/// POST /api/wildlands/{tileId}/collect/stop
/// body: `{ expeditionId?: number }`
async fn collect_stop(
    State(state): State<Arc<AppState>>,
    player: Player,
    Path(tile_id): Path<i64>,
    body: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    let body = json_body(&body);
    let (tile, city) = require_owned(&state, player.id, tile_id).await?;
    let spec_expedition = opt_i64(&body["expeditionId"]);

    let garrisons = arrived_at(&state, city.id, tile_id).await?;
    let target = garrisons
        .into_iter()
        .find(|g| has_collect(g) && spec_expedition.map_or(true, |id| g.id == id));
    let Some(target) = target else {
        return Err(ApiError::new(
            error::STATE_ERROR,
            "状态冲突: 该野地当前没有采集任务",
        ));
    };

    let now = chrono::Utc::now().timestamp_millis();
    let carry_before = parse_obj(&target.carrying);
    let start_at = carry_before
        .get("collect")
        .and_then(|c| c.get("startAt"))
        .and_then(Value::as_i64)
        .unwrap_or(0);

    let settled = settle_collect(&state, &target, now);
    let jewel =
        grant_for_collect(&state, city.player_id, tile_id, tile.terrain, start_at, now).await?;

    let resources = match &settled {
        Some(root) => {
            let mut root = root.clone();
            root.remove("collect");
            update_carrying(&state, target.id, &root).await?;
            resources_of(&root)
        }
        None => resources_of(&carry_before),
    };

    Ok(error::ok(json!({
        "tileId": tile_id,
        "expeditionId": target.id,
        "collecting": false,
        "resources": resources,
        "jewels": jewel["jewels"].clone(),
        "jewelElapsedHours": jewel["elapsedHours"].clone(),
        "jewelRollCount": jewel["rollCount"].clone(),
        "jewelHitCount": jewel["hitCount"].clone(),
        "jewelRolls": jewel["rolls"].clone(),
        "jewelGuaranteed": jewel["guaranteed"].clone(),
        "jewelGuaranteedJewel": jewel["guaranteedJewel"].clone(),
    })))
}

/// POST /api/wildlands/{tileId}/found-city
/// body: `{ name?: string, troopAbbr?: string }`
async fn found_city(
    State(state): State<Arc<AppState>>,
    player: Player,
    Path(tile_id): Path<i64>,
    body: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    let body = json_body(&body);
    let (tile, city) = require_owned(&state, player.id, tile_id).await?;
    if tile.terrain != 1 {
        return Err(ApiError::param("只有平原可以建城，其他地形只能采集"));
    }

    let rank_code: i64 = sqlx::query_scalar(
        "SELECT COALESCE(rank_code, 1)::bigint FROM player WHERE id = $1",
    )
    .bind(player.id)
    .fetch_optional(&state.pool)
    .await?
    .unwrap_or(1);
    let slots = CITY_SLOTS[(rank_code.clamp(1, CITY_SLOTS.len() as i64) - 1) as usize];
    let city_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM city WHERE player_id = $1")
            .bind(player.id)
            .fetch_one(&state.pool)
            .await?;
    if city_count >= slots {
        return Err(ApiError::new(
            error::STATE_ERROR,
            format!("状态冲突: 城市名额已满（{city_count}/{slots}），请先晋升官职解锁名额"),
        ));
    }

    let garrisons = arrived_at(&state, city.id, tile_id).await?;
    let mut target: Option<Exp> = None;
    let mut carried: Option<Map<String, Value>> = None;
    for g in garrisons {
        if has_collect(&g) {
            continue;
        }
        let res = resources_of(&parse_obj(&g.carrying));
        let enough = ["food", "stone", "oil", "rare", "gold"]
            .iter()
            .all(|k| res.get(*k).and_then(Value::as_i64).unwrap_or(0) >= 5_000);
        if enough {
            target = Some(g);
            carried = Some(res);
            break;
        }
    }
    let (Some(target), Some(carried)) = (target, carried) else {
        return Err(ApiError::new(
            error::RESOURCE_SHORTAGE,
            "资源不足: 建城需要驻军携带粮食、矿产、石油、稀土、黄金各 5,000；请先派遣卡车并携带资源",
        ));
    };

    let mut left = Map::new();
    for key in ["food", "stone", "oil", "rare", "gold"] {
        let have = carried.get(key).and_then(Value::as_i64).unwrap_or(0);
        left.insert(key.to_string(), json!((have - 5_000).max(0)));
    }

    // 先把扣除建城成本后的剩余资源写回驻军携带物。
    let mut root = parse_obj(&target.carrying);
    if !root.get("loot").map(Value::is_object).unwrap_or(false) {
        root.insert("loot".to_string(), json!({}));
    }
    if let Some(loot) = root.get_mut("loot").and_then(Value::as_object_mut) {
        for (k, v) in &left {
            loot.insert(k.clone(), v.clone());
        }
    }
    update_carrying(&state, target.id, &root).await?;

    let name_in = body["name"].as_str().map(str::trim).unwrap_or("");
    let city_name = if name_in.is_empty() {
        format!("新城{}.{}", tile.x, tile.y)
    } else {
        name_in.to_string()
    };
    let abbr_in = body["troopAbbr"].as_str().map(str::trim).unwrap_or("");
    let abbr = if abbr_in.is_empty() { "新" } else { abbr_in };

    let now = chrono::Utc::now();
    let food = left.get("food").and_then(Value::as_i64).unwrap_or(0);
    let stone = left.get("stone").and_then(Value::as_i64).unwrap_or(0);
    let oil = left.get("oil").and_then(Value::as_i64).unwrap_or(0);
    let rare = left.get("rare").and_then(Value::as_i64).unwrap_or(0);
    let gold = left.get("gold").and_then(Value::as_i64).unwrap_or(0);

    let row = sqlx::query(
        "INSERT INTO city(player_id, name, troop_abbr, tile_id, townhall_level, tax_rate, \
         food, stone, oil, rare, gold, population, working_pop, idle_pop, last_calc_time, current_flag) \
         VALUES($1, $2, $3, $4, 1, 5, $5, $6, $7, $8, $9, 100, 0, 100, $10, false) \
         RETURNING id::bigint AS id, name",
    )
    .bind(player.id)
    .bind(&city_name)
    .bind(abbr)
    .bind(tile_id)
    .bind(food)
    .bind(stone)
    .bind(oil)
    .bind(rare)
    .bind(gold)
    .bind(now)
    .fetch_optional(&state.pool)
    .await?;
    let Some(row) = row else {
        return Err(ApiError::new(error::SYSTEM_ERROR, "系统错误: 新城创建失败"));
    };
    let created_id: i64 = row.get("id");
    let created_name: String = row.get("name");

    // 驻军部队随建城转入新城。
    let troops = survivors(&target);
    for (ty, count) in &troops {
        if *count > 0 {
            sqlx::query(
                "INSERT INTO city_unit(city_id, unit_type, unit_count) VALUES($1, $2, $3) \
                 ON CONFLICT (city_id, unit_type) \
                 DO UPDATE SET unit_count = city_unit.unit_count + EXCLUDED.unit_count",
            )
            .bind(created_id)
            .bind(*ty as i16)
            .bind(*count)
            .execute(&state.pool)
            .await?;
        }
    }
    // 随驻军军官转入新城参谋部（不自动任市长）。
    if let Some(officer_id) = stationed_officer_id(&target.composition) {
        sqlx::query(
            "UPDATE officer SET city_id = $2, status = 2, is_mayor = FALSE, mayor_since = NULL \
             WHERE id = $1",
        )
        .bind(officer_id)
        .bind(created_id)
        .execute(&state.pool)
        .await?;
    }
    sqlx::query("UPDATE expedition SET status = 'DONE' WHERE id = $1")
        .bind(target.id)
        .execute(&state.pool)
        .await?;
    sqlx::query(
        "UPDATE tile SET status = 2, owner_city_id = NULL, captured_at = now(), next_decay_at = NULL \
         WHERE id = $1",
    )
    .bind(tile_id)
    .execute(&state.pool)
    .await?;

    let mut troops_json = Map::new();
    for (ty, count) in troops {
        troops_json.insert(ty.to_string(), json!(count));
    }

    Ok(error::ok(json!({
        "cityId": created_id,
        "name": created_name,
        "tileId": tile_id,
        "food": food,
        "stone": stone,
        "oil": oil,
        "rare": rare,
        "gold": gold,
        "population": 100,
        "troops": troops_json,
    })))
}

/// 建城转入新城的部队：优先 `carrying.survived`（战后真实幸存数），否则回退原始编成。
fn survivors(exp: &Exp) -> Vec<(i64, i64)> {
    let root = parse_obj(&exp.carrying);
    let mut out: Vec<(i64, i64)> = Vec::new();
    if let Some(survived) = root.get("survived").and_then(Value::as_object) {
        for (k, v) in survived {
            let Ok(ty) = k.parse::<i64>() else { continue };
            let n = v.as_i64().unwrap_or(0);
            if n > 0 {
                if let Some(entry) = out.iter_mut().find(|(t, _)| *t == ty) {
                    entry.1 += n;
                } else {
                    out.push((ty, n));
                }
            }
        }
    }
    if !out.is_empty() {
        return out;
    }
    units(&exp.composition)
}

/// Java 控制器里 `Long` 解析语义：数字或数字字符串，非法即 None。
/// Java 这三个接口用 `@RequestBody(required = false)`：无 body、无 Content-Type 都必须可用。
fn json_body(raw: &[u8]) -> Value {
    if raw.is_empty() {
        return Value::Null;
    }
    serde_json::from_slice(raw).unwrap_or(Value::Null)
}

fn opt_i64(v: &Value) -> Option<i64> {
    if v.is_null() {
        return None;
    }
    v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
}
