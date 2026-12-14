//! 出征（第 6/11 章）：预览、创建（8 种类型）、到点结算、返程结算、中途撤回、指挥部视图。
//!
//! 类型：1 侦查 / 2 掠夺 / 3 征服 / 4 派遣 / 5 运输 / 6 采集 / 7 城市调动 / 8 城际资源补给。
//! 战斗类型抵达后交给 `crate::live`：10 秒准备、每 30 秒推进一回合、玩家可实时指挥；
//! 战斗结束由 [`settle_live_battle`] 结算战利品/归属/道具/经验并写战报，随后返程或留驻。

use std::collections::{BTreeMap, HashMap};

use chrono::{Duration, Utc};
use rand::seq::SliceRandom;
use rand::Rng;
use serde_json::{json, Value};

use ag_domain::{BattleSnapshot, DefenseWeapon, Unit};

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

/// 军官道具 id（与 `officer.rs` / `phantom.rs` 顶部常量保持一致）。
const ITEM_JIANGXING: i64 = 1; // 将星令
const ITEM_BINGSHU: i64 = 2; // 兵书残卷
const ITEM_POGE: i64 = 3; // 破格令
const ITEM_WUDAO: i64 = 4; // 悟道卷
const ITEM_YANWU: i64 = 5; // 演武卷
const ITEM_ZHANGONG: i64 = 6; // 战功簿
const ITEM_ZHENCHUAN: i64 = 7; // 真传卷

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
/// 寇征服黄金单资源上限（13 §10；黄金不走 [`KOU_LOOT`] 表，对齐 Java `KOU_GOLD`）。
const KOU_GOLD: [i64; 10] = [
    73_400, 161_300, 273_900, 411_600, 574_400, 762_400, 992_800, 1_312_300, 1_742_900, 2_307_000,
];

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
pub struct Exp {
    pub id: i64,
    pub city_id: i64,
    pub kind: i64,
    pub from_tile_id: i64,
    pub to_tile_id: i64,
    pub status: String,
    pub snapshot: Value,
    pub carrying: Value,
    pub seed: i64,
}

#[derive(Debug, Clone)]
pub struct Kou {
    pub level: i64,
    pub coastal: bool,
    pub broken: bool,
    pub wall_state: f64,
    pub troops: Value,
    pub officer: Value,
    pub formation_id: i64,
    pub defense: Value,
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
        return Ok(60);
    };
    let Some(to) = tile_info(state, to_tile_id).await? else {
        return Ok(60);
    };
    let dx = (from.x - to.x) as f64;
    let dy = (from.y - to.y) as f64;
    let distance = (dx * dx + dy * dy).sqrt();
    let total: f64 = units.values().map(|v| *v as f64).sum();
    if total <= 0.0 {
        return Ok(60);
    }
    let mut sum = 0.0f64;
    for (troop, count) in units {
        sum += *count as f64 / troop_speed(state.cfg.troop(*troop));
    }
    if sum <= 0.0 {
        return Ok(60);
    }
    let speed = total / sum;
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

/// 读取出征快照：Java 创建时 `composition_snapshot.defender` 允许为 null（到点才生成守军），
/// 因此这里把 null 侧规范化为空编成再反序列化，避免整条远征永远结算失败。
fn read_battle_snapshot(raw: &Value) -> Result<BattleSnapshot, ApiError> {
    if !raw.is_object() {
        return Err(ApiError::state("出征快照不合法: 不是对象"));
    }
    let mut v = raw.clone();
    for side in ["attacker", "defender"] {
        if v.get(side).map_or(true, |s| s.is_null()) {
            v[side] = json!({});
        }
    }
    serde_json::from_value(v).map_err(|err| ApiError::state(format!("出征快照不合法: {err}")))
}

/// 校验编队里的兵种都在 troops.json 中（避免下游 `cfg.troop` 未命中而 panic）。
pub fn ensure_known_troops(state: &Ctx, units: &HashMap<i64, i64>) -> Result<(), ApiError> {
    for t in units.keys() {
        if state.cfg.troops.iter().all(|d| d["id"].as_i64() != Some(*t)) {
            return Err(ApiError::param(format!("未知兵种: {t}")));
        }
    }
    Ok(())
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

/// 对齐 Java `writeCarrying(e, survived, loot, collect)`：`collect` 只在是对象时才写入，
/// 传 None/非对象时保持与 Java 相同（不输出该键）。
fn carrying_with(survived: Value, loot: Value, collect: Option<&Value>) -> Value {
    let mut m = serde_json::Map::new();
    m.insert("survived".into(), survived);
    m.insert("loot".into(), loot);
    if let Some(c) = collect {
        if c.is_object() {
            m.insert("collect".into(), c.clone());
        }
    }
    Value::Object(m)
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
    // 军官只有在随军在外（行军/交战/驻守）时才繁忙；战斗结束进入返程后即释放，
    // 行军返程不再占用军官（用户口径 2026-12-14）。
    let rows = sqlx::query(
        "SELECT composition_snapshot::text AS snapshot FROM expedition \
         WHERE city_id = $1 AND status IN ('MOVING','FIGHTING','ARRIVED')",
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
    ensure_known_troops(state, &units)?;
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
        let units = parse_units(body)?;
        ensure_known_troops(state, &units)?;
        units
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
        let mut item = json!({
            "id": e.id,
            "type": e.kind,
            "status": e.status,
            "fromX": city.tile_x,
            "fromY": city.tile_y,
            "fromCityName": city.name,
            "toX": to_x,
            "toY": to_y,
            "toTerrainName": terrain_name(to_terrain),
            "toStatus": to_status,
            "toLabel": to_label,
            "units": units_to_json(&units),
            "departAt": depart_at,
            "endAt": end_at,
            "canRetreat": e.status == "MOVING" || e.status == "ARRIVED",
        });
        // 对齐 Java：只有目标地块是城市（status=2）时才写 toCityName（其余行没有该键）。
        if to_status == 2 {
            item["toCityName"] = json!(to_city_name);
        }
        list.push(item);
    }

    // 域外黑洞（对齐 Java `ExpeditionService.active` 末尾的 phantom 合并段）：
    // phantom_battle 不在 expedition 表里，但指挥部要显示「域外黑洞」行与 10~30 分钟返程倒计时。
    {
        use sqlx::Row;
        let prows = sqlx::query(
            "SELECT b.id, b.result, COALESCE(EXTRACT(EPOCH FROM b.return_at) * 1000, 0)::bigint AS end_at, \
             r.payload::text AS payload \
             FROM phantom_battle b LEFT JOIN battle_report r ON r.id = b.report_id \
             WHERE b.city_id = $1 AND b.participation_granted = FALSE ORDER BY b.id",
        )
        .bind(city.id)
        .fetch_all(&state.pool)
        .await?;
        for r in prows.iter() {
            let id: i64 = r.get("id");
            let result: String = r.get("result");
            let end_at: i64 = r.get("end_at");
            let payload_text: Option<String> = r.get("payload");
            let mut units: BTreeMap<i64, i64> = BTreeMap::new();
            if let Some(text) = payload_text {
                if let Ok(p) = serde_json::from_str::<Value>(&text) {
                    if let Some(arr) = p["attacker"].as_array() {
                        for u in arr {
                            let t = u["type"].as_i64().unwrap_or(0);
                            let c = u["count"].as_i64().unwrap_or(0);
                            if t > 0 && c > 0 {
                                *units.entry(t).or_insert(0) += c;
                            }
                        }
                    }
                }
            }
            occupied += 1;
            list.push(json!({
                "id": -id,
                "type": 9,
                "status": if result == "PENDING" { "FIGHTING" } else { "RETURNING" },
                "fromX": city.tile_x,
                "fromY": city.tile_y,
                "fromCityName": city.name,
                "toX": 0,
                "toY": 0,
                "toTerrainName": "域外黑洞",
                "toLabel": "域外黑洞",
                "phantom": true,
                "units": units_to_json(&units),
                "departAt": end_at,
                "endAt": end_at,
                "canRetreat": false,
            }));
        }
    }

    Ok(json!({
        "hqLevel": hq_level,
        "slots": slots,
        "occupied": occupied,
        "expeditions": list,
    }))
}

// ---------------------------------------------------------------- 到点结算

/// MOVING 到点 → 抵达结算；RETURNING/RETREATING 到点 → 返程结算。
static SETTLE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub async fn settle_due(state: &Ctx, limit: i64) -> Result<usize, ApiError> {
    let _guard = SETTLE_LOCK.lock().await;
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
        "MOVING" => {
            // 原子认领：并发结算下只有一次能进入（对齐 Java settleArrival 的 lockById + 状态复检），
            // 否则同一次出征会重复生成战报、重复入实时战斗队列（用户会看到多条战报）。
            let claimed: Option<i64> = sqlx::query_scalar(
                "UPDATE expedition SET status = 'ARRIVING' WHERE id = $1 AND status = 'MOVING' \
                 RETURNING id",
            )
            .bind(expedition_id)
            .fetch_optional(&state.pool)
            .await?;
            if claimed.is_none() {
                return Ok(());
            }
            match do_arrival(state, &e).await {
                Ok(()) => Ok(()),
                Err(err) => {
                    // 未完成结算时退回 MOVING，下一轮重试（下次会因为到点再次被选中）。
                    let _ = sqlx::query(
                        "UPDATE expedition SET status = 'MOVING' WHERE id = $1 AND status = 'ARRIVING'",
                    )
                    .bind(expedition_id)
                    .execute(&state.pool)
                    .await;
                    Err(err)
                }
            }
        }
        "RETURNING" | "RETREATING" => do_return(state, &e).await,
        _ => Ok(()),
    }
}

