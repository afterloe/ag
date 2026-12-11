//! 数据访问：城市/建筑/队列/地图/野地/战报/公告。

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Row};

#[derive(Debug, Clone)]
pub struct CityRow {
    pub id: i64,
    pub player_id: i64,
    pub name: String,
    pub tile_id: i64,
    pub tile_x: i64,
    pub tile_y: i64,
    pub townhall_level: i64,
    pub tax_rate: i64,
    pub food: i64,
    pub stone: i64,
    pub oil: i64,
    pub rare: i64,
    pub gold: i64,
    pub population: i64,
    pub working_pop: i64,
    pub idle_pop: i64,
    pub last_calc_time: Option<DateTime<Utc>>,
    pub townhall_upgrading_to: Option<i64>,
    pub townhall_finish_at: Option<DateTime<Utc>>,
    pub store_food_pct: i32,
    pub store_stone_pct: i32,
    pub store_oil_pct: i32,
    pub store_rare_pct: i32,
    pub wall_broken: bool,
}

pub const CITY_COLUMNS: &str = "c.id, c.player_id, c.name, c.tile_id, t.x::bigint AS tile_x, t.y::bigint AS tile_y, \
    c.townhall_level::bigint AS townhall_level, c.tax_rate::bigint AS tax_rate, c.food::bigint AS food, \
    c.stone::bigint AS stone, c.oil::bigint AS oil, c.rare::bigint AS rare, c.gold::bigint AS gold, \
    c.population::bigint AS population, c.working_pop::bigint AS working_pop, c.idle_pop::bigint AS idle_pop, \
    c.last_calc_time, c.townhall_upgrading_to::bigint AS townhall_upgrading_to, c.townhall_finish_at, \
    c.store_food_pct, c.store_stone_pct, c.store_oil_pct, c.store_rare_pct, c.wall_broken";

pub fn map_city(row: &sqlx::postgres::PgRow) -> CityRow {
    CityRow {
        id: row.get("id"),
        player_id: row.get("player_id"),
        name: row.get("name"),
        tile_id: row.get("tile_id"),
        tile_x: row.get("tile_x"),
        tile_y: row.get("tile_y"),
        townhall_level: row.get("townhall_level"),
        tax_rate: row.get("tax_rate"),
        food: row.get("food"),
        stone: row.get("stone"),
        oil: row.get("oil"),
        rare: row.get("rare"),
        gold: row.get("gold"),
        population: row.get("population"),
        working_pop: row.get("working_pop"),
        idle_pop: row.get("idle_pop"),
        last_calc_time: row.get("last_calc_time"),
        townhall_upgrading_to: row.get("townhall_upgrading_to"),
        townhall_finish_at: row.get("townhall_finish_at"),
        store_food_pct: row.get("store_food_pct"),
        store_stone_pct: row.get("store_stone_pct"),
        store_oil_pct: row.get("store_oil_pct"),
        store_rare_pct: row.get("store_rare_pct"),
        wall_broken: row.get("wall_broken"),
    }
}

pub async fn find_city(pool: &PgPool, city_id: i64) -> sqlx::Result<Option<CityRow>> {
    let sql = format!("SELECT {CITY_COLUMNS} FROM city c JOIN tile t ON t.id = c.tile_id WHERE c.id = $1");
    let row = sqlx::query(&sql).bind(city_id).fetch_optional(pool).await?;
    Ok(row.as_ref().map(map_city))
}

pub async fn cities_of_player(pool: &PgPool, player_id: i64) -> sqlx::Result<Vec<CityRow>> {
    let sql = format!(
        "SELECT {CITY_COLUMNS} FROM city c JOIN tile t ON t.id = c.tile_id WHERE c.player_id = $1 ORDER BY c.id"
    );
    let rows = sqlx::query(&sql).bind(player_id).fetch_all(pool).await?;
    Ok(rows.iter().map(map_city).collect())
}

pub async fn update_city_settle(
    pool: &PgPool,
    city_id: i64,
    food: i64,
    stone: i64,
    oil: i64,
    rare: i64,
    gold: i64,
    population: i64,
    working_pop: i64,
    idle_pop: i64,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE city SET food = $2, stone = $3, oil = $4, rare = $5, gold = $6, population = $7, \
         working_pop = $8, idle_pop = $9, last_calc_time = now() WHERE id = $1",
    )
    .bind(city_id)
    .bind(food)
    .bind(stone)
    .bind(oil)
    .bind(rare)
    .bind(gold)
    .bind(population)
    .bind(working_pop)
    .bind(idle_pop)
    .execute(pool)
    .await?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct BuildingRow {
    pub id: i64,
    pub city_id: i64,
    pub slot_no: i64,
    pub slot_kind: i64,
    pub building_type: i64,
    pub level: i64,
    pub work_pop: i64,
    pub upgrading_to: Option<i64>,
    pub finish_at: Option<DateTime<Utc>>,
}

