//! 出征：行军计算、创建、到点结算（野地/寇）、战报落库。
//!
//! MVP 范围：战斗出征（掠夺=2 / 征服=3）打野地与寇；侦察/派遣/运输/采集/调动等类型
//! 与玩家城 PvP 暂未支持（返回明确提示）。战利品曲线为 MVP 简化值（见 `loot_caps`）。

use std::collections::HashMap;

use serde_json::{json, Value};

use ag_domain::{simulate_with_seed, BattleSnapshot};

use crate::error;
use crate::error::ApiError;
use crate::{calc, db, Ctx};

const MARCH_OFFSET: f64 = 1.0 / 24.0;
const TECH_MARCH_SPEED: i64 = 9;
const TECH_MARCH_LOAD: i64 = 11;
const TECH_MARCH_CAP: i64 = 12;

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

fn march_speed(def: &Value) -> f64 {
    def["speed"].as_f64().unwrap_or(1.0).max(1.0)
}
fn march_load(def: &Value) -> i64 {
    def["load"].as_i64().unwrap_or(0)
}
fn march_oil_per_km(def: &Value) -> f64 {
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

pub async fn march_calc(
    state: &Ctx,
    city: &db::CityRow,
    to_tile_id: i64,
    units: &HashMap<i64, i64>,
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

    let mut total: f64 = 0.0;
    let mut sum: f64 = 0.0;
    let mut load: f64 = 0.0;
    let mut oil_per_grid = 0.0;
    for (troop, count) in units {
        let def = state.cfg.troop(*troop);
        let c = *count as f64;
        total += c;
        sum += c / march_speed(def);
        load += march_load(def) as f64 * c;
        oil_per_grid += march_oil_per_km(def) * c;
    }
    if total <= 0.0 {
        return Err(ApiError::param("编队为空"));
    }
    let mut speed = total / sum;
    speed *= 1.0 + 0.10 * (calc::effective_level(state, city, TECH_MARCH_SPEED).await.min(10) as f64);
    load *= 1.0 + 0.10 * (calc::effective_level(state, city, TECH_MARCH_LOAD).await.min(10) as f64);
    let resident_half = to.owner_city_id == Some(city.id);
    let hours = distance / speed * MARCH_OFFSET * if resident_half { 0.5 } else { 1.0 };
    let march_sec = ((hours * 3600.0).ceil() as i64).max(1);
    let (race_name, race_oil_mult, race_unit_cap_mult) = race_multipliers(state, city.player_id).await;
    let oil_cost =
        (oil_per_grid * distance * 2.0 * if resident_half { 0.5 } else { 1.0 } * race_oil_mult).floor() as i64;
    let load = load.round() as i64;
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

/// 前端 units 是 {"兵种": 数量} 的字符串键对象。
pub fn parse_units(body: &Value) -> Result<HashMap<i64, i64>, ApiError> {
    let mut out = HashMap::new();
    let Some(obj) = body["units"].as_object() else {
        return Err(ApiError::param("缺少出征部队"));
    };
    for (k, v) in obj {
        let troop: i64 = k.parse().map_err(|_| ApiError::param("出征部队兵种不合法"))?;
        let count = v.as_i64().unwrap_or(0);
        if count <= 0 {
            return Err(ApiError::param("出征部队数量不合法"));
        }
        out.insert(troop, count);
    }
    if out.is_empty() {
        return Err(ApiError::param("编队为空"));
    }
    Ok(out)
}

pub async fn create(state: &Ctx, player_id: i64, body: &Value) -> Result<Value, ApiError> {
    let kind = body["type"].as_i64().unwrap_or(0);
    if kind != 2 && kind != 3 {
        return Err(ApiError::param("该出征类型暂未支持（当前仅支持掠夺/征服）"));
    }
    let city_id = body["cityId"].as_i64().unwrap_or(0);
    let city = crate::load_owned(state, player_id, city_id).await?;
    let to_tile_id = body["toTileId"].as_i64().unwrap_or(0);
    let to = tile_info(state, to_tile_id)
        .await?
        .ok_or_else(|| ApiError::param("目标地块不存在"))?;
    if to.status == 2 || to.owner_city_id.is_some_and(|id| id != city.id) {
        return Err(ApiError::param("玩家城 PvP 暂未支持"));
    }
    let units = parse_units(body)?;

    for (troop, count) in &units {
        let have: i64 = sqlx::query_scalar(
            "SELECT COALESCE(unit_count,0)::bigint FROM city_unit WHERE city_id = $1 AND unit_type = $2")
            .bind(city.id).bind(*troop as i16).fetch_optional(&state.pool).await?
            .unwrap_or(0);
        if have < *count {
            return Err(ApiError::new(
                error::RESOURCE_SHORTAGE,
                format!(
                    "资源不足: {} 数量不足（需 {count}，现有 {have}）",
                    state.cfg.troop(*troop)["name"].as_str().unwrap_or("")
                ),
            ));
        }
    }

    let march = march_calc(state, &city, to_tile_id, &units).await?;
    if march.carry < 0 {
        return Err(ApiError::new(error::STATE_ERROR, "状态冲突: 装载量不足（负重-石油<0）"));
    }
    if city.oil < march.oil_cost {
        return Err(ApiError::new(error::RESOURCE_SHORTAGE, "资源不足"));
    }
    let cap_mult = march.race_unit_cap_mult;
    let unit_cap: i64 = sqlx::query_scalar::<_, i64>(
        "SELECT COALESCE(MAX(level),0)::bigint FROM building WHERE city_id = $1 AND building_type = 16",
    )
    .bind(city.id)
    .fetch_one(&state.pool)
    .await?
    .min(10);
    let hq_cap = [2500i64, 4500, 7500, 12000, 18000, 25000, 35000, 55000, 80000, 120000];
    let tech_cap = calc::effective_level(state, &city, TECH_MARCH_CAP).await.min(10);
    let cap_limit = (hq_cap[(unit_cap as usize).min(9)] as f64
        * (1.0 + 0.10 * tech_cap as f64)
        * cap_mult) as i64;
    let total: i64 = units.values().sum();
    if total > cap_limit {
        return Err(ApiError::new(
            error::STATE_ERROR,
            format!("状态冲突: 单支部队上限 {cap_limit}，当前编队 {total}"),
        ));
    }

    // 扣兵 + 扣油
    for (troop, count) in &units {
        sqlx::query("UPDATE city_unit SET unit_count = unit_count - $3 WHERE city_id = $1 AND unit_type = $2")
            .bind(city.id).bind(*troop as i16).bind(*count as i32).execute(&state.pool).await?;
    }
    sqlx::query("DELETE FROM city_unit WHERE city_id = $1 AND unit_count <= 0")
        .bind(city.id).execute(&state.pool).await?;
    db::update_city_settle(
        &state.pool, city.id, city.food, city.stone, city.oil - march.oil_cost, city.rare,
        city.gold, city.population, city.working_pop, city.idle_pop,
    )
    .await?;

    let techs = json!({
        "武器": calc::effective_level(state, &city, 6).await,
        "装甲": calc::effective_level(state, &city, 7).await,
        "火控": calc::effective_level(state, &city, 8).await,
        "推进": calc::effective_level(state, &city, 9).await,
        "生命": calc::effective_level(state, &city, 10).await,
    });
    let mut unit_list = Vec::new();
    for (troop, count) in &units {
        unit_list.push(json!({ "troopType": troop, "count": count }));
    }
    let officer = match body["officerId"].as_i64() {
        Some(oid) if oid > 0 => load_officer(state, oid).await?,
        _ => Value::Null,
    };
    let race_id = db::player_race(&state.pool, player_id).await?.unwrap_or(0);
    let formation_id = body["formationId"].as_i64().unwrap_or(1);
    let snapshot = json!({
        "attacker": {
            "name": "部队",
            "raceId": race_id,
            "units": unit_list,
            "formationId": formation_id,
            "formationLevel": 0,
            "officer": officer,
            "techs": techs,
            "defense": [],
            "wallHp": 0,
            "wallArmor": 0,
        },
        "defender": { "name": "守军", "raceId": 0, "units": [], "formationId": 1, "formationLevel": 0, "techs": {}, "defense": [], "wallHp": 0, "wallArmor": 0 },
        "attackerOfficerId": null,
        "conquest": kind == 3,
        "maxRounds": 30
    });

    let idem_key = body["idempotentKey"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("rust-{}-{}", city.id, chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)));
    let seed = (chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0) % 1_000_000_007).abs();
    let now = chrono::Utc::now();
    let arrive_at = now + chrono::Duration::seconds(march.march_sec);
    let carrying = json!({ "units": units });
    let row = sqlx::query(
        "INSERT INTO expedition(idempotent_key, city_id, type, from_tile_id, to_tile_id, \
         composition_snapshot, carrying, seed, status, depart_at, arrive_at) \
         VALUES($1, $2, $3, $4, $5, $6::jsonb, $7::jsonb, $8, 'MOVING', $9, $10) \
         ON CONFLICT (idempotent_key) DO NOTHING RETURNING id",
    )
    .bind(&idem_key)
    .bind(city.id)
    .bind(kind as i16)
    .bind(city.tile_id)
    .bind(to_tile_id)
    .bind(snapshot.to_string())
    .bind(carrying.to_string())
    .bind(seed)
    .bind(now)
    .bind(arrive_at)
    .fetch_optional(&state.pool)
    .await?;
    let Some(row) = row else {
        return Err(ApiError::new(error::IDEMPOTENT_CONFLICT, "重复操作（幂等冲突）: 相同幂等键的出征已存在"));
    };
    use sqlx::Row;
    let id: i64 = row.get("id");
    let mut out = march_json(&march);
    out["expeditionId"] = json!(id);
    out["arriveAt"] = json!(arrive_at.timestamp_millis());
    out["type"] = json!(kind);
    Ok(out)
}

