//! 科技研究（10-科技系统）：逐行移植 Java `TechController` / `TechService` / `TechEffectService`。
//!
//! - 每城固定 2 个研究槽；科技等级账号级共享（`player_tech`），完成才生效；
//! - 取消返还 80%（资源快照 × 0.8 截断）；10.3 成本曲线 + 各科技特例；
//! - 研究时间受「科研协作技术」（tech 22）生效等级影响；夕鸮族成本/速度修正。

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::Json;
use serde_json::{json, Value};
use sqlx::Row;

use crate::config::Config;
use crate::error::{self, ApiError};
use crate::{calc, db, AppState};

type Ctx = Arc<AppState>;

/// 10.6.7 科研协作：L1~L10 研究时间减少百分比。
const RESEARCH_REDUCE: [i64; 11] = [0, 10, 15, 20, 25, 30, 35, 40, 45, 48, 50];
const TYPE_LAB: i64 = 19; // 科研中心
const FACTOR: [f64; 10] = [1.0, 1.5, 2.25, 3.375, 5.4, 8.64, 13.824, 27.648, 60.8256, 152.064];
const HEAVY_RES: [i64; 10] = [2300, 4000, 7500, 15000, 40000, 55000, 70000, 120000, 200000, 350000];
const SLOTS_PER_CITY: i64 = 2;

pub fn routes() -> axum::Router<std::sync::Arc<crate::AppState>> {
    axum::Router::<std::sync::Arc<crate::AppState>>::new()
        .route("/api/cities/{id}/tech", get(view))
        .route("/api/cities/{id}/tech/{techId}/start", post(start))
        .route("/api/tech/projects/{id}/cancel", post(cancel))
}

// ---------------------------------------------------------------- handlers

