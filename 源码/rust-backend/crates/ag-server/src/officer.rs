//! 军官系统（07-军官系统）：军校推荐位/刷新/招募、参谋部、跨城调动、市长任命、
//! 外号/解雇、道具养成与技能。
//!
//! 语义逐行对齐 Java `OfficerController` / `OfficerService` / `OfficerMapper`：
//! - 推荐位：军校等级 N → N 个推荐位；刷新补满 N 名，招募后空缺不自动补齐（7.1/7.9）
//! - 刷新：每日 03:00（北京时间）自动刷新且不占次数；每日免费 5 次（按城市独立），
//!   用完后收 67×军校等级黄金（以 Java 源码常量 `67L * academyLevel` 为准，
//!   控制器注释里的「50×」是过期注释）
//! - 招募：只耗黄金 100/200/400/800/1500（实际常量 135/270/540/1080/2025，按星级），
//!   进入参谋部（容量 = 参谋部等级）
//! - 市长：后勤 → 资源生产系数 1 + 后勤×0.5%（7.6）
//! - 军官状态：1 = 军校推荐位，2 = 参谋部在编
//!
//! 注：本文件只读依赖 crate 内既有模块（auth/calc/config/db/error），不新增任何依赖。
//! 读 `skills` 一律 `::text` 后按 JSON 解析；写 `skills` 沿用 Java 的 `$2::jsonb`
//! （PG 允许任意类型按赋值语义落到 text 列，实测生产库该列即 text）。

use std::collections::HashSet;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use serde_json::{json, Map, Value};
use sqlx::Row;

use crate::db;
use crate::error::{self, ApiError};

type Ctx = Arc<crate::AppState>;

// ---------------------------------------------------------------- 常量（对齐 Java OfficerService）

const TYPE_ACADEMY: i64 = 17; // 军校
const TYPE_STAFF: i64 = 18; // 参谋部
const ACADEMY_DAILY_FREE: i64 = 5;
const ACADEMY_REFRESH_HOUR: i64 = 3;

/// 星级概率表（7.3），下标 = 军校等级-1 → {1星,2星,3星,4星,5星}（百分比）
const STAR_PCT: [[i64; 5]; 10] = [
    [60, 30, 10, 0, 0],
    [50, 33, 15, 2, 0],
    [40, 35, 20, 5, 0],
    [33, 32, 23, 10, 2],
    [25, 30, 25, 15, 5],
    [20, 28, 27, 18, 7],
    [15, 25, 30, 20, 10],
    [13, 23, 30, 22, 12],
    [12, 22, 30, 23, 13],
    [10, 20, 30, 25, 15],
];
/// 主/副属性上限区间（7.5），下标 = 星级-1 → {min, max}
const MAIN_RANGE: [[i64; 2]; 5] = [[30, 40], [45, 55], [60, 70], [75, 85], [90, 100]];
const SUB_RANGE: [[i64; 2]; 5] = [[10, 20], [15, 25], [20, 30], [25, 35], [30, 40]];
/// 招募成本（7.9），下标 = 星级-1
const RECRUIT_COST: [i64; 5] = [135, 270, 540, 1080, 2025];
/// 生成技能概率（5.3）：1/2/3 星必得概率
const SKILL_BASE_PCT: [i64; 3] = [5, 10, 20];
/// 技能池 12 种（5.3，各 3 级）
const SKILLS: [&str; 12] = [
    "势如破竹", "固若金汤", "要塞齐射", "军魂不灭", // A 组
    "制空", "锋线突击", "舰阵", // B 组
    "一击致命", "连战", "闪转腾挪", // C 组
    "还击", "明察秋毫", // 被动 / D 组
];
/// 名字池（13.12）：姓 10 + 名 16
const SURNAMES: [&str; 10] = ["欧阳", "吴", "萧", "冯", "钱", "秦", "赵", "沈", "韩", "柳"];
const GIVEN: [&str; 16] = [
    "山", "朔", "镇", "岩", "霆", "枭", "鸿", "策", "岳", "川", "烈", "铭", "岚", "锋", "澜", "骁",
];
const TYPE_NAMES: [&str; 3] = ["学识型", "后勤型", "军事型"];

/// 道具 id（config/items.json）
const ITEM_JIANGXING: i64 = 1; // 将星令
const ITEM_BINGSHU: i64 = 2; // 兵书残卷
const ITEM_POGE: i64 = 3; // 破格令
const ITEM_WUDAO: i64 = 4; // 悟道卷
const ITEM_YANWU: i64 = 5; // 演武卷
const ITEM_ZHANGONG: i64 = 6; // 战功簿
const ITEM_ZHENCHUAN: i64 = 7; // 真传卷

/// 破格令额度：星级 → {主属性, 副属性}
const POGE_QUOTA: [[i64; 2]; 5] = [[20, 10], [27, 12], [35, 15], [42, 17], [50, 20]];
/// 将星令升星成功率：1→2 / 2→3 / 3→4 / 4→5（%）
const STARUP_PCT: [i64; 4] = [100, 80, 60, 40];

/// Java `ErrorCode.SLOT_OCCUPIED` = 3002（Rust error.rs 里同值常量名为 IDEMPOTENT_CONFLICT）
const SLOT_OCCUPIED: i32 = 3002;

// ---------------------------------------------------------------- 路由

pub fn routes() -> Router<std::sync::Arc<crate::AppState>> {
    Router::new()
        .route("/api/cities/{id}/officers/academy", get(academy))
        .route("/api/cities/{id}/officers/refresh", post(refresh))
        .route("/api/cities/{id}/officers/{officerId}/recruit", post(recruit))
        .route("/api/cities/{id}/officers/staff", get(staff))
        .route("/api/cities/{id}/officers/transfer-options", get(transfer_options))
        .route("/api/officers/{officerId}/transfer", post(transfer))
        .route("/api/cities/{id}/officers/{officerId}/mayor", post(appoint_mayor))
        .route("/api/cities/{id}/officers/mayor", delete(remove_mayor))
        .route("/api/officers/{officerId}/nickname", post(set_nickname))
        .route("/api/officers/{officerId}/use-item", post(use_item))
        .route("/api/officers/{officerId}/swap-skill", post(swap_skill))
        .route("/api/officers/{officerId}/dismiss", post(dismiss))
}

// ---------------------------------------------------------------- 错误文案（照抄 Java ErrorCode + BizException）

fn param(detail: impl std::fmt::Display) -> ApiError {
    ApiError::new(error::PARAM_ERROR, format!("参数错误: {detail}"))
}

fn amount(detail: impl std::fmt::Display) -> ApiError {
    ApiError::new(error::PARAM_AMOUNT_INVALID, format!("数量不符合规则: {detail}"))
}

fn resource(detail: impl std::fmt::Display) -> ApiError {
    ApiError::new(error::RESOURCE_SHORTAGE, format!("资源不足: {detail}"))
}

fn conflict(detail: impl std::fmt::Display) -> ApiError {
    ApiError::new(error::STATE_ERROR, format!("状态冲突: {detail}"))
}

fn slot(detail: impl std::fmt::Display) -> ApiError {
    ApiError::new(SLOT_OCCUPIED, format!("卡槽/槽位已占用: {detail}"))
}

/// Java `new BizException(ErrorCode.FORBIDDEN)`（无 detail）→ message 恰为「无权限」
fn forbidden() -> ApiError {
    ApiError::new(error::FORBIDDEN, "无权限")
}

// ---------------------------------------------------------------- 实体与读取

#[derive(Debug, Clone)]
struct Officer {
    id: i64,
    city_id: i64,
    status: i64,
    name: String,
    nickname: Option<String>,
    star: i64,
    typ: i64,
    level: i64,
    exp: i64,
    logi: i64,
    logi_cap: i64,
    mil: i64,
    mil_cap: i64,
    scholar: i64,
    scholar_cap: i64,
    extra_logi: i64,
    extra_mil: i64,
    extra_scholar: i64,
    mayor_since: Option<DateTime<Utc>>,
    skills: String,
    is_mayor: bool,
}

