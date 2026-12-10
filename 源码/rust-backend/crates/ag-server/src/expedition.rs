//! 出征（第 6/11 章）：预览、创建（8 种类型）、到点结算、返程结算、中途撤回、指挥部视图。
//!
//! 类型：1 侦查 / 2 掠夺 / 3 征服 / 4 派遣 / 5 运输 / 6 采集 / 7 城市调动 / 8 城际资源补给。
//! 战斗类型抵达即算即结（不模拟 Java 的 30 秒/回合实时观战），战报落库后进入返程；
//! 征服无主野地成功后部队留驻（ARRIVED），可被后续运输/采集/召回操作。

use std::collections::{BTreeMap, HashMap};

use chrono::{Duration, Utc};
use serde_json::{json, Value};

use ag_domain::{simulate_with_seed, BattleSnapshot, DefenseWeapon, Unit};

use crate::error;
use crate::error::ApiError;
use crate::{calc, db, Ctx};

const MARCH_OFFSET: f64 = 1.0 / 24.0;
const TECH_MARCH_SPEED: i64 = 9;
const TECH_MARCH_LOAD: i64 = 11;
const TECH_MARCH_CAP: i64 = 12;

const TYPE_RECON: i64 = 1;
const TYPE_RAID: i64 = 2;
const TYPE_CONQUER: i64 = 3;
const TYPE_DISPATCH: i64 = 4;
const TYPE_TRANSPORT: i64 = 5;
const TYPE_COLLECT: i64 = 6;
const TYPE_TRANSFER: i64 = 7;
const TYPE_CITY_SUPPLY: i64 = 8;

const HQ_SLOTS: [i64; 10] = [1, 1, 2, 2, 3, 4, 5, 6, 7, 8];
const HQ_UNIT_CAP: [i64; 10] = [
    2500, 4500, 7500, 12000, 18000, 25000, 35000, 55000, 80000, 120000,
];
const HQ_BUILDING_TYPE: i64 = 16;
const WALL_BUILDING_TYPE: i64 = 8;

/// 寇征服单资源上限（13 §10；黄金不走本表）
const KOU_LOOT: [i64; 10] = [
    73_400, 161_300, 273_900, 500_000, 1_200_000, 3_000_000, 8_000_000, 11_000_000,
    15_000_000, 20_000_000,
];
/// 寇掠夺 = 征服口径 ×30%，8 级及以上恒 300 万
const KOU_RAID_RATIO: f64 = 0.30;
const KOU_RAID_CAP: i64 = 3_000_000;

const RES_KEYS: [&str; 5] = ["food", "stone", "oil", "rare", "gold"];
const TERRAIN: [&str; 9] = [
    "", "平原", "山脉", "海洋", "草原", "森林", "沼泽", "海底森林", "海底油田",
];

// ---------------------------------------------------------------- 基础结构

#[derive(Debug, Clone)]
pub struct March {
    pub distance: f64,
    pub speed: f64,
    pub march_sec: i64,
    pub resident_half: bool,
    pub oil_cost: i64,
    pub load: i64,
    pub carry: i64,
    pub city_oil: i64,
    pub race_name: String,
    pub race_oil_mult: f64,
    pub race_unit_cap_mult: f64,
}

#[derive(Debug, Clone)]
pub struct TileInfo {
    pub id: i64,
    pub x: i64,
    pub y: i64,
    pub terrain: i64,
    pub level: i64,
    pub status: i64,
    pub owner_city_id: Option<i64>,
}

#[derive(Debug, Clone)]
struct Exp {
    id: i64,
    city_id: i64,
    kind: i64,
    from_tile_id: i64,
    to_tile_id: i64,
    status: String,
    snapshot: Value,
    carrying: Value,
    seed: i64,
}

#[derive(Debug, Clone)]
struct Kou {
    level: i64,
    coastal: bool,
    broken: bool,
    wall_state: f64,
    troops: Value,
    officer: Value,
    formation_id: i64,
    defense: Value,
}

pub fn terrain_name(t: i64) -> &'static str {
    TERRAIN.get(t as usize).copied().unwrap_or("未知")
}

pub fn type_name(kind: i64) -> &'static str {
    match kind {
        1 => "侦查",
        2 => "掠夺",
        3 => "征服",
        4 => "派遣",
        5 => "运输",
        6 => "采集",
        7 => "调度",
        8 => "城际运输",
        _ => "出征",
    }
}

pub async fn tile_info(state: &Ctx, tile_id: i64) -> Result<Option<TileInfo>, ApiError> {
    let row = sqlx::query(
        "SELECT id, x::bigint AS x, y::bigint AS y, terrain::bigint AS terrain, \
         level::bigint AS level, status::bigint AS status, owner_city_id \
         FROM tile WHERE id = $1",
    )
    .bind(tile_id)
    .fetch_optional(&state.pool)
    .await?;
    use sqlx::Row;
    Ok(row.map(|r| TileInfo {
        id: r.get("id"),
        x: r.get("x"),
        y: r.get("y"),
        terrain: r.get("terrain"),
        level: r.get("level"),
        status: r.get("status"),
        owner_city_id: r.get("owner_city_id"),
    }))
}

// ---------------------------------------------------------------- 行军

fn troop_speed(def: &Value) -> f64 {
    def["speed"].as_f64().unwrap_or(1.0).max(1.0)
}
fn troop_load(def: &Value) -> i64 {
    def["load"].as_i64().unwrap_or(0)
}
fn troop_oil(def: &Value) -> f64 {
    def["oilPerKm"].as_f64().unwrap_or(0.0)
}

pub async fn race_multipliers(state: &Ctx, player_id: i64) -> (String, f64, f64) {
    let Ok(Some(race_id)) = db::player_race(&state.pool, player_id).await else {
        return (String::new(), 1.0, 1.0);
    };
    let Some(race) = state.cfg.race(race_id) else {
        return (String::new(), 1.0, 1.0);
    };
    (
        race["name"].as_str().unwrap_or("").to_string(),
        race["marchOilMult"].as_f64().unwrap_or(1.0),
        race["marchUnitCapMult"].as_f64().unwrap_or(1.0),
    )
}

async fn is_own_target(state: &Ctx, city: &db::CityRow, to: &TileInfo) -> Result<bool, ApiError> {
    if to.status == 3 {
        if let Some(owner) = to.owner_city_id {
            if let Some(c) = db::find_city(&state.pool, owner).await? {
                return Ok(c.player_id == city.player_id);
            }
        }
        return Ok(false);
    }
    if to.status == 2 {
        if to.id == city.tile_id {
            return Ok(true);
        }
        let pid: Option<i64> =
            sqlx::query_scalar("SELECT player_id::bigint FROM city WHERE tile_id = $1")
                .bind(to.id)
                .fetch_optional(&state.pool)
                .await?;
        return Ok(pid == Some(city.player_id));
    }
    Ok(false)
}

/// `slowest=true`：派遣/运输/调动/补给，速度取编队最慢单位并计入带队军官后勤；
/// `false`：战斗出征，兵数加权调和平均。
pub async fn march_calc(
    state: &Ctx,
    city: &db::CityRow,
    to_tile_id: i64,
    units: &HashMap<i64, i64>,
    officer_id: Option<i64>,
    slowest: bool,
) -> Result<March, ApiError> {
    let from = tile_info(state, city.tile_id)
        .await?
        .ok_or_else(|| ApiError::param("目标地块不存在"))?;
    let to = tile_info(state, to_tile_id)
        .await?
        .ok_or_else(|| ApiError::param("目标地块不存在"))?;
    let dx = (from.x - to.x) as f64;
    let dy = (from.y - to.y) as f64;
    let distance = (dx * dx + dy * dy).sqrt();

    let mut total = 0.0f64;
    let mut sum = 0.0f64;
    let mut slow = f64::MAX;
    let mut load = 0.0f64;
    let mut oil_per_grid = 0.0f64;
    for (troop, count) in units {
        let def = state.cfg.troop(*troop);
        let c = *count as f64;
        total += c;
        sum += c / troop_speed(def);
        slow = slow.min(troop_speed(def));
        load += troop_load(def) as f64 * c;
        oil_per_grid += troop_oil(def) * c;
    }
    if total <= 0.0 {
        return Err(ApiError::param("编队为空"));
    }
    let mut speed = if slowest {
        let mut s = slow;
        if let Some(oid) = officer_id {
            let logi: Option<i64> =
                sqlx::query_scalar("SELECT logi::bigint FROM officer WHERE id = $1")
                    .bind(oid)
                    .fetch_optional(&state.pool)
                    .await?;
            if let Some(logi) = logi {
                s *= 1.0 + logi as f64 * 0.003;
            }
        }
        s
    } else {
        total / sum
    };
    speed *=
        1.0 + 0.10 * (calc::effective_level(state, city, TECH_MARCH_SPEED).await.min(10) as f64);
    load *= 1.0 + 0.10 * (calc::effective_level(state, city, TECH_MARCH_LOAD).await.min(10) as f64);
    load = load.round();

    let resident_half = is_own_target(state, city, &to).await?;
    let hours = distance / speed * MARCH_OFFSET * if resident_half { 0.5 } else { 1.0 };
    let march_sec = ((hours * 3600.0).ceil() as i64).max(1);
    let (race_name, race_oil_mult, race_unit_cap_mult) =
        race_multipliers(state, city.player_id).await;
    let oil_cost =
        (oil_per_grid * distance * 2.0 * if resident_half { 0.5 } else { 1.0 } * race_oil_mult)
            .floor() as i64;
    let load = load as i64;
    Ok(March {
        distance: (distance * 10.0).round() / 10.0,
        speed: (speed * 100.0).round() / 100.0,
        march_sec,
        resident_half,
        oil_cost,
        load,
        carry: load - oil_cost,
        city_oil: city.oil,
        race_name,
        race_oil_mult,
        race_unit_cap_mult,
    })
}

