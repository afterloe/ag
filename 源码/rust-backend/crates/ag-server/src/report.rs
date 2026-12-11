//! 战报中心：列表 / 观战回放 / PVP 隐私脱敏（对齐 Java `ReportController` + `ReportPrivacyService`）。

use std::sync::Arc;

use serde_json::{json, Map, Value};
use sqlx::PgPool;

use crate::AppState;

fn terrain_name(t: i64) -> &'static str {
    match t {
        1 => "平原",
        2 => "山脉",
        3 => "海洋",
        4 => "草原",
        5 => "森林",
        6 => "沼泽",
        7 => "海底森林",
        8 => "海底油田",
        _ => "未知地形",
    }
}

fn is_opponent(side: &str, viewer_side: &str) -> bool {
    if side.starts_with("防守方") {
        return viewer_side == "ATTACKER";
    }
    if side.starts_with("进攻方") {
        return viewer_side == "DEFENDER";
    }
    false
}

fn drop_keys(m: &mut Map<String, Value>, keys: &[&str]) {
    for k in keys {
        m.remove(*k);
    }
}

fn redact_units(units: &mut Value, viewer_side: &str) {
    let Some(arr) = units.as_array_mut() else { return };
    for u in arr {
        let Some(u) = u.as_object_mut() else { continue };
        let side = u.get("side").map(|v| v.as_str().unwrap_or("")).unwrap_or("");
        if !is_opponent(side, viewer_side) {
            continue;
        }
        u.insert("hidden".into(), json!(true));
        drop_keys(
            u,
            &[
                "atk", "armor", "hp", "speed", "range", "atkParts", "armorParts", "hpParts",
                "speedParts", "rangeParts", "atkFormula", "breakdown",
            ],
        );
    }
}

fn redact_panels(panels: &mut Value, viewer_side: &str) {
    let Some(arr) = panels.as_array_mut() else { return };
    for p in arr {
        let Some(p) = p.as_object_mut() else { continue };
        let side = p.get("side").map(|v| v.as_str().unwrap_or("")).unwrap_or("");
        if !is_opponent(side, viewer_side) {
            continue;
        }
        p.insert("hidden".into(), json!(true));
        p.insert("hiddenLabel".into(), json!("PVP 对手信息已隐藏"));
        drop_keys(
            p,
            &["techs", "officerStats", "officerSkills", "formationBonus", "formationCounter"],
        );
        if let Some(units) = p.get_mut("units") {
            if let Some(units) = units.as_array_mut() {
                for u in units {
                    let Some(u) = u.as_object_mut() else { continue };
                    u.insert("hidden".into(), json!(true));
                    drop_keys(
                        u,
                        &[
                            "atk", "armor", "hp", "speed", "range", "atkParts", "armorParts",
                            "hpParts", "speedParts", "rangeParts", "atkFormula", "breakdown",
                        ],
                    );
                }
            }
        }
        if let Some(defenses) = p.get_mut("defense") {
            if let Some(defenses) = defenses.as_array_mut() {
                for d in defenses {
                    let Some(d) = d.as_object_mut() else { continue };
                    drop_keys(d, &["atk", "armor", "hp", "range"]);
                }
            }
        }
    }
}