/// 全部 `::bigint` 读取，避免 smallint/int4 的 ColumnDecode panic；jsonb/text 一律 `::text`。
const OFFICER_COLS: &str = "id, city_id, status::bigint AS status, name, nickname, \
    star::bigint AS star, type::bigint AS otype, level::bigint AS level, exp::bigint AS exp, \
    logi::bigint AS logi, logi_cap::bigint AS logi_cap, mil::bigint AS mil, mil_cap::bigint AS mil_cap, \
    scholar::bigint AS scholar, scholar_cap::bigint AS scholar_cap, extra_logi::bigint AS extra_logi, \
    extra_mil::bigint AS extra_mil, extra_scholar::bigint AS extra_scholar, mayor_since, \
    skills::text AS skills, is_mayor";

fn map_officer(r: &sqlx::postgres::PgRow) -> Officer {
    Officer {
        id: r.get("id"),
        city_id: r.get("city_id"),
        status: r.get("status"),
        name: r.get("name"),
        nickname: r.get("nickname"),
        star: r.get("star"),
        typ: r.get("otype"),
        level: r.get("level"),
        exp: r.get("exp"),
        logi: r.get("logi"),
        logi_cap: r.get("logi_cap"),
        mil: r.get("mil"),
        mil_cap: r.get("mil_cap"),
        scholar: r.get("scholar"),
        scholar_cap: r.get("scholar_cap"),
        extra_logi: r.get("extra_logi"),
        extra_mil: r.get("extra_mil"),
        extra_scholar: r.get("extra_scholar"),
        mayor_since: r.get("mayor_since"),
        skills: r.get("skills"),
        is_mayor: r.get("is_mayor"),
    }
}

async fn find_by_id(state: &Ctx, officer_id: i64) -> Result<Option<Officer>, ApiError> {
    let sql = format!("SELECT {OFFICER_COLS} FROM officer WHERE id = $1");
    let row = sqlx::query(&sql).bind(officer_id).fetch_optional(&state.pool).await?;
    Ok(row.as_ref().map(map_officer))
}

async fn find_by_city_status(state: &Ctx, city_id: i64, status: i64) -> Result<Vec<Officer>, ApiError> {
    let sql = format!(
        "SELECT {OFFICER_COLS} FROM officer WHERE city_id = $1 AND status = $2 ORDER BY id"
    );
    let rows = sqlx::query(&sql)
        .bind(city_id)
        .bind(status as i16)
        .fetch_all(&state.pool)
        .await?;
    Ok(rows.iter().map(map_officer).collect())
}

async fn find_mayor(state: &Ctx, city_id: i64) -> Result<Option<Officer>, ApiError> {
    let sql = format!(
        "SELECT {OFFICER_COLS} FROM officer WHERE city_id = $1 AND is_mayor = TRUE AND status = 2 LIMIT 1"
    );
    let row = sqlx::query(&sql).bind(city_id).fetch_optional(&state.pool).await?;
    Ok(row.as_ref().map(map_officer))
}

async fn count_staff(state: &Ctx, city_id: i64) -> Result<i64, ApiError> {
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM officer WHERE city_id = $1 AND status = 2",
    )
    .bind(city_id)
    .fetch_one(&state.pool)
    .await?;
    Ok(n)
}

/// Java `owned`：城市不存在或不属于该玩家 → FORBIDDEN。
/// Rust 侧沿用惰性结算（与 main.rs `load_owned` 一致），使黄金等资源为最新值。
async fn load_owned(state: &Ctx, player_id: i64, city_id: i64) -> Result<db::CityRow, ApiError> {
    let Some(raw) = db::find_city(&state.pool, city_id).await? else {
        return Err(forbidden());
    };
    if raw.player_id != player_id {
        return Err(forbidden());
    }
    Ok(crate::calc::settle_and_load(state, city_id).await?)
}

/// Java `mustOwn`：先按军官找城，再校验城归属。
async fn must_own(state: &Ctx, player_id: i64, officer_id: i64) -> Result<Officer, ApiError> {
    let Some(o) = find_by_id(state, officer_id).await? else {
        return Err(param("军官不存在"));
    };
    match db::find_city(&state.pool, o.city_id).await? {
        Some(c) if c.player_id == player_id => Ok(o),
        _ => Err(forbidden()),
    }
}

// ---------------------------------------------------------------- 城市辅助

/// Java `CityMapper.settle`：只写资源/黄金/空闲人口/结算时间（不写人口）。
async fn settle_city_gold(state: &Ctx, city: &db::CityRow, gold: i64) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE city SET food = $2, stone = $3, oil = $4, rare = $5, gold = $6, idle_pop = $7, \
         last_calc_time = now() WHERE id = $1",
    )
    .bind(city.id)
    .bind(city.food)
    .bind(city.stone)
    .bind(city.oil)
    .bind(city.rare)
    .bind(gold)
    .bind(city.idle_pop)
    .execute(&state.pool)
    .await?;
    Ok(())
}

async fn set_mayor_city(state: &Ctx, city_id: i64, officer_id: Option<i64>) -> Result<(), ApiError> {
    sqlx::query("UPDATE city SET mayor_officer_id = $2 WHERE id = $1")
        .bind(city_id)
        .bind(officer_id)
        .execute(&state.pool)
        .await?;
    Ok(())
}

async fn mayor_officer_id(state: &Ctx, city_id: i64) -> Result<Option<i64>, ApiError> {
    let mayor: Option<i64> = sqlx::query_scalar("SELECT mayor_officer_id FROM city WHERE id = $1")
        .bind(city_id)
        .fetch_one(&state.pool)
        .await?;
    Ok(mayor)
}

async fn set_academy_refresh(
    state: &Ctx,
    city_id: i64,
    free: i64,
    day: NaiveDate,
) -> Result<(), ApiError> {
    sqlx::query("UPDATE city SET academy_free_refresh = $2, academy_refresh_date = $3 WHERE id = $1")
        .bind(city_id)
        .bind(free as i16)
        .bind(day)
        .execute(&state.pool)
        .await?;
    Ok(())
}

async fn academy_state(state: &Ctx, city_id: i64) -> Result<(i64, Option<NaiveDate>), ApiError> {
    let row = sqlx::query(
        "SELECT academy_free_refresh::bigint AS free, academy_refresh_date FROM city WHERE id = $1",
    )
    .bind(city_id)
    .fetch_one(&state.pool)
    .await?;
    let free: i64 = row.get("free");
    let date: Option<NaiveDate> = row.get("academy_refresh_date");
    Ok((free, date))
}

/// 军校「自然日」以北京时间 03:00 为边界；03:00 前仍算前一天。
fn academy_day() -> NaiveDate {
    (Utc::now() + Duration::hours(8 - ACADEMY_REFRESH_HOUR)).date_naive()
}

/// 下一次 03:00 自动刷新时间（epoch millis，仅前端展示）。
fn next_academy_refresh_ms() -> i64 {
    let now_cn = Utc::now() + Duration::hours(8);
    let today = now_cn
        .date_naive()
        .and_hms_opt(ACADEMY_REFRESH_HOUR as u32, 0, 0)
        .expect("合法时刻");
    let target = if now_cn.naive_utc() < today {
        today
    } else {
        today + Duration::days(1)
    };
    (target - Duration::hours(8)).and_utc().timestamp_millis()
}

// ---------------------------------------------------------------- 生成（军校口径）

struct NewOfficer {
    city_id: i64,
    status: i64,
    name: String,
    star: i64,
    typ: i64,
    level: i64,
    exp: i64,
    logi: i64,
    logi_cap: i64,
    mil: i64,
    mil_cap: i64,
    scholar: i64,
    scholar_cap: i64,
    skills: String,
}

fn generate(city_id: i64, status: i64, academy_level: i64) -> NewOfficer {
    let mut rng = rand::rngs::StdRng::from_entropy();
    let star = roll_star(&mut rng, academy_level);
    let typ = roll_type(&mut rng);
    let caps = roll_caps(&mut rng, star, typ);
    let logi = roll_cur(&mut rng, caps[0]);
    let mil = roll_cur(&mut rng, caps[1]);
    let scholar = roll_cur(&mut rng, caps[2]);
    NewOfficer {
        city_id,
        status,
        name: roll_name(&mut rng),
        star,
        typ,
        level: 1,
        exp: 0,
        logi,
        logi_cap: caps[0],
        mil,
        mil_cap: caps[1],
        scholar,
        scholar_cap: caps[2],
        skills: roll_skills(&mut rng, star),
    }
}