pub fn march_json(march: &March) -> Value {
    json!({
        "distance": march.distance,
        "speed": march.speed,
        "marchSec": march.march_sec,
        "residentHalf": march.resident_half,
        "oilCost": march.oil_cost,
        "load": march.load,
        "carry": march.carry,
        "cityOil": march.city_oil,
        "raceName": march.race_name,
        "raceOilMult": march.race_oil_mult,
        "raceUnitCapMult": march.race_unit_cap_mult,
    })
}

/// 返程/回城时间：不含科技与军官加成，按编队调和平均速度。
async fn march_seconds(
    state: &Ctx,
    from_tile_id: i64,
    to_tile_id: i64,
    units: &BTreeMap<i64, i64>,
) -> Result<i64, ApiError> {
    let Some(from) = tile_info(state, from_tile_id).await? else {
        return Ok(1);
    };
    let Some(to) = tile_info(state, to_tile_id).await? else {
        return Ok(1);
    };
    let dx = (from.x - to.x) as f64;
    let dy = (from.y - to.y) as f64;
    let distance = (dx * dx + dy * dy).sqrt();
    let total: f64 = units.values().map(|v| *v as f64).sum();
    if total <= 0.0 {
        return Ok(1);
    }
    let mut sum = 0.0f64;
    for (troop, count) in units {
        sum += *count as f64 / troop_speed(state.cfg.troop(*troop));
    }
    let speed = (total / sum).max(0.01);
    let hours = distance / speed * MARCH_OFFSET;
    Ok(((hours * 3600.0).ceil() as i64).max(1))
}

// ---------------------------------------------------------------- 请求解析

pub fn parse_units(body: &Value) -> Result<HashMap<i64, i64>, ApiError> {
    let units = parse_units_lenient(body);
    if units.is_empty() {
        return Err(ApiError::param("编队为空"));
    }
    Ok(units)
}

fn parse_units_lenient(body: &Value) -> HashMap<i64, i64> {
    let mut out = HashMap::new();
    let Some(obj) = body["units"].as_object() else {
        return out;
    };
    for (k, v) in obj {
        if let Ok(troop) = k.parse::<i64>() {
            let count = v.as_i64().unwrap_or(0);
            if count > 0 {
                out.insert(troop, count);
            }
        }
    }
    out
}

fn parse_cargo(body: &Value) -> BTreeMap<String, i64> {
    let mut out = BTreeMap::new();
    if let Some(obj) = body["cargo"].as_object() {
        for key in RES_KEYS {
            let v = obj.get(key).and_then(|v| v.as_i64()).unwrap_or(0).max(0);
            if v > 0 {
                out.insert(key.to_string(), v);
            }
        }
    }
    out
}

// ---------------------------------------------------------------- JSON 工具

fn units_map(v: &Value) -> BTreeMap<i64, i64> {
    let mut out = BTreeMap::new();
    if let Some(obj) = v.as_object() {
        for (k, val) in obj {
            if let Ok(t) = k.parse::<i64>() {
                let c = val.as_i64().unwrap_or(0);
                if c > 0 {
                    out.insert(t, c);
                }
            }
        }
    }
    out
}

fn units_arr(v: &Value) -> BTreeMap<i64, i64> {
    let mut out = BTreeMap::new();
    if let Some(arr) = v.as_array() {
        for u in arr {
            let t = u["troopType"].as_i64().unwrap_or(0);
            let c = u["count"].as_i64().unwrap_or(0);
            if t > 0 && c > 0 {
                out.insert(t, c);
            }
        }
    }
    out
}

fn unit(t: i64, c: i64) -> Unit {
    Unit {
        troop_type: t as i32,
        count: c,
        ..Default::default()
    }
}

fn units_to_json(m: &BTreeMap<i64, i64>) -> Value {
    let mut obj = serde_json::Map::new();
    for (t, c) in m {
        obj.insert(t.to_string(), json!(c));
    }
    Value::Object(obj)
}

fn resources_of(v: &Value) -> BTreeMap<String, i64> {
    let mut out = BTreeMap::new();
    if let Some(obj) = v.as_object() {
        for key in RES_KEYS {
            let val = obj.get(key).and_then(|v| v.as_i64()).unwrap_or(0);
            if val > 0 {
                out.insert(key.to_string(), val);
            }
        }
    }
    out
}

fn res_json(m: &BTreeMap<String, i64>) -> Value {
    let mut obj = serde_json::Map::new();
    for key in RES_KEYS {
        obj.insert(key.to_string(), json!(m.get(key).copied().unwrap_or(0)));
    }
    Value::Object(obj)
}

fn snapshot_units(snapshot: &Value) -> BTreeMap<i64, i64> {
    units_arr(&snapshot["attacker"]["units"])
}

fn load_of(state: &Ctx, units: &BTreeMap<i64, i64>) -> i64 {
    units
        .iter()
        .map(|(t, c)| troop_load(state.cfg.troop(*t)) * *c)
        .sum()
}

async fn add_units(
    pool: &sqlx::PgPool,
    city_id: i64,
    units: &BTreeMap<i64, i64>,
) -> Result<(), ApiError> {
    for (troop, count) in units {
        if *count <= 0 {
            continue;
        }
        let n = sqlx::query(
            "UPDATE city_unit SET unit_count = unit_count + $3 WHERE city_id = $1 AND unit_type = $2",
        )
        .bind(city_id)
        .bind(*troop as i16)
        .bind(*count as i32)
        .execute(pool)
        .await?
        .rows_affected();
        if n == 0 {
            sqlx::query("INSERT INTO city_unit(city_id, unit_type, unit_count) VALUES($1, $2, $3)")
                .bind(city_id)
                .bind(*troop as i16)
                .bind(*count as i32)
                .execute(pool)
                .await?;
        }
    }
    Ok(())
}

async fn credit_city(
    state: &Ctx,
    city_id: i64,
    loot: &BTreeMap<String, i64>,
) -> Result<(), ApiError> {
    if loot.is_empty() {
        return Ok(());
    }
    let base = calc::settle_and_load(state, city_id).await?;
    db::update_city_settle(
        &state.pool,
        city_id,
        base.food + loot.get("food").copied().unwrap_or(0),
        base.stone + loot.get("stone").copied().unwrap_or(0),
        base.oil + loot.get("oil").copied().unwrap_or(0),
        base.rare + loot.get("rare").copied().unwrap_or(0),
        base.gold + loot.get("gold").copied().unwrap_or(0),
        base.population,
        base.working_pop,
        base.idle_pop,
    )
    .await?;
    Ok(())
}

async fn write_carrying(pool: &sqlx::PgPool, id: i64, value: &Value) -> Result<(), ApiError> {
    sqlx::query("UPDATE expedition SET carrying = $2::jsonb WHERE id = $1")
        .bind(id)
        .bind(value.to_string())
        .execute(pool)
        .await?;
    Ok(())
}

fn carrying_survived(carrying: &Value) -> BTreeMap<i64, i64> {
    units_map(&carrying["survived"])
}

fn carrying_loot(carrying: &Value) -> BTreeMap<String, i64> {
    resources_of(&carrying["loot"])
}