pub async fn buildings_of_city(pool: &PgPool, city_id: i64) -> sqlx::Result<Vec<BuildingRow>> {
    let rows = sqlx::query(
        "SELECT id, city_id, slot_no::bigint AS slot_no, slot_kind::bigint AS slot_kind, \
         building_type::bigint AS building_type, level::bigint AS level, work_pop::bigint AS work_pop, \
         upgrading_to::bigint AS upgrading_to, finish_at \
         FROM building WHERE city_id = $1 ORDER BY slot_kind, slot_no",
    )
    .bind(city_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| BuildingRow {
            id: r.get("id"),
            city_id: r.get("city_id"),
            slot_no: r.get("slot_no"),
            slot_kind: r.get("slot_kind"),
            building_type: r.get("building_type"),
            level: r.get("level"),
            work_pop: r.get("work_pop"),
            upgrading_to: r.get("upgrading_to"),
            finish_at: r.get("finish_at"),
        })
        .collect())
}

/// 某类型建筑最高等级。
pub async fn max_building_level(pool: &PgPool, city_id: i64, building_type: i64) -> sqlx::Result<i64> {
    let v: Option<i64> = sqlx::query_scalar(
        "SELECT COALESCE(MAX(level),0)::bigint FROM building WHERE city_id = $1 AND building_type = $2",
    )
    .bind(city_id)
    .bind(building_type)
    .fetch_one(pool)
    .await?;
    Ok(v.unwrap_or(0))
}

/// 账号级科技等级（player_tech）。
pub async fn tech_levels(pool: &PgPool, player_id: i64) -> sqlx::Result<std::collections::HashMap<i64, i64>> {
    let rows = sqlx::query("SELECT tech_id::bigint AS tech_id, level::bigint AS level FROM player_tech WHERE player_id = $1")
        .bind(player_id)
        .fetch_all(pool)
        .await?;
    Ok(rows.iter().map(|r| (r.get::<i64, _>("tech_id"), r.get::<i64, _>("level"))).collect())
}

/// 本城归属野地（产出加成用）。
pub async fn owned_tiles(pool: &PgPool, city_id: i64) -> sqlx::Result<Vec<(i64, i64)>> {
    let rows = sqlx::query(
        "SELECT terrain::bigint AS terrain, level::bigint AS level FROM tile WHERE owner_city_id = $1 AND status = 3",
    )
    .bind(city_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(|r| (r.get::<i64, _>("terrain"), r.get::<i64, _>("level"))).collect())
}

pub async fn mayor_logi(pool: &PgPool, city_id: i64) -> sqlx::Result<i64> {
    let v: Option<i64> = sqlx::query_scalar(
        "SELECT o.logi::bigint FROM officer o JOIN city c ON c.mayor_officer_id = o.id WHERE c.id = $1",
    )
    .bind(city_id)
    .fetch_optional(pool)
    .await?;
    Ok(v.unwrap_or(0))
}

pub async fn city_units(pool: &PgPool, city_id: i64) -> sqlx::Result<Vec<(i64, i64)>> {
    let rows = sqlx::query(
        "SELECT unit_type::bigint AS unit_type, unit_count::bigint AS unit_count FROM city_unit \
         WHERE city_id = $1 AND unit_count > 0",
    )
    .bind(city_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(|r| (r.get::<i64, _>("unit_type"), r.get::<i64, _>("unit_count"))).collect())
}

pub async fn active_orders(pool: &PgPool, city_id: i64) -> sqlx::Result<Vec<(i64, i64, i64, Option<DateTime<Utc>>)>> {
    let rows = sqlx::query(
        "SELECT unit_type::bigint AS unit_type, unit_count::bigint AS unit_count, factory_id, finish_at \
         FROM unit_order WHERE city_id = $1 AND status = 1 ORDER BY finish_at LIMIT 50",
    )
    .bind(city_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| (r.get::<i64, _>("unit_type"), r.get::<i64, _>("unit_count"), r.get::<i64, _>("factory_id"), r.get("finish_at")))
        .collect())
}

/// 军官黄金工资基数：参谋部在编（status=2）等级总和。
pub async fn officer_level_sum(pool: &PgPool, city_id: i64) -> sqlx::Result<i64> {
    let v: Option<i64> = sqlx::query_scalar(
        "SELECT COALESCE(SUM(level),0)::bigint FROM officer WHERE city_id = $1 AND status = 2",
    )
    .bind(city_id)
    .fetch_one(pool)
    .await?;
    Ok(v.unwrap_or(0))
}