/// 野地守军临时军官（Java `OfficerService.randomFieldOfficer`）：与军校同口径生成，
/// 不落库、不进参谋部，只写进战斗快照。等级 = 野地等级（1~10）。
pub(crate) fn random_field_officer(level: i64) -> Value {
    let o = generate(0, 0, level.clamp(1, 10));
    let skills: Value = serde_json::from_str(&o.skills).unwrap_or_else(|_| json!([]));
    json!({
        "name": o.name,
        "star": o.star,
        "str": o.mil,
        "wis": o.scholar,
        "lead": o.logi,
        "skills": skills,
    })
}

fn roll_star(rng: &mut rand::rngs::StdRng, academy_level: i64) -> i64 {
    let pct = STAR_PCT[(academy_level.clamp(1, 10) - 1) as usize];
    let mut roll: i64 = rng.gen_range(0..100);
    for (i, p) in pct.iter().enumerate() {
        if roll < *p {
            return i as i64 + 1;
        }
        roll -= *p;
    }
    1
}

/// 类型：学识 50% / 后勤 30% / 军事 20%（7.4）
fn roll_type(rng: &mut rand::rngs::StdRng) -> i64 {
    let roll: i64 = rng.gen_range(0..100);
    if roll < 50 {
        1
    } else if roll < 80 {
        2
    } else {
        3
    }
}

/// 三项上限：主属性取主区间，另两项取副区间（7.5）。返回 [后勤, 军事, 学识]。
fn roll_caps(rng: &mut rand::rngs::StdRng, star: i64, typ: i64) -> [i64; 3] {
    let star_idx = star.clamp(1, 5) as usize - 1;
    let main = MAIN_RANGE[star_idx];
    let sub = SUB_RANGE[star_idx];
    let mut caps = [0i64; 3];
    for (i, slot) in caps.iter_mut().enumerate() {
        let range = if i as i64 + 1 == typ { main } else { sub };
        *slot = range[0] + rng.gen_range(0..=(range[1] - range[0]));
    }
    [caps[1], caps[2], caps[0]]
}

/// 当前值 = 上限 × 60%~80% 均匀随机，向下取整（7.5 生成细则 4）
fn roll_cur(rng: &mut rand::rngs::StdRng, cap: i64) -> i64 {
    (cap as f64 * (0.60 + 0.20 * rng.gen::<f64>())).floor() as i64
}

/// 名字：姓池 + 1~2 个名字（可重复取字），13.12
fn roll_name(rng: &mut rand::rngs::StdRng) -> String {
    let surname = SURNAMES[rng.gen_range(0..SURNAMES.len())];
    let n = rng.gen_range(0..2) + 1;
    let mut name = String::from(surname);
    for _ in 0..n {
        name.push_str(GIVEN[rng.gen_range(0..GIVEN.len())]);
    }
    name
}

/// 技能（5.3 星级表）：不重复抽取，生成时一律 1 级
fn roll_skills(rng: &mut rand::rngs::StdRng, star: i64) -> String {
    let mut pool: Vec<usize> = (0..SKILLS.len()).collect();
    pool.shuffle(rng);
    let count = if star <= 3 {
        if rng.gen_range(0..100) < SKILL_BASE_PCT[(star.clamp(1, 3) - 1) as usize] {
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
    let picked: Vec<(i64, i64)> = pool
        .iter()
        .take(count.min(3))
        .map(|i| (*i as i64 + 1, 1))
        .collect();
    write_skills(&picked)
}

async fn insert_officer(state: &Ctx, o: &NewOfficer) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO officer(city_id, status, name, star, type, level, exp, logi, logi_cap, \
         mil, mil_cap, scholar, scholar_cap, skills) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)",
    )
    .bind(o.city_id)
    .bind(o.status as i16)
    .bind(o.name.as_str())
    .bind(o.star as i16)
    .bind(o.typ as i16)
    .bind(o.level as i32)
    .bind(o.exp as i32)
    .bind(o.logi as i32)
    .bind(o.logi_cap as i32)
    .bind(o.mil as i32)
    .bind(o.mil_cap as i32)
    .bind(o.scholar as i32)
    .bind(o.scholar_cap as i32)
    .bind(o.skills.as_str())
    .execute(&state.pool)
    .await?;
    Ok(())
}

async fn regenerate_recommendations(
    state: &Ctx,
    city_id: i64,
    academy_level: i64,
) -> Result<(), ApiError> {
    sqlx::query("DELETE FROM officer WHERE city_id = $1 AND status = 1")
        .bind(city_id)
        .execute(&state.pool)
        .await?;
    for _ in 0..academy_level.max(0) {
        let o = generate(city_id, 1, academy_level);
        insert_officer(state, &o).await?;
    }
    Ok(())
}

/// 跨过 03:00 后首次访问军校时兜底刷新；正常由每日定时任务完成。
async fn ensure_daily_academy(
    state: &Ctx,
    city_id: i64,
    academy_level: i64,
) -> Result<i64, ApiError> {
    let (free, date) = academy_state(state, city_id).await?;
    let day = academy_day();
    if date != Some(day) {
        regenerate_recommendations(state, city_id, academy_level).await?;
        set_academy_refresh(state, city_id, ACADEMY_DAILY_FREE, day).await?;
        return Ok(ACADEMY_DAILY_FREE);
    }
    Ok(free)
}

// ---------------------------------------------------------------- 技能 JSON 工具

fn read_skills(raw: &str) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    let text = if raw.trim().is_empty() { "[]" } else { raw };
    if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(text) {
        for n in arr {
            let id = n.get("id").and_then(Value::as_i64).unwrap_or(0);
            let level = n.get("level").and_then(Value::as_i64).unwrap_or(1);
            out.push((id, level));
        }
    }
    out
}

fn write_skills(skills: &[(i64, i64)]) -> String {
    let arr: Vec<Value> = skills
        .iter()
        .map(|(id, level)| json!({ "id": id, "level": level }))
        .collect();
    Value::Array(arr).to_string()
}

async fn set_skills(state: &Ctx, officer_id: i64, skills: &[(i64, i64)]) -> Result<(), ApiError> {
    let raw = write_skills(skills);
    sqlx::query("UPDATE officer SET skills = $2::jsonb WHERE id = $1")
        .bind(officer_id)
        .bind(raw.as_str())
        .execute(&state.pool)
        .await?;
    Ok(())
}

fn find_skill(o: &Officer, skill_id: Option<i64>) -> Option<(usize, i64)> {
    let sid = skill_id?;
    if !(1..=SKILLS.len() as i64).contains(&sid) {
        return None;
    }
    let skills = read_skills(&o.skills);
    skills
        .iter()
        .position(|(id, _)| *id == sid)
        .map(|i| (i, skills[i].1))
}

// ---------------------------------------------------------------- 属性工具

fn attr_name(attr: &str) -> &str {
    match attr {
        "logi" => "后勤",
        "mil" => "军事",
        "scholar" => "学识",
        other => other,
    }
}

fn attr_idx(attr: &str) -> Result<usize, ApiError> {
    match attr {
        "logi" => Ok(0),
        "mil" => Ok(1),
        "scholar" => Ok(2),
        _ => Err(param("请选择属性（后勤/军事/学识）")),
    }
}

fn cur_of(o: &Officer, attr: &str) -> i64 {
    match attr {
        "logi" => o.logi,
        "mil" => o.mil,
        "scholar" => o.scholar,
        _ => 0,
    }
}

fn cap_of(o: &Officer, attr: &str) -> i64 {
    match attr {
        "logi" => o.logi_cap,
        "mil" => o.mil_cap,
        "scholar" => o.scholar_cap,
        _ => 0,
    }
}

fn extra_of(o: &Officer, attr: &str) -> i64 {
    match attr {
        "logi" => o.extra_logi,
        "mil" => o.extra_mil,
        "scholar" => o.extra_scholar,
        _ => 0,
    }
}

/// 破格令额度：主属性（军官类型对应项）取主额度，其余取副额度（07 §5.2）
fn poge_quota(o: &Officer, attr: &str) -> i64 {
    let main = (o.typ == 2 && attr == "logi")
        || (o.typ == 3 && attr == "mil")
        || (o.typ == 1 && attr == "scholar");
    POGE_QUOTA[(o.star.clamp(1, 5) - 1) as usize][if main { 0 } else { 1 }]
}

