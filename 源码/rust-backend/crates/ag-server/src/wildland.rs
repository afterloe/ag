//! 我的野地（11-采集系统）：已占领野地 + 驻军 + 采集懒结算 + 野地加成/宝石候选。

use std::sync::Arc;

use serde_json::{json, Map, Value};
use sqlx::Row;

use crate::calc;
use crate::config::{self, Config};
use crate::db;
use crate::AppState;

fn member_keys(cfg: &Config, ty: i64) -> String {
    cfg.troop(ty)["name"].as_str().unwrap_or("").to_string()
}

fn total_load(cfg: &Config, composition: &str) -> i64 {
    let v: Value = serde_json::from_str(composition).unwrap_or(Value::Null);
    let mut total = 0;
    if let Some(units) = v.pointer("/attacker/units").and_then(|u| u.as_array()) {
        for u in units {
            let ty = u["troopType"].as_i64().unwrap_or(0);
            let count = u["count"].as_i64().unwrap_or(0);
            if count <= 0 || ty <= 0 {
                continue;
            }
            total += cfg.troop(ty)["load"].as_i64().unwrap_or(0) * count;
        }
    }
    total
}

fn officer_id(composition: &str) -> i64 {
    let v: Value = serde_json::from_str(composition).unwrap_or(Value::Null);
    v["attackerOfficerId"].as_i64().unwrap_or(0)
}

fn units_of(cfg: &Config, composition: &str) -> Vec<Value> {
    let v: Value = serde_json::from_str(composition).unwrap_or(Value::Null);
    let mut out = Vec::new();
    if let Some(units) = v.pointer("/attacker/units").and_then(|u| u.as_array()) {
        for u in units {
            let ty = u["troopType"].as_i64().unwrap_or(0);
            let count = u["count"].as_i64().unwrap_or(0);
            if count <= 0 {
                continue;
            }
            out.push(json!({ "unitType": ty, "name": member_keys(cfg, ty), "count": count }));
        }
    }
    out
}

fn resources(carrying: &str) -> Value {
    let v: Value = serde_json::from_str(carrying).unwrap_or(Value::Null);
    let loot = v.get("loot").cloned().unwrap_or(Value::Null);
    let get = |k: &str| loot.get(k).and_then(|x| x.as_i64()).unwrap_or(0);
    json!({ "food": get("food"), "stone": get("stone"), "oil": get("oil"), "rare": get("rare"), "gold": get("gold") })
}

fn collect_dto(collect: &Value, now: i64, known_load: i64) -> Value {
    let start_at = collect["startAt"].as_i64().unwrap_or(0);
    let elapsed = if start_at <= 0 { 0 } else { ((now - start_at) / 1000).max(0) };
    let mut w = collect["W"].as_i64().unwrap_or(0).max(0);
    if w <= 100_000 && known_load > w {
        w = known_load;
    }
    let l = collect["L"].as_i64().unwrap_or(1);
    let n = collect["N"].as_i64().unwrap_or(1);
    let r = collect["R"].as_f64().unwrap_or(0.0);
    let lg = collect["Lg"].as_f64().unwrap_or(0.0);
    let projected_total =
        (0.01 * 8.0 * w as f64 * l as f64 * (1.0 + lg * 0.02) * r * 0.3).floor() as i64;
    json!({
        "startAt": start_at,
        "elapsedSec": elapsed,
        "credited": collect["credited"].as_i64().unwrap_or(0),
        "W": w, "L": l, "N": n, "R": r, "Lg": lg,
        "keys": collect.get("keys").cloned().unwrap_or(json!([])),
        "projectedTotal": projected_total,
        "projectedPer": if n > 0 { projected_total / n } else { 0 },
        "officerId": collect.get("officerId").cloned().unwrap_or(Value::Null),
        "officerName": collect.get("officerName").cloned().unwrap_or(Value::Null),
        "capped": elapsed >= 8 * 3600,
    })
}