/// 野外驻军快照：已到达（归属城）或战斗中的远征编队。
pub async fn field_unit_snapshots(pool: &PgPool, city_id: i64) -> sqlx::Result<Vec<String>> {
    let rows = sqlx::query(
        "SELECT e.composition_snapshot::text AS snap FROM expedition e JOIN tile t ON t.id = e.to_tile_id \
         WHERE (e.status = 'ARRIVED' AND COALESCE(t.owner_city_id, e.city_id) = $1) \
            OR (e.status = 'FIGHTING' AND e.city_id = $1)",
    )
    .bind(city_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(|r| r.get::<String, _>("snap")).collect())
}

/// 域外黑洞中尚未返程结算的队伍快照（同样按野外驻军耗粮）。
pub async fn phantom_snapshots(pool: &PgPool, city_id: i64) -> sqlx::Result<Vec<String>> {
    let rows = sqlx::query(
        "SELECT r.payload::text AS snap FROM phantom_battle b JOIN battle_report r ON r.id = b.report_id \
         WHERE b.city_id = $1 AND b.participation_granted = FALSE",
    )
    .bind(city_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(|r| r.get::<String, _>("snap")).collect())
}

pub async fn player_race(pool: &PgPool, player_id: i64) -> sqlx::Result<Option<i64>> {    let v: Option<i64> = sqlx::query_scalar("SELECT race_id::bigint FROM player_race WHERE player_id = $1")
        .bind(player_id)
        .fetch_optional(pool)
        .await?;
    Ok(v)
}

/// 到点完工：市政中心升级 + 普通建筑升级（原子，和 Java 一致）。
pub async fn complete_due(pool: &PgPool, city_id: i64) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE city SET townhall_level = townhall_upgrading_to, townhall_upgrading_to = NULL, townhall_finish_at = NULL \
         WHERE id = $1 AND townhall_upgrading_to IS NOT NULL AND townhall_finish_at <= now()",
    )
    .bind(city_id)
    .execute(pool)
    .await?;
    // 城墙升级完工 = 修复完成：同步清掉破损状态（设计 09-战斗系统 城墙破损）。
    sqlx::query(
        "WITH done AS ( \
             UPDATE building SET level = upgrading_to, upgrading_to = NULL, finish_at = NULL \
             WHERE city_id = $1 AND upgrading_to IS NOT NULL AND finish_at <= now() \
             RETURNING building_type \
         ) \
         UPDATE city SET wall_broken = FALSE \
         WHERE id = $1 AND wall_broken AND EXISTS (SELECT 1 FROM done WHERE building_type = 8)",
    )
    .bind(city_id)
    .execute(pool)
    .await?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct OwnedTile {
    pub id: i64,
    pub x: i64,
    pub y: i64,
    pub terrain: i64,
    pub level: i64,
    pub next_decay_at: Option<DateTime<Utc>>,
}

/// 已占领野地（tile.status=3），与 Java `findOwnedByCity` 同序。
pub async fn owned_tiles_detail(pool: &PgPool, city_id: i64) -> sqlx::Result<Vec<OwnedTile>> {
    let rows = sqlx::query(
        "SELECT id, x::bigint AS x, y::bigint AS y, terrain::bigint AS terrain, level::bigint AS level, next_decay_at \
         FROM tile WHERE status = 3 AND owner_city_id = $1 ORDER BY level DESC, id",
    )
    .bind(city_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| OwnedTile {
            id: r.get("id"),
            x: r.get("x"),
            y: r.get("y"),
            terrain: r.get("terrain"),
            level: r.get("level"),
            next_decay_at: r.get("next_decay_at"),
        })
        .collect())
}

/// 已到达的远征（status='ARRIVED'），返回 (id, to_tile_id, composition, carrying)。
pub async fn arrived_expeditions(
    pool: &PgPool,
    city_id: i64,
) -> sqlx::Result<Vec<(i64, i64, String, String)>> {
    let rows = sqlx::query(
        "SELECT id, to_tile_id, composition_snapshot::text AS comp, carrying::text AS carry \
         FROM expedition WHERE city_id = $1 AND status = 'ARRIVED' ORDER BY id DESC LIMIT 50",
    )
    .bind(city_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| (r.get("id"), r.get("to_tile_id"), r.get("comp"), r.get("carry")))
        .collect())
}

/// 武将简要信息：(显示名, 后勤)
pub async fn officer_brief(pool: &PgPool, id: i64) -> sqlx::Result<Option<(String, i64)>> {
    let row = sqlx::query(
        "SELECT CASE WHEN nickname IS NOT NULL AND nickname <> '' THEN nickname ELSE name END AS disp, \
         logi::bigint AS logi FROM officer WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| (r.get::<String, _>("disp"), r.get::<i64, _>("logi"))))
}