async fn set_attr(state: &Ctx, o: &Officer, attr: &str, val: i64) -> Result<(), ApiError> {
    let (logi, mil, scholar) = match attr {
        "logi" => (val, o.mil, o.scholar),
        "mil" => (o.logi, val, o.scholar),
        "scholar" => (o.logi, o.mil, val),
        _ => return Err(param("属性不合法")),
    };
    sqlx::query("UPDATE officer SET logi = $2, mil = $3, scholar = $4 WHERE id = $1")
        .bind(o.id)
        .bind(logi as i32)
        .bind(mil as i32)
        .bind(scholar as i32)
        .execute(&state.pool)
        .await?;
    Ok(())
}

async fn set_extra_caps(
    state: &Ctx,
    officer_id: i64,
    extra_logi: i64,
    extra_mil: i64,
    extra_scholar: i64,
    logi_cap: i64,
    mil_cap: i64,
    scholar_cap: i64,
) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE officer SET extra_logi = $2, extra_mil = $3, extra_scholar = $4, \
         logi_cap = $5, mil_cap = $6, scholar_cap = $7 WHERE id = $1",
    )
    .bind(officer_id)
    .bind(extra_logi as i16)
    .bind(extra_mil as i16)
    .bind(extra_scholar as i16)
    .bind(logi_cap as i32)
    .bind(mil_cap as i32)
    .bind(scholar_cap as i32)
    .execute(&state.pool)
    .await?;
    Ok(())
}

async fn set_attrs(
    state: &Ctx,
    officer_id: i64,
    logi: i64,
    mil: i64,
    scholar: i64,
) -> Result<(), ApiError> {
    sqlx::query("UPDATE officer SET logi = $2, mil = $3, scholar = $4 WHERE id = $1")
        .bind(officer_id)
        .bind(logi as i32)
        .bind(mil as i32)
        .bind(scholar as i32)
        .execute(&state.pool)
        .await?;
    Ok(())
}

// ---------------------------------------------------------------- 出征占用

fn expedition_type_name(typ: i64) -> String {
    match typ {
        1 => "侦查",
        2 => "掠夺",
        3 => "征服",
        4 => "派遣驻守",
        5 => "资源运输",
        6 => "采集",
        7 => "城际调动",
        8 => "城际补给",
        _ => "出征",
    }
    .to_string()
}

fn expedition_status_name(status: Option<&str>) -> String {
    match status {
        None => "任务中".to_string(),
        Some(s) => match s {
            "MOVING" => "去程行军中",
            "FIGHTING" => "交战中",
            "ARRIVED" => "已抵达驻扎",
            "RETURNING" => "返程中",
            "RETREATING" => "撤回中",
            other => other,
        }
        .to_string(),
    }
}

/// 已在出征/运输/派遣/采集编成快照里的军官，视为不空闲，并给出具体去向。
/// key = 军官 id，value = OfficerBusyInfo。
async fn busy_info(state: &Ctx, city_id: i64) -> Result<std::collections::HashMap<i64, Value>, ApiError> {
    // 军官随军外出（行军/交战/驻守）才算繁忙；战斗结束进入返程即释放（用户口径 2026-12-14）。
    let rows = sqlx::query(
        "SELECT id, type::bigint AS type, to_tile_id, composition_snapshot::text AS composition, \
         status, depart_at, arrive_at, return_at FROM expedition \
         WHERE city_id = $1 AND status IN ('MOVING','FIGHTING','ARRIVED') \
         ORDER BY id DESC LIMIT 50",
    )
    .bind(city_id)
    .fetch_all(&state.pool)
    .await?;

    let mut out = std::collections::HashMap::new();
    for r in rows {
        let eid: i64 = r.get("id");
        let comp: String = r.get("composition");
        let parsed: Value = serde_json::from_str(&comp).unwrap_or(Value::Null);
        let officer_id = parsed
            .get("attackerOfficerId")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        if officer_id <= 0 {
            continue;
        }
        let typ: i64 = r.get("type");
        let status: Option<String> = r.get("status");
        let to_tile_id: i64 = r.get("to_tile_id");
        let depart_at: Option<DateTime<Utc>> = r.get("depart_at");
        let arrive_at: Option<DateTime<Utc>> = r.get("arrive_at");
        let return_at: Option<DateTime<Utc>> = r.get("return_at");

        let type_name = expedition_type_name(typ);
        let status_name = expedition_status_name(status.as_deref());

        let mut info = Map::new();
        info.insert("expeditionId".into(), json!(eid));
        info.insert("type".into(), json!(typ));
        info.insert("typeName".into(), json!(type_name));
        info.insert("status".into(), json!(status));
        info.insert("statusName".into(), json!(status_name));
        info.insert("tileId".into(), json!(to_tile_id));

        let tile = sqlx::query("SELECT x::bigint AS x, y::bigint AS y FROM tile WHERE id = $1")
            .bind(to_tile_id)
            .fetch_optional(&state.pool)
            .await?;
        let destination = if let Some(t) = tile {
            let x: i64 = t.get("x");
            let y: i64 = t.get("y");
            info.insert("tileX".into(), json!(x));
            info.insert("tileY".into(), json!(y));
            format!("地块 ({x},{y})")
        } else {
            format!("地块 #{to_tile_id}")
        };
        info.insert("destination".into(), json!(destination));

        if let Some(t) = depart_at {
            info.insert("departAt".into(), json!(t.timestamp_millis()));
        }
        if let Some(t) = arrive_at {
            info.insert("arriveAt".into(), json!(t.timestamp_millis()));
        }
        // 只有返程有明确结束时间；ARRIVED 是驻守/采集，需玩家召回才会结束。
        if let Some(t) = return_at {
            info.insert("endAt".into(), json!(t.timestamp_millis()));
        }
        info.insert(
            "label".into(),
            json!(format!(
                "{} · {} · {}",
                expedition_type_name(typ),
                destination,
                expedition_status_name(status.as_deref())
            )),
        );
        out.insert(officer_id, Value::Object(info));
    }
    Ok(out)
}

// ---------------------------------------------------------------- DTO

fn officer_dto(o: &Officer, recommended: bool) -> Value {
    let exp_need = if o.level >= 30 { 0 } else { 100 * o.level };
    let poge = json!({
        "logi": { "extra": o.extra_logi, "quota": poge_quota(o, "logi") },
        "mil": { "extra": o.extra_mil, "quota": poge_quota(o, "mil") },
        "scholar": { "extra": o.extra_scholar, "quota": poge_quota(o, "scholar") },
    });
    let skills: Vec<Value> = read_skills(&o.skills)
        .into_iter()
        .filter(|(id, _)| *id >= 1 && *id <= SKILLS.len() as i64)
        .map(|(id, level)| json!({ "name": SKILLS[(id - 1) as usize], "level": level }))
        .collect();
    json!({
        "id": o.id,
        "name": o.name,
        "nickname": o.nickname,
        "star": o.star,
        "typeName": TYPE_NAMES[(o.typ.clamp(1, 3) - 1) as usize],
        "level": o.level,
        "exp": o.exp,
        "expNeed": exp_need,
        "logi": o.logi,
        "logiCap": o.logi_cap,
        "mil": o.mil,
        "milCap": o.mil_cap,
        "scholar": o.scholar,
        "scholarCap": o.scholar_cap,
        "poge": poge,
        "mayorSince": o.mayor_since.map(|t| t.timestamp_millis()),
        "mayor": o.is_mayor,
        "recruitCost": (if recommended {
            json!(RECRUIT_COST[(o.star.clamp(1, 5) - 1) as usize])
        } else {
            Value::Null
        }),
        "skills": skills,
    })
}

fn with_busy(mut dto: Value, busy: Option<&Value>) -> Value {
    if let Value::Object(ref mut m) = dto {
        m.insert("busy".into(), json!(busy.is_some()));
        m.insert("busyInfo".into(), busy.cloned().unwrap_or(Value::Null));
    }
    dto
}

// ---------------------------------------------------------------- 军校（推荐位）

async fn academy_view(state: &Ctx, player_id: i64, city_id: i64) -> Result<Value, ApiError> {
    let city = load_owned(state, player_id, city_id).await?;
    let academy_level = db::max_building_level(&state.pool, city_id, TYPE_ACADEMY).await?;
    if academy_level < 1 {
        return Err(param("军校尚未建造"));
    }
    let free = ensure_daily_academy(state, city_id, academy_level).await?;
    let recs = find_by_city_status(state, city_id, 1).await?;
    let officers: Vec<Value> = recs.iter().map(|o| officer_dto(o, true)).collect();
    Ok(json!({
        "academyLevel": academy_level,
        "capacity": academy_level,
        "freeRefresh": free,
        "refreshCost": 67 * academy_level,
        "autoRefreshAt": next_academy_refresh_ms(),
        "gold": city.gold,
        "officers": officers,
    }))
}