/// 懒结算采集：把增量写回 carrying.loot，返回更新后的 carrying。
async fn settle_collect(state: &Arc<AppState>, cfg: &Config, exp_id: i64, composition: &str, carrying: &str) -> String {
    let mut root: Value = serde_json::from_str(carrying).unwrap_or(json!({}));
    let collect = match root.get("collect") {
        Some(c) if c.is_object() => c.clone(),
        _ => return carrying.to_string(),
    };
    let start_at = collect["startAt"].as_i64().unwrap_or(0);
    if start_at <= 0 {
        return carrying.to_string();
    }
    let now = chrono::Utc::now().timestamp_millis();
    let hours = ((now - start_at) as f64 / 1000.0).min(8.0 * 3600.0).max(0.0) / 3600.0;
    let mut w = collect["W"].as_i64().unwrap_or(0).max(0);
    let l = collect["L"].as_i64().unwrap_or(1);
    let lg = collect["Lg"].as_f64().unwrap_or(0.0);
    let r = collect["R"].as_f64().unwrap_or(0.0);
    let keys: Vec<String> = collect["keys"]
        .as_array()
        .map(|a| a.iter().map(|k| k.as_str().unwrap_or("").to_string()).collect())
        .unwrap_or_default();
    if keys.is_empty() {
        return carrying.to_string();
    }
    let n = keys.len() as i64;
    let mut credited = collect["credited"].as_i64().unwrap_or(0);
    let actual_w = total_load(cfg, composition);
    if w <= 100_000 && actual_w > w {
        w = actual_w;
        root["collect"]["W"] = json!(w);
    }
    let total = (0.01 * hours * w as f64 * l as f64 * (1.0 + lg * 0.02) * r * 0.3).floor() as i64;
    let delta = total - credited;
    if delta > 0 {
        let per = delta / n;
        if per > 0 {
            if !root.get("loot").map(|x| x.is_object()).unwrap_or(false) {
                root["loot"] = json!({});
            }
            for k in &keys {
                if k.is_empty() {
                    continue;
                }
                let cur = root["loot"][k].as_i64().unwrap_or(0);
                root["loot"][k] = json!(cur + per);
            }
            credited += per * n;
            root["collect"]["credited"] = json!(credited);
            root["collect"]["lastSettle"] = json!(now);
            let _ = sqlx::query("UPDATE expedition SET carrying = $2::jsonb WHERE id = $1")
                .bind(exp_id)
                .bind(root.to_string())
                .execute(&state.pool)
                .await;
        }
    }
    root.to_string()
}

pub async fn list(state: &Arc<AppState>, player_id: i64) -> anyhow::Result<Value> {
    let cfg = &state.cfg;
    let cities = db::cities_of_player(&state.pool, player_id).await?;
    let mut city_rows = Vec::new();
    let mut rows = Vec::new();
    let mut total = 0i64;

    for city in &cities {
        let _ = calc::settle_and_load(state, city.id).await;

        // 采集懒结算（与 Java WildlandService.list 一致）
        let exps = db::arrived_expeditions(&state.pool, city.id).await?;
        let mut live: Vec<(i64, i64, String, String)> = Vec::new();
        for (id, to_tile_id, comp, carry) in &exps {
            let carry2 = settle_collect(state, cfg, *id, comp, carry).await;
            live.push((*id, *to_tile_id, comp.clone(), carry2));
        }

        let tiles = db::owned_tiles_detail(&state.pool, city.id).await?;
        let cap = (city.townhall_level + 1).min(11);
        total += tiles.len() as i64;
        city_rows.push(json!({
            "id": city.id, "name": city.name, "townhallLevel": city.townhall_level,
            "count": tiles.len(), "cap": cap,
        }));

        for t in &tiles {
            let b = config::wildland_bonus(t.terrain, t.level);
            let mut garrison = Vec::new();
            let mut collecting = false;
            let now = chrono::Utc::now().timestamp_millis();
            for (eid, to_tile, comp, carry) in &live {
                if *to_tile != t.id {
                    continue;
                }
                let units = units_of(cfg, comp);
                if units.is_empty() {
                    continue;
                }
                let carry_v: Value = serde_json::from_str(carry).unwrap_or(Value::Null);
                let has_collect = carry_v.get("collect").map(|c| c.is_object()).unwrap_or(false);
                if has_collect {
                    collecting = true;
                }
                let mut g = Map::new();
                g.insert("expeditionId".into(), json!(eid));
                g.insert("units".into(), Value::Array(units));
                g.insert("resources".into(), resources(carry));
                g.insert("collecting".into(), json!(has_collect));
                if has_collect {
                    g.insert(
                        "collect".into(),
                        collect_dto(&carry_v["collect"], now, total_load(cfg, comp)),
                    );
                }
                let oid = officer_id(comp);
                if oid > 0 {
                    if let Ok(Some((name, logi))) = db::officer_brief(&state.pool, oid).await {
                        g.insert("officer".into(), json!({ "id": oid, "name": name, "logi": logi }));
                    }
                }
                garrison.push(Value::Object(g));
            }

            let jewels: Vec<Value> = cfg
                .jewels
                .iter()
                .filter(|j| {
                    j["terrain"]
                        .as_array()
                        .map(|a| a.iter().any(|v| v.as_i64() == Some(t.terrain)))
                        .unwrap_or(false)
                })
                .map(|j| json!({
                    "type": j["id"], "name": j["name"], "icon": j["icon"], "price": j["price"],
                }))
                .collect();

            rows.push(json!({
                "tileId": t.id, "x": t.x, "y": t.y,
                "terrain": t.terrain,
                "terrainName": config::TERRAIN_NAMES.get(t.terrain as usize).copied().unwrap_or("未知地形"),
                "level": t.level,
                "nextDecayAt": t.next_decay_at.map(crate::error::iso_offset),
                "cityId": city.id, "cityName": city.name,
                "bonus": {
                    "food": (b[0] * 100.0).round() as i64,
                    "stone": (b[1] * 100.0).round() as i64,
                    "oil": (b[2] * 100.0).round() as i64,
                    "rare": (b[3] * 100.0).round() as i64,
                },
                "garrison": garrison,
                "hasGarrison": !garrison.is_empty(),
                "collecting": collecting,
                "jewelCandidates": jewels,
            }));
        }
    }

    Ok(json!({ "total": total, "cities": city_rows, "wildlands": rows }))
}