async fn finish(pool: &sqlx::PgPool, id: i64) -> Result<(), ApiError> {
    sqlx::query("UPDATE expedition SET status = 'DONE' WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

async fn mark_arrived(pool: &sqlx::PgPool, id: i64) -> Result<(), ApiError> {
    sqlx::query("UPDATE expedition SET status = 'ARRIVED' WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

async fn return_home(state: &Ctx, e: &Exp, survived: &BTreeMap<i64, i64>) -> Result<(), ApiError> {
    let back = march_seconds(state, e.from_tile_id, e.to_tile_id, survived).await?;
    let at = Utc::now() + Duration::seconds(back);
    sqlx::query("UPDATE expedition SET status = 'RETURNING', return_at = $2 WHERE id = $1")
        .bind(e.id)
        .bind(at)
        .execute(&state.pool)
        .await?;
    Ok(())
}

// ---------------------------------------------------------------- 数据库读取

async fn load_exp(state: &Ctx, id: i64) -> Result<Option<Exp>, ApiError> {
    let row = sqlx::query(
        "SELECT id, city_id, type::bigint AS type, from_tile_id, to_tile_id, status, \
         composition_snapshot::text AS snapshot, carrying::text AS carrying, seed::bigint AS seed \
         FROM expedition WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?;
    use sqlx::Row;
    Ok(row.map(|r| Exp {
        id: r.get("id"),
        city_id: r.get("city_id"),
        kind: r.get("type"),
        from_tile_id: r.get("from_tile_id"),
        to_tile_id: r.get("to_tile_id"),
        status: r.get("status"),
        snapshot: serde_json::from_str(
            r.get::<Option<String>, _>("snapshot").as_deref().unwrap_or("{}"),
        )
        .unwrap_or_else(|_| json!({})),
        carrying: serde_json::from_str(
            r.get::<Option<String>, _>("carrying").as_deref().unwrap_or("{}"),
        )
        .unwrap_or_else(|_| json!({})),
        seed: r.get("seed"),
    }))
}

async fn kou_at(state: &Ctx, tile_id: i64) -> Result<Option<Kou>, ApiError> {
    let row = sqlx::query(
        "SELECT level::bigint AS level, coastal, \
         COALESCE(broken, false) AS broken, COALESCE(wall_state, 1.0)::float8 AS wall_state, \
         troops_snapshot::text AS troops, officer_snapshot::text AS officer, \
         formation_id::bigint AS formation_id, defense_snapshot::text AS defense \
         FROM kou WHERE tile_id = $1",
    )
    .bind(tile_id)
    .fetch_optional(&state.pool)
    .await?;
    use sqlx::Row;
    Ok(row.map(|r| Kou {
        level: r.get("level"),
        coastal: r.get("coastal"),
        broken: r.get("broken"),
        wall_state: r.get("wall_state"),
        troops: serde_json::from_str(
            r.get::<Option<String>, _>("troops").as_deref().unwrap_or("{}"),
        )
        .unwrap_or_else(|_| json!({})),
        officer: serde_json::from_str(
            r.get::<Option<String>, _>("officer").as_deref().unwrap_or("null"),
        )
        .unwrap_or(Value::Null),
        formation_id: r.get::<Option<i64>, _>("formation_id").unwrap_or(0),
        defense: serde_json::from_str(
            r.get::<Option<String>, _>("defense").as_deref().unwrap_or("null"),
        )
        .unwrap_or(Value::Null),
    }))
}

async fn fetch_exp_rows(
    state: &Ctx,
    sql: &str,
    binds: &[i64],
) -> Result<Vec<Exp>, ApiError> {
    let mut q = sqlx::query(sql);
    for b in binds {
        q = q.bind(*b);
    }
    let rows = q.fetch_all(&state.pool).await?;
    use sqlx::Row;
    Ok(rows
        .iter()
        .map(|r| Exp {
            id: r.get("id"),
            city_id: r.get("city_id"),
            kind: r.get("type"),
            from_tile_id: r.get("from_tile_id"),
            to_tile_id: r.get("to_tile_id"),
            status: r.get("status"),
            snapshot: serde_json::from_str(
                r.get::<Option<String>, _>("snapshot").as_deref().unwrap_or("{}"),
            )
            .unwrap_or_else(|_| json!({})),
            carrying: serde_json::from_str(
                r.get::<Option<String>, _>("carrying").as_deref().unwrap_or("{}"),
            )
            .unwrap_or_else(|_| json!({})),
            seed: r.get("seed"),
        })
        .collect())
}

async fn garrisons_at(state: &Ctx, city_id: i64, tile_id: i64) -> Result<Vec<Exp>, ApiError> {
    let rows = fetch_exp_rows(
        state,
        "SELECT id, city_id, type::bigint AS type, from_tile_id, to_tile_id, status, \
         composition_snapshot::text AS snapshot, carrying::text AS carrying, seed::bigint AS seed \
         FROM expedition WHERE city_id = $1 AND to_tile_id = $2 AND status = 'ARRIVED' ORDER BY id DESC",
        &[city_id, tile_id],
    )
    .await?;
    Ok(rows
        .into_iter()
        .filter(|e| !snapshot_units(&e.snapshot).is_empty())
        .collect())
}

async fn officer_busy(state: &Ctx, city_id: i64, officer_id: i64) -> Result<bool, ApiError> {
    let rows = sqlx::query(
        "SELECT composition_snapshot::text AS snapshot FROM expedition \
         WHERE city_id = $1 AND status IN ('MOVING','FIGHTING','ARRIVED','RETURNING','RETREATING')",
    )
    .bind(city_id)
    .fetch_all(&state.pool)
    .await?;
    use sqlx::Row;
    for r in rows {
        let snap: Value = serde_json::from_str(&r.get::<String, _>("snapshot")).unwrap_or(json!({}));
        if snap["attackerOfficerId"].as_i64() == Some(officer_id) {
            return Ok(true);
        }
    }
    Ok(false)
}

async fn load_officer(state: &Ctx, officer_id: i64) -> Result<Value, ApiError> {
    let row = sqlx::query(
        "SELECT COALESCE(NULLIF(nickname, ''), name) AS name, type::bigint AS officer_type, \
         mil::bigint AS mil, scholar::bigint AS scholar, logi::bigint AS logi, COALESCE(skills, '[]') AS skills \
         FROM officer WHERE id = $1",
    )
    .bind(officer_id)
    .fetch_optional(&state.pool)
    .await?;
    use sqlx::Row;
    let Some(r) = row else {
        return Ok(Value::Null);
    };
    let type_name = match r.get::<i64, _>("officer_type") {
        1 => "学识型",
        2 => "后勤型",
        _ => "军事型",
    };
    let skills: Value = serde_json::from_str(&r.get::<String, _>("skills")).unwrap_or(json!([]));
    Ok(json!({
        "name": format!("{}（{}）", r.get::<String, _>("name"), type_name),
        "mil": r.get::<i64, _>("mil"),
        "scholar": r.get::<i64, _>("scholar"),
        "logi": r.get::<i64, _>("logi"),
        "skills": skills,
    }))
}

// ---------------------------------------------------------------- 预览

pub async fn preview(state: &Ctx, player_id: i64, body: &Value) -> Result<Value, ApiError> {
    let city_id = body["cityId"].as_i64().unwrap_or(0);
    let city = crate::load_owned(state, player_id, city_id).await?;
    let to_tile_id = body["toTileId"]
        .as_i64()
        .ok_or_else(|| ApiError::param("目标地块不存在"))?;
    let units = parse_units(body)?;
    let officer_id = body["officerId"].as_i64().filter(|v| *v > 0);
    let slowest = body["slowest"].as_bool().unwrap_or(false);
    let march = march_calc(state, &city, to_tile_id, &units, officer_id, slowest).await?;
    let mut out = march_json(&march);
    out["canMarch"] = json!(march.carry >= 0 && march.city_oil >= march.oil_cost);
    Ok(out)
}

// ---------------------------------------------------------------- 创建

pub async fn create(state: &Ctx, player_id: i64, body: &Value) -> Result<Value, ApiError> {
    let kind = body["type"].as_i64().unwrap_or(0);
    if !(TYPE_RECON..=TYPE_CITY_SUPPLY).contains(&kind) {
        return Err(ApiError::param("出征类型不合法"));
    }
    let city_id = body["cityId"].as_i64().unwrap_or(0);
    let city = crate::load_owned(state, player_id, city_id).await?;

    let idem_key = body["idempotentKey"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    if idem_key.is_empty() {
        return Err(ApiError::param("缺少幂等键"));
    }
    let dup: Option<i64> = sqlx::query_scalar("SELECT id FROM expedition WHERE idempotent_key = $1")
        .bind(&idem_key)
        .fetch_optional(&state.pool)
        .await?;
    if dup.is_some() {
        return Ok(json!({ "duplicate": true }));
    }

    let to_tile_id = body["toTileId"]
        .as_i64()
        .ok_or_else(|| ApiError::param("目标地块不存在"))?;
    let to = tile_info(state, to_tile_id)
        .await?
        .ok_or_else(|| ApiError::param("目标地块不存在"))?;

    // 城市间调动 / 城际资源补给：目的地必须是玩家自己的另一座城
    let city_transfer = kind == TYPE_TRANSFER;
    let city_supply = kind == TYPE_CITY_SUPPLY;
    if city_transfer || city_supply {
        if to_tile_id == city.tile_id {
            return Err(ApiError::param(if city_supply {
                "不能把资源运往出发城市本身"
            } else {
                "不能把部队调往出发城市本身"
            }));
        }
        let dest_pid: Option<i64> =
            sqlx::query_scalar("SELECT player_id::bigint FROM city WHERE tile_id = $1")
                .bind(to_tile_id)
                .fetch_optional(&state.pool)
                .await?;
        if dest_pid != Some(player_id) {
            return Err(ApiError::param(if city_supply {
                "目的地不是你的城市，无法运输资源"
            } else {
                "目的地不是你的城市，无法调动部队"
            }));
        }
    }

    // 非战斗任务：派遣/运输/采集，只能对己方已占领野地；运输/采集要求已有驻军
    let non_combat = matches!(kind, TYPE_DISPATCH | TYPE_TRANSPORT | TYPE_COLLECT);
    let mut move_cargo: BTreeMap<String, i64> = BTreeMap::new();
    if non_combat {
        if to.status != 3 || to.owner_city_id != Some(city.id) {
            return Err(ApiError::param("只能对己方已占领的野地执行派遣/运输/采集"));
        }
        if matches!(kind, TYPE_TRANSPORT | TYPE_COLLECT)
            && garrisons_at(state, city.id, to_tile_id).await?.is_empty()
        {
            return Err(ApiError::param(
                "目的地还没有驻军：请先派一支「派遣」部队过去，再运输/采集",
            ));
        }
        if matches!(kind, TYPE_TRANSPORT | TYPE_DISPATCH) {
            move_cargo = parse_cargo(body);
            if kind == TYPE_TRANSPORT && move_cargo.is_empty() {
                return Err(ApiError::param("请选择要运输的资源"));
            }
        }
    }
    if city_supply {
        move_cargo = parse_cargo(body);
        if move_cargo.is_empty() {
            return Err(ApiError::param("请选择要运输的资源"));
        }
    }

    // 带队军官：必须在编（status=2）、未任市长、未带队
    let officer_id = body["officerId"].as_i64().filter(|v| *v > 0);
    if let Some(oid) = officer_id {
        let free: Option<bool> = sqlx::query_scalar(
            "SELECT NOT COALESCE(is_mayor, false) FROM officer \
             WHERE id = $1 AND city_id = $2 AND status = 2",
        )
        .bind(oid)
        .bind(city.id)
        .fetch_optional(&state.pool)
        .await?;
        if free != Some(true) {
            return Err(ApiError::param("军官不空闲（不在参谋部或已任市长），无法带队"));
        }
        if officer_busy(state, city.id, oid).await? {
            return Err(ApiError::new(
                error::STATE_ERROR,
                "状态冲突: 军官正在其它任务中，不能重复带队",
            ));
        }
    }

    // 编成：城际补给是系统运输队，不占玩家部队
    let units = if city_supply {
        HashMap::new()
    } else {
        parse_units(body)?
    };
    if !city_supply {
        for (troop, count) in &units {
            let n = sqlx::query(
                "UPDATE city_unit SET unit_count = unit_count - $3 \
                 WHERE city_id = $1 AND unit_type = $2 AND unit_count >= $3",
            )
            .bind(city.id)
            .bind(*troop as i16)
            .bind(*count as i32)
            .execute(&state.pool)
            .await?
            .rows_affected();
            if n == 0 {
                return Err(ApiError::param(format!(
                    "兵量不足：{} 需要 {}，请先征兵",
                    state.cfg.troop(*troop)["name"].as_str().unwrap_or(""),
                    count
                )));
            }
        }
        sqlx::query("DELETE FROM city_unit WHERE city_id = $1 AND unit_count <= 0")
            .bind(city.id)
            .execute(&state.pool)
            .await?;
    }

    // 指挥部卡槽与单支兵数上限
    let hq_level: i64 = sqlx::query_scalar::<_, i64>(
        "SELECT COALESCE(MAX(level), 0)::bigint FROM building WHERE city_id = $1 AND building_type = $2",
    )
    .bind(city.id)
    .bind(HQ_BUILDING_TYPE as i16)
    .fetch_one(&state.pool)
    .await?;
    if hq_level < 1 {
        return Err(ApiError::param("指挥部尚未建造，无法出征"));
    }
    let slots = HQ_SLOTS[(hq_level.min(10) - 1) as usize];
    let moving: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM expedition WHERE city_id = $1 AND status = 'MOVING'",
    )
    .bind(city.id)
    .fetch_one(&state.pool)
    .await?;
    if moving + 1 > slots {
        return Err(ApiError::new(
            error::STATE_ERROR,
            format!("状态冲突: 出征卡槽已满（指挥部 {hq_level} 级 → {slots} 支，仅移动期间占用）"),
        ));
    }
    let total_units: i64 = units.values().sum();
    let tech_unit = calc::effective_level(state, &city, TECH_MARCH_CAP)
        .await
        .min(10);
    let (_, _, race_cap_mult) = race_multipliers(state, player_id).await;
    let unit_cap = ((HQ_UNIT_CAP[(hq_level.min(10) - 1) as usize] as f64)
        * (1.0 + 0.10 * tech_unit as f64)
        * race_cap_mult)
        .round()
        .max(1.0) as i64;
    if total_units > unit_cap {
        return Err(ApiError::param(format!(
            "超过每支兵数上限（指挥部 {hq_level} 级 → {unit_cap} 个/支）"
        )));
    }

    // 行军测算：城际补给用 1 辆虚拟卡车做基准
    let mut march_units: HashMap<i64, i64> = units.clone();
    if city_supply {
        march_units = HashMap::new();
        march_units.insert(3, 1);
    }
    let march = march_calc(
        state,
        &city,
        to_tile_id,
        &march_units,
        officer_id,
        non_combat || city_transfer || city_supply,
    )
    .await?;
    let oil_cost = march.oil_cost;
    let march_sec = march.march_sec;
    if march.carry < 0 && !city_transfer && !city_supply {
        return Err(ApiError::new(
            error::SLOT_FULL,
            "装载量不足（负重-石油<0）",
        ));
    }
    let cargo_weight: i64 = move_cargo.values().sum();
    if kind == TYPE_DISPATCH && cargo_weight > march.carry {
        return Err(ApiError::new(
            error::SLOT_FULL,
            format!(
                "装载量不足（负重-石油<0）: 派遣携带资源超过部队可用载重（可用 {}，携带 {}）",
                march.carry, cargo_weight
            ),
        ));
    }
    let c_food = move_cargo.get("food").copied().unwrap_or(0);
    let c_stone = move_cargo.get("stone").copied().unwrap_or(0);
    let c_oil = move_cargo.get("oil").copied().unwrap_or(0);
    let c_rare = move_cargo.get("rare").copied().unwrap_or(0);
    let c_gold = move_cargo.get("gold").copied().unwrap_or(0);
    if city.oil < oil_cost + c_oil
        || city.food < c_food
        || city.stone < c_stone
        || city.rare < c_rare
        || city.gold < c_gold
    {
        return Err(ApiError::new(
            error::RESOURCE_SHORTAGE,
            format!(
                "资源不足（本次需 油{} / 粮{} / 矿{} / 稀{} / 金{}）",
                oil_cost + c_oil,
                c_food,
                c_stone,
                c_rare,
                c_gold
            ),
        ));
    }
    db::update_city_settle(
        &state.pool,
        city.id,
        city.food - c_food,
        city.stone - c_stone,
        city.oil - oil_cost - c_oil,
        city.rare - c_rare,
        city.gold - c_gold,
        city.population,
        city.working_pop,
        city.idle_pop,
    )
    .await?;

    // 冻结快照
    let race_id = db::player_race(&state.pool, player_id).await?.unwrap_or(0);
    let formation_id = body["formationId"].as_i64().unwrap_or(0).clamp(0, 8);
    let formation_level: i64 = sqlx::query_scalar(
        "SELECT COALESCE(level, 1)::bigint FROM player_formation WHERE player_id = $1 AND formation_id = $2",
    )
    .bind(player_id)
    .bind(formation_id as i16)
    .fetch_optional(&state.pool)
    .await?
    .unwrap_or(1);
    let mut sorted: Vec<(i64, i64)> = units.iter().map(|(t, c)| (*t, *c)).collect();
    sorted.sort_by_key(|(t, _)| *t);
    let mut unit_list = Vec::new();
    for (troop, count) in &sorted {
        unit_list.push(json!({ "troopType": troop, "count": count }));
    }
    let officer = match officer_id {
        Some(oid) => load_officer(state, oid).await?,
        None => Value::Null,
    };
    let techs = json!({
        "武器": calc::effective_level(state, &city, 6).await,
        "装甲": calc::effective_level(state, &city, 7).await,
        "火控": calc::effective_level(state, &city, 8).await,
        "推进": calc::effective_level(state, &city, 9).await,
        "生命": calc::effective_level(state, &city, 10).await,
    });
    let snapshot = json!({
        "attacker": {
            "name": if city_supply { "运输队" } else { "部队" },
            "raceId": race_id,
            "units": unit_list,
            "formationId": formation_id,
            "formationLevel": formation_level,
            "officer": officer,
            "techs": techs,
            "defense": [],
            "wallHp": 0,
            "wallArmor": 0,
        },
        "defender": {
            "name": "守军", "raceId": 0, "units": [], "formationId": 1, "formationLevel": 1,
            "officer": null, "techs": {}, "defense": [], "wallHp": 0, "wallArmor": 0,
        },
        "attackerOfficerId": officer_id,
        "conquest": kind == TYPE_CONQUER,
        "maxRounds": if kind == TYPE_RECON { 5 } else { 30 },
    });
    let carrying = if matches!(kind, TYPE_TRANSPORT | TYPE_DISPATCH | TYPE_CITY_SUPPLY) {
        json!({ "cargo": res_json(&move_cargo) })
    } else {
        json!({})
    };

    let now = Utc::now();
    let arrive_at = now + Duration::seconds(march_sec);
    let row = sqlx::query(
        "INSERT INTO expedition(idempotent_key, city_id, type, from_tile_id, to_tile_id, \
         composition_snapshot, carrying, seed, status, depart_at, arrive_at) \
         VALUES($1, $2, $3, $4, $5, $6::jsonb, $7::jsonb, 0, 'MOVING', $8, $9) \
         ON CONFLICT (idempotent_key) DO NOTHING RETURNING id",
    )
    .bind(&idem_key)
    .bind(city.id)
    .bind(kind as i16)
    .bind(city.tile_id)
    .bind(to_tile_id)
    .bind(snapshot.to_string())
    .bind(carrying.to_string())
    .bind(now)
    .bind(arrive_at)
    .fetch_optional(&state.pool)
    .await?;
    use sqlx::Row;
    let Some(row) = row else {
        return Ok(json!({ "duplicate": true }));
    };
    let id: i64 = row.get("id");
    let mut out = march_json(&march);
    out["expeditionId"] = json!(id);
    out["oilCost"] = json!(oil_cost);
    out["arriveAt"] = json!(arrive_at.timestamp_millis());
    out["type"] = json!(kind);
    Ok(out)
}

// ---------------------------------------------------------------- 中途撤回

pub async fn retreat(state: &Ctx, player_id: i64, expedition_id: i64) -> Result<Value, ApiError> {
    let e = load_exp(state, expedition_id)
        .await?
        .ok_or_else(|| ApiError::param("出征不存在"))?;
    let city = crate::load_owned(state, player_id, e.city_id).await?;
    if e.status != "MOVING" && e.status != "ARRIVED" {
        return Err(ApiError::new(
            error::STATE_ERROR,
            "状态冲突: 当前状态不可撤回（重复撤回/已战斗/已返程）",
        ));
    }
    let mut carrying = e.carrying.clone();
    if e.status == "ARRIVED" {
        // 召回驻军：先清掉采集标记，把已结算 loot 留在 carrying 里
        if let Some(obj) = carrying.as_object_mut() {
            obj.remove("collect");
        }
    }
    let survived = if !carrying_survived(&carrying).is_empty() {
        carrying_survived(&carrying)
    } else {
        snapshot_units(&e.snapshot)
    };
    let mut loot = carrying_loot(&carrying);
    let cargo = resources_of(&carrying["cargo"]);
    for (k, v) in cargo {
        *loot.entry(k).or_insert(0) += v;
    }
    if let Some(obj) = carrying.as_object_mut() {
        obj.remove("cargo");
        obj.insert("survived".into(), units_to_json(&survived));
        obj.insert("loot".into(), res_json(&loot));
    }
    write_carrying(&state.pool, e.id, &carrying).await?;

    let back = march_seconds(state, e.from_tile_id, e.to_tile_id, &survived).await?;
    let at = Utc::now() + Duration::seconds(back);
    sqlx::query("UPDATE expedition SET status = 'RETREATING', return_at = $2 WHERE id = $1")
        .bind(e.id)
        .bind(at)
        .execute(&state.pool)
        .await?;

    // 往返石油全额返还（不含种族系数）
    let mut detail_oil = 0.0f64;
    for (troop, count) in snapshot_units(&e.snapshot) {
        detail_oil += troop_oil(state.cfg.troop(troop)) * count as f64;
    }
    let (distance, own) = match tile_info(state, e.to_tile_id).await? {
        Some(to) => {
            let d = match tile_info(state, e.from_tile_id).await? {
                Some(from) => {
                    let dx = (to.x - from.x) as f64;
                    let dy = (to.y - from.y) as f64;
                    (dx * dx + dy * dy).sqrt()
                }
                None => 0.0,
            };
            let own = is_own_target(state, &city, &to).await.unwrap_or(false);
            (d, own)
        }
        None => (0.0, false),
    };
    let refund = (detail_oil * distance * 2.0 * if own { 0.5 } else { 1.0 }).floor() as i64;
    if refund > 0 {
        let fresh = calc::settle_and_load(state, city.id).await?;
        db::update_city_settle(
            &state.pool,
            city.id,
            fresh.food,
            fresh.stone,
            fresh.oil + refund,
            fresh.rare,
            fresh.gold,
            fresh.population,
            fresh.working_pop,
            fresh.idle_pop,
        )
        .await?;
    }
    Ok(json!({
        "message": "已撤回，部队返程中",
        "returnAt": at.timestamp_millis(),
        "oilRefund": refund,
    }))
}

// ---------------------------------------------------------------- 指挥部视图

pub async fn hq_view(state: &Ctx, player_id: i64, city_id: i64) -> Result<Value, ApiError> {
    let city = crate::load_owned(state, player_id, city_id).await?;
    let hq_level: i64 = sqlx::query_scalar::<_, i64>(
        "SELECT COALESCE(MAX(level), 0)::bigint FROM building WHERE city_id = $1 AND building_type = $2",
    )
    .bind(city.id)
    .bind(HQ_BUILDING_TYPE as i16)
    .fetch_one(&state.pool)
    .await?;
    let slots = if hq_level >= 1 {
        HQ_SLOTS[(hq_level.min(10) - 1) as usize]
    } else {
        0
    };
    let rows = fetch_exp_rows(
        state,
        "SELECT id, city_id, type::bigint AS type, from_tile_id, to_tile_id, status, \
         composition_snapshot::text AS snapshot, carrying::text AS carrying, seed::bigint AS seed \
         FROM expedition WHERE city_id = $1 \
         AND status IN ('MOVING','FIGHTING','ARRIVED','RETURNING','RETREATING') ORDER BY id DESC LIMIT 50",
        &[city.id],
    )
    .await?;
    let mut occupied = 0i64;
    let mut list = Vec::new();
    for e in &rows {
        if matches!(
            e.status.as_str(),
            "MOVING" | "FIGHTING" | "RETURNING" | "RETREATING"
        ) {
            occupied += 1;
        }
        let to = tile_info(state, e.to_tile_id).await?;
        let to_x = to.as_ref().map(|t| t.x).unwrap_or(0);
        let to_y = to.as_ref().map(|t| t.y).unwrap_or(0);
        let to_terrain = to.as_ref().map(|t| t.terrain).unwrap_or(0);
        let to_status = to.as_ref().map(|t| t.status).unwrap_or(0);
        let to_city_name: Option<String> = match sqlx::query_scalar::<_, String>(
            "SELECT name FROM city WHERE tile_id = $1",
        )
        .bind(e.to_tile_id)
        .fetch_optional(&state.pool)
        .await?
        {
            Some(n) => Some(n),
            None => None,
        };
        let to_label = if to_status == 2 {
            match &to_city_name {
                Some(n) => format!("{n}（城市）"),
                None => "城市".to_string(),
            }
        } else if to_status == 3 {
            let own = match to.as_ref().and_then(|t| t.owner_city_id) {
                Some(owner) => db::find_city(&state.pool, owner)
                    .await?
                    .map(|c| c.player_id == city.player_id)
                    .unwrap_or(false),
                None => false,
            };
            format!(
                "{}·{}",
                if own { "己方" } else { "敌方" },
                terrain_name(to_terrain)
            )
        } else if to_status == 4 {
            format!("寇·{}", terrain_name(to_terrain))
        } else {
            terrain_name(to_terrain).to_string()
        };
        let survived = carrying_survived(&e.carrying);
        let units = if survived.is_empty() {
            snapshot_units(&e.snapshot)
        } else {
            survived
        };
        let depart_at: i64 = sqlx::query_scalar(
            "SELECT COALESCE(EXTRACT(EPOCH FROM depart_at) * 1000, 0)::bigint FROM expedition WHERE id = $1",
        )
        .bind(e.id)
        .fetch_one(&state.pool)
        .await?;
        let end_at: i64 = sqlx::query_scalar(
            "SELECT COALESCE(EXTRACT(EPOCH FROM CASE WHEN status = 'MOVING' THEN arrive_at \
             WHEN status IN ('RETURNING','RETREATING') THEN return_at ELSE NULL END) * 1000, 0)::bigint \
             FROM expedition WHERE id = $1",
        )
        .bind(e.id)
        .fetch_one(&state.pool)
        .await?;
        list.push(json!({
            "id": e.id,
            "type": e.kind,
            "typeName": type_name(e.kind),
            "status": e.status,
            "statusName": status_name(&e.status),
            "fromX": city.tile_x,
            "fromY": city.tile_y,
            "fromCityName": city.name,
            "toX": to_x,
            "toY": to_y,
            "toTerrainName": terrain_name(to_terrain),
            "toStatus": to_status,
            "toLabel": to_label,
            "toCityName": to_city_name,
            "units": units_to_json(&units),
            "departAt": depart_at,
            "endAt": end_at,
            "canRetreat": e.status == "MOVING" || e.status == "ARRIVED",
            "phantom": false,
        }));
    }
    Ok(json!({
        "hqLevel": hq_level,
        "slots": slots,
        "occupied": occupied,
        "expeditions": list,
    }))
}

fn status_name(status: &str) -> &'static str {
    match status {
        "MOVING" => "行军中",
        "FIGHTING" => "交战中",
        "ARRIVED" => "驻守中",
        "RETURNING" => "返程中",
        "RETREATING" => "撤回中",
        "DONE" => "已结束",
        _ => "未知",
    }
}

// ---------------------------------------------------------------- 到点结算

/// MOVING 到点 → 抵达结算；RETURNING/RETREATING 到点 → 返程结算。
pub async fn settle_due(state: &Ctx, limit: i64) -> Result<usize, ApiError> {
    let rows = sqlx::query(
        "SELECT id FROM expedition WHERE (status = 'MOVING' AND arrive_at <= now()) \
         OR (status IN ('RETURNING','RETREATING') AND return_at <= now()) ORDER BY id LIMIT $1",
    )
    .bind(limit)
    .fetch_all(&state.pool)
    .await?;
    use sqlx::Row;
    let mut done = 0;
    for r in rows.iter() {
        let id: i64 = r.get("id");
        match settle_one(state, id).await {
            Ok(()) => done += 1,
            Err(e) => tracing::warn!("结算远征 {id} 失败: {}", e.message),
        }
    }
    Ok(done)
}

async fn settle_one(state: &Ctx, expedition_id: i64) -> Result<(), ApiError> {
    let Some(e) = load_exp(state, expedition_id).await? else {
        return Ok(());
    };
    match e.status.as_str() {
        "MOVING" => do_arrival(state, &e).await,
        "RETURNING" | "RETREATING" => do_return(state, &e).await,
        _ => Ok(()),
    }
}

async fn do_return(state: &Ctx, e: &Exp) -> Result<(), ApiError> {
    let loot = carrying_loot(&e.carrying);
    credit_city(state, e.city_id, &loot).await?;
    let survived = carrying_survived(&e.carrying);
    if !survived.is_empty() {
        add_units(&state.pool, e.city_id, &survived).await?;
    }
    finish(&state.pool, e.id).await
}

async fn do_arrival(state: &Ctx, e: &Exp) -> Result<(), ApiError> {
    let Some(tile) = tile_info(state, e.to_tile_id).await? else {
        return finish(&state.pool, e.id).await;
    };
    match e.kind {
        TYPE_CITY_SUPPLY => do_city_supply(state, e, &tile).await,
        TYPE_TRANSFER => do_city_transfer(state, e, &tile).await,
        TYPE_DISPATCH => do_dispatch(state, e).await,
        TYPE_TRANSPORT => do_transport(state, e).await,
        TYPE_COLLECT => do_collect(state, e).await,
        _ => do_combat(state, e, &tile).await,
    }
}

async fn do_city_supply(state: &Ctx, e: &Exp, tile: &TileInfo) -> Result<(), ApiError> {
    let cargo = resources_of(&e.carrying["cargo"]);
    let dest: Option<i64> =
        sqlx::query_scalar("SELECT id FROM city WHERE tile_id = $1 AND player_id = (SELECT player_id FROM city WHERE id = $2)")
            .bind(tile.id)
            .bind(e.city_id)
            .fetch_optional(&state.pool)
            .await?;
    match dest {
        Some(dest_id) => credit_city(state, dest_id, &cargo).await?,
        None => credit_city(state, e.city_id, &cargo).await?,
    }
    finish(&state.pool, e.id).await
}

async fn do_city_transfer(state: &Ctx, e: &Exp, tile: &TileInfo) -> Result<(), ApiError> {
    let units = snapshot_units(&e.snapshot);
    let dest: Option<i64> =
        sqlx::query_scalar("SELECT id FROM city WHERE tile_id = $1 AND player_id = (SELECT player_id FROM city WHERE id = $2)")
            .bind(tile.id)
            .bind(e.city_id)
            .fetch_optional(&state.pool)
            .await?;
    let Some(dest_id) = dest else {
        let carrying = json!({ "survived": units_to_json(&units), "loot": res_json(&BTreeMap::new()) });
        write_carrying(&state.pool, e.id, &carrying).await?;
        return return_home(state, e, &units).await;
    };
    add_units(&state.pool, dest_id, &units).await?;
    if let Some(oid) = e.snapshot["attackerOfficerId"].as_i64() {
        sqlx::query("UPDATE officer SET city_id = $2 WHERE id = $1")
            .bind(oid)
            .bind(dest_id)
            .execute(&state.pool)
            .await?;
    }
    finish(&state.pool, e.id).await
}

async fn do_dispatch(state: &Ctx, e: &Exp) -> Result<(), ApiError> {
    let units = snapshot_units(&e.snapshot);
    let mut loot = carrying_loot(&e.carrying);
    for (k, v) in resources_of(&e.carrying["cargo"]) {
        *loot.entry(k).or_insert(0) += v;
    }
    let carrying = json!({ "survived": units_to_json(&units), "loot": res_json(&loot) });
    write_carrying(&state.pool, e.id, &carrying).await?;
    mark_arrived(&state.pool, e.id).await
}

async fn do_transport(state: &Ctx, e: &Exp) -> Result<(), ApiError> {
    let survived = carrying_survived(&e.carrying);
    let survived = if survived.is_empty() {
        snapshot_units(&e.snapshot)
    } else {
        survived
    };
    let cargo = resources_of(&e.carrying["cargo"]);
    let garrisons = garrisons_at(state, e.city_id, e.to_tile_id).await?;
    let Some(target) = garrisons.first() else {
        let carrying = json!({ "survived": units_to_json(&survived), "loot": res_json(&cargo) });
        write_carrying(&state.pool, e.id, &carrying).await?;
        return return_home(state, e, &survived).await;
    };
    let mut loot = carrying_loot(&target.carrying);
    for (k, v) in &cargo {
        *loot.entry(k.clone()).or_insert(0) += v;
    }
    let target_carrying = json!({
        "survived": units_to_json(&snapshot_units(&target.snapshot)),
        "loot": res_json(&loot),
    });
    write_carrying(&state.pool, target.id, &target_carrying).await?;
    let carrying = json!({ "survived": units_to_json(&survived), "loot": res_json(&BTreeMap::new()) });
    write_carrying(&state.pool, e.id, &carrying).await?;
    return_home(state, e, &survived).await
}

async fn do_collect(state: &Ctx, e: &Exp) -> Result<(), ApiError> {
    let survived = carrying_survived(&e.carrying);
    let survived = if survived.is_empty() {
        snapshot_units(&e.snapshot)
    } else {
        survived
    };
    let mut loot: BTreeMap<String, i64> = BTreeMap::new();
    for g in garrisons_at(state, e.city_id, e.to_tile_id).await? {
        for (k, v) in carrying_loot(&g.carrying) {
            *loot.entry(k).or_insert(0) += v;
        }
        let carrying = json!({
            "survived": units_to_json(&snapshot_units(&g.snapshot)),
            "loot": res_json(&BTreeMap::new()),
        });
        write_carrying(&state.pool, g.id, &carrying).await?;
    }
    let carrying = json!({ "survived": units_to_json(&survived), "loot": res_json(&loot) });
    write_carrying(&state.pool, e.id, &carrying).await?;
    return_home(state, e, &survived).await
}

// ---------------------------------------------------------------- 战斗结算

async fn do_combat(state: &Ctx, e: &Exp, tile: &TileInfo) -> Result<(), ApiError> {
    let kou = kou_at(state, tile.id).await?;
    let is_conquer = e.kind == TYPE_CONQUER;
    let conquest = is_conquer && (kou.is_some() || tile.status == 2);

    let mut snap: BattleSnapshot = serde_json::from_value(e.snapshot.clone())
        .map_err(|err| ApiError::state(format!("出征快照不合法: {err}")))?;
    snap.conquest = conquest;
    snap.max_rounds = if e.kind == TYPE_RECON { 5 } else { 30 };

    // 玩家城市守军（PVP）
    let target_city: Option<db::CityRow> = if tile.status == 2 {
        let id: Option<i64> = sqlx::query_scalar("SELECT id FROM city WHERE tile_id = $1")
            .bind(tile.id)
            .fetch_optional(&state.pool)
            .await?;
        match id {
            Some(id) => db::find_city(&state.pool, id).await?,
            None => None,
        }
    } else {
        None
    };

    let defender = build_defender(state, tile, kou.as_ref(), target_city.as_ref(), conquest).await?;
    snap.defender = defender;

    let seed = if e.seed != 0 {
        e.seed
    } else {
        Utc::now().timestamp_nanos_opt().unwrap_or(0)
    };
    let report = simulate_with_seed(&snap, seed);
    let attacker_won = report.winner == "ATTACKER";
    let total_rounds = report.total_rounds;

    // 幸存编成
    let base_units = snapshot_units(&e.snapshot);
    let mut survived = BTreeMap::new();
    for (troop, count) in &base_units {
        let loss = report
            .attacker_loss_by_type
            .get(&(*troop as i32))
            .copied()
            .unwrap_or(0);
        let left = (*count - loss).max(0);
        if left > 0 {
            survived.insert(*troop, left);
        }
    }

    // 战利品与归属
    let mut loot: BTreeMap<String, i64> = BTreeMap::new();
    let mut city_conquest = false;
    if attacker_won {
        match e.kind {
            TYPE_RAID => {
                if let Some(k) = &kou {
                    loot = kou_raid(state, k, &survived);
                } else {
                    loot = wildland_loot(state, tile.level, &survived, 6);
                }
            }
            TYPE_CONQUER => {
                if let Some(k) = &kou {
                    loot = kou_conquer(state, k, &survived);
                    sqlx::query(
                        "UPDATE kou SET broken = TRUE, broken_since = now(), wall_state = 0.3 WHERE tile_id = $1",
                    )
                    .bind(tile.id)
                    .execute(&state.pool)
                    .await?;
                } else if let Some(tc) = &target_city {
                    city_conquest = true;
                    loot = city_loot(state, tc, &survived);
                    punish_city(state, tc, &loot).await?;
                } else {
                    loot = wildland_loot(state, tile.level, &survived, 5);
                }
            }
            _ => {}
        }
    }

    // 无主野地征服 → 归为己方已占领野地
    if attacker_won && is_conquer && kou.is_none() && !city_conquest {
        sqlx::query(
            "UPDATE tile SET status = 3, owner_city_id = $2, captured_at = now() WHERE id = $1",
        )
        .bind(tile.id)
        .bind(e.city_id)
        .execute(&state.pool)
        .await?;
    }

    // PVP：守方城市部队按战损扣除
    if let Some(tc) = &target_city {
        for (troop, lost) in &report.defender_loss_by_type {
            if *lost > 0 {
                sqlx::query(
                    "UPDATE city_unit SET unit_count = GREATEST(0, unit_count - $3) \
                     WHERE city_id = $1 AND unit_type = $2",
                )
                .bind(tc.id)
                .bind(*troop as i16)
                .bind(*lost as i32)
                .execute(&state.pool)
                .await?;
            }
        }
        sqlx::query("DELETE FROM city_unit WHERE city_id = $1 AND unit_count <= 0")
            .bind(tc.id)
            .execute(&state.pool)
            .await?;
    }

    let mut payload = json!({
        "winner": report.winner,
        "input": serde_json::to_value(&snap).unwrap_or(Value::Null),
        "report": report,
        "loot": res_json(&loot),
        "live": {
            "status": "FINISHED",
            "phase": "FINISHED",
            "prepSeconds": 0,
            "roundSeconds": 0,
            "round": total_rounds,
            "maxRounds": snap.max_rounds,
            "winner": report.winner,
            "readyAt": 0,
            "nextRoundAt": 0,
            "queuePosition": 0,
        },
        "viewerSide": "ATTACKER",
    });
    if e.kind == TYPE_RECON {
        let available = !survived.is_empty();
        payload["intel"] = json!({
            "available": available,
            "result": if !available { "情报未回传" } else if attacker_won { "侦查成功" } else { "情报已回传" },
        });
    }
    if city_conquest {
        payload["punishment"] = json!({
            "cityKept": true,
            "populationCleared": true,
            "highestBuildingDowngraded": true,
        });
    }

    let report_id: i64 = sqlx::query_scalar(
        "INSERT INTO battle_report(city_id, type, seed, payload, created_at) \
         VALUES($1, $2, $3, $4::jsonb, now()) RETURNING id",
    )
    .bind(e.city_id)
    .bind(e.kind as i16)
    .bind(seed)
    .bind(payload.to_string())
    .fetch_one(&state.pool)
    .await?;
    let _ = state.ws_tx.send(json!({ "id": report_id, "type": e.kind }).to_string());

    // 防守方战报镜像
    if let Some(tc) = &target_city {
        if tc.id != e.city_id {
            let mut mirror = payload.clone();
            mirror["viewerSide"] = json!("DEFENDER");
            let mirror_id = sqlx::query_scalar::<_, i64>(
                "INSERT INTO battle_report(city_id, type, seed, payload, created_at) \
                 VALUES($1, $2, $3, $4::jsonb, now()) RETURNING id",
            )
            .bind(tc.id)
            .bind(e.kind as i16)
            .bind(seed)
            .bind(mirror.to_string())
            .fetch_one(&state.pool)
            .await;
            if let Ok(mid) = mirror_id {
                let _ = state.ws_tx.send(json!({ "id": mid, "type": e.kind }).to_string());
            }
        }
    }

    let carrying = json!({ "survived": units_to_json(&survived), "loot": res_json(&loot) });
    write_carrying(&state.pool, e.id, &carrying).await?;

    if attacker_won && is_conquer && kou.is_none() && !city_conquest {
        mark_arrived(&state.pool, e.id).await
    } else {
        return_home(state, e, &survived).await
    }
}

fn kou_idx(level: i64) -> usize {
    (level.clamp(1, 10) - 1) as usize
}

fn kou_raid(state: &Ctx, kou: &Kou, survived: &BTreeMap<i64, i64>) -> BTreeMap<String, i64> {
    let idx = kou_idx(kou.level);
    let cap = load_of(state, survived) / 6;
    let base = (KOU_LOOT[idx] as f64 * KOU_RAID_RATIO).floor() as i64;
    let base = base.min(KOU_RAID_CAP) * if kou.coastal { 2 } else { 1 };
    let per = base.min(cap);
    let mut out = BTreeMap::new();
    if per > 0 {
        for key in ["food", "stone", "oil", "rare"] {
            out.insert(key.to_string(), per);
        }
    }
    out
}

fn kou_conquer(state: &Ctx, kou: &Kou, survived: &BTreeMap<i64, i64>) -> BTreeMap<String, i64> {
    let idx = kou_idx(kou.level);
    let cap = load_of(state, survived) / 5;
    let base = KOU_LOOT[idx] * if kou.coastal { 2 } else { 1 };
    let per = base.min(cap);
    let mut out = BTreeMap::new();
    if per > 0 {
        for key in RES_KEYS {
            out.insert(key.to_string(), per);
        }
    }
    out
}

fn wildland_loot(
    state: &Ctx,
    level: i64,
    survived: &BTreeMap<i64, i64>,
    divisor: i64,
) -> BTreeMap<String, i64> {
    let cap = load_of(state, survived) / divisor.max(1);
    let base = [
        2_000i64, 6_000, 15_000, 40_000, 90_000, 180_000, 400_000, 800_000, 1_500_000, 3_000_000,
    ][kou_idx(level)];
    let per = base.min(cap);
    let mut out = BTreeMap::new();
    if per > 0 {
        for key in ["food", "stone", "oil", "rare"] {
            out.insert(key.to_string(), per);
        }
    }
    out
}

fn city_loot(
    state: &Ctx,
    city: &db::CityRow,
    survived: &BTreeMap<i64, i64>,
) -> BTreeMap<String, i64> {
    let cap = load_of(state, survived);
    let mut out = BTreeMap::new();
    if cap <= 0 {
        return out;
    }
    let stocks = [city.food, city.stone, city.oil, city.rare, city.gold];
    let mut remaining = cap;
    for (i, key) in RES_KEYS.iter().enumerate() {
        let share = remaining / (RES_KEYS.len() - i) as i64;
        let take = stocks[i].max(0).min(share);
        if take > 0 {
            out.insert(key.to_string(), take);
            remaining -= take;
        }
    }
    out
}

async fn punish_city(
    state: &Ctx,
    city: &db::CityRow,
    loot: &BTreeMap<String, i64>,
) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE city SET food = GREATEST(0, food - $2), stone = GREATEST(0, stone - $3), \
         oil = GREATEST(0, oil - $4), rare = GREATEST(0, rare - $5), gold = GREATEST(0, gold - $6) \
         WHERE id = $1",
    )
    .bind(city.id)
    .bind(loot.get("food").copied().unwrap_or(0))
    .bind(loot.get("stone").copied().unwrap_or(0))
    .bind(loot.get("oil").copied().unwrap_or(0))
    .bind(loot.get("rare").copied().unwrap_or(0))
    .bind(loot.get("gold").copied().unwrap_or(0))
    .execute(&state.pool)
    .await?;
    // 最高等级建筑降 1 级（不含市政中心则同步 townhall_level）
    let best: Option<(i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT id, building_type::bigint, level::bigint, work_pop::bigint FROM building \
         WHERE city_id = $1 AND level > 1 ORDER BY level DESC, id LIMIT 1",
    )
    .bind(city.id)
    .fetch_optional(&state.pool)
    .await?;
    if let Some((id, btype, level, work_pop)) = best {
        let nl = level - 1;
        let nw = ((work_pop as f64) * (nl as f64 / level as f64)).round() as i64;
        sqlx::query("UPDATE building SET level = $2, work_pop = $3 WHERE id = $1")
            .bind(id)
            .bind(nl as i16)
            .bind(nw as i32)
            .execute(&state.pool)
            .await?;
        if btype == 1 {
            sqlx::query("UPDATE city SET townhall_level = $2 WHERE id = $1")
                .bind(city.id)
                .bind(nl as i16)
                .execute(&state.pool)
                .await?;
        }
    }
    sqlx::query("UPDATE city SET population = 0, working_pop = 0, idle_pop = 0 WHERE id = $1")
        .bind(city.id)
        .execute(&state.pool)
        .await?;
    Ok(())
}

fn weapon_from_cfg(state: &Ctx, id: i64) -> Option<DefenseWeapon> {
    let def = state
        .cfg
        .defenses
        .iter()
        .find(|d| d["id"].as_i64() == Some(id))?;
    Some(weapon_from_value(def)?)
}

fn weapon_from_name(state: &Ctx, name: &str) -> Option<DefenseWeapon> {
    let def = state
        .cfg
        .defenses
        .iter()
        .find(|d| d["name"].as_str() == Some(name))?;
    Some(weapon_from_value(def)?)
}

fn weapon_from_value(def: &Value) -> Option<DefenseWeapon> {
    Some(DefenseWeapon {
        name: def["name"].as_str().map(|s| s.to_string()),
        count: 0,
        hp: def["hp"].as_f64().unwrap_or(0.0),
        armor: def["armor"].as_f64().unwrap_or(0.0),
        atk: def["atk"].as_f64().unwrap_or(0.0),
        range: def["range"].as_i64().unwrap_or(0) as i32,
        vs_air: def["vsAir"].as_f64().unwrap_or(0.0),
        vs_ground: def["vsGround"].as_f64().unwrap_or(0.0),
        vs_sea: def["vsSea"].as_f64().unwrap_or(0.0),
    })
}

async fn build_defender(
    state: &Ctx,
    tile: &TileInfo,
    kou: Option<&Kou>,
    target_city: Option<&db::CityRow>,
    conquest: bool,
) -> Result<ag_domain::Side, ApiError> {
    let mut side = ag_domain::Side::default();
    if let Some(k) = kou {
        side.name = Some("寇".into());
        side.formation_id = k.formation_id as i32;
        side.formation_level = 1;
        for (t, c) in units_map(&k.troops) {
            side.units.push(unit(t, c));
        }
        side.officer = serde_json::from_value(k.officer.clone()).ok();
        let tech = k.level.min(10) as i32;
        let mut techs = BTreeMap::new();
        for key in ["武器", "装甲", "火控", "推进", "生命"] {
            techs.insert(key.to_string(), tech);
        }
        side.techs = Some(techs);
        if conquest {
            let wall_level = k
                .defense
                .get("wallLevel")
                .and_then(|v| v.as_i64())
                .unwrap_or(k.level);
            let wall_state = if k.broken {
                if k.wall_state > 0.0 {
                    k.wall_state
                } else {
                    0.3
                }
            } else {
                1.0
            };
            side.wall_hp = ((130000.0
                * (wall_level as f64)
                * (wall_level as f64)
                * (1.0 + 0.35 * k.level as f64)
                * wall_state)
                .round() as i64)
                .max(1);
            side.wall_armor = 0;
            side.wall_label = Some("寇城墙".into());
            if !k.broken {
                let mut weapons = Vec::new();
                if let Some(obj) = k.defense.get("weapons").and_then(|w| w.as_object()) {
                    for (name, count) in obj {
                        if let Some(mut w) = weapon_from_name(state, name) {
                            w.count = count.as_i64().unwrap_or(0);
                            if w.count > 0 {
                                weapons.push(w);
                            }
                        }
                    }
                }
                side.defense = Some(weapons);
            }
        }
        return Ok(side);
    }

    if let Some(city) = target_city {
        side.name = Some(city.name.clone());
        side.race_id = db::player_race(&state.pool, city.player_id)
            .await?
            .map(|v| v as i32);
        side.formation_id = 0;
        side.formation_level = 1;
        for (t, c) in db::city_units(&state.pool, city.id).await? {
            if c > 0 {
                side.units.push(unit(t, c));
            }
        }
        let mayor: Option<i64> = sqlx::query_scalar("SELECT mayor_officer_id FROM city WHERE id = $1")
            .bind(city.id)
            .fetch_optional(&state.pool)
            .await?
            .flatten();
        if let Some(mid) = mayor {
            let o = load_officer(state, mid).await?;
            side.officer = serde_json::from_value(o).ok();
        }
        let mut techs = BTreeMap::new();
        for (key, tid) in [("武器", 6), ("装甲", 7), ("火控", 8), ("推进", 9), ("生命", 10)] {
            techs.insert(
                key.to_string(),
                calc::effective_level(state, city, tid).await.min(10) as i32,
            );
        }
        side.techs = Some(techs);
        if conquest {
            let wall_level: i64 = sqlx::query_scalar::<_, i64>(
                "SELECT COALESCE(MAX(level), 0)::bigint FROM building WHERE city_id = $1 AND building_type = $2",
            )
            .bind(city.id)
            .bind(WALL_BUILDING_TYPE as i16)
            .fetch_one(&state.pool)
            .await?;
            if wall_level >= 1 {
                let wall_tech = calc::effective_level(state, city, 18).await;
                side.wall_hp = (130000.0
                    * wall_level as f64
                    * wall_level as f64
                    * (1.0 + 0.35 * wall_tech as f64))
                    .round() as i64;
                side.wall_armor = 0;
                side.wall_label = Some("城墙".into());
            }
            let rows = sqlx::query(
                "SELECT weapon::bigint AS weapon, count::bigint AS count FROM city_defense WHERE city_id = $1",
            )
            .bind(city.id)
            .fetch_all(&state.pool)
            .await?;
            use sqlx::Row;
            let mut weapons = Vec::new();
            for r in rows {
                let id: i64 = r.get("weapon");
                let count: i64 = r.get("count");
                if let Some(mut w) = weapon_from_cfg(state, id) {
                    w.count = count;
                    if w.count > 0 {
                        weapons.push(w);
                    }
                }
            }
            side.defense = Some(weapons);
        }
        return Ok(side);
    }

    // 普通野地守军（按等级生成，排除卡车/侦察机）
    let level = tile.level.clamp(1, 10);
    side.name = Some("野地守军".into());
    side.formation_id = 1;
    side.formation_level = 1;
    let types: Vec<i64> = if tile.terrain == 7 || tile.terrain == 8 {
        vec![13, 14, 15]
    } else {
        vec![1, 4, 5, 7]
    };
    for t in types {
        side.units.push(unit(t, 40 + level * 30));
    }
    Ok(side)
}