async fn refresh_view(state: &Ctx, player_id: i64, city_id: i64) -> Result<Value, ApiError> {
    let city = load_owned(state, player_id, city_id).await?;
    let academy_level = db::max_building_level(&state.pool, city_id, TYPE_ACADEMY).await?;
    if academy_level < 1 {
        return Err(param("军校尚未建造"));
    }
    let free = ensure_daily_academy(state, city_id, academy_level).await?;
    let mut cost = 0i64;
    if free > 0 {
        set_academy_refresh(state, city_id, free - 1, academy_day()).await?;
    } else {
        cost = 67 * academy_level;
        if city.gold < cost {
            return Err(resource(format!(
                "黄金不足（今日免费刷新已用完，需黄金 {cost}）"
            )));
        }
        settle_city_gold(state, &city, city.gold - cost).await?;
    }
    regenerate_recommendations(state, city_id, academy_level).await?;
    let mut data = academy_view(state, player_id, city_id).await?;
    if let Value::Object(ref mut m) = data {
        m.insert("costPaid".into(), json!(cost));
    }
    Ok(data)
}

async fn recruit_view(
    state: &Ctx,
    player_id: i64,
    city_id: i64,
    officer_id: i64,
) -> Result<(), ApiError> {
    let city = load_owned(state, player_id, city_id).await?;
    let Some(o) = find_by_id(state, officer_id).await? else {
        return Err(param("推荐位中无此军官"));
    };
    if o.city_id != city_id || o.status != 1 {
        return Err(param("推荐位中无此军官"));
    }
    let staff_level = db::max_building_level(&state.pool, city_id, TYPE_STAFF).await?;
    if staff_level < 1 {
        return Err(param("参谋部尚未建造，无法存放军官"));
    }
    if count_staff(state, city_id).await? >= staff_level {
        return Err(slot(format!(
            "参谋部已满（容量 {staff_level}），先解雇闲置军官腾位（7.8）"
        )));
    }
    let cost = RECRUIT_COST[(o.star.clamp(1, 5) - 1) as usize];
    if city.gold < cost {
        return Err(resource(format!("黄金不足（招募需黄金 {cost}）")));
    }
    settle_city_gold(state, &city, city.gold - cost).await?;
    let affected = sqlx::query("UPDATE officer SET status = 2 WHERE id = $1 AND status = 1")
        .bind(officer_id)
        .execute(&state.pool)
        .await?
        .rows_affected();
    if affected == 0 {
        return Err(conflict("该军官已被招募"));
    }
    Ok(())
}

// ---------------------------------------------------------------- 经验 / 升级链（07 §5.1）

async fn grant_item(
    state: &Ctx,
    player_id: i64,
    item_type: i64,
    count: i64,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO player_item(player_id, item_type, count) VALUES($1, $2, $3) \
         ON CONFLICT (player_id, item_type) DO UPDATE SET count = player_item.count + EXCLUDED.count",
    )
    .bind(player_id)
    .bind(item_type as i16)
    .bind(count as i32)
    .execute(&state.pool)
    .await?;
    Ok(())
}

/// 升级随机领悟（07 §5.1 表）：从未掌握技能中抽 1 个，成功得 1 级。
///
/// 注意：与 Java 一致，判定始终基于传入的 `skills_json`（本函数不做回写，
/// 同一次 awardExp 的多次升级不会看到前一次刚领悟的技能）。
async fn awaken_skill(
    state: &Ctx,
    skills_json: &str,
    officer_id: i64,
    new_level: i64,
) -> Result<(), ApiError> {
    let skills = read_skills(skills_json);
    if skills.len() >= 3 {
        return Ok(());
    }
    let base: f64 = if new_level <= 5 {
        match skills.len() {
            0 => 3.0,
            1 => 1.5,
            _ => 0.5,
        }
    } else if new_level <= 10 {
        match skills.len() {
            0 => 6.0,
            1 => 3.0,
            _ => 1.0,
        }
    } else if new_level <= 20 {
        match skills.len() {
            0 => 10.0,
            1 => 5.0,
            _ => 2.0,
        }
    } else {
        match skills.len() {
            0 => 15.0,
            1 => 8.0,
            _ => 3.0,
        }
    };
    let mut rng = rand::rngs::StdRng::from_entropy();
    if rng.gen::<f64>() * 100.0 >= base {
        return Ok(());
    }
    let owned: HashSet<i64> = skills.iter().map(|(id, _)| *id).collect();
    let unlearned: Vec<i64> = (1..=SKILLS.len() as i64)
        .filter(|id| !owned.contains(id))
        .collect();
    if unlearned.is_empty() {
        return Ok(());
    }
    let mut next = skills;
    next.push((unlearned[rng.gen_range(0..unlearned.len())], 1));
    set_skills(state, officer_id, &next).await?;
    Ok(())
}

/// 发经验 + 升级链（07 §5.1）：EXP(L)=100×L，溢出带入下一级；
/// 每级三维当前值 +1（不超上限）；固定升级奖励 + 随机领悟技能。
/// 注意：升级奖励没有 `officer_level_reward_log` 幂等判定，与 Java 一致。
async fn award_exp(state: &Ctx, o: &Officer, exp: i64, city_id: i64) -> Result<(), ApiError> {
    if o.level >= 30 || exp <= 0 {
        return Ok(());
    }
    let mut total = o.exp + exp;
    let mut level = o.level;
    let mut logi = o.logi;
    let mut mil = o.mil;
    let mut scholar = o.scholar;
    let mut city = db::find_city(&state.pool, city_id)
        .await?
        .ok_or_else(forbidden)?;

    while level < 30 && total >= 100 * level {
        total -= 100 * level;
        level += 1;
        // 每升 1 级：三维当前值各 +1，不超过各自上限（含破格令额外上限）
        logi = (logi + 1).min(o.logi_cap);
        mil = (mil + 1).min(o.mil_cap);
        scholar = (scholar + 1).min(o.scholar_cap);
        // 固定升级奖励：黄金 100×新等级 + 兵书残卷×1
        let gold = 100 * level;
        settle_city_gold(state, &city, city.gold + gold).await?;
        city = db::find_city(&state.pool, city_id)
            .await?
            .ok_or_else(forbidden)?;
        grant_item(state, city.player_id, ITEM_BINGSHU, 1).await?;
        // 里程碑：L5/15/25 破格令；L10/20 破格令+将星令；L30 破格令×2+将星令+黄金 5,000
        if level == 5 || level == 15 || level == 25 {
            grant_item(state, city.player_id, ITEM_POGE, 1).await?;
        }
        if level == 10 || level == 20 {
            grant_item(state, city.player_id, ITEM_POGE, 1).await?;
            grant_item(state, city.player_id, ITEM_JIANGXING, 1).await?;
        }
        if level == 30 {
            grant_item(state, city.player_id, ITEM_POGE, 2).await?;
            grant_item(state, city.player_id, ITEM_JIANGXING, 1).await?;
            settle_city_gold(state, &city, city.gold + 5000).await?;
        }
        // 随机领悟技能（L2~L30，技能<3 时判定；概率随等级升高、随技能数降低）
        awaken_skill(state, &o.skills, o.id, level).await?;
    }

    sqlx::query(
        "UPDATE officer SET level = $2, exp = $3, logi = $4, mil = $5, scholar = $6 WHERE id = $1",
    )
    .bind(o.id)
    .bind(level as i32)
    .bind(total as i32)
    .bind(logi as i32)
    .bind(mil as i32)
    .bind(scholar as i32)
    .execute(&state.pool)
    .await?;
    Ok(())
}

/// 市长在任经验（07 §5.1）：每在任满 1 小时 +10 点，按城市结算、离线累计，未满小时不计。
async fn settle_mayor_exp(state: &Ctx, city_id: i64) -> Result<(), ApiError> {
    let Some(mayor) = find_mayor(state, city_id).await? else {
        return Ok(());
    };
    let now = Utc::now();
    let since = mayor.mayor_since.unwrap_or(now);
    let hours = (now - since).num_hours();
    if hours < 1 {
        return Ok(());
    }
    // 先结算经验（升级链路可能读 mayor），再把在任起点前移整小时数
    award_exp(state, &mayor, hours * 10, city_id).await?;
    sqlx::query("UPDATE officer SET mayor_since = $2 WHERE id = $1")
        .bind(mayor.id)
        .bind(since + Duration::hours(hours))
        .execute(&state.pool)
        .await?;
    Ok(())
}