/// 补齐目标元数据并按 PVP 规则脱敏（原地修改）。
pub async fn decorate(pool: &PgPool, payload: &mut Value, report_type: i64) -> sqlx::Result<()> {
    let Some(obj) = payload.as_object_mut() else { return Ok(()) };
    let Some(tile_id) = obj.get("tileId").and_then(|v| v.as_i64()) else { return Ok(()) };

    #[derive(sqlx::FromRow)]
    struct T {
        x: i64,
        y: i64,
        terrain: i64,
        status: i64,
        owner_city_id: Option<i64>,
    }
    let tile: Option<T> = sqlx::query_as(
        "SELECT x::bigint AS x, y::bigint AS y, terrain::bigint AS terrain, status::bigint AS status, \
         owner_city_id::bigint AS owner_city_id FROM tile WHERE id = $1",
    )
    .bind(tile_id)
    .fetch_optional(pool)
    .await?;
    let Some(tile) = tile else { return Ok(()) };

    #[derive(sqlx::FromRow)]
    struct C {
        id: i64,
        name: String,
        player_id: i64,
        townhall_level: i64,
    }
    let target_city: Option<C> = sqlx::query_as(
        "SELECT id, name, player_id, townhall_level::bigint AS townhall_level FROM city WHERE tile_id = $1",
    )
    .bind(tile_id)
    .fetch_optional(pool)
    .await?;
    let owner_city: Option<C> = match (&target_city, tile.owner_city_id) {
        (Some(c), _) => Some(C {
            id: c.id,
            name: c.name.clone(),
            player_id: c.player_id,
            townhall_level: c.townhall_level,
        }),
        (None, Some(ocid)) => sqlx::query_as(
            "SELECT id, name, player_id, townhall_level::bigint AS townhall_level FROM city WHERE id = $1",
        )
        .bind(ocid)
        .fetch_optional(pool)
        .await?,
        _ => None,
    };

    let target_kind = if target_city.is_some() {
        "city"
    } else if tile.status == 4 {
        "kou"
    } else if tile.owner_city_id.is_some() {
        "ownedWildland"
    } else {
        "wildland"
    };
    let target_kind_label = match target_kind {
        "city" => "玩家城市",
        "kou" => "寇据点",
        "ownedWildland" => "有主野地",
        _ => "无主野地",
    };

    let mut target = Map::new();
    target.insert("tileId".into(), json!(tile_id));
    target.insert("tileX".into(), json!(tile.x));
    target.insert("tileY".into(), json!(tile.y));
    target.insert("terrain".into(), json!(tile.terrain));
    target.insert("terrainName".into(), json!(terrain_name(tile.terrain)));
    target.insert("targetKind".into(), json!(target_kind));
    target.insert("targetKindLabel".into(), json!(target_kind_label));
    if let Some(c) = &owner_city {
        let player_name: Option<String> = sqlx::query_scalar("SELECT username FROM player WHERE id = $1")
            .bind(c.player_id)
            .fetch_optional(pool)
            .await?;
        target.insert("cityId".into(), json!(c.id));
        target.insert("cityName".into(), json!(c.name));
        target.insert("cityCode".into(), json!(format!("#{}", c.id)));
        target.insert("playerId".into(), json!(c.player_id));
        target.insert("townhallLevel".into(), json!(c.townhall_level));
        target.insert("playerName".into(), player_name.map(Value::String).unwrap_or(Value::Null));
    }
    obj.insert("target".into(), Value::Object(target));

    let pvp = target_city.is_some() && tile.status == 2 && report_type != 1;
    obj.insert("pvp".into(), json!(pvp));
    obj.insert("pvpLabel".into(), if pvp { json!("PVP") } else { Value::Null });
    if !pvp {
        return Ok(());
    }

    let viewer_side = match obj.get("viewerSide").and_then(|v| v.as_str()) {
        Some("DEFENDER") => "DEFENDER",
        _ => "ATTACKER",
    }
    .to_string();
    obj.insert("viewerSide".into(), json!(viewer_side));
    obj.insert("privacyHidden".into(), json!(true));
    if let Some(panels) = obj.get_mut("panels") {
        redact_panels(panels, &viewer_side);
    }
    if let Some(units) = obj.get_mut("units") {
        redact_units(units, &viewer_side);
    }
    Ok(())
}

fn forbidden() -> crate::error::ApiError {
    crate::error::ApiError::forbidden()
}

pub async fn list(state: &Arc<AppState>, player_id: i64, city_id: i64, limit: i64) -> Result<Value, crate::error::ApiError> {
    let owner: Option<i64> = sqlx::query_scalar("SELECT player_id FROM city WHERE id = $1")
        .bind(city_id)
        .fetch_optional(&state.pool)
        .await?;
    if owner != Some(player_id) {
        return Err(forbidden());
    }
    #[derive(sqlx::FromRow)]
    struct ReportRow {
        id: i64,
        type_: i64,
        seed: i64,
        created_at: chrono::DateTime<chrono::Utc>,
        payload: String,
    }
    let rows: Vec<ReportRow> = sqlx::query_as(
        "SELECT id, type::bigint AS type_, seed, created_at, payload::text AS payload \
         FROM battle_report WHERE city_id = $1 ORDER BY id DESC LIMIT $2",
    )
    .bind(city_id)
    .bind(limit.min(100))
    .fetch_all(&state.pool)
    .await?;

    let mut out = Vec::new();
    for r in rows {
        let mut payload: Value = serde_json::from_str(&r.payload).unwrap_or_else(|_| json!({}));
        let _ = decorate(&state.pool, &mut payload, r.type_).await;
        out.push(json!({
            "id": r.id,
            "type": r.type_,
            "seed": r.seed,
            "createdAt": r.created_at.timestamp_millis(),
            "payload": payload,
        }));
    }
    Ok(Value::Array(out))
}

/// 观战回放：优先读进程内的实时战况（`LiveState`），战斗结束/不存在时回退 payload.live。
pub async fn live(state: &Arc<AppState>, player_id: i64, id: i64) -> Result<Value, crate::error::ApiError> {
    let row: Option<(i64, i64, String)> =
        sqlx::query_as("SELECT city_id, type::bigint, payload::text FROM battle_report WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.pool)
            .await?;
    let Some((city_id, type_, raw)) = row else {
        return Err(crate::error::ApiError::param("战报不存在"));
    };
    let owner: Option<i64> = sqlx::query_scalar("SELECT player_id FROM city WHERE id = $1")
        .bind(city_id)
        .fetch_optional(&state.pool)
        .await?;
    if owner != Some(player_id) {
        return Err(forbidden());
    }
    if let Some(live) = state.live.live(id) {
        return Ok(live);
    }
    if let Some(live) = crate::phantom::live_of(state, id) {
        return Ok(live);
    }
    let mut payload: Value = serde_json::from_str(&raw).unwrap_or_else(|_| json!({}));
    decorate(&state.pool, &mut payload, type_).await?;
    match payload.get("live") {
        Some(live) if live.is_object() => Ok(live.clone()),
        _ => Ok(json!({ "status": "FINISHED", "phase": "FINISHED" })),
    }
}