/// 科技页：2 研究槽状态 + 23 项科技（等级 / 下一级成本 / 前置 / 是否可研究）。
async fn view(
    State(state): State<Ctx>,
    player: crate::auth::Player,
    Path(city_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let city = load_owned(&state, player.id, city_id).await?;
    let lab = db::max_building_level(&state.pool, city_id, TYPE_LAB).await?;
    complete_finished(&state, player.id).await?; // 惰性完工：完成才生效（10.4）

    let levels = db::tech_levels(&state.pool, player.id).await?;
    let b = b_levels(&state, city_id).await?;

    let active = sqlx::query(
        "SELECT id, tech_id::bigint AS tech_id, target_level::bigint AS target_level, finish_at \
         FROM tech_project WHERE city_id = $1 AND status = 1 ORDER BY finish_at",
    )
    .bind(city_id)
    .fetch_all(&state.pool)
    .await?;

    let queued_ids: HashSet<i64> = sqlx::query_scalar::<_, i64>(
        "SELECT tech_id::bigint FROM tech_project WHERE player_id = $1 AND status = 1",
    )
    .bind(player.id)
    .fetch_all(&state.pool)
    .await?
    .into_iter()
    .collect();

    let (race_cost, race_speed, race_name) = race_bonus(&state, player.id).await;
    let research_lv = eff_level(&state.cfg, *levels.get(&22).unwrap_or(&0), lab, &b, 22);

    let mut techs: Vec<Value> = Vec::new();
    for def in state.cfg.techs.iter() {
        let id = def["id"].as_i64().unwrap_or(0);
        let level = *levels.get(&id).unwrap_or(&0);
        let cap = cap_level(def, lab, &b);
        let next = level + 1;
        let queued = queued_ids.contains(&id);
        let mut reason: Option<String> = None;
        let mut next_cost = Value::Null;
        if next > cap {
            reason = Some(cap_reason(&state.cfg, def, next, lab, &b));
        } else {
            reason = prereq_reason(&state.cfg, def, next, &b);
            if reason.is_none() && queued {
                reason = Some("该科技正在研究中（同一科技不能重复排队）".to_string());
            }
            if reason.is_none() {
                let cost = cost_of(&state.cfg, def, next, research_lv, race_cost, race_speed);
                if !can_afford(&city, &cost) {
                    reason = Some(shortage_reason(&cost));
                }
                next_cost = cost;
            }
        }
        techs.push(json!({
            "id": id,
            "name": def["name"].clone(),
            "category": def["category"].clone(),
            "effect": def["effect"].clone(),
            "level": level,
            "capLevel": cap,
            "effectiveLevel": eff_level(&state.cfg, level, lab, &b, id),
            "effectiveReason": limit_reason(&state.cfg, def, level, lab, &b),
            "queued": queued,
            "canResearch": reason.is_none(),
            "reason": reason,
            "nextCost": next_cost,
        }));
    }
    // 可研究的排前面；同组内等级低的优先，最后按科技 id 保持稳定
    techs.sort_by_key(|t| {
        (
            if t["canResearch"].as_bool() == Some(true) { 0 } else { 1 },
            t["level"].as_i64().unwrap_or(0),
            t["id"].as_i64().unwrap_or(0),
        )
    });

    let projects: Vec<Value> = active
        .iter()
        .map(|r| {
            let tech_id: i64 = r.get("tech_id");
            json!({
                "id": r.get::<i64, _>("id"),
                "techId": tech_id,
                "name": tech_name(&state.cfg, tech_id),
                "targetLevel": r.get::<i64, _>("target_level"),
                "finishAt": r.get::<chrono::DateTime<chrono::Utc>, _>("finish_at").timestamp_millis(),
            })
        })
        .collect();

    Ok(error::ok(json!({
        "labLevel": lab,
        "slots": SLOTS_PER_CITY,
        "projects": projects,
        "techs": techs,
        "gold": city.gold,
        "raceTechCostMult": race_cost,
        "raceTechSpeedMult": race_speed,
        "raceName": race_name,
    })))
}

/// 开始研究：扣黄金 + 指定资源（10.1）。
async fn start(
    State(state): State<Ctx>,
    player: crate::auth::Player,
    Path((city_id, tech_id)): Path<(i64, i64)>,
) -> Result<Json<Value>, ApiError> {
    let city = load_owned(&state, player.id, city_id).await?;
    if state.cfg.techs.iter().all(|t| t["id"].as_i64() != Some(tech_id)) {
        return Err(ApiError::param("科技不存在"));
    }
    let lab = db::max_building_level(&state.pool, city_id, TYPE_LAB).await?;
    if lab < 1 {
        return Err(ApiError::param("科研中心尚未建造"));
    }
    let active_city: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM tech_project WHERE city_id = $1 AND status = 1",
    )
    .bind(city_id)
    .fetch_one(&state.pool)
    .await?;
    if active_city >= SLOTS_PER_CITY {
        return Err(biz_slot("本城研究槽已满（每城固定 2 个，10.1）"));
    }
    let active_tech: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM tech_project WHERE player_id = $1 AND tech_id = $2 AND status = 1",
    )
    .bind(player.id)
    .bind(tech_id as i16)
    .fetch_one(&state.pool)
    .await?;
    if active_tech > 0 {
        return Err(biz_slot("同一科技不能重复排队（10.4）"));
    }

    let def = tech_def(&state.cfg, tech_id).ok_or_else(|| ApiError::param("科技配置不存在"))?;
    let levels = db::tech_levels(&state.pool, player.id).await?;
    let b = b_levels(&state, city_id).await?;
    let next = *levels.get(&tech_id).unwrap_or(&0) + 1;
    if next > cap_level(def, lab, &b) {
        return Err(biz_state(cap_reason(&state.cfg, def, next, lab, &b)));
    }
    if let Some(reason) = prereq_reason(&state.cfg, def, next, &b) {
        return Err(biz_state(reason));
    }

    let research_lv = eff_level(&state.cfg, *levels.get(&22).unwrap_or(&0), lab, &b, 22);
    let (race_cost, race_speed, _) = race_bonus(&state, player.id).await;
    let cost = cost_of(&state.cfg, def, next, research_lv, race_cost, race_speed);
    let food = cost["food"].as_i64().unwrap_or(0);
    let stone = cost["stone"].as_i64().unwrap_or(0);
    let oil = cost["oil"].as_i64().unwrap_or(0);
    let rare = cost["rare"].as_i64().unwrap_or(0);
    let gold = cost["gold"].as_i64().unwrap_or(0);
    if city.gold < gold || city.stone < stone || city.oil < oil || city.rare < rare || city.food < food {
        return Err(ApiError::new(
            error::RESOURCE_SHORTAGE,
            format!("资源不足: {}", shortage_reason(&cost)),
        ));
    }

    let finish_at = chrono::Utc::now() + chrono::Duration::seconds(cost["timeSec"].as_i64().unwrap_or(0));
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "UPDATE city SET food = $2, stone = $3, oil = $4, rare = $5, gold = $6, last_calc_time = now() \
         WHERE id = $1",
    )
    .bind(city.id)
    .bind(city.food - food)
    .bind(city.stone - stone)
    .bind(city.oil - oil)
    .bind(city.rare - rare)
    .bind(city.gold - gold)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO tech_project(player_id, city_id, tech_id, target_level, cost_snapshot, finish_at) \
         VALUES($1, $2, $3, $4, $5, $6)",
    )
    .bind(player.id)
    .bind(city_id)
    .bind(tech_id as i16)
    .bind(next as i16)
    .bind(cost.to_string())
    .bind(finish_at)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(error::ok(Value::Null))
}