// ---------------------------------------------------------------- 参谋部 / 调动

async fn staff_view(state: &Ctx, player_id: i64, city_id: i64) -> Result<Value, ApiError> {
    let _city = load_owned(state, player_id, city_id).await?;
    settle_mayor_exp(state, city_id).await?;
    let staff_level = db::max_building_level(&state.pool, city_id, TYPE_STAFF).await?;
    let staff = find_by_city_status(state, city_id, 2).await?;
    let mayor_id = mayor_officer_id(state, city_id).await?;
    let busy = busy_info(state, city_id).await?;

    let officers: Vec<Value> = staff
        .iter()
        .map(|o| with_busy(officer_dto(o, false), busy.get(&o.id)))
        .collect();
    Ok(json!({
        "staffLevel": staff_level,
        "capacity": staff_level,
        "used": staff.len(),
        "mayorOfficerId": mayor_id,
        "officers": officers,
    }))
}

async fn transfer_options_view(
    state: &Ctx,
    player_id: i64,
    city_id: i64,
) -> Result<Value, ApiError> {
    let city = load_owned(state, player_id, city_id).await?;
    let staff_level = db::max_building_level(&state.pool, city_id, TYPE_STAFF).await?;
    let busy = busy_info(state, city_id).await?;
    let officers: Vec<Value> = find_by_city_status(state, city_id, 2)
        .await?
        .iter()
        .map(|o| with_busy(officer_dto(o, false), busy.get(&o.id)))
        .collect();

    let mut destinations = Vec::new();
    for c in db::cities_of_player(&state.pool, player_id).await? {
        if c.id == city_id {
            continue;
        }
        let level = db::max_building_level(&state.pool, c.id, TYPE_STAFF).await?;
        let used = count_staff(state, c.id).await?;
        destinations.push(json!({
            "id": c.id,
            "name": c.name,
            "tileId": c.tile_id,
            "staffLevel": level,
            "capacity": level,
            "used": used,
            "free": (level - used).max(0),
        }));
    }

    let used_now = count_staff(state, city_id).await?;
    Ok(json!({
        "cityId": city.id,
        "cityName": city.name,
        "staffLevel": staff_level,
        "capacity": staff_level,
        "used": used_now,
        "officers": officers,
        "destinations": destinations,
    }))
}

/// 军官跨城调动：目的城参谋部有空位即可，直接到岗，不消耗资源、不产生行军。
async fn transfer_view(
    state: &Ctx,
    player_id: i64,
    officer_id: i64,
    to_city_id: i64,
) -> Result<Value, ApiError> {
    let o = must_own(state, player_id, officer_id).await?;
    if o.status != 2 {
        return Err(param("军官不在参谋部，无法调动"));
    }
    if o.city_id == to_city_id {
        return Err(param("军官已经在该城市"));
    }
    if busy_info(state, o.city_id).await?.contains_key(&officer_id) {
        return Err(conflict("军官正在带队或采集，结束任务后才能调动"));
    }
    let from = db::find_city(&state.pool, o.city_id)
        .await?
        .ok_or_else(forbidden)?;
    let Some(to) = db::find_city(&state.pool, to_city_id).await? else {
        return Err(param("目的地不是你的城市"));
    };
    if to.player_id != player_id {
        return Err(param("目的地不是你的城市"));
    }
    let capacity = db::max_building_level(&state.pool, to_city_id, TYPE_STAFF).await?;
    if capacity < 1 {
        return Err(param("目的地参谋部尚未建造"));
    }
    let used = count_staff(state, to_city_id).await?;
    if used >= capacity {
        return Err(slot(format!(
            "目的地参谋部已满（容量 {capacity}），先解雇闲置军官或升级参谋部"
        )));
    }
    let was_mayor = o.is_mayor;
    if was_mayor {
        set_mayor_city(state, from.id, None).await?;
    }
    let affected = sqlx::query(
        "UPDATE officer SET city_id = $2, status = 2, is_mayor = FALSE, mayor_since = NULL WHERE id = $1",
    )
    .bind(officer_id)
    .bind(to_city_id)
    .execute(&state.pool)
    .await?
    .rows_affected();
    if affected == 0 {
        return Err(conflict("军官调动失败"));
    }
    let officer_name = match o.nickname.as_deref() {
        Some(n) if !n.trim().is_empty() => n,
        _ => o.name.as_str(),
    };
    Ok(json!({
        "officerId": officer_id,
        "officerName": officer_name,
        "fromCityId": from.id,
        "toCityId": to.id,
        "toCityName": to.name,
        "capacity": capacity,
        "used": used + 1,
        "free": (capacity - used - 1).max(0),
        "mayorCleared": was_mayor,
    }))
}

// ---------------------------------------------------------------- 市长

async fn appoint_mayor_view(
    state: &Ctx,
    player_id: i64,
    city_id: i64,
    officer_id: i64,
) -> Result<Value, ApiError> {
    let _city = load_owned(state, player_id, city_id).await?;
    let Some(o) = find_by_id(state, officer_id).await? else {
        return Err(param("军官不在本城参谋部，无法任命"));
    };
    if o.city_id != city_id || o.status != 2 {
        return Err(param("军官不在本城参谋部，无法任命"));
    }
    sqlx::query("UPDATE officer SET is_mayor = FALSE, mayor_since = NULL WHERE city_id = $1 AND is_mayor = TRUE")
        .bind(city_id)
        .execute(&state.pool)
        .await?;
    sqlx::query("UPDATE officer SET is_mayor = TRUE, mayor_since = now() WHERE id = $1")
        .bind(officer_id)
        .execute(&state.pool)
        .await?;
    set_mayor_city(state, city_id, Some(officer_id)).await?;
    let logi = find_by_id(state, officer_id)
        .await?
        .map(|x| x.logi)
        .unwrap_or(0);
    Ok(json!({
        "cityId": city_id,
        "productionFactor": 1.0 + logi as f64 * 0.005,
    }))
}

async fn remove_mayor_view(state: &Ctx, player_id: i64, city_id: i64) -> Result<(), ApiError> {
    let _city = load_owned(state, player_id, city_id).await?;
    sqlx::query("UPDATE officer SET is_mayor = FALSE, mayor_since = NULL WHERE city_id = $1 AND is_mayor = TRUE")
        .bind(city_id)
        .execute(&state.pool)
        .await?;
    set_mayor_city(state, city_id, None).await?;
    Ok(())
}

// ---------------------------------------------------------------- 外号 / 解雇

async fn set_nickname_view(
    state: &Ctx,
    player_id: i64,
    officer_id: i64,
    body: &Value,
) -> Result<(), ApiError> {
    let _o = must_own(state, player_id, officer_id).await?;
    let raw = body.get("nickname").and_then(Value::as_str);
    if let Some(n) = raw {
        if n.chars().count() > 8 {
            return Err(amount("外号最多 8 个字"));
        }
    }
    let cleaned = match raw {
        Some(n) if !n.trim().is_empty() => Some(n.trim().to_string()),
        _ => None,
    };
    sqlx::query("UPDATE officer SET nickname = $2 WHERE id = $1")
        .bind(officer_id)
        .bind(cleaned)
        .execute(&state.pool)
        .await?;
    Ok(())
}

async fn dismiss_view(state: &Ctx, player_id: i64, officer_id: i64) -> Result<(), ApiError> {
    let o = must_own(state, player_id, officer_id).await?;
    if o.is_mayor {
        return Err(conflict("市长需先卸任再解雇（7.8）"));
    }
    let affected = sqlx::query(
        "DELETE FROM officer WHERE id = $1 AND status = 2 AND is_mayor = FALSE",
    )
    .bind(officer_id)
    .execute(&state.pool)
    .await?
    .rows_affected();
    if affected == 0 {
        return Err(conflict("军官不存在或不在编"));
    }
    Ok(())
}

// ---------------------------------------------------------------- 道具（07 §5.2/§5.3）

