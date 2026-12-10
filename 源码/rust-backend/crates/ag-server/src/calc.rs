//! 产速/容量/人口上限（02/05/10 章，与 Java ProductionCalculator 对齐）+ 惰性结算。

use std::sync::Arc;

use serde_json::Value;

use crate::config::*;
use crate::db::{self, CityRow};
use crate::AppState;

pub struct Prod {
    pub food_rate: i64,
    pub stone_rate: i64,
    pub oil_rate: i64,
    pub rare_rate: i64,
    pub gold_rate: i64,
    pub food_base: i64,
    pub stone_base: i64,
    pub oil_base: i64,
    pub rare_base: i64,
    pub mayor_factor: f64,
    pub tech_food: i64,
    pub tech_stone: i64,
    pub tech_oil: i64,
    pub tech_rare: i64,
    pub wild: [f64; 4],
    pub food_consumption: i64,
    pub pop_food: i64,
    pub city_garrison_food: i64,
    pub city_garrison_units: Vec<(i64, String, i64, i64)>,
    pub field_garrison_food: i64,
    pub field_garrison_units: Vec<(i64, String, i64, i64)>,
    pub training_queue: Vec<(i64, String, i64, Option<chrono::DateTime<chrono::Utc>>)>,
    pub storage_tech: i64,
    pub officer_gold: i64,
    pub pop_cap: i64,
    pub pop_growth_pct: i64,
    pub food_cap: i64,
    pub stone_cap: i64,
    pub oil_cap: i64,
    pub rare_cap: i64,
    pub gold_cap: i64,
    pub working_pop: i64,
    pub labor_ratio: f64,
    pub race_production_mult: f64,
    pub race_build_cost_mult: f64,
    pub race_name: String,
}

fn tech_bonus(table: &[i64; 10], level: i64) -> i64 {
    if level <= 0 {
        0
    } else {
        table[(level.min(10) as usize) - 1]
    }
}

/// 本城科技生效等级 = min(已研究等级, 科研中心等级, 前置建筑等级)。
fn effective_tech(cfg: &Config, researched: i64, lab: i64, gates: &std::collections::HashMap<i64, i64>, tech_id: i64) -> i64 {
    if researched <= 0 || lab <= 0 {
        return 0;
    }
    let mut cap = researched.min(lab);
    let def = cfg.tech(tech_id);
    let gate = def["prodBuilding"].as_i64().or_else(|| def["reqBuilding"].as_i64());
    if let Some(g) = gate {
        cap = cap.min(*gates.get(&g).unwrap_or(&0));
    } else if let Some(cap_building) = def["capBuilding"].as_i64() {
        cap = cap.min(*gates.get(&cap_building).unwrap_or(&0) + 2);
    }
    cap.max(0)
}

/// 本城某科技的生效等级（建筑门禁、船坞/城墙等校验用）。
pub async fn effective_level(state: &Arc<AppState>, city: &CityRow, tech_id: i64) -> i64 {
    let pool = &state.pool;
    let researched = db::tech_levels(pool, city.player_id).await.unwrap_or_default();
    let lab = db::max_building_level(pool, city.id, 19).await.unwrap_or(0);
    let mut gates = std::collections::HashMap::new();
    for b in state.cfg.buildings.iter() {
        let id = b["id"].as_i64().unwrap_or(0);
        gates.insert(id, db::max_building_level(pool, city.id, id).await.unwrap_or(0));
    }
    effective_tech(&state.cfg, *researched.get(&tech_id).unwrap_or(&0), lab, &gates, tech_id)
}