async fn load_officer(state: &Ctx, officer_id: i64) -> Result<Value, ApiError> {
    let row = sqlx::query(
        "SELECT name, str::bigint AS mil, wis::bigint AS scholar, lead::bigint AS logi, skills::text AS skills \
         FROM officer WHERE id = $1",
    )
    .bind(officer_id)
    .fetch_optional(&state.pool)
    .await?;
    use sqlx::Row;
    Ok(row
        .map(|r| {
            let skills: Value = r
                .get::<Option<String>, _>("skills")
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_else(|| json!([]));
            json!({
                "name": r.get::<String, _>("name"),
                "mil": r.get::<i64, _>("mil"),
                "scholar": r.get::<i64, _>("scholar"),
                "logi": r.get::<i64, _>("logi"),
                "skills": skills,
            })
        })
        .unwrap_or(Value::Null))
}

pub async fn list_active(state: &Ctx, player_id: i64, city_id: i64) -> Result<Vec<Value>, ApiError> {
    let city = crate::load_owned(state, player_id, city_id).await?;
    let rows = sqlx::query(
        "SELECT id, type::bigint AS type, from_tile_id, to_tile_id, status, depart_at, arrive_at, return_at, seed \
         FROM expedition WHERE city_id = $1 \
         AND status IN ('MOVING','FIGHTING','RETURNING','RETREATING','ARRIVED') ORDER BY id DESC LIMIT 50",
    )
    .bind(city.id)
    .fetch_all(&state.pool)
    .await?;
    use sqlx::Row;
    Ok(rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64, _>("id"),
                "type": r.get::<i64, _>("type"),
                "fromTileId": r.get::<i64, _>("from_tile_id"),
                "toTileId": r.get::<i64, _>("to_tile_id"),
                "status": r.get::<String, _>("status"),
                "departAt": r.get::<Option<chrono::DateTime<chrono::Utc>>, _>("depart_at").map(|t| t.timestamp_millis()),
                "arriveAt": r.get::<Option<chrono::DateTime<chrono::Utc>>, _>("arrive_at").map(|t| t.timestamp_millis()),
                "returnAt": r.get::<Option<chrono::DateTime<chrono::Utc>>, _>("return_at").map(|t| t.timestamp_millis()),
            })
        })
        .collect())
}