fn validate_use(
    o: &Officer,
    item_type: i64,
    attr: &str,
    skill_id: Option<i64>,
) -> Result<(), ApiError> {
    match item_type {
        ITEM_BINGSHU => {
            // Java 在 consume 之后由 setAttr 抛「属性不合法」；本文件无事务，
            // 前置校验属性以保证「无效不消耗」的净效果一致。
            if !matches!(attr, "logi" | "mil" | "scholar") {
                return Err(param("请选择属性（后勤/军事/学识）"));
            }
            let cur = cur_of(o, attr);
            let cap = cap_of(o, attr);
            if cap > 0 && cur >= cap {
                return Err(param("该项已到上限，兵书残卷无效、不消耗"));
            }
        }
        ITEM_POGE => {
            if !matches!(attr, "logi" | "mil" | "scholar") {
                return Err(param("请选择属性（后勤/军事/学识）"));
            }
            if extra_of(o, attr) >= poge_quota(o, attr) {
                return Err(param("破格令额度已用满，无效、不消耗"));
            }
        }
        ITEM_JIANGXING => {
            if o.star >= 5 {
                return Err(param("军官已是 5 星，将星令无效、不消耗"));
            }
        }
        ITEM_WUDAO => {
            if read_skills(&o.skills).len() >= 3 {
                return Err(param("已掌握 3 个技能，悟道卷无效、不消耗"));
            }
        }
        ITEM_YANWU => match find_skill(o, skill_id) {
            None => return Err(param("未掌握该技能")),
            Some((_, level)) if level >= 3 => {
                return Err(param("该技能已满级，演武卷无效、不消耗"))
            }
            _ => {}
        },
        ITEM_ZHENCHUAN => {
            // Java 对 null/越界 skillId 会在 consume 之后抛 NPE/AIOOBE；此处前置拦截，
            // 避免把 {"id":0} 写进 skills（净效果仍为「无效、不消耗」）。
            let valid = matches!(skill_id, Some(sid) if (1..=SKILLS.len() as i64).contains(&sid));
            if !valid {
                return Err(param("请选择技能（1~12）"));
            }
            if find_skill(o, skill_id).is_some() {
                return Err(param("已掌握该技能，真传卷无效、不消耗"));
            }
            if read_skills(&o.skills).len() >= 3 {
                return Err(param("已掌握 3 个技能，真传卷无效、不消耗"));
            }
        }
        ITEM_ZHANGONG => {
            if o.level >= 30 {
                return Err(param("军官已满 30 级，战功簿无效、不消耗"));
            }
        }
        _ => return Err(param("该道具不能用于军官")),
    }
    Ok(())
}

/// 兵书残卷：未达上限时随机 +0~10（均匀取整，不超上限）
async fn use_bingshu(state: &Ctx, o: &Officer, attr: &str) -> Result<String, ApiError> {
    let mut rng = rand::rngs::StdRng::from_entropy();
    let gain: i64 = rng.gen_range(0..11);
    let cur = (cur_of(o, attr) + gain).min(cap_of(o, attr));
    set_attr(state, o, attr, cur).await?;
    if gain == 0 {
        Ok("「兵书残卷」：运气不佳 +0 点（道具已消耗）".to_string())
    } else {
        Ok(format!(
            "「兵书残卷」：{} +{} → {}/{}",
            attr_name(attr),
            gain,
            cur,
            cap_of(o, attr)
        ))
    }
}

/// 破格令：按已用额度占比分档成功率，成功随机 +0~5 上限（截断到额度）
async fn use_poge(state: &Ctx, o: &Officer, attr: &str) -> Result<String, ApiError> {
    let quota = poge_quota(o, attr);
    let used = extra_of(o, attr);
    let ratio = if quota <= 0 {
        1.0
    } else {
        used as f64 / quota as f64
    };
    let pct: i64 = if ratio < 0.25 {
        100
    } else if ratio < 0.5 {
        80
    } else if ratio < 0.75 {
        60
    } else {
        40
    };
    let mut rng = rand::rngs::StdRng::from_entropy();
    if rng.gen_range(0..100) >= pct {
        return Ok(format!(
            "「破格令」失败（成功率 {pct}%）：上限不变，道具已消耗"
        ));
    }
    let gain = rng.gen_range(0..6).min(quota - used);
    let mut extra = [o.extra_logi, o.extra_mil, o.extra_scholar];
    let idx = attr_idx(attr)?;
    extra[idx] += gain;
    let logi_cap = o.logi_cap + if idx == 0 { gain } else { 0 };
    let mil_cap = o.mil_cap + if idx == 1 { gain } else { 0 };
    let scholar_cap = o.scholar_cap + if idx == 2 { gain } else { 0 };
    set_extra_caps(
        state, o.id, extra[0], extra[1], extra[2], logi_cap, mil_cap, scholar_cap,
    )
    .await?;
    if gain == 0 {
        Ok("「破格令」成功但 +0 点上限（道具已消耗）".to_string())
    } else {
        Ok(format!(
            "「破格令」成功：{}上限 +{} → {}（额度 {}/{}）",
            attr_name(attr),
            gain,
            cap_of(o, attr) + gain,
            used + gain,
            quota
        ))
    }
}

/// 将星令：升星成功后按新星级重生成基础上限，额外上限保留并按新额度封顶，当前值封顶
async fn use_jiangxing(state: &Ctx, o: &Officer) -> Result<String, ApiError> {
    let pct = STARUP_PCT[(o.star.clamp(1, 4) - 1) as usize];
    let mut rng = rand::rngs::StdRng::from_entropy();
    if rng.gen_range(0..100) >= pct {
        return Ok(format!(
            "「将星令」失败（成功率 {pct}%）：星级不变，道具已消耗"
        ));
    }
    let new_star = o.star + 1;
    let caps = roll_caps(&mut rng, new_star, o.typ);
    // 额外上限保留，按新星级额度重新封顶
    let quota = POGE_QUOTA[(new_star.clamp(1, 5) - 1) as usize];
    let e_logi = o.extra_logi.min(if o.typ == 2 { quota[0] } else { quota[1] });
    let e_mil = o.extra_mil.min(if o.typ == 3 { quota[0] } else { quota[1] });
    let e_scholar = o.extra_scholar.min(if o.typ == 1 { quota[0] } else { quota[1] });
    let logi_cap = caps[0] + e_logi;
    let mil_cap = caps[1] + e_mil;
    let scholar_cap = caps[2] + e_scholar;

    sqlx::query("UPDATE officer SET star = $2 WHERE id = $1")
        .bind(o.id)
        .bind(new_star as i16)
        .execute(&state.pool)
        .await?;
    set_extra_caps(
        state, o.id, e_logi, e_mil, e_scholar, logi_cap, mil_cap, scholar_cap,
    )
    .await?;
    set_attrs(
        state,
        o.id,
        o.logi.min(logi_cap),
        o.mil.min(mil_cap),
        o.scholar.min(scholar_cap),
    )
    .await?;
    // 4 星及以上保底：无技能则补 1 个 1 级技能（07 §5.3）
    if new_star >= 4 && read_skills(&o.skills).is_empty() {
        let sid = 1 + rng.gen_range(0..SKILLS.len() as i64);
        set_skills(state, o.id, &[(sid, 1)]).await?;
    }
    Ok(format!(
        "「将星令」成功（成功率 {pct}%）：军官升到 {new_star} 星，基础上限已按新星级重新生成"
    ))
}

/// 悟道卷：随机抽 1 个未掌握技能尝试领悟（30%/20%/10%，已满 3 个不可用）
async fn use_wudao(state: &Ctx, o: &Officer) -> Result<String, ApiError> {
    let mut skills = read_skills(&o.skills);
    let pct: i64 = match skills.len() {
        0 => 30,
        1 => 20,
        _ => 10,
    };
    let owned: HashSet<i64> = skills.iter().map(|(id, _)| *id).collect();
    let unlearned: Vec<i64> = (1..=SKILLS.len() as i64)
        .filter(|id| !owned.contains(id))
        .collect();
    let mut rng = rand::rngs::StdRng::from_entropy();
    if rng.gen_range(0..100) >= pct {
        return Ok(format!(
            "「悟道卷」失败（成功率 {pct}%）：未领悟，道具已消耗"
        ));
    }
    let sid = unlearned[rng.gen_range(0..unlearned.len())];
    skills.push((sid, 1));
    set_skills(state, o.id, &skills).await?;
    Ok(format!(
        "「悟道卷」成功：领悟技能「{}」1 级",
        SKILLS[(sid - 1) as usize]
    ))
}