pub async fn compute(state: &Arc<AppState>, city: &CityRow) -> anyhow::Result<Prod> {
    let pool = &state.pool;
    let cfg = &state.cfg;
    let mut p = Prod {
        food_rate: 0,
        stone_rate: 0,
        oil_rate: 0,
        rare_rate: 0,
        gold_rate: 0,
        food_base: 0,
        stone_base: 0,
        oil_base: 0,
        rare_base: 0,
        mayor_factor: 1.0,
        tech_food: 0,
        tech_stone: 0,
        tech_oil: 0,
        tech_rare: 0,
        wild: [0.0; 4],
        food_consumption: 0,
        pop_food: 0,
        city_garrison_food: 0,
        city_garrison_units: Vec::new(),
        field_garrison_food: 0,
        field_garrison_units: Vec::new(),
        training_queue: Vec::new(),
        storage_tech: 0,
        officer_gold: 0,
        pop_cap: 0,
        pop_growth_pct: 10,
        food_cap: 0,
        stone_cap: 0,
        oil_cap: 0,
        rare_cap: 0,
        gold_cap: 0,
        working_pop: 0,
        labor_ratio: 1.0,
        race_production_mult: 1.0,
        race_build_cost_mult: 1.0,
        race_name: String::new(),
    };

    let t = TOWNHALL_CAPACITY[(city.townhall_level.clamp(0, 10)) as usize];

    // 市长后勤加成
    let logi = db::mayor_logi(pool, city.id).await.unwrap_or(0);
    if logi > 0 {
        p.mayor_factor = 1.0 + logi as f64 * 0.005;
    }

    // 种族产出加成
    if let Ok(Some(race_id)) = db::player_race(pool, city.player_id).await {
        if let Some(race) = cfg.race(race_id) {
            p.race_production_mult = race["productionMult"].as_f64().unwrap_or(1.0);
            p.race_build_cost_mult = race["buildCostMult"].as_f64().unwrap_or(1.0);
            p.race_name = race["name"].as_str().unwrap_or("").to_string();
        }
    }

    // 科技生效等级
    let researched = db::tech_levels(pool, city.player_id).await.unwrap_or_default();
    let lab = db::max_building_level(pool, city.id, 19).await.unwrap_or(0);
    let mut gates = std::collections::HashMap::new();
    for b in cfg.buildings.iter() {
        let id = b["id"].as_i64().unwrap_or(0);
        gates.insert(id, db::max_building_level(pool, city.id, id).await.unwrap_or(0));
    }
    let eff = |tech: i64| -> i64 {
        effective_tech(cfg, *researched.get(&tech).unwrap_or(&0), lab, &gates, tech)
    };
    p.tech_food = tech_bonus(&TECH_FOOD, eff(1));
    p.tech_stone = tech_bonus(&TECH_STONE, eff(2));
    p.tech_oil = tech_bonus(&TECH_OIL, eff(3));
    p.tech_rare = tech_bonus(&TECH_RARE, eff(4));
    let tech_factor = [
        1.0 + p.tech_food as f64 / 100.0,
        1.0 + p.tech_stone as f64 / 100.0,
        1.0 + p.tech_oil as f64 / 100.0,
        1.0 + p.tech_rare as f64 / 100.0,
    ];

    // 野地加成
    if let Ok(tiles) = db::owned_tiles(pool, city.id).await {
        for (terrain, level) in tiles {
            let b = wildland_bonus(terrain, level);
            for i in 0..4 {
                p.wild[i] += b[i];
            }
        }
    }
    let wild_factor = [1.0 + p.wild[0], 1.0 + p.wild[1], 1.0 + p.wild[2], 1.0 + p.wild[3]];

    p.storage_tech = eff(16);
    let storage_factor = 1.0 + p.storage_tech as f64 * 0.15;

    let buildings = db::buildings_of_city(pool, city.id).await?;

    // 满编岗位 → 劳动力比例
    let mut total_needed: i64 = 0;
    for b in &buildings {
        let def = cfg.building(b.building_type);
        if def["kind"].as_str() == Some("res") {
            let wb = def["workerBase"].as_i64().unwrap_or(0);
            let wp = def["workerPer"].as_i64().unwrap_or(0);
            total_needed += (wb + wp * (b.level - 1)).max(0);
        }
    }
    p.working_pop = total_needed;
    p.labor_ratio = if total_needed > 0 {
        ((city.population as f64 / total_needed as f64).clamp(0.1, 1.0) * 1000.0).round() / 1000.0
    } else {
        1.0
    };
    let labor = p.labor_ratio;
    let mut res_cap = [0i64; 4];
    let mut warehouse: i64 = 0;

    for b in &buildings {
        let def = cfg.building(b.building_type);
        let kind = def["kind"].as_str().unwrap_or("");
        if kind == "res" {
            let res = def["res"].as_str().unwrap_or("");
            let idx = match res {
                "food" => 0,
                "stone" => 1,
                "oil" => 2,
                _ => 3,
            };
            let cap_base = def["capBase"].as_i64().unwrap_or(0);
            let cap_per = def["capPer"].as_i64().unwrap_or(0);
            let raw_cap = cap_base + cap_per * (b.level - 1);
            res_cap[idx] += (raw_cap as f64 * storage_factor).floor() as i64;
            let rate_base = def["rateBase"].as_i64().unwrap_or(0);
            let rate_per = def["ratePer"].as_i64().unwrap_or(0);
            let level_factor = resource_rate_factor(b.level);
            let base = ((rate_base as f64 + rate_per as f64 * (b.level - 1) as f64) * level_factor * labor).round() as i64;
            let rate = (base as f64 * p.mayor_factor * tech_factor[idx] * wild_factor[idx] * p.race_production_mult).floor() as i64;
            match idx {
                0 => { p.food_base += base; p.food_rate += rate; }
                1 => { p.stone_base += base; p.stone_rate += rate; }
                2 => { p.oil_base += base; p.oil_rate += rate; }
                _ => { p.rare_base += base; p.rare_rate += rate; }
            }
        } else if b.building_type == 3 {
            warehouse += WAREHOUSE_BASE_CAPACITY * b.level;
        } else if b.building_type == 2 {
            p.pop_cap += 80 * b.level * (b.level + 4);
        }
    }

    let effective_warehouse = (warehouse as f64 * storage_factor * WAREHOUSE_STORAGE_MULT).floor() as i64;
    let storage_total = t + effective_warehouse;
    let pct = |v: i32| v.clamp(0, 100) as f64;
    let quota = |v: i32| (storage_total as f64 * pct(v) / 100.0).floor() as i64;
    p.food_cap = quota(city.store_food_pct) + res_cap[0];
    p.stone_cap = quota(city.store_stone_pct) + res_cap[1];
    p.oil_cap = quota(city.store_oil_pct) + res_cap[2];
    p.rare_cap = quota(city.store_rare_pct) + res_cap[3];

    let home_tech = eff(17).clamp(0, 10);
    p.pop_cap = ((p.pop_cap as f64) * (1.0 + 0.10 * home_tech as f64)).round() as i64;
    p.pop_cap += city.townhall_level * 100;
    let base_growth = 10 + TAX_POP_EFFECT[(city.tax_rate / 5).clamp(0, 5) as usize];
    let pop_ratio = if p.pop_cap <= 0 { 1.0 } else { city.population as f64 / p.pop_cap as f64 };
    p.pop_growth_pct = if base_growth > 0 && pop_ratio < 0.80 { base_growth * 3 } else { base_growth };
    p.gold_rate = city.population * city.tax_rate / 100;
    p.gold_cap = p.food_cap + p.stone_cap + p.oil_cap + p.rare_cap;

    p.pop_food = city.population / 2;
    if let Ok(units) = db::city_units(pool, city.id).await {
        for (ut, count) in units {
            let food = count * troop_food_per_unit(cfg, ut);
            p.city_garrison_food += food;
            p.city_garrison_units.push((ut, troop_name(cfg, ut), count, food));
        }
    }
    if let Ok(orders) = db::active_orders(pool, city.id).await {
        for (ut, count, _factory, finish_at) in orders {
            p.training_queue.push((ut, troop_name(cfg, ut), count, finish_at));
        }
    }
    // 野外驻军与域外黑洞：按 2 倍耗粮，结构兼容 BattleSnapshot（attacker.units）与旧结构。
    // 顺序按 Java `LinkedHashMap` 的首次出现序（遍历 SQL 返回的快照顺序），不能按兵种 id 排序。
    let mut field_agg: Vec<(i64, (i64, i64))> = Vec::new();
    let mut snaps = db::field_unit_snapshots(pool, city.id).await.unwrap_or_default();
    snaps.extend(db::phantom_snapshots(pool, city.id).await.unwrap_or_default());
    for snap in snaps {
        let v: Value = serde_json::from_str(&snap).unwrap_or(Value::Null);
        let mut arr = v.pointer("/attacker/units").cloned();
        let is_arr = |a: &Option<Value>| a.as_ref().map(|x| x.is_array()).unwrap_or(false);
        if !is_arr(&arr) {
            arr = v.pointer("/attacker").cloned();
        }
        if !is_arr(&arr) {
            arr = v.pointer("/units").cloned();
        }
        let arr = match arr {
            Some(a) if a.is_array() => a,
            _ => v.clone(),
        };
        if let Some(items) = arr.as_array() {
            for u in items {
                let mut ty = u["troopType"].as_i64().unwrap_or(0);
                if ty <= 0 {
                    ty = u["type"].as_i64().unwrap_or(0);
                }
                let count = u["count"].as_i64().unwrap_or(0);
                if count <= 0 || ty <= 0 {
                    continue;
                }
                let food = count * troop_food_per_unit(cfg, ty) * 2;
                p.field_garrison_food += food;
                if let Some(pos) = field_agg.iter().position(|(t, _)| *t == ty) {
                    field_agg[pos].1 .0 += count;
                    field_agg[pos].1 .1 += food;
                } else {
                    field_agg.push((ty, (count, food)));
                }
            }
        }
    }
    for (ty, (count, food)) in field_agg {
        p.field_garrison_units.push((ty, troop_name(cfg, ty), count, food));
    }
    p.officer_gold = db::officer_level_sum(pool, city.id).await.unwrap_or(0) * 10;
    p.food_consumption = p.pop_food + p.city_garrison_food + p.field_garrison_food;
    Ok(p)
}