async fn do_return(state: &Ctx, e: &Exp) -> Result<(), ApiError> {
    // 对齐 Java settleReturn：先确认仍在返程（锁行/幂等），再发放，避免并发结算重复入账。
    let claimed: Option<i64> = sqlx::query_scalar(
        "UPDATE expedition SET status = 'DONE' WHERE id = $1 AND status IN ('RETURNING','RETREATING') \
         RETURNING id",
    )
    .bind(e.id)
    .fetch_optional(&state.pool)
    .await?;
    if claimed.is_none() {
        return Ok(());
    }
    let loot = carrying_loot(&e.carrying);
    credit_city(state, e.city_id, &loot).await?;
    let survived = carrying_survived(&e.carrying);
    if !survived.is_empty() {
        add_units(&state.pool, e.city_id, &survived).await?;
    }
    Ok(())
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
    // 对齐 Java doTransport：writeCarrying(target, …, targetCarrying.path("collect"))——
    // 运输卸货不能中断目的地驻军的采集状态。
    let target_carrying = carrying_with(
        units_to_json(&snapshot_units(&target.snapshot)),
        res_json(&loot),
        target.carrying.get("collect"),
    );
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
        // 对齐 Java doCollect：writeCarrying(g, unitsOf(g.composition), 空 loot, gCarrying.path("collect"))
        // —— 被采集队收走资源后，驻军的采集参数（W/L/R/credited…）必须原样保留。
        let carrying = carrying_with(
            units_to_json(&snapshot_units(&g.snapshot)),
            res_json(&BTreeMap::new()),
            g.carrying.get("collect"),
        );
        write_carrying(&state.pool, g.id, &carrying).await?;
    }
    let carrying = json!({ "survived": units_to_json(&survived), "loot": res_json(&loot) });
    write_carrying(&state.pool, e.id, &carrying).await?;
    return_home(state, e, &survived).await
}

// ---------------------------------------------------------------- 战斗结算

async fn do_combat(state: &Ctx, e: &Exp, tile: &TileInfo) -> Result<(), ApiError> {
    // 寇记录只对 status=4 的据点有效（对齐 Java `tile.status == 4 ? findByTile : null`），
    // 避免残留在野地上的旧 kou 行污染普通战斗的守军与征服判定。
    let kou = if tile.status == 4 {
        kou_at(state, tile.id).await?
    } else {
        None
    };
    let is_conquer = e.kind == TYPE_CONQUER;
    let conquest = is_conquer && (kou.is_some() || tile.status == 2);

    let mut snap: BattleSnapshot = read_battle_snapshot(&e.snapshot)?;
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

    let defender = build_defender(state, tile, kou.as_ref(), target_city.as_ref(), conquest, e.kind).await?;
    snap.defender = defender;

    let seed = if e.seed != 0 {
        e.seed
    } else {
        Utc::now().timestamp_nanos_opt().unwrap_or(0)
    };

    // 出发城市：进攻方 playerId（道具/经验归属）与城市缺失时兜底结束出征。
    let Some(owner) = db::find_city(&state.pool, e.city_id).await? else {
        return finish(&state.pool, e.id).await;
    };
    // 侦查情报在开战时冻结，战斗结束随战报落库（对齐 Java `buildScoutIntel`）。
    let intel = if e.kind == TYPE_RECON {
        Some(build_scout_intel(state, tile, &snap, target_city.as_ref()).await?)
    } else {
        None
    };
    let base_payload = live_base_payload(state, e, tile, &snap);
    let report_id: i64 = sqlx::query_scalar(
        "INSERT INTO battle_report(city_id, type, seed, payload, created_at) \
         VALUES($1, $2, $3, $4::jsonb, now()) RETURNING id",
    )
    .bind(e.city_id)
    .bind(e.kind as i16)
    .bind(seed)
    .bind(base_payload.to_string())
    .fetch_one(&state.pool)
    .await?;

    sqlx::query("UPDATE expedition SET status = 'FIGHTING' WHERE id = $1")
        .bind(e.id)
        .execute(&state.pool)
        .await?;

    let lb = crate::live::LiveBattle {
        expedition: e.clone(),
        tile: tile.clone(),
        kou,
        snapshot: snap,
        seed,
        report_id,
        city_id: e.city_id,
        player_id: owner.player_id,
        base_payload,
        intel,
        engine: ag_domain::BattleEngine::new(),
        pending: HashMap::new(),
        ready_at: 0,
        next_round_at: 0,
        phase: "QUEUED".to_string(),
        queue_position: 0,
    };
    crate::live::enqueue(state, lb).await
}

/// 实时战斗开局战报基础字段（对齐 Java `liveBasePayload`）：
/// 回合/存活/live 由 `crate::live::write_report` 持续覆盖。
fn live_base_payload(state: &Ctx, e: &Exp, tile: &TileInfo, snap: &BattleSnapshot) -> Value {
    let attacker: Vec<Value> = snap
        .attacker
        .units
        .iter()
        .map(|u| {
            let tt = u.troop_type as i64;
            json!({
                "type": tt,
                "name": troop_name(state, tt),
                "count": u.count,
                "loss": 0,
                "survived": u.count,
            })
        })
        .collect();
    let defender: Vec<Value> = snap
        .defender
        .units
        .iter()
        .map(|u| {
            let tt = u.troop_type as i64;
            json!({
                "type": tt,
                "name": troop_name(state, tt),
                "count": u.count,
                "loss": 0,
            })
        })
        .collect();
    json!({
        "expeditionId": e.id,
        "actionType": e.kind,
        "tileId": tile.id,
        "tileX": tile.x,
        "tileY": tile.y,
        "tileLevel": tile.level,
        "defenderName": &snap.defender.name,
        "winner": null,
        "totalRounds": 0,
        "rounds": [],
        "loot": {},
        "drops": {},
        "attacker": attacker,
        "defender": defender,
    })
}

