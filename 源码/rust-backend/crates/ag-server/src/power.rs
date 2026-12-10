//! 战力计算（对齐 Java `PowerService` / `LeaderboardService`）：
//! 兵力 = Σ 兵数 × (矿+油+稀)/108，科技 = Σ lv²×100，城防 = Σ 座数×武器成本系数 + 城墙×1000，
//! 军官 = Σ 星×2000+级×100+三维×50，阵法 = Σ lv×300。

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{json, Value};
use sqlx::Row;

use crate::config::Config;
use crate::AppState;

const WEIGHT_BASE: f64 = 108.0;
const TECH_PER_LEVEL2: i64 = 100;
const OFFICER_PER_STAR: i64 = 2000;
const OFFICER_PER_LEVEL: i64 = 100;
const OFFICER_PER_ATTR: i64 = 50;
const FORMATION_PER_LEVEL: i64 = 300;
const WALL_PER_LEVEL: i64 = 1000;
const TRANSPORT_UNIT_TYPE: i64 = 3;

fn unit_weights(cfg: &Config) -> HashMap<i64, f64> {
    cfg.troops
        .iter()
        .filter_map(|t| {
            let id = t["id"].as_i64()?;
            let c = &t["cost"];
            let sum = c["stone"].as_i64().unwrap_or(0)
                + c["oil"].as_i64().unwrap_or(0)
                + c["rare"].as_i64().unwrap_or(0);
            Some((id, sum as f64 / WEIGHT_BASE))
        })
        .collect()
}

fn defense_weight(cfg: &Config, weapon: i64) -> f64 {
    cfg.defenses
        .iter()
        .find(|d| d["id"].as_i64() == Some(weapon))
        .map(|d| {
            let c = &d["cost"];
            let sum = c["stone"].as_i64().unwrap_or(0)
                + c["oil"].as_i64().unwrap_or(0)
                + c["rare"].as_i64().unwrap_or(0);
            sum as f64 / WEIGHT_BASE
        })
        .unwrap_or(0.0)
}

async fn army_of_player(state: &Arc<AppState>, player_id: i64) -> anyhow::Result<i64> {
    let weights = unit_weights(&state.cfg);
    let mut total = 0i64;
    let queries = [
        "SELECT u.unit_type::bigint AS unit_type, SUM(u.unit_count)::bigint AS cnt \
         FROM city_unit u JOIN city c ON c.id = u.city_id \
         WHERE c.player_id = $1 GROUP BY u.unit_type".to_string(),
        "SELECT (u->>'troopType')::bigint AS unit_type, SUM((u->>'count')::bigint)::bigint AS cnt \
         FROM expedition e JOIN city c ON c.id = e.city_id \
         CROSS JOIN LATERAL jsonb_array_elements(e.composition_snapshot -> 'attacker' -> 'units') AS u \
         WHERE c.player_id = $1 AND e.status <> 'DONE' GROUP BY (u->>'troopType')".to_string(),
        "SELECT (u->>'type')::bigint AS unit_type, SUM((u->>'count')::bigint)::bigint AS cnt \
         FROM phantom_battle b JOIN battle_report r ON r.id = b.report_id \
         CROSS JOIN LATERAL jsonb_array_elements(r.payload -> 'attacker') AS u \
         WHERE b.player_id = $1 AND b.participation_granted = FALSE GROUP BY (u->>'type')".to_string(),
    ];
    for sql in queries {
        let rows = sqlx::query(&sql).bind(player_id).fetch_all(&state.pool).await?;
        for r in rows {
            let ut: i64 = r.get("unit_type");
            let cnt: i64 = r.get("cnt");
            if ut == TRANSPORT_UNIT_TYPE {
                continue;
            }
            if let Some(w) = weights.get(&ut) {
                total += (cnt as f64 * w).round() as i64;
            }
        }
    }
    Ok(total)
}