/// 取消研究：返还 80% 黄金 + 资源（10.4），槽位立即释放。
async fn cancel(
    State(state): State<Ctx>,
    player: crate::auth::Player,
    Path(project_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let row = sqlx::query(
        "SELECT id, player_id, city_id, cost_snapshot FROM tech_project WHERE id = $1",
    )
    .bind(project_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some(row) = row else {
        return Err(ApiError::param("研究项目不存在"));
    };
    if row.get::<i64, _>("player_id") != player.id {
        return Err(ApiError::param("研究项目不存在"));
    }
    let city_id: i64 = row.get("city_id");
    let snapshot: String = row.get("cost_snapshot");
    let city = match load_owned(&state, player.id, city_id).await {
        Ok(c) => c,
        Err(_) => return Err(ApiError::param("研究项目所属城市不存在")),
    };
    let cost: Value = serde_json::from_str(&snapshot).unwrap_or_else(|_| json!({}));
    // Java `(long) (num(cost) * 0.8)`：截断（非四舍五入）
    let back = |k: &str| -> i64 {
        let v = cost[k].as_f64().unwrap_or(0.0);
        (v * 0.8) as i64
    };

    let mut tx = state.pool.begin().await?;
    let affected = sqlx::query("DELETE FROM tech_project WHERE id = $1 AND status = 1")
        .bind(project_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if affected == 0 {
        return Err(biz_state("研究已完成，无法取消"));
    }
    sqlx::query(
        "UPDATE city SET food = $2, stone = $3, oil = $4, rare = $5, gold = $6, last_calc_time = now() \
         WHERE id = $1",
    )
    .bind(city.id)
    .bind(city.food + back("food"))
    .bind(city.stone + back("stone"))
    .bind(city.oil + back("oil"))
    .bind(city.rare + back("rare"))
    .bind(city.gold + back("gold"))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(error::ok(Value::Null))
}

// ---------------------------------------------------------------- 惰性完工

/// 完成到点的研究项目：等级全账号共享（10.4.1）。
/// 注：Java 对 tech 21（快速动员）完成后会重排生产队列，此处暂未移植（见交付说明）。
async fn complete_finished(state: &Ctx, player_id: i64) -> Result<(), ApiError> {
    let mut tx = state.pool.begin().await?;
    let rows = sqlx::query(
        "SELECT id, tech_id::bigint AS tech_id, target_level::bigint AS target_level \
         FROM tech_project WHERE player_id = $1 AND status = 1 AND finish_at <= now() FOR UPDATE",
    )
    .bind(player_id)
    .fetch_all(&mut *tx)
    .await?;
    for row in rows.iter() {
        let id: i64 = row.get("id");
        let tech_id: i64 = row.get("tech_id");
        let target_level: i64 = row.get("target_level");
        sqlx::query(
            "INSERT INTO player_tech(player_id, tech_id, level) VALUES($1, $2, $3) \
             ON CONFLICT (player_id, tech_id) DO UPDATE SET level = $3",
        )
        .bind(player_id)
        .bind(tech_id as i16)
        .bind(target_level as i16)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE tech_project SET status = 2 WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

// ---------------------------------------------------------------- 成本与上限

fn r(x: f64) -> i64 {
    x.round() as i64
}

fn tech_def<'a>(cfg: &'a Config, id: i64) -> Option<&'a Value> {
    cfg.techs.iter().find(|t| t["id"].as_i64() == Some(id))
}

fn tech_name(cfg: &Config, id: i64) -> String {
    cfg.techs
        .iter()
        .find(|t| t["id"].as_i64() == Some(id))
        .and_then(|t| t["name"].as_str())
        .unwrap_or("")
        .to_string()
}

fn building_name(cfg: &Config, id: i64) -> String {
    cfg.buildings
        .iter()
        .find(|b| b["id"].as_i64() == Some(id))
        .and_then(|b| b["name"].as_str())
        .unwrap_or("")
        .to_string()
}

/// 单级成本/时间（10.3 曲线 + 各科技特例）。
fn cost_of(cfg: &Config, def: &Value, level: i64, research_lv: i64, race_cost: f64, race_speed: f64) -> Value {
    let f = FACTOR[(level - 1).clamp(0, 9) as usize];
    let mult = def["mult"].as_f64().unwrap_or(1.0);
    let l1 = &def["l1"];
    let heavy = def["heavy"].as_bool().unwrap_or(false);
    let gold_only = def["goldOnly"].as_bool().unwrap_or(false);

    let mut food = 0i64;
    let mut stone = 0i64;
    let mut oil = 0i64;
    let mut rare = 0i64;
    if heavy {
        // 10.2.1 专用资源表，黄金/时间仍走曲线
        let v = r(HEAVY_RES[(level - 1).clamp(0, 9) as usize] as f64 * mult);
        stone = v;
        oil = v;
        rare = v;
    } else if gold_only {
        // 科研协作只耗黄金
    } else {
        food = r(l1["food"].as_f64().unwrap_or(0.0) * f);
        stone = r(l1["stone"].as_f64().unwrap_or(0.0) * f);
        oil = r(l1["oil"].as_f64().unwrap_or(0.0) * f);
        rare = r(l1["rare"].as_f64().unwrap_or(0.0) * f);
    }
    let mut gold = r(l1["gold"].as_f64().unwrap_or(0.0) * f * mult);
    let mut time_sec = r(l1["timeSec"].as_f64().unwrap_or(0.0) * f * mult);

    // 4) 科技研究消耗整体 ×2.5；时间基础 +25%，7~10 级额外延长。
    food = r(food as f64 * 2.5);
    stone = r(stone as f64 * 2.5);
    oil = r(oil as f64 * 2.5);
    rare = r(rare as f64 * 2.5);
    gold = r(gold as f64 * 2.5);

    let lab_plus = def["labPlus"].as_bool().unwrap_or(false);
    if lab_plus || gold_only {
        if level == 8 {
            gold = r(gold as f64 * 1.25);
            time_sec = r(time_sec as f64 * 1.25);
        }
        if level == 9 {
            gold = r(gold as f64 * 1.5);
            time_sec = r(time_sec as f64 * 1.5);
        }
    }
    if level == 10 {
        // L10 黄金下限与时间特例（10.1）
        match def["goldFloor"].as_i64() {
            Some(floor) => gold = gold.max(floor),
            None => {
                if def["category"].as_str() != Some("生产") {
                    gold = gold.max(500_000);
                }
            }
        }
        if let Some(m) = def["l10TimeMult"].as_f64() {
            time_sec = r(l1["timeSec"].as_f64().unwrap_or(0.0) * FACTOR[9] * mult * m);
        }
    }
    let tech_time_mult = match level {
        7 => 1.5,
        8 => 1.75,
        9 => 2.0,
        10 => 2.25,
        _ => 1.25,
    };
    time_sec = r(time_sec as f64 * tech_time_mult);

    // 10.6.7：只影响之后新开始的研究；科研协作自身不享受自己的加速
    if def["id"].as_i64().unwrap_or(0) != 22 {
        let lv = research_lv.clamp(0, 10) as usize;
        time_sec = 1.max(r(time_sec as f64 * (100 - RESEARCH_REDUCE[lv]) as f64 / 100.0));
    }
    if def["healing"].as_bool().unwrap_or(false) {
        // 伤病治愈：时间固定为「同级武器科技」的 3 倍；只消耗黄金。
        let weapon = cost_of(cfg, cfg.tech(6), level, research_lv, race_cost, race_speed);
        let weapon_time = weapon["timeSec"].as_i64().unwrap_or(0);
        time_sec = 1.max(weapon_time * 3);
        food = 0;
        stone = 0;
        oil = 0;
        rare = 0;
    }

    // 夕鸮：科技成本 -10%、研究速度 +10%（只影响新开始的研究）
    if race_cost != 1.0 {
        let apply = |base: i64| -> i64 {
            if base <= 0 {
                0
            } else {
                1.max((base as f64 * race_cost).ceil() as i64)
            }
        };
        food = apply(food);
        stone = apply(stone);
        oil = apply(oil);
        rare = apply(rare);
        gold = 1.max((gold as f64 * race_cost).ceil() as i64);
    }
    if race_speed != 1.0 {
        time_sec = 1.max((time_sec as f64 / race_speed).ceil() as i64);
    }

    json!({
        "food": food,
        "stone": stone,
        "oil": oil,
        "rare": rare,
        "gold": gold,
        "timeSec": time_sec,
    })
}

fn can_afford(city: &db::CityRow, cost: &Value) -> bool {
    city.gold >= cost["gold"].as_i64().unwrap_or(0)
        && city.stone >= cost["stone"].as_i64().unwrap_or(0)
        && city.oil >= cost["oil"].as_i64().unwrap_or(0)
        && city.rare >= cost["rare"].as_i64().unwrap_or(0)
        && city.food >= cost["food"].as_i64().unwrap_or(0)
}

/// Java `TechService.shortageReason`：只给「资源不足（需 …）」，不带 ErrorCode 前缀。
fn shortage_reason(cost: &Value) -> String {
    format!(
        "资源不足（需 金{} / 矿{} / 油{} / 稀{} / 粮{}）",
        cost["gold"].as_i64().unwrap_or(0),
        cost["stone"].as_i64().unwrap_or(0),
        cost["oil"].as_i64().unwrap_or(0),
        cost["rare"].as_i64().unwrap_or(0),
        cost["food"].as_i64().unwrap_or(0),
    )
}

/// 实际可研究等级 = min(科研中心, 对应生产建筑, 各额外上限)（10.1）。
fn cap_level(def: &Value, lab_level: i64, b: &HashMap<i64, i64>) -> i64 {
    let mut cap = lab_level;
    if def["labPlus"].as_bool().unwrap_or(false) {
        cap = cap.min(lab_level - 1); // 中心 ≥N+1
    }
    if let Some(p) = def["prodBuilding"].as_i64() {
        cap = cap.min(*b.get(&p).unwrap_or(&0));
    }
    if let Some(cb) = def["capBuilding"].as_i64() {
        cap = cap.min(*b.get(&cb).unwrap_or(&0) + 2);
    }
    if def["healing"].as_bool().unwrap_or(false) {
        cap = cap.min(*b.get(&20).unwrap_or(&0));
    }
    cap.max(0)
}

fn cap_reason(cfg: &Config, def: &Value, next: i64, lab_level: i64, b: &HashMap<i64, i64>) -> String {
    if def["labPlus"].as_bool().unwrap_or(false) && lab_level < next + 1 {
        return format!(
            "需「科研中心」≥ {} 级（快速动员/科研协作要求科研中心等级 ≥ 目标级+1，10.1）",
            next + 1
        );
    }
    if lab_level < next {
        return format!("需「科研中心」≥ {next} 级（研究等级不能超过本城科研中心等级）");
    }
    if let Some(p) = def["prodBuilding"].as_i64() {
        if *b.get(&p).unwrap_or(&0) < next {
            return format!(
                "需「{}」≥ {next} 级（生产科技研究等级不能超过对应生产建筑等级）",
                building_name(cfg, p)
            );
        }
    }
    if let Some(cb) = def["capBuilding"].as_i64() {
        if *b.get(&cb).unwrap_or(&0) + 2 < next {
            return format!(
                "需「{}」≥ {} 级（侦查/反侦查可研究上限受机场限制）",
                building_name(cfg, cb),
                next - 2
            );
        }
    }
    if def["healing"].as_bool().unwrap_or(false) && *b.get(&20).unwrap_or(&0) < next {
        return format!("需「医院」≥ {next} 级（伤病治愈科技等级不能超过医院等级）");
    }
    "研究等级受本城建筑等级限制（10.1）".to_string()
}

/// 研究前置（10.1/10.2/10.5）：reqBuilding ≥N / 其它指定建筑。
fn prereq_reason(cfg: &Config, def: &Value, next: i64, b: &HashMap<i64, i64>) -> Option<String> {
    if let Some(rb) = def["reqBuilding"].as_i64() {
        if *b.get(&rb).unwrap_or(&0) < next {
            return Some(format!(
                "研究 {next} 级需「{}」≥ {next} 级",
                building_name(cfg, rb)
            ));
        }
    }
    if let Some(map) = def["reqAny"].as_object() {
        for (k, v) in map.iter() {
            let id: i64 = k.parse().unwrap_or(0);
            let need = v.as_i64().unwrap_or(0);
            if *b.get(&id).unwrap_or(&0) < need {
                return Some(format!(
                    "需前置建筑「{}」≥ {need} 级",
                    building_name(cfg, id)
                ));
            }
        }
    }
    None
}

// ---------------------------------------------------------------- 科技生效

/// 本城科技实际生效等级（与 `calc::effective_level` 同口径，用内存建筑等级避免 N 次查询）。
fn eff_level(cfg: &Config, researched: i64, lab: i64, b: &HashMap<i64, i64>, tech_id: i64) -> i64 {
    if researched <= 0 || lab <= 0 {
        return 0;
    }
    let Some(def) = tech_def(cfg, tech_id) else {
        return 0;
    };
    let mut cap = researched.min(lab);
    let gate = def["prodBuilding"]
        .as_i64()
        .or_else(|| def["reqBuilding"].as_i64());
    if let Some(g) = gate {
        cap = cap.min(*b.get(&g).unwrap_or(&0));
    } else if let Some(cb) = def["capBuilding"].as_i64() {
        cap = cap.min(*b.get(&cb).unwrap_or(&0) + 2);
    }
    cap.max(0)
}

/// 本城生效等级低于账号已研究等级时的原因（科技页提示）。
fn limit_reason(cfg: &Config, def: &Value, researched: i64, lab: i64, b: &HashMap<i64, i64>) -> Option<String> {
    if researched <= 0 {
        return None;
    }
    if lab <= 0 {
        return Some("本城科研中心未建成，科技不生效".to_string());
    }
    let mut cap = lab;
    let mut reason = if lab < researched {
        Some(format!("本城科研中心仅 {lab} 级，最高生效 {lab} 级"))
    } else {
        None
    };
    let gate = def["prodBuilding"]
        .as_i64()
        .or_else(|| def["reqBuilding"].as_i64());
    if let Some(g) = gate {
        let lv = *b.get(&g).unwrap_or(&0);
        if lv < cap {
            cap = lv;
            reason = Some(format!(
                "本城「{}」仅 {lv} 级，最高生效 {lv} 级",
                building_name(cfg, g)
            ));
        }
    } else if let Some(cb) = def["capBuilding"].as_i64() {
        let lv = *b.get(&cb).unwrap_or(&0);
        let air_cap = lv + 2;
        if air_cap < cap {
            cap = air_cap;
            reason = Some(format!(
                "本城「{}」仅 {lv} 级，最高生效 {air_cap} 级",
                building_name(cfg, cb)
            ));
        }
    }
    if cap < researched {
        reason
    } else {
        None
    }
}

// ---------------------------------------------------------------- 工具

async fn b_levels(state: &Ctx, city_id: i64) -> Result<HashMap<i64, i64>, ApiError> {
    let mut out: HashMap<i64, i64> = HashMap::new();
    for b in db::buildings_of_city(&state.pool, city_id).await? {
        if b.level < 1 {
            continue;
        }
        let e = out.entry(b.building_type).or_insert(0);
        *e = (*e).max(b.level);
    }
    Ok(out)
}

/// 种族科技成本/速度修正（夕鸮 -10% 成本 / +10% 速度）。
async fn race_bonus(state: &Ctx, player_id: i64) -> (f64, f64, String) {
    let race_id = db::player_race(&state.pool, player_id).await.unwrap_or(None);
    if let Some(id) = race_id {
        if let Some(r) = state.cfg.race(id) {
            return (
                r["techCostMult"].as_f64().unwrap_or(1.0),
                r["techSpeedMult"].as_f64().unwrap_or(1.0),
                r["name"].as_str().unwrap_or("").to_string(),
            );
        }
    }
    (1.0, 1.0, String::new())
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

fn biz_state(detail: impl Into<String>) -> ApiError {
    ApiError::new(error::STATE_ERROR, format!("状态冲突: {}", detail.into()))
}