/// 侦查情报快照（逐字段对齐 Java `buildScoutIntel`）。
async fn build_scout_intel(
    state: &Ctx,
    tile: &TileInfo,
    snap: &BattleSnapshot,
    target_city: Option<&db::CityRow>,
) -> Result<Value, ApiError> {
    let mut m = serde_json::Map::new();
    m.insert("tileX".to_string(), json!(tile.x));
    m.insert("tileY".to_string(), json!(tile.y));
    m.insert("tileLevel".to_string(), json!(tile.level));
    m.insert("terrain".to_string(), json!(tile.terrain));
    m.insert("terrainName".to_string(), json!(terrain_name(tile.terrain)));

    let owner_city: Option<db::CityRow> = match target_city {
        Some(c) => Some(c.clone()),
        None => match tile.owner_city_id {
            Some(id) => db::find_city(&state.pool, id).await?,
            None => None,
        },
    };
    let player_name: Option<String> = match &owner_city {
        Some(c) => {
            // 对齐 Java `findMapCities().playerName`：玩家只有 username 一列（player 表无 nickname/name）。
            sqlx::query_scalar("SELECT username FROM player WHERE id = $1")
            .bind(c.player_id)
            .fetch_optional(&state.pool)
            .await?
        }
        None => None,
    };

    let (target_kind, target_kind_label) = if target_city.is_some() {
        ("city", "玩家城市")
    } else if tile.status == 4 {
        ("kou", "寇据点")
    } else if tile.owner_city_id.is_some() {
        ("ownedWildland", "有主野地")
    } else {
        ("wildland", "无主野地")
    };
    m.insert("targetKind".to_string(), json!(target_kind));
    m.insert("targetKindLabel".to_string(), json!(target_kind_label));

    if let Some(city) = &owner_city {
        m.insert(
            "city".to_string(),
            json!({
                "cityId": city.id,
                "cityName": &city.name,
                "playerId": city.player_id,
                "playerName": player_name,
                "townhallLevel": city.townhall_level,
            }),
        );
        if let Some(tc) = target_city {
            m.insert(
                "cityResources".to_string(),
                json!({
                    "food": tc.food,
                    "stone": tc.stone,
                    "oil": tc.oil,
                    "rare": tc.rare,
                    "gold": tc.gold,
                }),
            );
            m.insert("population".to_string(), json!(tc.population));
        }
    }

    let units: Vec<Value> = snap
        .defender
        .units
        .iter()
        .filter(|u| troop_known(state, u.troop_type as i64))
        .map(|u| {
            let tt = u.troop_type as i64;
            json!({ "troopType": tt, "name": troop_name(state, tt), "count": u.count })
        })
        .collect();
    m.insert("units".to_string(), Value::Array(units));

    let officer = match &snap.defender.officer {
        Some(o) => {
            let mut om = json!(o);
            if om.get("skills").map(Value::is_null).unwrap_or(true) {
                om["skills"] = json!([]);
            }
            om
        }
        None => Value::Null,
    };
    m.insert("officer".to_string(), officer);

    // 容错：历史脏数据可能带越界阵法 id，找不到按普通阵处理（与引擎一致）。
    let formation_name = state
        .cfg
        .formations
        .iter()
        .find(|f| f["id"].as_i64() == Some(snap.defender.formation_id as i64))
        .and_then(|f| f["name"].as_str())
        .unwrap_or("普通");
    m.insert(
        "formation".to_string(),
        json!({
            "id": snap.defender.formation_id,
            "name": formation_name,
            "level": snap.defender.formation_level,
        }),
    );
    m.insert(
        "techs".to_string(),
        json!(snap.defender.techs.clone().unwrap_or_default()),
    );

    if snap.defender.wall_hp > 0 {
        m.insert(
            "wall".to_string(),
            json!({ "hp": snap.defender.wall_hp, "armor": snap.defender.wall_armor }),
        );
    }
    let defense: Vec<Value> = snap
        .defender
        .defense
        .clone()
        .unwrap_or_default()
        .iter()
        .map(|d| {
            json!({
                "name": d.name,
                "count": d.count,
                "atk": d.atk,
                "armor": d.armor,
                "hp": d.hp,
                "range": d.range,
            })
        })
        .collect();
    m.insert("defense".to_string(), Value::Array(defense));
    m.insert(
        "defenderTechNote".to_string(),
        json!("城防/城墙在侦查战中不参战；已获取到的字段来自守军快照"),
    );
    Ok(Value::Object(m))
}