/// 个人实时战力明细（不入库）。
pub async fn live(state: &Arc<AppState>, player_id: i64) -> anyhow::Result<Value> {
    let army = army_of_player(state, player_id).await?;

    let tech: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(level::bigint * level::bigint), 0)::bigint FROM player_tech \
         WHERE player_id = $1 AND level > 0",
    )
    .bind(player_id)
    .fetch_one(&state.pool)
    .await?;
    let tech = tech * TECH_PER_LEVEL2;

    let defense_rows = sqlx::query(
        "SELECT d.weapon::bigint AS weapon, d.count::bigint AS cnt FROM city_defense d \
         JOIN city c ON c.id = d.city_id WHERE c.player_id = $1 AND d.count > 0",
    )
    .bind(player_id)
    .fetch_all(&state.pool)
    .await?;
    let mut defense = 0i64;
    for r in &defense_rows {
        let w: i64 = r.get("weapon");
        let cnt: i64 = r.get("cnt");
        defense += (cnt as f64 * defense_weight(&state.cfg, w)).round() as i64;
    }
    let wall: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(b.level), 0)::bigint FROM building b JOIN city c ON c.id = b.city_id \
         WHERE c.player_id = $1 AND b.building_type = 8",
    )
    .bind(player_id)
    .fetch_one(&state.pool)
    .await?;
    defense += wall * WALL_PER_LEVEL;

    let officers = sqlx::query(
        "SELECT o.star::bigint AS star, o.level::bigint AS level, o.logi::bigint AS logi, \
         o.mil::bigint AS mil, o.scholar::bigint AS scholar FROM officer o JOIN city c ON c.id = o.city_id \
         WHERE c.player_id = $1 AND o.status = 2",
    )
    .bind(player_id)
    .fetch_all(&state.pool)
    .await?;
    let mut officer = 0i64;
    for r in &officers {
        officer += OFFICER_PER_STAR * r.get::<i64, _>("star")
            + OFFICER_PER_LEVEL * r.get::<i64, _>("level")
            + OFFICER_PER_ATTR * (r.get::<i64, _>("logi") + r.get::<i64, _>("mil") + r.get::<i64, _>("scholar"));
    }

    let formation: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(level::bigint), 0)::bigint FROM player_formation WHERE player_id = $1",
    )
    .bind(player_id)
    .fetch_one(&state.pool)
    .await?;
    let formation = formation * FORMATION_PER_LEVEL;

    Ok(json!({
        "power": army + tech + defense + officer + formation,
        "army": army, "tech": tech, "defense": defense, "officer": officer, "formation": formation,
    }))
}

pub async fn leaderboard_power(state: &Arc<AppState>, player_id: i64, page: i64, size: i64) -> anyhow::Result<Value> {
    let p = page.max(1);
    let s = size.clamp(1, 100);
    let offset = (p - 1) * s;

    let rows = sqlx::query(
        "SELECT ROW_NUMBER() OVER (ORDER BY s.power DESC, s.player_id) AS rank_no, \
         s.player_id AS player_id, p.username, COALESCE(pr.race_id, 0)::bigint AS race_id, \
         (SELECT COUNT(*) FROM city c WHERE c.player_id = s.player_id)::bigint AS city_count, \
         s.power, s.power_army AS power_army, s.power_tech AS power_tech, s.power_defense AS power_defense, \
         s.power_officer AS power_officer, s.power_formation AS power_formation \
         FROM player_power_snapshot s JOIN player p ON p.id = s.player_id \
         LEFT JOIN player_race pr ON pr.player_id = s.player_id \
         ORDER BY s.power DESC, s.player_id LIMIT $1 OFFSET $2",
    )
    .bind(s)
    .bind(offset)
    .fetch_all(&state.pool)
    .await?;

    let list: Vec<Value> = rows
        .iter()
        .map(|r| {
            let race_id: i64 = r.get("race_id");
            let race = state.cfg.race(race_id);
            json!({
                "rank": r.get::<i64, _>("rank_no"), "playerId": r.get::<i64, _>("player_id"),
                "username": r.get::<String, _>("username"),
                "raceId": race.map(|x| x["id"].clone()).unwrap_or(json!(0)),
                "raceName": race.map(|x| x["name"].clone()).unwrap_or(json!("未选择")),
                "raceKey": race.map(|x| x["key"].clone()).unwrap_or(Value::Null),
                "cityCount": r.get::<i64, _>("city_count"),
                "power": r.get::<i64, _>("power"),
                "army": r.get::<i64, _>("power_army"), "tech": r.get::<i64, _>("power_tech"),
                "defense": r.get::<i64, _>("power_defense"), "officer": r.get::<i64, _>("power_officer"),
                "formation": r.get::<i64, _>("power_formation"),
                "me": r.get::<i64, _>("player_id") == player_id,
            })
        })
        .collect();

    let total: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM player")
        .fetch_one(&state.pool)
        .await?;

    let mine = sqlx::query(
        "SELECT t.rank_no, t.power FROM (SELECT ROW_NUMBER() OVER (ORDER BY power DESC, player_id) AS rank_no, \
         player_id, power FROM player_power_snapshot) t WHERE t.player_id = $1",
    )
    .bind(player_id)
    .fetch_optional(&state.pool)
    .await?;

    let live = live(state, player_id).await?;
    let me = match mine {
        Some(r) => json!({ "rank": r.get::<i64, _>("rank_no"), "power": r.get::<i64, _>("power"), "live": live }),
        None => json!({ "rank": Value::Null, "power": Value::Null, "live": live }),
    };

    Ok(json!({ "page": p, "size": s, "total": total, "list": list, "me": me }))
}