/// 到点结算：MOVING → 战斗 → 战报落库 → DONE（MVP 部队即时回城）。
pub async fn settle_due(state: &Ctx, limit: i64) -> Result<usize, ApiError> {
    let rows = sqlx::query(
        "SELECT id FROM expedition WHERE status = 'MOVING' AND arrive_at <= now() ORDER BY arrive_at LIMIT $1",
    )
    .bind(limit)
    .fetch_all(&state.pool)
    .await?;
    use sqlx::Row;
    let mut done = 0;
    for r in rows.iter() {
        let id: i64 = r.get("id");
        if let Err(e) = settle_one(state, id).await {
            tracing::warn!("结算远征 {id} 失败: {}", e.message);
        } else {
            done += 1;
        }
    }
    Ok(done)
}

async fn settle_one(state: &Ctx, expedition_id: i64) -> Result<(), ApiError> {
    let row = sqlx::query(
        "SELECT id, city_id, type::bigint AS type, to_tile_id, composition_snapshot::text AS snapshot, seed \
         FROM expedition WHERE id = $1 AND status = 'MOVING'",
    )
    .bind(expedition_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some(row) = row else { return Ok(()) };
    use sqlx::Row;
    let city_id: i64 = row.get("city_id");
    let kind: i64 = row.get("type");
    let to_tile_id: i64 = row.get("to_tile_id");
    let seed: i64 = row.get("seed");
    let snapshot: Value = serde_json::from_str(&row.get::<String, _>("snapshot"))
        .map_err(|e| ApiError::state(format!("出征快照损坏: {e}")))?;
    let city = db::find_city(&state.pool, city_id).await?
        .ok_or_else(|| ApiError::state("城市不存在"))?;
    let defender = build_defender(state, &city, to_tile_id).await?;

    let mut snap_value = snapshot.clone();
    snap_value["defender"] = defender;
    let snap: BattleSnapshot = serde_json::from_value(snap_value.clone())
        .map_err(|e| ApiError::state(format!("战斗快照不合法: {e}")))?;
    let report = simulate_with_seed(&snap, seed);

    for (troop, lost) in &report.attacker_loss_by_type {
        if *lost > 0 {
            sqlx::query("UPDATE city_unit SET unit_count = GREATEST(0, unit_count - $3) WHERE city_id = $1 AND unit_type = $2")
                .bind(city_id).bind(*troop as i16).bind(*lost as i32).execute(&state.pool).await?;
        }
    }
    sqlx::query("DELETE FROM city_unit WHERE city_id = $1 AND unit_count <= 0")
        .bind(city_id).execute(&state.pool).await?;

    let attacker_won = report.winner == "ATTACKER";
    if !attacker_won {
        for (troop, lost) in &report.defender_loss_by_type {
            if *lost > 0 {
                sqlx::query(
                    "UPDATE kou SET troops_snapshot = jsonb_set(troops_snapshot, ARRAY[$2::text], \
                     to_jsonb(GREATEST(0, COALESCE((troops_snapshot->>$2)::bigint,0) - $3::bigint))) WHERE tile_id = $1",
                )
                .bind(to_tile_id).bind(troop.to_string()).bind(*lost)
                .execute(&state.pool).await?;
            }
        }
    }

    let mut loot = json!({"food": 0, "stone": 0, "oil": 0, "rare": 0, "gold": 0});
    if attacker_won && (kind == 2 || kind == 3) {
        let to = tile_info(state, to_tile_id).await?.ok_or_else(|| ApiError::state("目标地块不存在"))?;
        let carry = snap.attacker.units.iter()
            .map(|u| march_load(state.cfg.troop(u.troop_type as i64)) * u.count)
            .sum::<i64>();
        let per = (carry / 4).min(loot_caps(to.level, kind == 3, to.terrain));
        if per > 0 {
            loot = json!({"food": per, "stone": per, "oil": per, "rare": per, "gold": 0});
            sqlx::query(
                "UPDATE city SET food = food + $2, stone = stone + $3, oil = oil + $4, rare = rare + $5 WHERE id = $1",
            )
            .bind(city_id).bind(per).bind(per).bind(per).bind(per)
            .execute(&state.pool).await?;
        }
        if kind == 3 && to.status != 4 && to.owner_city_id.is_none() {
            sqlx::query("UPDATE tile SET owner_city_id = $2, status = 2 WHERE id = $1")
                .bind(to_tile_id).bind(city_id).execute(&state.pool).await?;
        }
    }

    let payload = json!({
        "winner": report.winner,
        "input": snap_value,
        "report": report,
        "loot": loot,
    });
    sqlx::query(
        "INSERT INTO battle_report(city_id, type, seed, payload, created_at) VALUES($1, $2, $3, $4::jsonb, now())",
    )
    .bind(city_id).bind(kind as i16).bind(seed).bind(payload.to_string())
    .execute(&state.pool).await?;

    sqlx::query("UPDATE expedition SET status = 'DONE' WHERE id = $1")
        .bind(expedition_id).execute(&state.pool).await?;
    Ok(())
}

fn loot_caps(level: i64, conquer: bool, terrain: i64) -> i64 {
    let base = [2_000i64, 6_000, 15_000, 40_000, 90_000, 180_000, 400_000, 800_000, 1_500_000, 3_000_000];
    let idx = (level.clamp(1, 10) - 1) as usize;
    let mut cap = base[idx];
    if conquer {
        cap *= 2;
    }
    if terrain == 7 || terrain == 8 {
        cap = cap * 3 / 2;
    }
    cap
}

/// 守军快照：寇地块用存量与寇将，普通野地按等级生成（MVP 简化）。
async fn build_defender(state: &Ctx, city: &db::CityRow, tile_id: i64) -> Result<Value, ApiError> {
    let to = tile_info(state, tile_id).await?.ok_or_else(|| ApiError::state("目标地块不存在"))?;
    let kou = sqlx::query(
        "SELECT level::bigint AS level, troops_snapshot::text AS troops, officer_snapshot::text AS officer, \
         formation_id::bigint AS formation_id FROM kou WHERE tile_id = $1",
    )
    .bind(tile_id)
    .fetch_optional(&state.pool)
    .await?;
    use sqlx::Row;
    if let Some(k) = kou {
        let troops: Value = serde_json::from_str(&k.get::<String, _>("troops")).unwrap_or(json!({}));
        let officer: Value = k
            .get::<Option<String>, _>("officer")
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .map(|o| {
                json!({
                    "name": o["name"].clone(),
                    "mil": o["str"].as_i64().unwrap_or(0),
                    "scholar": o["wis"].as_i64().unwrap_or(0),
                    "logi": o["lead"].as_i64().unwrap_or(0),
                    "skills": o["skills"].clone(),
                })
            })
            .unwrap_or(Value::Null);
        let mut units = Vec::new();
        if let Some(obj) = troops.as_object() {
            for (t, c) in obj {
                if let Ok(troop) = t.parse::<i64>() {
                    units.push(json!({ "troopType": troop, "count": c.as_i64().unwrap_or(0) }));
                }
            }
        }
        let lv = k.get::<i64, _>("level");
        let mut techs = serde_json::Map::new();
        for key in ["武器", "装甲", "火控", "推进", "生命"] {
            techs.insert(key.into(), json!(lv));
        }
        return Ok(json!({
            "name": "寇",
            "raceId": 0,
            "units": units,
            "formationId": k.get::<i64, _>("formation_id"),
            "formationLevel": 0,
            "officer": officer,
            "techs": techs,
            "defense": [],
            "wallHp": 0,
            "wallArmor": 0,
        }));
    }

    let lv = to.level.clamp(1, 10);
    let types: Vec<i64> = if to.terrain == 7 || to.terrain == 8 { vec![13, 14, 15] } else { vec![1, 4, 5, 7] };
    let units: Vec<Value> = types
        .into_iter()
        .map(|t| json!({ "troopType": t, "count": 40 + lv * 30 }))
        .collect();
    let _ = city;
    Ok(json!({
        "name": "野地守军",
        "raceId": 0,
        "units": units,
        "formationId": 1,
        "formationLevel": 0,
        "officer": null,
        "techs": {},
        "defense": [],
        "wallHp": 0,
        "wallArmor": 0,
    }))
}