/// 演武卷：1→2 级 50%，2→3 级 25%
async fn use_yanwu(
    state: &Ctx,
    o: &Officer,
    skill_id: Option<i64>,
) -> Result<String, ApiError> {
    let mut skills = read_skills(&o.skills);
    let sid = skill_id.unwrap_or(0);
    let Some(idx) = skills.iter().position(|(id, _)| *id == sid) else {
        return Err(param("未掌握该技能"));
    };
    let pct: i64 = if skills[idx].1 == 1 { 50 } else { 25 };
    let mut rng = rand::rngs::StdRng::from_entropy();
    if rng.gen_range(0..100) >= pct {
        return Ok(format!(
            "「演武卷」失败（成功率 {pct}%）：技能等级不变，道具已消耗"
        ));
    }
    skills[idx].1 += 1;
    let new_level = skills[idx].1;
    set_skills(state, o.id, &skills).await?;
    Ok(format!(
        "「演武卷」成功：「{}」升至 {} 级",
        SKILLS[(sid - 1) as usize], new_level
    ))
}

/// 真传卷：指定技能 100% 学会（1 级）
async fn use_zhenchuan(
    state: &Ctx,
    o: &Officer,
    skill_id: Option<i64>,
) -> Result<String, ApiError> {
    let mut skills = read_skills(&o.skills);
    let sid = skill_id.unwrap_or(0);
    skills.push((sid, 1));
    set_skills(state, o.id, &skills).await?;
    Ok(format!(
        "「真传卷」：学会技能「{}」1 级",
        SKILLS[((sid - 1).clamp(0, SKILLS.len() as i64 - 1)) as usize]
    ))
}

async fn use_item_view(
    state: &Ctx,
    player_id: i64,
    officer_id: i64,
    body: &Value,
) -> Result<Value, ApiError> {
    let o = must_own(state, player_id, officer_id).await?;
    if o.status != 2 {
        return Err(param("军官不在参谋部，无法使用道具"));
    }
    let city = db::find_city(&state.pool, o.city_id)
        .await?
        .ok_or_else(forbidden)?;
    let pid = city.player_id;

    let item_type = body_i64(body, "itemType", 0);
    let attr = body.get("attr").and_then(Value::as_str).unwrap_or("");
    let skill_id = body_opt_i64(body, "skillId");

    // 先校验「无效不消耗」类的前置，再消耗道具
    validate_use(&o, item_type, attr, skill_id)?;
    let consumed = sqlx::query(
        "UPDATE player_item SET count = count - 1 \
         WHERE player_id = $1 AND item_type = $2 AND count > 0",
    )
    .bind(pid)
    .bind(item_type as i16)
    .execute(&state.pool)
    .await?
    .rows_affected();
    if consumed == 0 {
        return Err(resource("背包中没有该道具"));
    }

    let message = match item_type {
        ITEM_BINGSHU => use_bingshu(state, &o, attr).await?,
        ITEM_POGE => use_poge(state, &o, attr).await?,
        ITEM_JIANGXING => use_jiangxing(state, &o).await?,
        ITEM_WUDAO => use_wudao(state, &o).await?,
        ITEM_YANWU => use_yanwu(state, &o, skill_id).await?,
        ITEM_ZHENCHUAN => use_zhenchuan(state, &o, skill_id).await?,
        ITEM_ZHANGONG => {
            award_exp(state, &o, 500, o.city_id).await?;
            "「战功簿」使用成功：军官获得 500 点经验".to_string()
        }
        _ => return Err(param("该道具不能用于军官")),
    };
    Ok(json!({ "message": message }))
}

/// 换技能（07 §5.3）：仅 3 个技能满时可用；随机消耗 1 个已学技能，
/// 从未掌握技能中随机获得 1 个 1 级技能，不消耗道具。
async fn swap_skill_view(
    state: &Ctx,
    player_id: i64,
    officer_id: i64,
) -> Result<Value, ApiError> {
    let o = must_own(state, player_id, officer_id).await?;
    let mut skills = read_skills(&o.skills);
    if skills.len() < 3 {
        return Err(conflict("技能未满 3 个，请先用悟道卷/真传卷学习"));
    }
    let owned: HashSet<i64> = skills.iter().map(|(id, _)| *id).collect();
    let unlearned: Vec<i64> = (1..=SKILLS.len() as i64)
        .filter(|id| !owned.contains(id))
        .collect();
    if unlearned.is_empty() {
        return Err(conflict("已掌握全部技能，无法更换"));
    }
    let mut rng = rand::rngs::StdRng::from_entropy();
    let removed = skills.remove(rng.gen_range(0..skills.len()));
    let sid = unlearned[rng.gen_range(0..unlearned.len())];
    skills.push((sid, 1));
    set_skills(state, o.id, &skills).await?;
    Ok(json!({
        "message": format!(
            "「换技能」成功：消耗「{}」{}级，获得「{}」1级",
            SKILLS[(removed.0 - 1) as usize], removed.1, SKILLS[(sid - 1) as usize]
        ),
        "removed": { "name": SKILLS[(removed.0 - 1) as usize], "level": removed.1 },
        "gained": { "name": SKILLS[(sid - 1) as usize], "level": 1 },
    }))
}

// ---------------------------------------------------------------- body 解析（对齐 Java parseInt(String.valueOf(...))）

fn body_i64(body: &Value, key: &str, default: i64) -> i64 {
    match body.get(key) {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(default),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(default),
        _ => default,
    }
}

fn body_opt_i64(body: &Value, key: &str) -> Option<i64> {
    match body.get(key) {
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) => s.trim().parse().ok(),
        _ => None,
    }
}

// ---------------------------------------------------------------- Handler

async fn academy(
    State(state): State<Ctx>,
    player: crate::auth::Player,
    Path(city_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    Ok(error::ok(academy_view(&state, player.id, city_id).await?))
}

async fn refresh(
    State(state): State<Ctx>,
    player: crate::auth::Player,
    Path(city_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    Ok(error::ok(refresh_view(&state, player.id, city_id).await?))
}

async fn recruit(
    State(state): State<Ctx>,
    player: crate::auth::Player,
    Path((city_id, officer_id)): Path<(i64, i64)>,
) -> Result<Json<Value>, ApiError> {
    recruit_view(&state, player.id, city_id, officer_id).await?;
    Ok(error::ok(Value::Null))
}

async fn staff(
    State(state): State<Ctx>,
    player: crate::auth::Player,
    Path(city_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    Ok(error::ok(staff_view(&state, player.id, city_id).await?))
}

async fn transfer_options(
    State(state): State<Ctx>,
    player: crate::auth::Player,
    Path(city_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    Ok(error::ok(
        transfer_options_view(&state, player.id, city_id).await?,
    ))
}

async fn transfer(
    State(state): State<Ctx>,
    player: crate::auth::Player,
    Path(officer_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let to_city_id = body_i64(&body, "toCityId", 0);
    Ok(error::ok(
        transfer_view(&state, player.id, officer_id, to_city_id).await?,
    ))
}

async fn appoint_mayor(
    State(state): State<Ctx>,
    player: crate::auth::Player,
    Path((city_id, officer_id)): Path<(i64, i64)>,
) -> Result<Json<Value>, ApiError> {
    Ok(error::ok(
        appoint_mayor_view(&state, player.id, city_id, officer_id).await?,
    ))
}

async fn remove_mayor(
    State(state): State<Ctx>,
    player: crate::auth::Player,
    Path(city_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    remove_mayor_view(&state, player.id, city_id).await?;
    Ok(error::ok(Value::Null))
}

async fn set_nickname(
    State(state): State<Ctx>,
    player: crate::auth::Player,
    Path(officer_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    set_nickname_view(&state, player.id, officer_id, &body).await?;
    Ok(error::ok(Value::Null))
}

async fn use_item(
    State(state): State<Ctx>,
    player: crate::auth::Player,
    Path(officer_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    Ok(error::ok(
        use_item_view(&state, player.id, officer_id, &body).await?,
    ))
}

async fn swap_skill(
    State(state): State<Ctx>,
    player: crate::auth::Player,
    Path(officer_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    Ok(error::ok(
        swap_skill_view(&state, player.id, officer_id).await?,
    ))
}

async fn dismiss(
    State(state): State<Ctx>,
    player: crate::auth::Player,
    Path(officer_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    dismiss_view(&state, player.id, officer_id).await?;
    Ok(error::ok(Value::Null))
}