/// 实时战斗结束结算（逐项对齐 Java `ExpeditionSettleService.settleLiveBattle`）。
///
/// 由 `crate::live::finish` 调用；本函数只读 `lb.engine` 的最终结果，不修改内存态。
pub async fn settle_live_battle(
    state: &Ctx,
    lb: &crate::live::LiveBattle,
    r: &ag_domain::BattleReport,
) -> Result<(), ApiError> {
    let e = &lb.expedition;
    let tile = &lb.tile;
    let snap = &lb.snapshot;
    let kou_at_target = lb.kou.as_ref();
    let is_raid = e.kind == TYPE_RAID;
    let is_conquer = e.kind == TYPE_CONQUER;
    let win = r.winner == "ATTACKER";

    // 幸存编成（按快照编成逐兵种扣损，同兵种合并）
    let mut survived: BTreeMap<i64, i64> = BTreeMap::new();
    for u in &snap.attacker.units {
        let tt = u.troop_type as i64;
        let loss = r
            .attacker_loss_by_type
            .get(&u.troop_type)
            .copied()
            .unwrap_or(0);
        let left = (u.count - loss).max(0);
        if left > 0 {
            *survived.entry(tt).or_insert(0) += left;
        }
    }

    // 战利品：掠夺（寇表/野地公式）、征服寇据点（寇表 + 断城）
    let mut loot: BTreeMap<String, i64> = BTreeMap::new();
    if win && is_raid {
        loot = match kou_at_target {
            Some(k) => kou_raid(state, k, &survived),
            None => wildland_loot(state, tile.terrain, tile.level, &survived),
        };
    }
    if win && is_conquer {
        if let Some(k) = kou_at_target {
            loot = kou_conquer(state, k, &survived);
            // 与 Java KouMapper.markBroken 一致：清空快照、城墙破损、2 小时后整点重刷。
            sqlx::query(
                "UPDATE kou SET broken = TRUE, broken_since = now(), wall_state = 0.3, \
                 troops_snapshot = '{}'::jsonb, officer_snapshot = '{}'::jsonb, \
                 defense_snapshot = '{}'::jsonb, next_respawn_at = now() + interval '2 hours' \
                 WHERE tile_id = $1",
            )
            .bind(tile.id)
            .execute(&state.pool)
            .await?;
        }
    }

    // 被攻击城市（PVP / 城战）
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
    let city_conquest = win && is_conquer && kou_at_target.is_none() && target_city.is_some();
    if city_conquest {
        let tc = target_city.as_ref().expect("city_conquest 已保证存在");
        loot = city_loot(state, tc, &survived);
        // punish_city = Java 的 updateResources + downgradeHighestBuilding + updatePops(0,0,0)。
        punish_city(state, tc, &loot).await?;
    }
    // 无主野地征服 → 归己方已占领野地（PVP 城市征服不占城）
    // 对齐 Java `TileMapper.updateStatus(id, 3, …)`：按当前等级设定掉级时间 +36/48/72h。
    if win && is_conquer && kou_at_target.is_none() && !city_conquest {
        sqlx::query(
            "UPDATE tile SET status = 3, owner_city_id = $2, captured_at = now(), \
                 next_decay_at = now() + CASE WHEN level >= 8 THEN INTERVAL '36 hours' \
                                              WHEN level >= 5 THEN INTERVAL '48 hours' \
                                              ELSE INTERVAL '72 hours' END \
             WHERE id = $1",
        )
        .bind(tile.id)
        .bind(e.city_id)
        .execute(&state.pool)
        .await?;
    }
    // PVP：守方城市部队按战损扣除，清零行删除
    if let Some(tc) = &target_city {
        for (troop, lost) in &r.defender_loss_by_type {
            if *lost <= 0 || !troop_known(state, *troop as i64) {
                continue;
            }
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
        sqlx::query("DELETE FROM city_unit WHERE city_id = $1 AND unit_count <= 0")
            .bind(tc.id)
            .execute(&state.pool)
            .await?;

        // 城防持久化（设计 09-战斗系统「战斗后状态」/ TC-BTL-004/005）：
        // 城防武器战损持久保留、需从 0 重建；城墙归零进入破损状态（下一场 60% 最大血量）。
        let final_state = lb.engine.state();
        if snap.defender.defense.is_some() {
            let mut alive: BTreeMap<String, i64> = BTreeMap::new();
            if let Some(units) = final_state.get("units").and_then(|v| v.as_array()) {
                for u in units {
                    if u.get("defenseWeapon").and_then(|v| v.as_bool()) == Some(true) {
                        let name = u.get("name").and_then(|v| v.as_str()).unwrap_or_default();
                        let count = u.get("count").and_then(|v| v.as_i64()).unwrap_or(0);
                        *alive.entry(name.to_string()).or_insert(0) += count.max(0);
                    }
                }
            }
            for def in &state.cfg.defenses {
                let id = def["id"].as_i64().unwrap_or(0);
                let name = def["name"].as_str().unwrap_or_default();
                if id <= 0 || name.is_empty() {
                    continue;
                }
                let left = alive.get(name).copied().unwrap_or(0);
                sqlx::query(
                    "UPDATE city_defense SET count = $3 WHERE city_id = $1 AND weapon = $2",
                )
                .bind(tc.id)
                .bind(id as i16)
                .bind(left.max(0) as i32)
                .execute(&state.pool)
                .await?;
            }
            // 打空的武器行直接删除，避免城防列表出现 0 计数占位。
            sqlx::query("DELETE FROM city_defense WHERE city_id = $1 AND count <= 0")
                .bind(tc.id)
                .execute(&state.pool)
                .await?;
        }
        if snap.defender.wall_hp > 0 {
            let wall_hp = final_state
                .get("wall")
                .and_then(|w| w.get("hp"))
                .and_then(|v| v.as_i64())
                .unwrap_or(1);
            if wall_hp <= 0 {
                sqlx::query(
                    "UPDATE city SET wall_broken = TRUE WHERE id = $1 AND wall_broken = FALSE",
                )
                .bind(tc.id)
                .execute(&state.pool)
                .await?;
            }
        }
    }

    // 军官道具掉落（胜方掠夺/征服）：5%/10%，寇等级≥5 再 5% 真传卷
    let owner = db::find_city(&state.pool, e.city_id).await?;
    let mut drops: BTreeMap<String, i64> = BTreeMap::new();
    if win && (is_raid || is_conquer) {
        if let Some(owner) = &owner {
            let kou_level = kou_at_target.map(|k| k.level).unwrap_or(0);
            let mut to_grant: Vec<i64> = Vec::new();
            for (item, pct) in [
                (ITEM_JIANGXING, 5u32),
                (ITEM_BINGSHU, 5),
                (ITEM_POGE, 5),
                (ITEM_WUDAO, 5),
                (ITEM_YANWU, 5),
                (ITEM_ZHANGONG, 10),
            ] {
                if rand::random::<u32>() % 100 < pct {
                    to_grant.push(item);
                }
            }
            if kou_level >= 5 && rand::random::<u32>() % 100 < 5 {
                to_grant.push(ITEM_ZHENCHUAN);
            }
            for item in to_grant {
                grant_item(state, owner.player_id, item).await?;
                *drops.entry(item_name(state, item)).or_insert(0) += 1;
            }
        }
    }

    // 医院战损：进攻方归出发城，防守方归目标城/野地归属城
    let defender_city: Option<db::CityRow> = if tile.status == 2 {
        target_city.clone()
    } else if let Some(oid) = tile.owner_city_id {
        db::find_city(&state.pool, oid).await?
    } else {
        None
    };
    let at = Utc::now();
    let attacker_losses: Vec<(i64, i64)> = r
        .attacker_loss_by_type
        .iter()
        .map(|(t, c)| (*t as i64, *c))
        .collect();
    crate::hospital::record_losses(state, e.city_id, &attacker_losses, at).await?;
    if let Some(dc) = &defender_city {
        let defender_losses: Vec<(i64, i64)> = r
            .defender_loss_by_type
            .iter()
            .map(|(t, c)| (*t as i64, *c))
            .collect();
        crate::hospital::record_losses(state, dc.id, &defender_losses, at).await?;
    }

    // 带队军官经验：胜 100+目标等级×20，败 20；侦查/运输不发
    let mut officer_exp_gain = 0i64;
    if (is_raid || is_conquer) && snap.attacker_officer_id.is_some() {
        if let Some(owner) = &owner {
            let oid = snap.attacker_officer_id.expect("已判空");
            // 对齐 Java awardOfficerExp：军官不存在时不发经验、战报记 0。
            let exists: Option<i64> = sqlx::query_scalar("SELECT id FROM officer WHERE id = $1")
                .bind(oid)
                .fetch_optional(&state.pool)
                .await?;
            if exists.is_some() {
                let target_level = kou_at_target.map(|k| k.level).unwrap_or(tile.level.max(1));
                let exp = if win {
                    100 + target_level.max(1) * 20
                } else {
                    20
                };
                let mut tx = state.pool.begin().await?;
                crate::phantom::award_officer_exp(&mut tx, owner.player_id, e.city_id, oid, exp)
                    .await?;
                tx.commit().await?;
                officer_exp_gain = exp;
            }
        }
    }

    // 战报 payload（对齐 Java buildPayload + officerExpGain + intel + live + punishment）
    let attacker_units: Vec<Value> = snap
        .attacker
        .units
        .iter()
        .map(|u| {
            let tt = u.troop_type as i64;
            json!({
                "type": tt,
                "name": troop_name(state, tt),
                "count": u.count,
                "loss": r.attacker_loss_by_type.get(&u.troop_type).copied().unwrap_or(0),
                "survived": survived.get(&tt).copied().unwrap_or(0),
            })
        })
        .collect();
    let defender_units: Vec<Value> = snap
        .defender
        .units
        .iter()
        .map(|u| {
            let tt = u.troop_type as i64;
            json!({
                "type": tt,
                "name": troop_name(state, tt),
                "count": u.count,
                "loss": r.defender_loss_by_type.get(&u.troop_type).copied().unwrap_or(0),
            })
        })
        .collect();
    let mut payload = json!({
        "expeditionId": e.id,
        "actionType": e.kind,
        "tileId": tile.id,
        "tileX": tile.x,
        "tileY": tile.y,
        "tileLevel": tile.level,
        "winner": &r.winner,
        "totalRounds": r.total_rounds,
        "defenderName": &snap.defender.name,
        "battlefield": &r.battlefield,
        "panels": &r.panels,
        "rounds": &r.rounds,
        "lossReport": &r.loss_report,
        "attacker": attacker_units,
        "defender": defender_units,
        "loot": &loot,
        "drops": &drops,
        "officerExpGain": officer_exp_gain,
    });

    let live = json!({
        "status": "FINISHED",
        "phase": "FINISHED",
        "prepSeconds": crate::live::PREP_SECONDS,
        "roundSeconds": crate::live::ROUND_SECONDS,
        "round": r.total_rounds,
        "maxRounds": snap.max_rounds,
        "winner": &r.winner,
        "readyAt": 0,
        "nextRoundAt": 0,
        "queuePosition": 0,
    });
    if e.kind == TYPE_RECON {
        let mut intel = lb.intel.clone().unwrap_or_else(|| json!({}));
        if let Some(obj) = intel.as_object_mut() {
            let available = !survived.is_empty();
            obj.insert("available".to_string(), json!(available));
            if !available {
                obj.insert(
                    "reason".to_string(),
                    json!("进攻方全灭，情报未回传"),
                );
            } else {
                obj.insert(
                    "result".to_string(),
                    json!(if win { "侦查成功" } else { "情报已回传" }),
                );
            }
        }
        payload["intel"] = intel;
    }
    payload["live"] = live;
    payload["viewerSide"] = json!("ATTACKER");
    if city_conquest {
        payload["punishment"] = json!({
            "cityKept": true,
            "populationCleared": true,
            "highestBuildingDowngraded": true,
        });
    }

    sqlx::query("UPDATE battle_report SET payload = $2::jsonb WHERE id = $1")
        .bind(lb.report_id)
        .bind(payload.to_string())
        .execute(&state.pool)
        .await?;

    // 防守方镜像战报（仅当被攻击城不是出发城）
    if let Some(dc) = &defender_city {
        if dc.id != e.city_id {
            let mut mirror = payload.clone();
            mirror["viewerSide"] = json!("DEFENDER");
            mirror["mirrorOf"] = json!(lb.report_id);
            let inserted: Result<Option<i64>, sqlx::Error> = sqlx::query_scalar(
                "INSERT INTO battle_report(city_id, type, seed, payload, created_at) \
                 VALUES($1, $2, $3, $4::jsonb, now()) RETURNING id",
            )
            .bind(dc.id)
            .bind(e.kind as i16)
            .bind(e.seed)
            .bind(mirror.to_string())
            .fetch_optional(&state.pool)
            .await;
            match inserted {
                Ok(Some(mid)) => {
                    let _ = state.ws_tx.send(json!({ "id": mid, "type": e.kind }).to_string());
                }
                Ok(None) => {}
                Err(err) => tracing::error!(
                    "防守方战报复制失败 reportId={} defenderCityId={}: {err}",
                    lb.report_id,
                    dc.id
                ),
            }
        }
    }

    // 与 Java `writeCarrying` 一致：只写实际掠夺到的资源键，不做五资源补零。
    let carrying = json!({ "survived": units_to_json(&survived), "loot": &loot });
    write_carrying(&state.pool, e.id, &carrying).await?;

    if win && is_conquer && kou_at_target.is_none() && !city_conquest {
        mark_arrived(&state.pool, e.id).await
    } else {
        return_home(state, e, &survived).await
    }
}

fn troop_known(state: &Ctx, troop_type: i64) -> bool {
    state
        .cfg
        .troops
        .iter()
        .any(|t| t["id"].as_i64() == Some(troop_type))
}

fn troop_name(state: &Ctx, troop_type: i64) -> String {
    state
        .cfg
        .troops
        .iter()
        .find(|t| t["id"].as_i64() == Some(troop_type))
        .and_then(|t| t["name"].as_str())
        .unwrap_or("")
        .to_string()
}

fn item_name(state: &Ctx, item_id: i64) -> String {
    state
        .cfg
        .items
        .iter()
        .find(|v| v["id"].as_i64() == Some(item_id))
        .and_then(|v| v["name"].as_str())
        .unwrap_or("")
        .to_string()
}

/// 道具入库（`player_item` upsert，与 `phantom::grant_item_tx` 同语义）。
async fn grant_item(state: &Ctx, player_id: i64, item_type: i64) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO player_item(player_id, item_type, count) VALUES($1, $2, 1) \
         ON CONFLICT (player_id, item_type) DO UPDATE SET count = player_item.count + 1",
    )
    .bind(player_id)
    .bind(item_type as i16)
    .execute(&state.pool)
    .await?;
    Ok(())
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
    let mult = if kou.coastal { 2 } else { 1 };
    let base = KOU_LOOT[idx] * mult;
    let gold_base = KOU_GOLD[idx] * mult;
    let mut out = BTreeMap::new();
    for key in RES_KEYS {
        let b = if key == "gold" { gold_base } else { base };
        let per = b.min(cap);
        if per > 0 {
            out.insert(key.to_string(), per);
        }
    }
    out
}