/// 惰性结算：补齐 N 小时产出/税收/人口，超软上限保留不丢。
pub async fn settle_and_load(state: &Arc<AppState>, city_id: i64) -> anyhow::Result<CityRow> {
    let pool = &state.pool;
    db::complete_due(pool, city_id).await?;
    let mut city = db::find_city(pool, city_id).await?.ok_or_else(|| anyhow::anyhow!("城市不存在"))?;
    let now = chrono::Utc::now();
    let Some(last) = city.last_calc_time else {
        return Ok(city);
    };
    let p = compute(state, &city).await?;
    let seconds = (now - last).num_seconds().max(0);
    if seconds == 0 {
        // 只同步岗位人口
        let idle = city.population - p.working_pop;
        db::update_city_settle(pool, city.id, city.food, city.stone, city.oil, city.rare, city.gold, city.population, p.working_pop, idle).await?;
        city.working_pop = p.working_pop;
        city.idle_pop = idle;
        return Ok(city);
    }
    let hours = seconds as f64 / 3600.0;

    let grow = |current: i64, delta: f64, cap: i64| -> i64 {
        let whole = delta.floor() as i64;
        if whole >= 0 {
            if current >= cap { current } else { (current + whole).min(cap) }
        } else {
            (current + whole).max(0)
        }
    };

    let food = grow(city.food, p.food_rate as f64 * hours - p.food_consumption as f64 * hours, p.food_cap);
    let stone = grow(city.stone, p.stone_rate as f64 * hours, p.stone_cap);
    let oil = grow(city.oil, p.oil_rate as f64 * hours, p.oil_cap);
    let rare = grow(city.rare, p.rare_rate as f64 * hours, p.rare_cap);
    let gold_delta = ((p.gold_rate - p.officer_gold) as f64 * hours).floor() as i64;
    let gold = if gold_delta >= 0 {
        if city.gold >= p.gold_cap { city.gold } else { (city.gold + gold_delta).min(p.gold_cap) }
    } else {
        (city.gold + gold_delta).max(0)
    };

    let mut pop = city.population;
    if p.pop_growth_pct >= 0 {
        if pop < p.pop_cap {
            let inc = (p.pop_cap as f64 * p.pop_growth_pct as f64 / 100.0 * hours).floor() as i64;
            pop = (pop + inc).min(p.pop_cap);
        }
    } else {
        let dec = (p.pop_cap as f64 * -p.pop_growth_pct as f64 / 100.0 * hours).floor() as i64;
        pop = (pop - dec).max(0);
    }
    let idle = pop - p.working_pop;

    db::update_city_settle(pool, city.id, food, stone, oil, rare, gold, pop, p.working_pop, idle).await?;
    city.food = food;
    city.stone = stone;
    city.oil = oil;
    city.rare = rare;
    city.gold = gold;
    city.population = pop;
    city.working_pop = p.working_pop;
    city.idle_pop = idle;
    city.last_calc_time = Some(now);
    Ok(city)
}