fn wildland_loot(
    state: &Ctx,
    terrain: i64,
    level: i64,
    survived: &BTreeMap<i64, i64>,
) -> BTreeMap<String, i64> {
    // 对齐 Java `rollLoot(terrain, level, survived)`：按地形选资源种类、难度区间 [lo, hi)
    // 与 0.7~1.3 随机浮动，总上限 = 幸存部队总负重（返程不再扣油）。
    let kinds: Vec<&str> = match terrain {
        1 | 4 => vec!["food"],
        2 => vec!["stone"],
        5 => vec!["rare"],
        6 => vec!["oil"],
        3 => vec!["food", "stone", "oil", "rare"],
        7 => vec!["rare", "stone"],
        8 => vec!["rare", "oil"],
        _ => Vec::new(),
    };
    let hi = (50_000i64).min(
        ((1000.0 * (level.max(1) as f64).powf(1.7) / 100.0).round() as i64) * 100,
    );
    let lo = hi / 10;
    let cap = load_of(state, survived);
    let mut out = BTreeMap::new();
    if kinds.is_empty() {
        return out;
    }
    let mut rng = rand::thread_rng();
    let mut total = 0i64;
    for k in kinds {
        let b = lo + ((hi - lo) as f64 * rng.gen::<f64>()) as i64;
        let mut amount = (b as f64 * (0.7 + rng.gen::<f64>() * 0.6)).floor() as i64;
        if total + amount > cap {
            amount = (cap - total).max(0);
        }
        if amount > 0 {
            out.insert(k.to_string(), amount);
            total += amount;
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
    attack_type: i64,
) -> Result<ag_domain::Side, ApiError> {
    let mut side = ag_domain::Side::default();
    if let Some(k) = kou {
        side.name = Some("寇".into());
        side.formation_id = k.formation_id as i32;
        side.formation_level = 1;
        // 寇快照同样要过 PVE 参战兵种 + 地形开放校验（Java buildDefender 397-415）。
        if !k.broken {
            for (t, c) in units_map(&k.troops) {
                if c > 0
                    && is_pve_combat_unit(state, t)
                    && (k.coastal || is_wildland_troop_allowed(t, k.level, tile.terrain))
                {
                    side.units.push(unit(t, c));
                }
            }
        }
        if side.units.is_empty() && !k.broken {
            // 兜底：寇用寇的兵力区间（Java kouRespawnService.randomTroops）。
            for (t, c) in random_kou_troops(state, k.level, k.coastal) {
                if c > 0 && is_pve_combat_unit(state, t) {
                    side.units.push(unit(t, c));
                }
            }
        }
        side.officer = if k.broken {
            None
        } else if let Some(o) = officer_from_snapshot(&k.officer) {
            Some(o)
        } else {
            let generated = random_kou_officer(k.level);
            officer_from_snapshot(&generated)
        };
        if let Some(o) = &side.officer {
            let nm = o.name.clone().unwrap_or_default();
            side.name = Some(format!("寇·Lv{}·{}", k.level, nm));
        }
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
        // 城市中心「防御部署」：按战斗类型（1 侦查 / 2 掠夺 / 3 征服）读取防御阵法与参战部队。
        // 未配置时保持旧口径：全部驻军 + 普通阵。
        let plan = sqlx::query(
            "SELECT formation_id::bigint AS fid, units::text AS units FROM city_guard_plan \
             WHERE city_id = $1 AND battle_type = $2",
        )
        .bind(city.id)
        .bind(attack_type as i16)
        .fetch_optional(&state.pool)
        .await?;
        use sqlx::Row;
        let mut planned: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
        if let Some(r) = plan {
            let fid: i64 = r.get("fid");
            if fid > 0 {
                let lv: Option<i64> = sqlx::query_scalar(
                    "SELECT level::bigint FROM player_formation WHERE player_id = $1 AND formation_id = $2",
                )
                .bind(city.player_id)
                .bind(fid as i16)
                .fetch_optional(&state.pool)
                .await?;
                if let Some(lv) = lv {
                    side.formation_id = fid as i32;
                    side.formation_level = lv.max(1) as i32;
                }
            }
            let units: Value = serde_json::from_str(&r.get::<String, _>("units")).unwrap_or(json!({}));
            if let Some(obj) = units.as_object() {
                for (k, v) in obj {
                    if let Ok(t) = k.parse::<i64>() {
                        let c = v.as_i64().unwrap_or(0);
                        if c > 0 {
                            planned.insert(t, c);
                        }
                    }
                }
            }
        }
        let stock = db::city_units(&state.pool, city.id).await?;
        if planned.is_empty() {
            for (t, c) in stock {
                if c > 0 {
                    side.units.push(unit(t, c));
                }
            }
        } else {
            for (t, c) in stock {
                if let Some(&want) = planned.get(&t) {
                    let n = want.min(c);
                    if n > 0 {
                        side.units.push(unit(t, n));
                    }
                }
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
                // 设计 09-战斗系统：城墙被打穿后进入破损状态，之后每场按 60% 最大血量。
                if city.wall_broken {
                    side.wall_hp = ((side.wall_hp as f64) * 0.6).round() as i64;
                }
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

    // 普通野地守军：按等级 + 地形生成（Java KouRespawnService.randomWildlandTroops）。
    // 海洋类地形（海洋 3 / 海底森林 7 / 海底油田 8）只刷海军 + 空军；陆地刷陆军 + 空军。
    let level = tile.level.clamp(1, 10);
    side.name = Some("野地守军".into());
    side.formation_id = 0;
    side.formation_level = 1;
    for (t, c) in random_wildland_troops(state, level, tile.terrain) {
        if c > 0 {
            side.units.push(unit(t, c));
        }
    }
    if let Some(o) = officer_from_snapshot(&crate::officer::random_field_officer(level)) {
        let nm = o.name.clone().unwrap_or_default();
        side.name = Some(format!("野地守军·{nm}"));
        side.officer = Some(o);
    }
    let tech = wildland_tech_level(level) as i32;
    let mut techs = BTreeMap::new();
    for key in ["武器", "装甲", "火控", "推进", "生命"] {
        techs.insert(key.to_string(), tech);
    }
    side.techs = Some(techs);
    Ok(side)
}

// ---------------------------------------------------------------- 守军生成（口径对齐 KouRespawnService）

/// 野地守军基础兵数区间（第一章守军生成表），3 级起再乘强度系数。
const WILDLAND_COUNTS: [(i64, i64); 10] = [
    (19, 31),
    (34, 56),
    (63, 106),
    (119, 200),
    (219, 375),
    (406, 688),
    (750, 1_250),
    (1_375, 2_313),
    (2_500, 4_375),
    (9_375, 12_500),
];

/// 寇守军兵力区间（13.6）。
const KOU_COUNTS: [(i64, i64); 10] = [
    (2_000, 2_500),
    (3_500, 4_500),
    (6_000, 7_500),
    (9_000, 11_000),
    (12_000, 15_000),
    (14_000, 17_000),
    (15_000, 19_000),
    (15_000, 20_000),
    (27_800, 37_000),
    (51_300, 68_500),
];

/// 野地守军按等级逐级开放兵种（陆地）。
const WILDLAND_POOLS: [&[i64]; 10] = [
    &[1, 19],
    &[1, 19, 4],
    &[19, 4],
    &[19, 4, 6],
    &[4, 6, 7, 10],
    &[6, 7, 8, 10, 11],
    &[6, 7, 8, 10, 11],
    &[6, 7, 8, 10, 11],
    &[6, 7, 8, 10, 11],
    &[7, 8, 10, 11],
];

/// 海洋野地守军池：只刷海军 + 空军。
const OCEAN_WILDLAND_POOLS: [&[i64]; 10] = [
    &[13, 14],
    &[13, 14, 10],
    &[13, 14, 15, 10],
    &[15, 16, 10, 11],
    &[15, 16, 11],
    &[15, 16, 11],
    &[16, 17, 11],
    &[16, 17, 11],
    &[16, 17, 11],
    &[16, 17, 11],
];

/// 沿海寇海军池。
const COASTAL_SEA_POOLS: [&[i64]; 10] = [
    &[13, 14],
    &[13, 14],
    &[14, 15],
    &[15, 16],
    &[16, 17],
    &[16, 17],
    &[17],
    &[17],
    &[17],
    &[17],
];

/// 海洋类地形：海洋 3 / 海底森林 7 / 海底油田 8。
pub fn is_ocean_terrain(terrain: i64) -> bool {
    matches!(terrain, 3 | 7 | 8)
}

/// 野地守军科技：1~5 级无科技，6~10 级为 Lv1~Lv5。
pub fn wildland_tech_level(level: i64) -> i64 {
    let lv = level.clamp(1, 10);
    if lv <= 5 {
        0
    } else {
        lv - 5
    }
}

/// 野地守军兵种上限：6 级以上最多 4 个，1~5 级最多 2 个。
fn wildland_max_types(level: i64) -> i64 {
    if level.clamp(1, 10) >= 6 {
        4
    } else {
        2
    }
}

/// 野地守军总兵力区间（已含 3 级起的新政加成）。
pub fn wildland_troop_range(level: i64) -> (i64, i64) {
    let lv = level.clamp(1, 10);
    let base = WILDLAND_COUNTS[(lv - 1) as usize];
    let mult = if lv <= 2 {
        1.0
    } else if lv <= 6 {
        1.5
    } else if lv <= 9 {
        1.8
    } else {
        2.0
    };
    if mult == 1.0 {
        base
    } else {
        (
            (base.0 as f64 * mult).round() as i64,
            (base.1 as f64 * mult).round() as i64,
        )
    }
}

/// PVE 参战兵种：陆军/空军/海军，排除侦察机与卡车。
fn is_pve_combat_unit(state: &Ctx, troop_type: i64) -> bool {
    let Some(def) = state
        .cfg
        .troops
        .iter()
        .find(|t| t["id"].as_i64() == Some(troop_type))
    else {
        return false;
    };
    let cat = def["category"].as_str().unwrap_or("");
    let recon = def["recon"].as_bool().unwrap_or(false);
    let name = def["name"].as_str().unwrap_or("");
    (cat == "land" || cat == "air" || cat == "sea") && !recon && name != "卡车"
}

/// 按地形校验守军快照：海洋只允许海军/空军池，陆地只允许陆军/空军池。
pub fn is_wildland_troop_allowed(troop_type: i64, level: i64, terrain: i64) -> bool {
    let lv = level.clamp(1, 10);
    let ocean = is_ocean_terrain(terrain);
    if !ocean && lv >= 3 && troop_type == 1 {
        return false;
    }
    (if ocean {
        OCEAN_WILDLAND_POOLS
    } else {
        WILDLAND_POOLS
    })[(lv - 1) as usize]
        .contains(&troop_type)
}

/// 随机分母：把 total 拆成 n 份正整数，并打乱顺序。
fn random_shares(rng: &mut rand::rngs::StdRng, total: i64, n: usize) -> Vec<i64> {
    let mut shares = vec![0i64; n];
    let mut remaining = total;
    for i in 0..n {
        let left = (n - i - 1) as i64;
        if left == 0 {
            shares[i] = remaining;
            break;
        }
        let max = (remaining - left).max(1);
        let share = 1 + rng.gen_range(0..max);
        shares[i] = share;
        remaining -= share;
    }
    shares.shuffle(rng);
    shares
}

fn new_rng() -> rand::rngs::StdRng {
    use rand::SeedableRng;
    rand::rngs::StdRng::from_entropy()
}

/// 野地守军生成（Java randomWildlandTroops）：总兵力取区间随机，先按等级/地形选 N 个不同兵种，
/// 再随机切分总兵力；海洋地形只刷海军 + 空军。
pub fn random_wildland_troops(state: &Ctx, level: i64, terrain: i64) -> Vec<(i64, i64)> {
    let lv = level.clamp(1, 10);
    let ocean = is_ocean_terrain(terrain);
    let (lo, hi) = wildland_troop_range(lv);
    let mut rng = new_rng();
    let total = lo + rng.gen_range(0..=(hi - lo));
    let mut candidates: Vec<i64> = (if ocean {
        OCEAN_WILDLAND_POOLS
    } else {
        WILDLAND_POOLS
    })[(lv - 1) as usize]
        .to_vec();
    if !ocean && lv >= 3 {
        candidates.retain(|id| *id != 1); // 步兵只允许陆地 1~2 级野地
    }
    if candidates.is_empty() {
        candidates.push(if ocean {
            13
        } else if lv >= 3 {
            19
        } else {
            1
        });
    }
    candidates.shuffle(&mut rng);
    let type_count = (wildland_max_types(lv) as usize).min(candidates.len());
    let mut out: Vec<(i64, i64)> = Vec::new();
    if total < type_count as i64 {
        for t in candidates.iter().take(total as usize) {
            out.push((*t, 1));
        }
    } else {
        let shares = random_shares(&mut rng, total, type_count);
        for (i, t) in candidates.iter().take(type_count).enumerate() {
            out.push((*t, shares[i]));
        }
    }
    out.retain(|(t, c)| *c > 0 && is_pve_combat_unit(state, *t));
    out
}
/// 寇守军生成（Java randomTroops）：陆地池 + 沿海寇 25%~40% 海军。
pub fn random_kou_troops(state: &Ctx, level: i64, coastal: bool) -> Vec<(i64, i64)> {
    let lv = level.clamp(1, 10);
    let (lo, hi) = KOU_COUNTS[(lv - 1) as usize];
    let mut rng = new_rng();
    let mut total = lo + rng.gen_range(0..=(hi - lo));
    let mut out: Vec<(i64, i64)> = Vec::new();
    if coastal {
        let sea_pool = COASTAL_SEA_POOLS[(lv - 1) as usize];
        let sea_type = sea_pool[rng.gen_range(0..sea_pool.len())];
        let sea_count = ((total as f64) * (0.25 + rng.gen::<f64>() * 0.15))
            .round()
            .max(1.0) as i64;
        let sea_count = sea_count.min(total);
        out.push((sea_type, sea_count));
        total -= sea_count;
    }
    let pool = WILDLAND_POOLS[(lv - 1) as usize];
    while total > 0 {
        let t = pool[rng.gen_range(0..pool.len())];
        let cap = total.min(100);
        let n = 1 + rng.gen_range(0..cap);
        match out.iter_mut().find(|(x, _)| *x == t) {
            Some((_, c)) => *c += n,
            None => out.push((t, n)),
        }
        total -= n;
    }
    out
}

/// 寇将兜底生成（Java KouRespawnService.randomOfficer，13.12）。
fn random_kou_officer(level: i64) -> Value {
    let mut rng = new_rng();
    let lv = level.max(1);
    let star = (1 + lv / 2).min(5);
    let count = if star <= 3 {
        let pct = [5, 10, 20][(star.clamp(1, 3) - 1) as usize];
        if rng.gen_range(0..100) < pct {
            1
        } else {
            0
        }
    } else {
        let mut c = 1;
        if star == 4 && rng.gen_range(0..100) < 20 {
            c += 1;
        }
        if star == 5 {
            if rng.gen_range(0..100) < 40 {
                c += 1;
            }
            if rng.gen_range(0..100) < 15 {
                c += 1;
            }
        }
        c
    };
    let mut pool: Vec<i64> = (1..=12).collect();
    pool.shuffle(&mut rng);
    let skills: Vec<Value> = pool
        .iter()
        .take(count.min(3))
        .map(|id| json!({ "id": id, "level": 1 }))
        .collect();
    // Java: (char)('甲' + nextInt(10)) —— 码点连续，不是汉字甲子顺序。
    let mark = char::from_u32(0x7532 + rng.gen_range(0..10u32)).unwrap_or('甲');
    json!({
        "name": format!("寇将·{}{}", mark, lv),
        "star": star,
        "str": 10 + lv * 8,
        "wis": 10 + lv * 5,
        "lead": 10 + lv * 8,
        "skills": skills,
    })
}

/// 寇城防（Java KouRespawnService.randomDefense）：城墙等级 = 寇等级，5 类城防按等级线性。
pub fn random_kou_defense(level: i64) -> Value {
    let lv = level.clamp(1, 10);
    json!({
        "wallLevel": lv,
        "weapons": {
            "碉堡": lv * 150,
            "反坦克炮": lv * 250,
            "防空炮": lv * 250,
            "榴弹炮阵地": lv * 200,
            "岸防导弹": lv * 50,
        }
    })
}

/// 寇 2h 重刷调度（Java KouRespawnTask 每 5 分钟 `respawnDue(100)`）：
/// 扫描 next_respawn_at 到期的寇，整体替换兵力/军官/阵法/城防并把城墙复位满血。
pub async fn respawn_due(state: &Ctx, limit: i64) -> Result<usize, ApiError> {
    use sqlx::Row;
    let rows = sqlx::query(
        "SELECT tile_id::bigint AS tile_id FROM kou WHERE next_respawn_at <= now() \
         ORDER BY next_respawn_at LIMIT $1",
    )
    .bind(limit)
    .fetch_all(&state.pool)
    .await?;
    let mut done = 0usize;
    for r in rows {
        let tile_id: i64 = r.get("tile_id");
        match respawn_one(state, tile_id).await {
            Ok(true) => done += 1,
            Ok(false) => {}
            Err(e) => tracing::warn!("kou respawn failed tile={tile_id}: {e:?}"),
        }
    }
    Ok(done)
}

/// 单个寇重刷（Java KouRespawnService.respawnOne）：沿海判定 → 重抽兵力/军官/阵法/城防 → 满血。
pub async fn respawn_one(state: &Ctx, tile_id: i64) -> Result<bool, ApiError> {
    use sqlx::Row;
    let row = sqlx::query(
        "SELECT k.level::bigint AS level, t.x::bigint AS x, t.y::bigint AS y \
         FROM kou k JOIN tile t ON t.id = k.tile_id WHERE k.tile_id = $1",
    )
    .bind(tile_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some(row) = row else { return Ok(false) };
    let level: i64 = row.get("level");
    let x: i64 = row.get("x");
    let y: i64 = row.get("y");

    // 寇所在地块是平原，沿海 = 周边 2 格（切比雪夫，含斜向）内存在海洋类地块。
    let coastal: bool = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM tile WHERE terrain IN (3, 7, 8) \
         AND abs(x - $1) <= 2 AND abs(y - $2) <= 2)",
    )
    .bind(x)
    .bind(y)
    .fetch_one(&state.pool)
    .await?;

    let troops: serde_json::Map<String, Value> = random_kou_troops(state, level, coastal)
        .into_iter()
        .map(|(t, c)| (t.to_string(), json!(c)))
        .collect();
    let officer = random_kou_officer(level);
    let formation_id = 1 + new_rng().gen_range(0..8i64); // 1~8，避免历史脏数据 9
    let defense = random_kou_defense(level);

    let affected = sqlx::query(
        "UPDATE kou SET wall_state = 1.00, broken = false, broken_since = NULL, \
         troops_snapshot = $2::jsonb, officer_snapshot = $3::jsonb, formation_id = $4, \
         defense_snapshot = $5::jsonb, coastal = $6, next_respawn_at = now() + interval '2 hours' \
         WHERE tile_id = $1",
    )
    .bind(tile_id)
    .bind(Value::Object(troops).to_string())
    .bind(officer.to_string())
    .bind(formation_id as i16)
    .bind(defense.to_string())
    .bind(coastal)
    .execute(&state.pool)
    .await?
    .rows_affected();
    Ok(affected > 0)
}

/// 周三寇刷新（Java KouSpawnService.refreshWeekly，13.1）：删光全部寇 → status=4 地块复位 →
/// 所有无主平原按「距城 5 格内 80%、否则 10%」重新生成寇并标记 status=4。
/// 与 Java 的唯一偏差：阵法取 1~8（Java 用 nextInt(9) 会生成越界 9，导致侦察/出征卡 MOVING）。
pub async fn refresh_weekly(state: &Ctx) -> Result<usize, ApiError> {
    use sqlx::Row;
    let mut tx = state.pool.begin().await?;
    sqlx::query("DELETE FROM kou").execute(&mut *tx).await?;
    // status=4 的寇地块恢复为无主平原后重新参与判定。
    sqlx::query("UPDATE tile SET status = 1 WHERE status = 4")
        .execute(&mut *tx)
        .await?;

    let cities: Vec<(i64, i64)> = sqlx::query(
        "SELECT t.x::bigint AS x, t.y::bigint AS y FROM city c JOIN tile t ON t.id = c.tile_id",
    )
    .fetch_all(&mut *tx)
    .await?
    .iter()
    .map(|r| (r.get::<i64, _>("x"), r.get::<i64, _>("y")))
    .collect();

    let plains: Vec<(i64, i64, i64, i64)> = sqlx::query(
        "SELECT id::bigint AS id, x::bigint AS x, y::bigint AS y, level::bigint AS level \
         FROM tile WHERE status = 1 AND terrain = 1 ORDER BY id",
    )
    .fetch_all(&mut *tx)
    .await?
    .iter()
    .map(|r| {
        (
            r.get::<i64, _>("id"),
            r.get::<i64, _>("x"),
            r.get::<i64, _>("y"),
            r.get::<i64, _>("level"),
        )
    })
    .collect();

    let plain_count = plains.len();
    let mut rng = new_rng();
    let mut spawned = 0usize;
    for (tile_id, x, y, level) in plains {
        let near = cities
            .iter()
            .any(|(cx, cy)| (x - cx).abs().max((y - cy).abs()) <= 5);
        let chance = if near { 0.8 } else { 0.1 };
        if rng.gen::<f64>() >= chance {
            continue;
        }
        let coastal: bool = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM tile WHERE terrain IN (3, 7, 8) \
             AND abs(x - $1) <= 2 AND abs(y - $2) <= 2)",
        )
        .bind(x)
        .bind(y)
        .fetch_one(&mut *tx)
        .await?;
        let troops: serde_json::Map<String, Value> = random_kou_troops(state, level, coastal)
            .into_iter()
            .map(|(t, c)| (t.to_string(), json!(c)))
            .collect();
        let officer = random_kou_officer(level);
        let formation_id = 1 + rng.gen_range(0..8i64);
        let defense = random_kou_defense(level);
        sqlx::query(
            "INSERT INTO kou(tile_id, level, next_respawn_at, troops_snapshot, officer_snapshot, \
             formation_id, defense_snapshot, source, coastal) \
             VALUES($1, $2, now() + interval '2 hours', $3::jsonb, $4::jsonb, $5, $6::jsonb, 1, $7)",
        )
        .bind(tile_id)
        .bind(level as i16)
        .bind(Value::Object(troops).to_string())
        .bind(officer.to_string())
        .bind(formation_id as i16)
        .bind(defense.to_string())
        .bind(coastal)
        .execute(&mut *tx)
        .await?;
        let marked = sqlx::query("UPDATE tile SET status = 4 WHERE id = $1 AND status = 1")
            .bind(tile_id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if marked > 0 {
            spawned += 1;
        }
    }
    tx.commit().await?;
    tracing::info!(
        "schedule: weekly kou refresh done, {plain_count} plain(s) considered, {spawned} kou spawned"
    );
    Ok(spawned)
}

/// 战斗快照军官 JSON（{name,star,str,wis,lead,skills}）→ 引擎军官；缺字段按 Java 默认 10。
fn officer_from_snapshot(v: &Value) -> Option<ag_domain::Officer> {
    let name = v.get("name").and_then(|n| n.as_str())?;
    let skills: Vec<ag_domain::Skill> = v
        .get("skills")
        .and_then(|s| s.as_array())
        .map(|arr| {
            arr.iter()
                .map(|s| ag_domain::Skill {
                    id: s.get("id").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
                    level: s.get("level").and_then(|x| x.as_i64()).unwrap_or(1) as i32,
                })
                .collect()
        })
        .unwrap_or_default();
    Some(ag_domain::Officer {
        name: Some(name.to_string()),
        mil: v
            .get("str")
            .or_else(|| v.get("mil"))
            .and_then(|x| x.as_i64())
            .unwrap_or(10) as i32,
        scholar: v
            .get("wis")
            .or_else(|| v.get("scholar"))
            .and_then(|x| x.as_i64())
            .unwrap_or(10) as i32,
        logi: v
            .get("lead")
            .or_else(|| v.get("logi"))
            .and_then(|x| x.as_i64())
            .unwrap_or(10) as i32,
        skills: Some(skills),
    })
}
