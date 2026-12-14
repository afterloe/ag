//! 域外黑洞（phantom）活动：状态 / 配置 / 出征 / 榜单。
//!
//! 语义对齐 Java（`PhantomController` + `PhantomService` + `PhantomRankService` + `PhantomMapper`）：
//! - 每日 `dailyAttempts` 次，游戏日以 `Asia/Shanghai` 的 `resetHour`（10:00）为分界；
//! - 出征消耗**真实部队**，幻影零战损，返程（10~30 分钟）到点后原样还兵并发参与奖；
//! - 防守方=「域外幻影」：四肢按出战兵种均值生成（60% 兵力），躯体（城墙）耐久 1e12、护甲 0，
//!   只有打到躯体（`防守方·幻影躯体`）的伤害才计分；
//! - 榜单按当日 `attacks` 降序、`damage` 降序、`player_id` 升序，并列同名次；
//!   当日榜单实时聚合，历史日读 `phantom_rank` 快照（查询到未结算的历史日会按需补结算，幂等）。
//!
//! Rust 侧实时战斗：`PhantomLive` 独立竞技场（`arenaKey=reportId`，不排队），
//! 30 秒准备后每 30 秒推进一回合，`commands_json/rounds_done` 每回合落断点，
//! 重启时按断点重放并续战（对齐 Java `LiveBattleService` + `PhantomService.resumePendingBattles`）；
//! `settle_returns` / `settle_rank_due` 仍是给 main 里定时任务（或惰性调用）用的补结算入口。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use ag_domain::{
    BattleReport, BattleSnapshot, Command, Officer, PhantomBattleEngine, PhantomOptions, Side,
    Skill, Unit,
};
use axum::extract::{Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Duration, NaiveDate, Timelike, Utc};
use rand::{Rng, SeedableRng};
use serde_json::{json, Value};
use sqlx::postgres::PgRow;
use sqlx::Row;

use crate::auth::Player;
use crate::calc;
use crate::config::Config;
use crate::db;
use crate::error::{self, ApiError};

type Ctx = Arc<crate::AppState>;

// ------------------------------------------------------------------ 常量（对齐 Java PhantomService）

const REPORT_TYPE_CONQUER: i16 = 3;
const DEFENDER_NAME: &str = "域外幻影";
const ACTIVITY_NAME: &str = "域外黑洞";
const BODY_LABEL: &str = "幻影躯体";
const LIMB_LABELS: [&str; 4] = ["幻影左臂", "幻影右臂", "幻影左腿", "幻影右腿"];
const PHANTOM_NOTE: &str = "域外幻影：零战损，去多少兵回多少兵；仅身体（城墙）受真实伤害计分";

/// 时区固定 +08:00（Java 侧 `Asia/Shanghai`；Rust 依赖里没有 chrono-tz）。
const TZ_OFFSET_SECS: i64 = 8 * 3600;
/// 指挥部（TYPE_HQ）下的单支兵力上限表，与 expedition.rs / Java ArmyCapacityService 同源。
const HQ_UNIT_CAP: [i64; 10] = [2500, 4500, 7500, 12000, 18000, 25000, 35000, 55000, 80000, 120000];
const HQ_TYPE: i64 = 16;
/// 战役编组科技（提升单支上限 10%/级）。
const TECH_MARCH: i64 = 12;
/// 军事科技：武器/装甲/火控/推进/生命。
const TECH_COMBAT: [i64; 5] = [6, 7, 8, 9, 10];
const TECH_KEYS: [&str; 5] = ["武器", "装甲", "火控", "推进", "生命"];

// ------------------------------------------------------------------ phantom.json

/// `config/phantom.json`（Java `GameConfigHolder.PhantomConfig`）。
#[derive(Debug, Clone)]
struct PhantomCfg {
    reset_hour: i64,
    daily_attempts: i64,
    march_sec: i64,
    return_min_sec: i64,
    return_max_sec: i64,
    limb_ratio_percent: i64,
    limb_count: usize,
    limb_max_total: i64,
    tech_divisor: i64,
    skill_levels: Vec<i32>,
    skill_blacklist: HashSet<i32>,
    formation_level_min: i64,
    formation_level_max: i64,
    wall_hp: i64,
    wall_armor: i64,
    max_rounds: i32,
    revive_after_rounds: i32,
    revive_base_chance_percent: i32,
    revive_chance_step_percent: i32,
    reflect_start_round: i32,
    reflect_chance_percent: i32,
    reflect_ratio_percent: i32,
    /// 原始奖励规则（config 接口原样下发）。
    participation_rewards: Value,
    rank_rewards: Value,
}

impl Default for PhantomCfg {
    fn default() -> Self {
        Self {
            reset_hour: 10,
            daily_attempts: 3,
            march_sec: 30,
            return_min_sec: 600,
            return_max_sec: 1800,
            limb_ratio_percent: 60,
            limb_count: 4,
            limb_max_total: 0,
            tech_divisor: 2,
            skill_levels: vec![1, 2, 3],
            skill_blacklist: [3, 12].into_iter().collect(),
            formation_level_min: 1,
            formation_level_max: 5,
            wall_hp: 1_000_000_000_000,
            wall_armor: 0,
            max_rounds: 30,
            revive_after_rounds: 3,
            revive_base_chance_percent: 20,
            revive_chance_step_percent: 20,
            reflect_start_round: 20,
            reflect_chance_percent: 30,
            reflect_ratio_percent: 30,
            participation_rewards: json!([
                {"itemType": 8, "min": 1, "max": 3, "label": "资源箱·小 ×1~3"}
            ]),
            rank_rewards: json!([
                {"minRank": 1, "maxRank": 1, "rewards": [
                    {"itemType": 10, "count": 5, "label": "资源箱·大 ×5"},
                    {"itemType": 5, "count": 5, "label": "真传卷 ×5"}
                ]},
                {"minRank": 2, "maxRank": 3, "rewards": [
                    {"itemType": 10, "count": 3, "label": "资源箱·大 ×3"},
                    {"itemType": 5, "count": 3, "label": "真传卷 ×3"}
                ]},
                {"minRank": 4, "maxRank": 10, "rewards": [
                    {"itemType": 10, "count": 2, "label": "资源箱·大 ×2"}
                ]},
                {"minRank": 11, "maxRank": 100, "rewards": [
                    {"itemType": 8, "count": 3, "label": "资源箱·小 ×3"}
                ]}
            ]),
        }
    }
}

static PHANTOM_CFG: OnceLock<PhantomCfg> = OnceLock::new();

fn phantom_cfg() -> &'static PhantomCfg {
    PHANTOM_CFG.get_or_init(load_phantom_cfg)
}

fn load_phantom_cfg() -> PhantomCfg {
    // 与 main.rs 的 config_dir 推导保持一致。
    let dir = std::env::var("AG_CONFIG_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../../backend/config/src/main/resources/config")
        });
    let path = dir.join("phantom.json");
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            tracing::warn!("读取 {} 失败：{e}，幻影活动使用内置默认值", path.display());
            return PhantomCfg::default();
        }
    };
    let v: Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!("解析 {} 失败：{e}，幻影活动使用内置默认值", path.display());
            return PhantomCfg::default();
        }
    };
    let mut c = PhantomCfg::default();
    let gi = |k: &str, d: i64| v.get(k).and_then(Value::as_i64).unwrap_or(d);
    c.reset_hour = gi("resetHour", c.reset_hour);
    c.daily_attempts = gi("dailyAttempts", c.daily_attempts);
    c.march_sec = gi("marchSec", c.march_sec);
    c.return_min_sec = gi("returnMinSec", c.return_min_sec);
    c.return_max_sec = gi("returnMaxSec", c.return_max_sec);
    c.limb_ratio_percent = gi("limbRatioPercent", c.limb_ratio_percent);
    c.limb_max_total = gi("limbMaxTotal", c.limb_max_total);
    c.tech_divisor = gi("techDivisor", c.tech_divisor).max(1);
    c.formation_level_min = gi("formationLevelMin", c.formation_level_min);
    c.formation_level_max = gi("formationLevelMax", c.formation_level_max);
    c.wall_hp = gi("wallHp", c.wall_hp);
    c.wall_armor = gi("wallArmor", c.wall_armor);
    c.max_rounds = gi("maxRounds", c.max_rounds as i64) as i32;
    c.revive_after_rounds = gi("reviveAfterRounds", c.revive_after_rounds as i64) as i32;
    c.revive_base_chance_percent = gi("reviveBaseChancePercent", c.revive_base_chance_percent as i64) as i32;
    c.revive_chance_step_percent = gi("reviveChanceStepPercent", c.revive_chance_step_percent as i64) as i32;
    c.reflect_start_round = gi("reflectStartRound", c.reflect_start_round as i64) as i32;
    c.reflect_chance_percent = gi("reflectChancePercent", c.reflect_chance_percent as i64) as i32;
    c.reflect_ratio_percent = gi("reflectRatioPercent", c.reflect_ratio_percent as i64) as i32;
    if let Some(x) = v.get("limbCount").and_then(Value::as_i64) {
        c.limb_count = x.clamp(1, 8) as usize;
    }
    if let Some(arr) = v.get("skillLevels").and_then(Value::as_array) {
        let lv: Vec<i32> = arr.iter().filter_map(Value::as_i64).map(|x| x as i32).collect();
        if !lv.is_empty() {
            c.skill_levels = lv;
        }
    }
    if let Some(arr) = v.get("skillBlacklist").and_then(Value::as_array) {
        c.skill_blacklist = arr.iter().filter_map(Value::as_i64).map(|x| x as i32).collect();
    }
    if v.get("participationRewards").map(Value::is_array).unwrap_or(false) {
        c.participation_rewards = v["participationRewards"].clone();
    }
    if v.get("rankRewards").map(Value::is_array).unwrap_or(false) {
        c.rank_rewards = v["rankRewards"].clone();
    }
    c
}

// ------------------------------------------------------------------ 路由

/// 挂进 main.rs：`.merge(phantom::routes())`。
pub fn routes() -> Router<Ctx> {
    Router::new()
        .route("/api/phantom/status", get(status))
        .route("/api/phantom/config", get(config_info))
        .route("/api/phantom/start", post(start))
        .route("/api/phantom/rank", get(rank))
}

/// GET /api/phantom/status
async fn status(State(state): State<Ctx>, player: Player) -> Result<Json<Value>, ApiError> {
    let c = phantom_cfg();
    let day = game_day_at(Utc::now(), c.reset_hour);
    // 无调度器：读取前先把到点的还兵/参与奖结掉，状态里的 live 数据才准。
    let _ = settle_returns(&state, 20).await;

    let pool = &state.pool;
    // 次数口径：每座城市每个游戏日 1 次 → 剩余 = 城市数 − 今日已出征过的城市数
    let total_cities: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM city WHERE player_id = $1",
    )
    .bind(player.id)
    .fetch_one(pool)
    .await?;
    let used: i64 = sqlx::query_scalar(
        "SELECT COUNT(DISTINCT city_id)::bigint FROM phantom_battle WHERE player_id = $1 AND game_day = $2",
    )
    .bind(player.id)
    .bind(day)
    .fetch_one(pool)
    .await?;

    let live_attacks: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(attacks),0)::bigint FROM phantom_battle \
         WHERE game_day = $1 AND player_id = $2 AND result IN ('SUCCESS','FAIL')",
    )
    .bind(day)
    .bind(player.id)
    .fetch_one(pool)
    .await?;
    let live_damage: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(damage),0)::bigint FROM phantom_battle \
         WHERE game_day = $1 AND player_id = $2 AND result IN ('SUCCESS','FAIL')",
    )
    .bind(day)
    .bind(player.id)
    .fetch_one(pool)
    .await?;

    // 今日名次：对齐 Java `myRank`（未结算的当日榜单行不存在 → rank 为 null）
    let rank_no: Option<i64> = sqlx::query_scalar(
        "SELECT rank_no::bigint FROM phantom_rank WHERE game_day = $1 AND player_id = $2",
    )
    .bind(day)
    .bind(player.id)
    .fetch_optional(pool)
    .await?;

    let race_id = daily_race_id(&state, day).await?;
    let race = state.cfg.race(race_id);
    let race_name = race
        .and_then(|r| r["name"].as_str())
        .unwrap_or("未选择")
        .to_string();
    let race_key = race.and_then(|r| r["key"].as_str()).map(|s| s.to_string());

    Ok(error::ok(json!({
        "gameDay": day.to_string(),
        "resetHour": c.reset_hour,
        "dailyAttempts": total_cities,
        "used": used,
        "remaining": (total_cities - used).max(0),
        "liveAttacks": live_attacks,
        "liveDamage": live_damage,
        "rank": rank_no,
        "raceId": race_id,
        "raceName": race_name,
        "raceKey": race_key,
    })))
}

/// Java `PhantomConfig.ParticipationReward` / `RankReward.Reward` 的字段全集（POJO 默认值也会被序列化）。
fn reward_node(v: &Value) -> Value {
    json!({
        "itemType": v["itemType"].as_i64().unwrap_or(0),
        "itemPool": v.get("itemPool").cloned().unwrap_or(Value::Null),
        "count": v["count"].as_i64().unwrap_or(0),
        "min": v["min"].as_i64().unwrap_or(0),
        "max": v["max"].as_i64().unwrap_or(0),
        "picks": v["picks"].as_i64().unwrap_or(0),
        "label": v["label"].as_str().unwrap_or(""),
    })
}

/// GET /api/phantom/config：活动规则（不含内部字段）。
async fn config_info(_player: Player) -> Result<Json<Value>, ApiError> {
    let c = phantom_cfg();
    let part: Vec<Value> = c
        .participation_rewards
        .as_array()
        .map(|a| a.iter().map(reward_node).collect())
        .unwrap_or_default();
    let rank: Vec<Value> = c
        .rank_rewards
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|row| {
                    json!({
                        "minRank": row["minRank"].as_i64().unwrap_or(0),
                        "maxRank": row["maxRank"].as_i64().unwrap_or(0),
                        "rewards": row["rewards"]
                            .as_array()
                            .map(|r| r.iter().map(reward_node).collect::<Vec<_>>())
                            .unwrap_or_default(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(error::ok(json!({
        "dailyAttempts": c.daily_attempts,
        "resetHour": c.reset_hour,
        "marchSec": c.march_sec,
        "returnMinSec": c.return_min_sec,
        "returnMaxSec": c.return_max_sec,
        "limbRatioPercent": c.limb_ratio_percent,
        "limbMaxTotal": c.limb_max_total,
        "maxRounds": c.max_rounds,
        "reviveAfterRounds": c.revive_after_rounds,
        "reviveBaseChancePercent": c.revive_base_chance_percent,
        "reviveChanceStepPercent": c.revive_chance_step_percent,
        "reflectStartRound": c.reflect_start_round,
        "reflectChancePercent": c.reflect_chance_percent,
        "reflectRatioPercent": c.reflect_ratio_percent,
        "participationRewards": part,
        "rankRewards": rank,
    })))
}

/// POST /api/phantom/start
async fn start(
    State(state): State<Ctx>,
    player: Player,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let c = phantom_cfg();
    let city_id = body
        .get("cityId")
        .and_then(Value::as_i64)
        .ok_or_else(|| ApiError::new(error::PARAM_ERROR, "参数错误: 缺少 cityId"))?;
    let officer_id = body.get("officerId").and_then(Value::as_i64);
    let formation_id = body.get("formationId").and_then(Value::as_i64);

    // 编队（对齐 Java Controller：先去空，再进服务层做权限/次数校验）
    let mut units: BTreeMap<i64, i64> = BTreeMap::new();
    if let Some(obj) = body.get("units").and_then(Value::as_object) {
        for (k, v) in obj {
            if let Ok(t) = k.trim().parse::<i64>() {
                // Java 取 `v.longValue()`：JSON 里写成整数/浮点都按整型截断
                let cnt = v
                    .as_i64()
                    .or_else(|| v.as_f64().map(|f| f as i64))
                    .unwrap_or(0);
                if cnt > 0 {
                    units.insert(t, cnt);
                }
            }
        }
    }
    // Controller 层判空（Java `PhantomController.start` 在进服务层前就抛「编队为空」）；服务层步骤从 1) 次数 起。
    if units.is_empty() {
        return Err(ApiError::new(error::PARAM_ERROR, "参数错误: 编队为空"));
    }
    let now = Utc::now();
    let day = game_day_at(now, c.reset_hour);
    let _ = settle_returns(&state, 20).await;

    let city = match db::find_city(&state.pool, city_id).await? {
        Some(x) => x,
        None => return Err(ApiError::new(error::FORBIDDEN, "无权限")),
    };
    if city.player_id != player.id {
        return Err(ApiError::new(error::FORBIDDEN, "无权限"));
    }

    // 1) 次数：每座城市每个游戏日只能出征 1 次（城市越多可出征次数越多）
    let city_used: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM phantom_battle WHERE city_id = $1 AND game_day = $2",
    )
    .bind(city.id)
    .bind(day)
    .fetch_one(&state.pool)
    .await?;
    if city_used > 0 {
        return Err(ApiError::new(
            error::STATE_ERROR,
            "状态冲突: 本城今日已出征过域外黑洞（每座城市每日 1 次，10:00 重置）",
        ));
    }

    // 2) 军官（参谋部在编且非市长）—— Java 在编队筛选之前校验，错误优先级保持一致
    let officer_info = fetch_officer(&state, city.id, officer_id).await?;

    // 3) 未知兵种直接过滤（Java: troopOrNull(type) == null 跳过）
    let mut atk: Vec<(i64, i64)> = Vec::new();
    let mut total: i64 = 0;
    for (t, cnt) in &units {
        if *cnt <= 0 || state.cfg.troops.iter().all(|d| d["id"].as_i64() != Some(*t)) {
            continue;
        }
        atk.push((*t, *cnt));
        total += *cnt;
    }
    if atk.is_empty() || total <= 0 {
        return Err(ApiError::new(error::PARAM_ERROR, "参数错误: 编队为空"));
    }

    // 4) 单支兵力上限
    let hq_level = db::max_building_level(&state.pool, city.id, HQ_TYPE).await?;
    let cap = unit_cap(&state, &city, hq_level).await?;
    if cap > 0 && total > cap {
        return Err(ApiError::new(
            error::PARAM_ERROR,
            format!("参数错误: 超过每支兵数上限（指挥部 {hq_level} 级 → {cap} 个/支）"),
        ));
    }

    // 5) 科技/阵容/幻影
    let mut atk_techs: BTreeMap<String, i32> = BTreeMap::new();
    for (i, k) in TECH_KEYS.iter().enumerate() {
        let lv = calc::effective_level(&state, &city, TECH_COMBAT[i]).await;
        atk_techs.insert((*k).to_string(), lv as i32);
    }
    let atk_officer = officer_info.as_ref().map(|o| Officer {
        name: Some(o.name.clone()),
        mil: o.mil,
        scholar: o.scholar,
        logi: o.logi,
        skills: Some(o.skills.clone()),
    });
    let (o_mil, o_scholar, o_logi) = officer_info
        .as_ref()
        .map(|o| (o.mil, o.scholar, o.logi))
        .unwrap_or((0, 0, 0));

    let limb_sum = limb_total(total, c);
    let limbs = build_limbs(&state.cfg, &atk, limb_sum, c.limb_count);

    let max_tech = atk_techs.values().copied().max().unwrap_or(0).max(0);
    let def_tech_lv = (max_tech / (c.tech_divisor.max(1) as i32)).max(0);
    let mut def_techs: BTreeMap<String, i32> = BTreeMap::new();
    for k in TECH_KEYS {
        def_techs.insert(k.to_string(), def_tech_lv);
    }

    let mut rng = rand::rngs::StdRng::from_entropy();
    let def_formation = 1 + rng.gen_range(0..8i32);
    let span = (c.formation_level_max - c.formation_level_min).max(0) + 1;
    let def_formation_level = (c.formation_level_min + rng.gen_range(0..span)) as i32;
    let race_id = db::player_race(&state.pool, player.id).await?;

    let atk_units: Vec<Unit> = atk
        .iter()
        .map(|(t, cnt)| Unit {
            troop_type: *t as i32,
            count: *cnt,
            ..Unit::default()
        })
        .collect();
    let snap = BattleSnapshot {
        attacker: Side {
            name: Some("进攻方".to_string()),
            race_id: race_id.map(|x| x as i32),
            units: atk_units,
            formation_id: formation_id.unwrap_or(0).clamp(0, 8) as i32,
            formation_level: 1,
            officer: atk_officer,
            techs: Some(atk_techs),
            wall_hp: 0,
            wall_armor: 0,
            wall_label: None,
            defense: None,
        },
        defender: Side {
            name: Some(DEFENDER_NAME.to_string()),
            race_id: Some(daily_race_id(&state, day).await? as i32),
            units: limbs,
            formation_id: def_formation,
            formation_level: def_formation_level,
            officer: Some(Officer {
                name: Some(DEFENDER_NAME.to_string()),
                mil: o_mil,
                scholar: o_scholar,
                logi: o_logi,
                skills: Some(Vec::new()),
            }),
            techs: Some(def_techs),
            wall_hp: c.wall_hp,
            wall_armor: c.wall_armor,
            wall_label: Some(BODY_LABEL.to_string()),
            defense: None,
        },
        attacker_officer_id: officer_id,
        conquest: true,
        max_rounds: c.max_rounds,
    };

    let mut opts = PhantomOptions::default();
    opts.allowed_skill_ids = allowed_skills(&state.cfg, &snap.defender.units, c);
    opts.skill_levels = c.skill_levels.clone();
    opts.revive_after_rounds = c.revive_after_rounds;
    opts.revive_base_chance = c.revive_base_chance_percent;
    opts.revive_chance_step = c.revive_chance_step_percent;
    opts.reflect_start_round = c.reflect_start_round;
    opts.reflect_chance_percent = c.reflect_chance_percent;
    opts.reflect_ratio_percent = c.reflect_ratio_percent;

    // 6) 落库（一个事务：锁城 → 重读次数 → 扣兵 → 次数 → 战报 → phantom_battle → 战斗结果）
    let seed: i64 = rng.gen();
    let back_sec = return_back_sec(c, &mut rng);
    let mut tx = state.pool.begin().await?;

    // 对齐 Java `cityMapper.lockById`：锁城行并在事务内重读本城当日记录，避免并发超发
    sqlx::query("SELECT id FROM city WHERE id = $1 FOR UPDATE")
        .bind(city.id)
        .fetch_optional(&mut *tx)
        .await?;
    let city_used_now: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM phantom_battle WHERE city_id = $1 AND game_day = $2",
    )
    .bind(city.id)
    .bind(day)
    .fetch_one(&mut *tx)
    .await?;
    if city_used_now > 0 {
        return Err(ApiError::new(
            error::STATE_ERROR,
            "状态冲突: 本城今日已出征过域外黑洞（每座城市每日 1 次，10:00 重置）",
        ));
    }
    // 今日第几次（账号口径，仅用于展示）
    let used_now: i64 = sqlx::query_scalar(
        "SELECT used::bigint FROM phantom_attempt WHERE player_id = $1 AND game_day = $2",
    )
    .bind(player.id)
    .bind(day)
    .fetch_optional(&mut *tx)
    .await?
    .unwrap_or(0);
    let seq = (used_now + 1) as i32;

    for (t, cnt) in &atk {
        let r = sqlx::query(
            "UPDATE city_unit SET unit_count = unit_count - $3 \
             WHERE city_id = $1 AND unit_type = $2 AND unit_count >= $3",
        )
        .bind(city.id)
        .bind(*t as i16)
        .bind(*cnt as i32)
        .execute(&mut *tx)
        .await?;
        if r.rows_affected() == 0 {
            return Err(ApiError::new(
                error::PARAM_ERROR,
                format!("参数错误: 兵量不足：{}", crate::config::troop_name(&state.cfg, *t)),
            ));
        }
    }

    sqlx::query(
        "INSERT INTO phantom_attempt(player_id, game_day, used) VALUES($1, $2, 1) \
         ON CONFLICT (player_id, game_day) DO UPDATE SET used = phantom_attempt.used + 1",
    )
    .bind(player.id)
    .bind(day)
    .execute(&mut *tx)
    .await?;

    let base_payload = json!({
        "phantom": true,
        "actionType": 3,
        "activityName": ACTIVITY_NAME,
        "defenderName": DEFENDER_NAME,
        "target": { "targetKindLabel": ACTIVITY_NAME },
        "tileLevel": 0,
        "attacker": atk.iter().map(|(t, cnt)| json!({
            "type": t,
            "name": crate::config::troop_name(&state.cfg, *t),
            "count": cnt,
            "loss": 0,
            "survived": cnt,
        })).collect::<Vec<_>>(),
    });
    let report_row = sqlx::query(
        "INSERT INTO battle_report(city_id, type, seed, payload) VALUES($1, $2, $3, $4::jsonb) \
         RETURNING id",
    )
    .bind(city.id)
    .bind(REPORT_TYPE_CONQUER)
    .bind(seed)
    .bind(base_payload.to_string())
    .fetch_one(&mut *tx)
    .await?;
    let report_id: i64 = report_row.get("id");

    // 快照/种子落库（对齐 Java V34，便于日后排查与跨重启重放）
    let snap_json = serde_json::to_string(&snap).map_err(|e| ApiError::internal(e))?;
    let battle_row = sqlx::query(
        "INSERT INTO phantom_battle(player_id, city_id, report_id, game_day, attempts_seq, \
         total_units, limb_total, attacks, damage, result, battle_end_at, return_at, \
         snapshot_json, seed) \
         VALUES($1, $2, $3, $4, $5, $6, $7, 0, 0, 'PENDING', $8, $9, $10::jsonb, $11) \
         RETURNING id",
    )
    .bind(player.id)
    .bind(city.id)
    .bind(report_id)
    .bind(day)
    .bind(seq)
    .bind(total)
    .bind(limb_sum)
    .bind(now)
    .bind(now + Duration::seconds(back_sec))
    .bind(&snap_json)
    .bind(seed)
    .fetch_one(&mut *tx)
    .await?;
    let battle_id: i64 = battle_row.get("id");

    // 7) 落断点后提交，再入独立竞技场（30s 准备 → 每 30s 一回合）
    sqlx::query(
        "UPDATE phantom_battle SET snapshot_json = $2::jsonb, seed = $3, \
         commands_json = '[]'::jsonb, rounds_done = 0 WHERE id = $1",
    )
    .bind(battle_id)
    .bind(&snap_json)
    .bind(seed)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    // 8) 入实时战场：准备 c.marchSec 秒，之后每 30s 推进一回合；结束时写流水/返程/战报。
    let mut engine = PhantomBattleEngine::new();
    engine.configure_skills(
        Some(opts.allowed_skill_ids.clone()),
        Some(opts.skill_levels.clone()),
    );
    engine.configure_revive(
        opts.revive_after_rounds,
        opts.revive_base_chance,
        opts.revive_chance_step,
    );
    engine.configure_reflect(
        opts.reflect_start_round,
        opts.reflect_chance_percent,
        opts.reflect_ratio_percent,
    );
    let lb = PhantomLive {
        battle_id,
        report_id,
        player_id: player.id,
        city_id: city.id,
        seed,
        snapshot: snap,
        base_payload,
        officer_id,
        prep_seconds: c.march_sec,
        engine,
        pending: HashMap::new(),
        ready_at: 0,
        next_round_at: 0,
        phase: "PREP".to_string(),
        snap_json,
        cmd_log: Vec::new(),
    };
    if let Err(e) = enqueue_phantom(&state, lb).await {
        tracing::warn!("域外黑洞入实时竞技场失败 report={report_id}: {}", e.message);
    }

    // 9) 战力快照（Java 由定时任务全量重算；这里即时刷新本玩家，失败不影响出征结果）
    if let Err(e) = refresh_power_snapshot(&state, player.id).await {
        tracing::warn!("刷新战力快照失败 player={}: {}", player.id, e.message);
    }

    Ok(error::ok(json!({
        "battleId": battle_id,
        "reportId": report_id,
        "gameDay": day.to_string(),
        "seq": seq,
        "totalUnits": total,
        "marchSec": c.march_sec,
        "limbTotal": limb_sum,
    })))
}

// ------------------------------------------------------------------ 实时战斗竞技场（phantom）

/// 每回合间隔（秒），与 Java `LiveBattleService.ROUND_SECONDS` 一致。
pub const PHANTOM_ROUND_SECONDS: i64 = 30;
/// Java `liveMap` 的 prepSeconds 恒用常量 10（phantom 实际准备 30s，仅上报口径）。
const REPORT_PREP_SECONDS: i64 = 10;

/// 一场域外黑洞实时战斗（对齐 Java `LiveBattleService.LiveBattle` 的 phantom 用法）。
pub struct PhantomLive {
    pub battle_id: i64,
    pub report_id: i64,
    pub player_id: i64,
    pub city_id: i64,
    pub seed: i64,
    pub snapshot: BattleSnapshot,
    pub base_payload: Value,
    pub officer_id: Option<i64>,
    /// 准备时长（= cfg.marchSec，30s）。
    pub prep_seconds: i64,
    pub engine: PhantomBattleEngine,
    /// 下一回合生效的指挥：key = `进攻方:<troopType>`。
    pub pending: HashMap<String, Command>,
    pub ready_at: i64,
    pub next_round_at: i64,
    /// PREP / ROUND / FINISHED。
    pub phase: String,
    /// 快照 JSON（断点落库用，避免每回合重复序列化）。
    pub snap_json: String,
    /// 已推进回合的指挥日志：`[{round, commands}]`，重启重放用。
    pub cmd_log: Vec<Value>,
}

/// 域外黑洞内存竞技场：report_id → 战斗（每场独立，不排队）。
pub struct PhantomArena {
    inner: Mutex<HashMap<i64, PhantomLive>>,
}

impl PhantomArena {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(HashMap::new()),
        }
    }

    /// 观战：返回 liveMap；不在内存中（已结束/不存在）时返回 None。
    pub fn live(&self, report_id: i64) -> Option<Value> {
        let inner = arena_lock(self);
        inner.get(&report_id).map(phantom_live_map)
    }

    fn contains(&self, report_id: i64) -> bool {
        arena_lock(self).contains_key(&report_id)
    }
}

impl Default for PhantomArena {
    fn default() -> Self {
        Self::new()
    }
}

fn arena_lock(a: &PhantomArena) -> MutexGuard<'_, HashMap<i64, PhantomLive>> {
    a.inner.lock().unwrap_or_else(|e| e.into_inner())
}

fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

fn commands_json(cmds: &HashMap<String, Command>) -> Value {
    let mut m = serde_json::Map::new();
    for (k, c) in cmds {
        m.insert(
            k.clone(),
            json!({
                "troopType": c.troop_type,
                "action": c.action,
                "targetType": c.target_type,
            }),
        );
    }
    Value::Object(m)
}

fn commands_from_log(entry: &Value) -> HashMap<String, Command> {
    let mut out = HashMap::new();
    let Some(obj) = entry["commands"].as_object() else {
        return out;
    };
    for (k, v) in obj {
        out.insert(
            k.clone(),
            Command {
                troop_type: v["troopType"].as_i64().map(|x| x as i32),
                action: v["action"].as_str().map(|s| s.to_string()),
                target_type: v["targetType"].as_i64().map(|x| x as i32),
            },
        );
    }
    out
}

fn apply_command(lb: &mut PhantomLive, c: &Value) {
    let Some(troop_type) = c["troopType"].as_i64() else {
        return;
    };
    let action = c["action"]
        .as_str()
        .map(|s| s.to_uppercase())
        .unwrap_or_else(|| "ADVANCE".to_string());
    lb.pending.insert(
        format!("进攻方:{troop_type}"),
        Command {
            troop_type: Some(troop_type as i32),
            action: Some(action),
            target_type: c["targetType"].as_i64().map(|v| v as i32),
        },
    );
}

/// 入竞技场：准备 `lb.prep_seconds` 秒后开战（永不排队，直接覆盖同 report）。
pub async fn enqueue_phantom(state: &Ctx, mut lb: PhantomLive) -> Result<(), ApiError> {
    lb.engine.init(&lb.snapshot, lb.seed);
    let report_id = lb.report_id;
    let now = now_ms();
    let payload = {
        let mut inner = arena_lock(&state.phantom_arena);
        lb.phase = "PREP".to_string();
        lb.ready_at = now + lb.prep_seconds.max(0) * 1000;
        lb.next_round_at = lb.ready_at;
        let p = phantom_report_payload(&lb);
        inner.insert(report_id, lb);
        p
    };
    if let Err(e) = update_phantom_payload(state, report_id, &payload).await {
        tracing::warn!("域外黑洞实时战报写入失败 reportId={report_id}: {}", e.message);
    }
    Ok(())
}

/// 调度器每秒调用：准备倒计时、按 30 秒推进回合、结束结算。
pub async fn tick_phantom(state: &Ctx) {
    let now = now_ms();
    let mut payloads: Vec<(i64, Value)> = Vec::new();
    let mut finished: Vec<PhantomLive> = Vec::new();
    let mut checkpoints: Vec<(i64, String, i32)> = Vec::new();

    {
        let mut inner = arena_lock(&state.phantom_arena);
        let keys: Vec<i64> = inner.keys().copied().collect();
        for key in keys {
            let mut done = false;
            {
                let Some(lb) = inner.get_mut(&key) else {
                    continue;
                };
                if lb.phase == "PREP" && now >= lb.ready_at {
                    lb.phase = "ROUND".to_string();
                    lb.next_round_at = now;
                }
                if lb.phase == "ROUND" && now >= lb.next_round_at {
                    let cmds = std::mem::take(&mut lb.pending);
                    let cj = commands_json(&cmds);
                    let rd = lb.engine.step(&cmds);
                    let round = lb.engine.current_round_no();
                    // 对齐 Java：每回合先落断点（回合号 + 本回合指挥），再判断是否结束。
                    lb.cmd_log.push(json!({ "round": round, "commands": cj }));
                    let log_json = serde_json::to_string(&Value::Array(lb.cmd_log.clone()))
                        .unwrap_or_else(|_| "[]".to_string());
                    checkpoints.push((lb.battle_id, log_json, round));
                    if lb.engine.is_finished() || rd.is_none() {
                        lb.phase = "FINISHED".to_string();
                        done = true;
                    } else {
                        lb.next_round_at = now + PHANTOM_ROUND_SECONDS * 1000;
                        payloads.push((lb.report_id, phantom_report_payload(lb)));
                    }
                }
            }
            if done {
                if let Some(lb) = inner.remove(&key) {
                    finished.push(lb);
                }
            }
        }
    }

    for (battle_id, log_json, round) in checkpoints {
        if let Err(e) = sqlx::query(
            "UPDATE phantom_battle SET commands_json = $2::jsonb, rounds_done = $3 WHERE id = $1",
        )
        .bind(battle_id)
        .bind(log_json)
        .bind(round)
        .execute(&state.pool)
        .await
        {
            tracing::warn!("域外黑洞断点写入失败 battle={battle_id}: {e}");
        }
    }
    for (report_id, p) in payloads {
        if let Err(e) = update_phantom_payload(state, report_id, &p).await {
            tracing::warn!("域外黑洞实时战报写入失败 reportId={report_id}: {}", e.message);
        }
    }
    for lb in finished {
        finish_phantom(state, lb).await;
    }
}

/// 结束一场：统计身体伤害/积分 → 写流水（返程从结束时刻起算）→ 军官经验 → 回填战报。
async fn finish_phantom(state: &Ctx, lb: PhantomLive) {
    let c = phantom_cfg();
    let report = lb.engine.result();
    let (attacks, damage) = tally(&report);
    let result = if report.winner == "DEFENDER" {
        "FAIL"
    } else {
        "SUCCESS"
    };
    let mut rng = rand::rngs::StdRng::from_entropy();
    let end = Utc::now();
    let end_day = game_day_at(end, c.reset_hour);
    let back_sec = return_back_sec(c, &mut rng);
    let return_at = end + Duration::seconds(back_sec);

    // 军官经验：成功 300 / 失败 20（与 Java `awardOfficerExp` 同口径）。
    let mut exp_gain = 0i64;
    if let Some(oid) = lb.officer_id {
        exp_gain = if result == "SUCCESS" { 300 } else { 20 };
        match state.pool.begin().await {
            Ok(mut tx) => {
                match award_officer_exp(&mut tx, lb.player_id, lb.city_id, oid, exp_gain).await {
                    Ok(()) => {
                        if let Err(e) = tx.commit().await {
                            tracing::warn!("域外黑洞军官经验提交失败 battle={}: {e}", lb.battle_id);
                        }
                    }
                    Err(e) => tracing::warn!(
                        "域外黑洞军官经验发放失败 battle={}: {}",
                        lb.battle_id,
                        e.message
                    ),
                }
            }
            Err(e) => tracing::warn!("域外黑洞军官经验事务失败 battle={}: {e}", lb.battle_id),
        }
    }

    let payload =
        phantom_final_payload(state, &lb, &report, result, attacks, damage, exp_gain);
    let res: Result<(), sqlx::Error> = async {
        let mut tx = state.pool.begin().await?;
        sqlx::query(
            "UPDATE phantom_battle SET attacks = $2, damage = $3, result = $4, \
             battle_end_at = $5, game_day = $6, return_at = $7 WHERE id = $1",
        )
        .bind(lb.battle_id)
        .bind(attacks as i32)
        .bind(damage)
        .bind(result)
        .bind(end)
        .bind(end_day)
        .bind(return_at)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE battle_report SET payload = $2::jsonb WHERE id = $1")
            .bind(lb.report_id)
            .bind(payload.to_string())
            .execute(&mut *tx)
            .await?;
        tx.commit().await
    }
    .await;
    if let Err(e) = res {
        tracing::error!(
            "域外黑洞结算失败 battle={} report={}: {e}",
            lb.battle_id,
            lb.report_id
        );
    }
    tracing::info!(
        "域外黑洞结算 battle={} report={} result={} 积分={} 伤害={} 军官经验={} 返程={}s",
        lb.battle_id,
        lb.report_id,
        result,
        attacks,
        damage,
        exp_gain,
        back_sec
    );
}

fn phantom_final_payload(
    state: &Ctx,
    lb: &PhantomLive,
    report: &BattleReport,
    result: &str,
    attacks: i64,
    damage: i64,
    exp_gain: i64,
) -> Value {
    let winner = if result == "SUCCESS" {
        "ATTACKER"
    } else {
        "DEFENDER"
    };
    let mut p = serde_json::to_value(report).unwrap_or_else(|_| json!({}));
    if let Some(obj) = p.as_object_mut() {
        obj.insert("winner".to_string(), json!(winner));
        obj.insert(
            "defenderName".to_string(),
            json!(lb
                .snapshot
                .defender
                .name
                .clone()
                .unwrap_or_else(|| DEFENDER_NAME.to_string())),
        );
        obj.insert("activityName".to_string(), json!(ACTIVITY_NAME));
        obj.insert("phantomBody".to_string(), json!(BODY_LABEL));
        obj.insert("actionType".to_string(), json!(3));
        obj.insert("phantom".to_string(), json!(true));
        obj.insert("phantomResult".to_string(), json!(result));
        obj.insert("phantomAttacks".to_string(), json!(attacks));
        obj.insert("phantomDamage".to_string(), json!(damage));
        obj.insert("officerExpGain".to_string(), json!(exp_gain));
        obj.insert("phantomNote".to_string(), json!(PHANTOM_NOTE));
        let attacker: Vec<Value> = lb
            .snapshot
            .attacker
            .units
            .iter()
            .map(|u| {
                json!({
                    "type": u.troop_type,
                    "name": crate::config::troop_name(&state.cfg, u.troop_type as i64),
                    "count": u.count,
                    "loss": report.attacker_loss_by_type.get(&u.troop_type).copied().unwrap_or(0),
                    "survived": u.count,
                })
            })
            .collect();
        obj.insert("attacker".to_string(), json!(attacker));
        obj.insert(
            "live".to_string(),
            json!({
                "status": "FINISHED",
                "phase": "FINISHED",
                "round": report.total_rounds,
                "winner": report.winner,
            }),
        );
    }
    p
}

/// 战报实时 payload（对齐 Java `writeReport`：基础字段 + 引擎状态 + liveMap）。
fn phantom_report_payload(lb: &PhantomLive) -> Value {
    let st = lb.engine.state();
    let mut p = lb.base_payload.clone();
    if let Some(obj) = p.as_object_mut() {
        obj.insert("winner".to_string(), json!(lb.engine.winner()));
        obj.insert(
            "totalRounds".to_string(),
            json!(lb.engine.current_round_no()),
        );
        for key in ["rounds", "units", "wall", "panels", "battlefield"] {
            obj.insert(
                key.to_string(),
                st.get(key).cloned().unwrap_or(Value::Null),
            );
        }
        obj.insert("live".to_string(), phantom_live_map(lb));
    }
    p
}

fn phantom_live_map(lb: &PhantomLive) -> Value {
    let status = if lb.phase == "FINISHED" {
        "FINISHED"
    } else if lb.phase == "QUEUED" {
        "QUEUED"
    } else {
        "BATTLE"
    };
    json!({
        "status": status,
        "phase": lb.phase,
        "prepSeconds": REPORT_PREP_SECONDS,
        "roundSeconds": PHANTOM_ROUND_SECONDS,
        "readyAt": lb.ready_at,
        "nextRoundAt": lb.next_round_at,
        "queuePosition": 0,
        "state": lb.engine.state(),
        "round": lb.engine.current_round_no(),
        "maxRounds": lb.engine.max_rounds(),
        "winner": lb.engine.winner(),
    })
}

async fn update_phantom_payload(
    state: &Ctx,
    report_id: i64,
    payload: &Value,
) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE battle_report SET payload = $2::jsonb WHERE id = $1 \
         AND COALESCE(payload#>>'{live,status}', '') <> 'FINISHED'",
    )
    .bind(report_id)
    .bind(payload.to_string())
    .execute(&state.pool)
    .await?;
    Ok(())
}

/// 观战入口：内存中有该场则返回 liveMap。
pub fn live_of(state: &Ctx, report_id: i64) -> Option<Value> {
    state.phantom_arena.live(report_id)
}

/// 指挥入口：返回 None 表示该战报不在 phantom 竞技场（交给普通出征实时战斗处理）。
pub async fn command_phantom(
    state: &Ctx,
    report_id: i64,
    player_id: i64,
    cmds: &[Value],
) -> Option<Value> {
    let owner = {
        let inner = arena_lock(&state.phantom_arena);
        inner.get(&report_id).map(|lb| lb.player_id)
    };
    let Some(owner) = owner else {
        return None;
    };
    if owner != player_id {
        return Some(json!({ "ok": false, "reason": "不是你的战斗" }));
    }

    let (resp, payload) = {
        let mut inner = arena_lock(&state.phantom_arena);
        let Some(lb) = inner.get_mut(&report_id) else {
            return Some(json!({ "ok": false, "reason": "战斗已结束或不存在" }));
        };
        for c in cmds {
            apply_command(lb, c);
        }
        let resp = json!({
            "ok": true,
            "queued": lb.pending.len(),
            "phase": lb.phase,
            "nextRoundAt": lb.next_round_at,
        });
        (resp, phantom_report_payload(lb))
    };
    if let Err(e) = update_phantom_payload(state, report_id, &payload).await {
        tracing::warn!("域外黑洞指挥写报失败 reportId={report_id}: {}", e.message);
    }
    Some(resp)
}

/// 重启恢复（对齐 Java `resumePendingBattles`）：无快照的 PENDING 标 VOID，
/// 其余按 `commands_json` 重放到 `rounds_done` 后立即续战（准备阶段已过）。
pub async fn recover_phantom_on_startup(state: &Ctx) -> Result<(), ApiError> {
    let voided = sqlx::query(
        "UPDATE phantom_battle SET result = 'VOID', battle_end_at = now(), return_at = now(), \
         participation_granted = FALSE WHERE result = 'PENDING' AND snapshot_json IS NULL",
    )
    .execute(&state.pool)
    .await?;
    if voided.rows_affected() > 0 {
        tracing::warn!(
            "域外黑洞旧数据无快照，标记 VOID 并走返程：{} 场",
            voided.rows_affected()
        );
    }

    let rows = sqlx::query(
        "SELECT id, player_id, city_id, report_id, seed, snapshot_json::text AS snap, \
         commands_json::text AS cmds, rounds_done FROM phantom_battle \
         WHERE result = 'PENDING' AND snapshot_json IS NOT NULL ORDER BY id",
    )
    .fetch_all(&state.pool)
    .await?;

    let c = phantom_cfg();
    let now = now_ms();
    let mut resumed = 0;
    for r in rows.iter() {
        let battle_id: i64 = r.get("id");
        let report_id: Option<i64> = r.try_get("report_id").ok();
        let Some(report_id) = report_id else {
            continue;
        };
        let player_id: i64 = r.get("player_id");
        let city_id: i64 = r.get("city_id");
        let seed: i64 = r.get("seed");
        let snap_text: Option<String> = r.try_get("snap").ok();
        let Some(snap_text) = snap_text else {
            continue;
        };
        let snap: BattleSnapshot = match serde_json::from_str(&snap_text) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("域外黑洞恢复快照解析失败 battle={battle_id}: {e}");
                continue;
            }
        };
        let cmd_text: Option<String> = r.try_get("cmds").ok();
        let cmd_log: Vec<Value> = cmd_text
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default();
        let rounds_done: i32 = r.try_get::<Option<i32>, _>("rounds_done").ok().flatten().unwrap_or(0);

        let mut engine = PhantomBattleEngine::new();
        engine.configure_skills(
            Some(allowed_skills(&state.cfg, &snap.defender.units, c)),
            Some(c.skill_levels.clone()),
        );
        engine.configure_revive(
            c.revive_after_rounds,
            c.revive_base_chance_percent,
            c.revive_chance_step_percent,
        );
        engine.configure_reflect(
            c.reflect_start_round,
            c.reflect_chance_percent,
            c.reflect_ratio_percent,
        );
        engine.init(&snap, seed);
        for i in 0..rounds_done.max(0) as usize {
            let cmds = cmd_log
                .get(i)
                .map(commands_from_log)
                .unwrap_or_default();
            let rd = engine.step(&cmds);
            if engine.is_finished() || rd.is_none() {
                break;
            }
        }

        let lb = PhantomLive {
            battle_id,
            report_id,
            player_id,
            city_id,
            seed,
            base_payload: phantom_base_payload(&state.cfg, &snap),
            officer_id: snap.attacker_officer_id,
            prep_seconds: c.march_sec,
            snapshot: snap,
            engine,
            pending: HashMap::new(),
            ready_at: now,
            next_round_at: now,
            phase: "ROUND".to_string(),
            snap_json: snap_text,
            cmd_log,
        };
        let payload = {
            let mut inner = arena_lock(&state.phantom_arena);
            let p = phantom_report_payload(&lb);
            inner.insert(report_id, lb);
            p
        };
        let _ = update_phantom_payload(state, report_id, &payload).await;
        resumed += 1;
    }
    if resumed > 0 {
        tracing::warn!("域外黑洞重启恢复：{resumed} 场战斗已续战");
    }
    Ok(())
}

/// 战报基础字段（出征与恢复共用），对齐 Java `PhantomService.basePayload`。
fn phantom_base_payload(cfg: &Config, snap: &BattleSnapshot) -> Value {
    json!({
        "phantom": true,
        "actionType": REPORT_TYPE_CONQUER,
        "activityName": ACTIVITY_NAME,
        "defenderName": DEFENDER_NAME,
        "target": { "targetKindLabel": ACTIVITY_NAME },
        "tileLevel": 0,
        "attacker": snap.attacker.units.iter().map(|u| json!({
            "type": u.troop_type,
            "name": crate::config::troop_name(cfg, u.troop_type as i64),
            "count": u.count,
            "loss": 0,
            "survived": u.count,
        })).collect::<Vec<_>>(),
    })
}

/// GET /api/phantom/rank?day=&page=&size=
async fn rank(
    State(state): State<Ctx>,
    player: Player,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let c = phantom_cfg();
    let page = q
        .get("page")
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(1)
        .max(1);
    let size = q
        .get("size")
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(30)
        .clamp(1, 100);
    let today = game_day_at(Utc::now(), c.reset_hour);
    let day = match q
        .get("day")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        Some(s) => NaiveDate::parse_from_str(&s, "%Y-%m-%d").map_err(|_| {
            ApiError::new(error::PARAM_ERROR, "参数错误: day 格式应为 YYYY-MM-DD")
        })?,
        None => today,
    };

    let _ = settle_returns(&state, 20).await;

    // 当日：实时聚合（Java liveRank）；未来日期按历史日处理（结果为空的快照）
    if day == today {
        return live_rank(&state, player.id, day, page, size).await;
    }

    // 历史日：无调度器时按需补结算（幂等；已结算过（count>0）则不动）
    let existing: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM phantom_rank WHERE game_day = $1")
        .bind(day)
        .fetch_one(&state.pool)
        .await?;
    if existing == 0 {
        if let Err(e) = settle_rank_of(&state, day).await {
            tracing::warn!("幻影榜单补结算 {} 失败: {}", day, e.message);
        }
    }

    let total: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM phantom_rank WHERE game_day = $1")
        .bind(day)
        .fetch_one(&state.pool)
        .await?;
    let offset = (page - 1) * size;
    let rows = sqlx::query(
        "SELECT rank_no::bigint AS rank_no, player_id, attacks::bigint AS attacks, \
         damage::bigint AS damage, battles::bigint AS battles \
         FROM phantom_rank WHERE game_day = $1 ORDER BY rank_no LIMIT $2 OFFSET $3",
    )
    .bind(day)
    .bind(size)
    .bind(offset)
    .fetch_all(&state.pool)
    .await?;

    let ids: Vec<i64> = rows.iter().map(|r| r.get::<i64, _>("player_id")).collect();
    let names = usernames(&state, &ids).await?;
    let list: Vec<Value> = rows
        .iter()
        .map(|r| {
            let pid: i64 = r.get("player_id");
            json!({
                "rank": r.get::<i64, _>("rank_no"),
                "playerId": pid,
                "username": names.get(&pid).cloned().unwrap_or_else(|| format!("玩家{pid}")),
                "attacks": r.get::<i64, _>("attacks"),
                "damage": r.get::<i64, _>("damage"),
                "battles": r.get::<i64, _>("battles"),
                "me": pid == player.id,
            })
        })
        .collect();

    let me_row: Option<PgRow> = sqlx::query(
        "SELECT rank_no::bigint AS rank_no, attacks::bigint AS attacks, \
         damage::bigint AS damage, battles::bigint AS battles \
         FROM phantom_rank WHERE game_day = $1 AND player_id = $2",
    )
    .bind(day)
    .bind(player.id)
    .fetch_optional(&state.pool)
    .await?;
    let me = me_row
        .map(|r| {
            json!({
                "rank": r.get::<i64, _>("rank_no"),
                "attacks": r.get::<i64, _>("attacks"),
                "damage": r.get::<i64, _>("damage"),
                "battles": r.get::<i64, _>("battles"),
            })
        })
        .unwrap_or(Value::Null);

    Ok(error::ok(json!({
        "gameDay": day.to_string(),
        "page": page,
        "size": size,
        "total": total,
        "list": list,
        "me": me,
    })))
}

// ------------------------------------------------------------------ 榜单

#[derive(Debug, Clone, Copy)]
struct RankAgg {
    player_id: i64,
    attacks: i64,
    damage: i64,
    battles: i64,
    rank: i64,
}

/// Java 排序：attacks 降序 → damage 降序 → playerId 升序；attacks+damage 相同则同名次。
fn sort_rank(v: &mut [RankAgg]) {
    v.sort_by(|a, b| {
        b.attacks
            .cmp(&a.attacks)
            .then(b.damage.cmp(&a.damage))
            .then(a.player_id.cmp(&b.player_id))
    });
    let mut rank = 0i64;
    let mut prev: Option<(i64, i64)> = None;
    for (i, a) in v.iter_mut().enumerate() {
        let key = (a.attacks, a.damage);
        if prev != Some(key) {
            rank = i as i64 + 1;
            prev = Some(key);
        }
        a.rank = rank;
    }
}

async fn live_rank(
    state: &Ctx,
    player_id: i64,
    day: NaiveDate,
    page: i64,
    size: i64,
) -> Result<Json<Value>, ApiError> {
    let rows = sqlx::query(
        "SELECT player_id, COUNT(*)::bigint AS battles, COALESCE(SUM(attacks),0)::bigint AS attacks, \
         COALESCE(SUM(damage),0)::bigint AS damage \
         FROM phantom_battle WHERE game_day = $1 AND result IN ('SUCCESS','FAIL') GROUP BY player_id",
    )
    .bind(day)
    .fetch_all(&state.pool)
    .await?;
    let mut agg: Vec<RankAgg> = rows
        .iter()
        .map(|r| RankAgg {
            player_id: r.get("player_id"),
            attacks: r.get("attacks"),
            damage: r.get("damage"),
            battles: r.get("battles"),
            rank: 0,
        })
        .collect();
    sort_rank(&mut agg);
    let total = agg.len() as i64;

    let start = ((page - 1) * size).max(0) as usize;
    let page_rows: Vec<RankAgg> = agg.iter().skip(start).take(size as usize).copied().collect();
    let ids: Vec<i64> = page_rows.iter().map(|a| a.player_id).collect();
    let names = usernames(state, &ids).await?;
    let list: Vec<Value> = page_rows
        .iter()
        .map(|a| {
            json!({
                "rank": a.rank,
                "playerId": a.player_id,
                "username": names.get(&a.player_id).cloned().unwrap_or_else(|| format!("玩家{}", a.player_id)),
                "attacks": a.attacks,
                "damage": a.damage,
                "battles": a.battles,
                "me": a.player_id == player_id,
            })
        })
        .collect();
    let me = agg
        .iter()
        .find(|a| a.player_id == player_id)
        .map(|a| {
            json!({
                "rank": a.rank,
                "attacks": a.attacks,
                "damage": a.damage,
                "battles": a.battles,
            })
        })
        .unwrap_or(Value::Null);

    Ok(error::ok(json!({
        "gameDay": day.to_string(),
        "page": page,
        "size": size,
        "total": total,
        "list": list,
        "me": me,
        "live": true,
    })))
}

async fn usernames(state: &Ctx, ids: &[i64]) -> Result<HashMap<i64, String>, ApiError> {
    let mut out: HashMap<i64, String> = HashMap::new();
    if ids.is_empty() {
        return Ok(out);
    }
    let rows = sqlx::query("SELECT id::bigint AS id, username FROM player WHERE id = ANY($1)")
        .bind(ids.to_vec())
        .fetch_all(&state.pool)
        .await?;
    for r in rows.iter() {
        out.insert(r.get::<i64, _>("id"), r.get::<String, _>("username"));
    }
    Ok(out)
}

/// 结算结算某日的榜单（Java `settleRankOf`）：重算名次、写快照、首次写入时发奖。
pub async fn settle_rank_of(state: &Ctx, day: NaiveDate) -> Result<Value, ApiError> {
    let c = phantom_cfg();
    let rows = sqlx::query(
        "SELECT player_id, attacks::bigint AS attacks, damage::bigint AS damage \
         FROM phantom_battle WHERE game_day = $1 AND result IN ('SUCCESS','FAIL')",
    )
    .bind(day)
    .fetch_all(&state.pool)
    .await?;

    let mut map: HashMap<i64, RankAgg> = HashMap::new();
    for r in rows.iter() {
        let pid: i64 = r.get("player_id");
        let e = map.entry(pid).or_insert(RankAgg {
            player_id: pid,
            attacks: 0,
            damage: 0,
            battles: 0,
            rank: 0,
        });
        e.attacks += r.get::<i64, _>("attacks");
        e.damage += r.get::<i64, _>("damage");
        e.battles += 1;
    }
    let mut agg: Vec<RankAgg> = map.into_values().collect();
    sort_rank(&mut agg);
    let players = agg.len() as i64;

    let mut rng = rand::rngs::StdRng::from_entropy();
    let mut granted = 0i64;
    for a in &agg {
        let rules = rewards_for(a.rank, &c.rank_rewards);
        let reward_json = if rules.is_null() { json!([]) } else { rules };
        sqlx::query(
            "INSERT INTO phantom_rank(game_day, player_id, rank_no, attacks, damage, battles, reward_items) \
             VALUES($1, $2, $3, $4, $5, $6, $7::jsonb) \
             ON CONFLICT (game_day, player_id) DO UPDATE SET rank_no = EXCLUDED.rank_no, \
             attacks = EXCLUDED.attacks, damage = EXCLUDED.damage, battles = EXCLUDED.battles, \
             reward_items = EXCLUDED.reward_items, settled_at = now()",
        )
        .bind(day)
        .bind(a.player_id)
        .bind(a.rank as i32)
        .bind(a.attacks as i32)
        .bind(a.damage)
        .bind(a.battles as i32)
        .bind(reward_json.to_string())
        .execute(&state.pool)
        .await?;

        let claimed = sqlx::query(
            "UPDATE phantom_rank SET reward_granted = TRUE \
             WHERE game_day = $1 AND player_id = $2 AND reward_granted = FALSE",
        )
        .bind(day)
        .bind(a.player_id)
        .execute(&state.pool)
        .await?;
        if claimed.rows_affected() == 0 {
            continue;
        }
        grant_rewards(state, a.player_id, &reward_json, &mut rng).await?;
        granted += 1;
    }

    Ok(json!({
        "gameDay": day.to_string(),
        "players": players,
        "granted": granted,
    }))
}

/// 每日 10:00 后的定榜（Java `settleRank`：结算“日历上的昨天”）。
pub async fn settle_rank_due(state: &Ctx) -> Result<Value, ApiError> {
    let yesterday = zone_today().pred_opt().unwrap_or_else(zone_today);
    settle_rank_of(state, yesterday).await
}

fn rewards_for(rank: i64, rules: &Value) -> Value {
    for t in rules.as_array().cloned().unwrap_or_default() {
        let min_rank = t["minRank"].as_i64().unwrap_or(0);
        let max_rank = t["maxRank"].as_i64().unwrap_or(0);
        if rank >= min_rank && (max_rank <= 0 || rank <= max_rank) {
            return t["rewards"].clone();
        }
    }
    Value::Null
}

// ------------------------------------------------------------------ 还兵 / 发奖

/// 到点还兵 + 参与奖（Java `settleReturns`），幂等：先抢占 `participation_granted`。
pub async fn settle_returns(state: &Ctx, limit: i64) -> Result<usize, ApiError> {
    // 残局回收：兼容 Java 实时战斗遗留的 PENDING 行（战报已 FINISHED 但没跑 finishHook）。
    let _ = sqlx::query(
        "UPDATE phantom_battle b SET result = CASE WHEN r.payload->>'winner' = 'ATTACKER' \
         THEN 'SUCCESS' ELSE 'FAIL' END, battle_end_at = now(), return_at = now() \
         FROM battle_report r WHERE b.report_id = r.id AND b.result = 'PENDING' \
         AND b.participation_granted = FALSE AND r.payload->'live'->>'status' = 'FINISHED' \
         AND COALESCE(r.payload->>'phantom','false') <> 'true'",
    )
    .execute(&state.pool)
    .await;

    // 旧数据/无快照的 PENDING 场：标 VOID 走返程还兵但不计分（对齐 Java `recoverUnresumable`）。
    let _ = sqlx::query(
        "UPDATE phantom_battle SET result = 'VOID', battle_end_at = now(), return_at = now(), \
         participation_granted = FALSE WHERE result = 'PENDING' AND snapshot_json IS NULL",
    )
    .execute(&state.pool)
    .await;

    let rows = sqlx::query(
        "SELECT id, player_id, city_id, total_units::bigint AS total_units, report_id \
         FROM phantom_battle WHERE result IN ('SUCCESS','FAIL','VOID') AND return_at <= now() \
         AND participation_granted = FALSE ORDER BY return_at LIMIT $1",
    )
    .bind(limit)
    .fetch_all(&state.pool)
    .await?;

    let mut done = 0usize;
    for r in rows.iter() {
        let id: i64 = r.get("id");
        let player_id: i64 = r.get("player_id");
        let city_id: i64 = r.get("city_id");
        let report_id: Option<i64> = r.get("report_id");

        let claimed = sqlx::query(
            "UPDATE phantom_battle SET participation_granted = TRUE \
             WHERE id = $1 AND participation_granted = FALSE",
        )
        .bind(id)
        .execute(&state.pool)
        .await?;
        if claimed.rows_affected() == 0 {
            continue;
        }
        if let Err(e) = restore_units(state, city_id, report_id).await {
            tracing::warn!("幻影还兵失败 battle={id}: {}", e.message);
        }
        if let Err(e) = grant_participation(state, player_id).await {
            tracing::warn!("幻影参与奖发放失败 battle={id}: {}", e.message);
        }
        done += 1;
    }
    Ok(done)
}

/// 把出征部队原样还回城市（零战损）。
async fn restore_units(state: &Ctx, city_id: i64, report_id: Option<i64>) -> Result<(), ApiError> {
    let Some(rid) = report_id else { return Ok(()) };
    let text: Option<String> =
        sqlx::query_scalar("SELECT payload::text FROM battle_report WHERE id = $1")
            .bind(rid)
            .fetch_optional(&state.pool)
            .await?;
    let v: Value = text
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(Value::Null);

    // 对齐 Java `restoreUnits`：优先战报 attacker 快照；否则读实时快照 live.state.units，逐单位按 side 过滤
    let (arr, from_live) = match v.pointer("/attacker").cloned().filter(|x| x.is_array()) {
        Some(a) => (a, false),
        None => match v
            .pointer("/live/state/units")
            .cloned()
            .filter(|x| x.is_array())
        {
            Some(a) => (a, true),
            None => (Value::Array(Vec::new()), false),
        },
    };

    for u in arr.as_array().cloned().unwrap_or_default() {
        // Java: `if (fromLive && !"进攻方".equals(u.path("side").asText())) continue;`
        if from_live && u["side"].as_str().map(|s| s != "进攻方").unwrap_or(false) {
            continue;
        }
        let mut ty = u["type"].as_i64().unwrap_or(0);
        if ty <= 0 {
            ty = u["troopType"].as_i64().unwrap_or(0);
        }
        let mut count = u["count"].as_i64().unwrap_or(0);
        if from_live {
            let start = u["startCount"].as_i64().unwrap_or(0);
            if start > 0 {
                count = start;
            }
        }
        if ty <= 0 || count <= 0 {
            continue;
        }
        sqlx::query(
            "INSERT INTO city_unit(city_id, unit_type, unit_count) VALUES($1, $2, $3) \
             ON CONFLICT (city_id, unit_type) DO UPDATE SET unit_count = city_unit.unit_count + EXCLUDED.unit_count",
        )
        .bind(city_id)
        .bind(ty as i16)
        .bind(count.min(i32::MAX as i64) as i32)
        .execute(&state.pool)
        .await?;
    }
    Ok(())
}

async fn grant_participation(state: &Ctx, player_id: i64) -> Result<(), ApiError> {
    let c = phantom_cfg();
    let mut rng = rand::rngs::StdRng::from_entropy();
    grant_rewards(state, player_id, &c.participation_rewards, &mut rng).await
}

async fn grant_rewards(
    state: &Ctx,
    player_id: i64,
    rules: &Value,
    rng: &mut impl Rng,
) -> Result<(), ApiError> {
    for rule in rules.as_array().cloned().unwrap_or_default() {
        if let Some((item_type, count)) = resolve_reward(&rule, &mut *rng) {
            sqlx::query(
                "INSERT INTO player_item(player_id, item_type, count) VALUES($1, $2, $3) \
                 ON CONFLICT (player_id, item_type) DO UPDATE SET count = player_item.count + EXCLUDED.count",
            )
            .bind(player_id)
            .bind(item_type as i16)
            .bind(count.min(i32::MAX as i64) as i32)
            .execute(&state.pool)
            .await?;
        }
    }
    Ok(())
}

/// Java `count = itemType>0 && count>0 ? count : (min>0 ? min+rand(max(1,max-min+1)) : 0)`。
fn resolve_reward(rule: &Value, rng: &mut impl Rng) -> Option<(i64, i64)> {
    let item_type = rule["itemType"].as_i64().unwrap_or(0);
    let count = rule["count"].as_i64().unwrap_or(0);
    let min = rule["min"].as_i64().unwrap_or(0);
    let max = rule["max"].as_i64().unwrap_or(0);
    let count = if item_type > 0 && count > 0 {
        count
    } else if min > 0 {
        min + rng.gen_range(0..(max - min + 1).max(1))
    } else {
        0
    };
    if count > 0 && item_type > 0 {
        Some((item_type, count))
    } else {
        None
    }
}

// ------------------------------------------------------------------ 军官经验（对齐 officer.rs::award_exp / Java officerService.awardExp）

const OFFICER_MAX_LEVEL: i64 = 30;
/// 技能总数（officer.rs `SKILLS` 12 个）。
const SKILL_TOTAL: i64 = 12;
const ITEM_JIANGXING: i16 = 1; // 将星令
const ITEM_BINGSHU: i16 = 2; // 兵书残卷
const ITEM_POGE: i16 = 3; // 破格令

/// 发经验 + 升级链（07 §5.1）：EXP(L)=100×L，溢出带入下一级；每级三维 +1（不超上限）；
/// 升级固定奖励 + 随机领悟技能。与 Java 一致：领悟判定基于升级前技能快照，且升级奖励无幂等日志。
pub(crate) async fn award_officer_exp(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    player_id: i64,
    city_id: i64,
    officer_id: i64,
    exp: i64,
) -> Result<(), ApiError> {
    if exp <= 0 {
        return Ok(());
    }
    let row = sqlx::query(
        "SELECT level::bigint AS level, exp::bigint AS exp, logi::bigint AS logi, mil::bigint AS mil, \
         scholar::bigint AS scholar, logi_cap::bigint AS logi_cap, mil_cap::bigint AS mil_cap, \
         scholar_cap::bigint AS scholar_cap, skills::text AS skills \
         FROM officer WHERE id = $1",
    )
    .bind(officer_id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(r) = row else { return Ok(()) };
    let mut level: i64 = r.get("level");
    if level >= OFFICER_MAX_LEVEL {
        return Ok(());
    }
    let mut total: i64 = r.get::<Option<i64>, _>("exp").unwrap_or(0) + exp;
    let mut logi: i64 = r.get::<Option<i64>, _>("logi").unwrap_or(0);
    let mut mil: i64 = r.get::<Option<i64>, _>("mil").unwrap_or(0);
    let mut scholar: i64 = r.get::<Option<i64>, _>("scholar").unwrap_or(0);
    let logi_cap: i64 = r.get::<Option<i64>, _>("logi_cap").unwrap_or(i64::MAX);
    let mil_cap: i64 = r.get::<Option<i64>, _>("mil_cap").unwrap_or(i64::MAX);
    let scholar_cap: i64 = r.get::<Option<i64>, _>("scholar_cap").unwrap_or(i64::MAX);
    let initial_skills = parse_skills(r.get::<Option<String>, _>("skills"));
    let mut rng = rand::rngs::StdRng::from_entropy();

    while level < OFFICER_MAX_LEVEL && total >= 100 * level {
        total -= 100 * level;
        level += 1;
        // 每升 1 级：三维当前值各 +1，不超过各自上限（含破格令额外上限）
        logi = (logi + 1).min(logi_cap);
        mil = (mil + 1).min(mil_cap);
        scholar = (scholar + 1).min(scholar_cap);
        // 固定升级奖励：黄金 100×新等级 + 兵书残卷×1
        sqlx::query("UPDATE city SET gold = gold + $2 WHERE id = $1")
            .bind(city_id)
            .bind(100 * level)
            .execute(&mut **tx)
            .await?;
        grant_item_tx(tx, player_id, ITEM_BINGSHU, 1).await?;
        if level == 5 || level == 15 || level == 25 {
            grant_item_tx(tx, player_id, ITEM_POGE, 1).await?;
        }
        if level == 10 || level == 20 {
            grant_item_tx(tx, player_id, ITEM_POGE, 1).await?;
            grant_item_tx(tx, player_id, ITEM_JIANGXING, 1).await?;
        }
        if level == OFFICER_MAX_LEVEL {
            grant_item_tx(tx, player_id, ITEM_POGE, 2).await?;
            grant_item_tx(tx, player_id, ITEM_JIANGXING, 1).await?;
            sqlx::query("UPDATE city SET gold = gold + 5000 WHERE id = $1")
                .bind(city_id)
                .execute(&mut **tx)
                .await?;
        }
        if let Some(next) = roll_skill(&initial_skills, level, &mut rng) {
            let arr: Vec<Value> = next
                .iter()
                .map(|(id, lv)| json!({ "id": id, "level": lv }))
                .collect();
            sqlx::query("UPDATE officer SET skills = $2::jsonb WHERE id = $1")
                .bind(officer_id)
                .bind(Value::Array(arr).to_string())
                .execute(&mut **tx)
                .await?;
        }
    }

    sqlx::query(
        "UPDATE officer SET level = $2, exp = $3, logi = $4, mil = $5, scholar = $6 WHERE id = $1",
    )
    .bind(officer_id)
    .bind(level as i32)
    .bind(total as i32)
    .bind(logi as i32)
    .bind(mil as i32)
    .bind(scholar as i32)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn grant_item_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    player_id: i64,
    item_type: i16,
    count: i32,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO player_item(player_id, item_type, count) VALUES($1, $2, $3) \
         ON CONFLICT (player_id, item_type) DO UPDATE SET count = player_item.count + EXCLUDED.count",
    )
    .bind(player_id)
    .bind(item_type)
    .bind(count)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// 升级随机领悟（07 §5.1 概率表）：技能 <3 时判定，概率随等级升高、随技能数降低。
fn roll_skill(initial: &[Skill], new_level: i64, rng: &mut impl Rng) -> Option<Vec<(i64, i64)>> {
    if initial.len() >= 3 {
        return None;
    }
    let base: f64 = if new_level <= 5 {
        match initial.len() {
            0 => 3.0,
            1 => 1.5,
            _ => 0.5,
        }
    } else if new_level <= 10 {
        match initial.len() {
            0 => 6.0,
            1 => 3.0,
            _ => 1.0,
        }
    } else if new_level <= 20 {
        match initial.len() {
            0 => 10.0,
            1 => 5.0,
            _ => 2.0,
        }
    } else {
        match initial.len() {
            0 => 15.0,
            1 => 8.0,
            _ => 3.0,
        }
    };
    if rng.gen::<f64>() * 100.0 >= base {
        return None;
    }
    let owned: HashSet<i64> = initial.iter().map(|s| s.id as i64).collect();
    let unlearned: Vec<i64> = (1..=SKILL_TOTAL)
        .filter(|id| !owned.contains(id))
        .collect();
    if unlearned.is_empty() {
        return None;
    }
    let mut next: Vec<(i64, i64)> = initial
        .iter()
        .map(|s| (s.id as i64, s.level as i64))
        .collect();
    next.push((unlearned[rng.gen_range(0..unlearned.len())], 1));
    Some(next)
}

// ------------------------------------------------------------------ 幻影阵容 / 战斗统计

/// 四肢总兵力：`max(1, total*limbRatioPercent/100)`，`limbMaxTotal>0` 时再封顶。
fn limb_total(total: i64, c: &PhantomCfg) -> i64 {
    let raw = (total * c.limb_ratio_percent / 100).max(1);
    if c.limb_max_total > 0 {
        raw.min(c.limb_max_total)
    } else {
        raw
    }
}

/// Java `buildLimbs`：属性=出战兵种（去重）均值；兵力从 `limbTotal` 里随机切；兵种从 land/air/sea 池随机。
fn build_limbs(cfg: &Config, atk: &[(i64, i64)], limb_sum: i64, count: usize) -> Vec<Unit> {
    let mut ids: Vec<i64> = atk.iter().map(|(t, _)| *t).collect();
    ids.sort_unstable();
    ids.dedup();

    let mut sum = [0f64; 9];
    for id in &ids {
        if let Some(d) = cfg.troops.iter().find(|t| t["id"].as_i64() == Some(*id)) {
            sum[0] += d["atk"].as_f64().unwrap_or(0.0);
            sum[1] += d["armor"].as_f64().unwrap_or(0.0);
            sum[2] += d["speed"].as_f64().unwrap_or(0.0);
            sum[3] += d["hp"].as_f64().unwrap_or(0.0);
            sum[4] += d["range"].as_f64().unwrap_or(0.0);
            sum[5] += d["vsGround"].as_f64().unwrap_or(0.0);
            sum[6] += d["vsAir"].as_f64().unwrap_or(0.0);
            sum[7] += d["vsSea"].as_f64().unwrap_or(0.0);
            sum[8] += d["vsFort"].as_f64().unwrap_or(0.0);
        }
    }
    let denom = ids.len().max(1) as f64;
    let avg: [f64; 9] = sum.map(|x| x / denom);

    let mut rng = rand::rngs::StdRng::from_entropy();
    let pool_of = |cat: &str| -> Vec<i64> {
        cfg.troops
            .iter()
            .filter(|d| {
                d["id"].as_i64() != Some(3)
                    && !d["retired"].as_bool().unwrap_or(false)
                    && d["category"].as_str() == Some(cat)
            })
            .filter_map(|d| d["id"].as_i64())
            .collect()
    };
    let land = pool_of("land");
    let air = pool_of("air");
    let sea = pool_of("sea");
    let fallback: Vec<i64> = vec![1];

    let n = count.max(1);
    let mut counts = vec![1i64; n];
    let mut remain = limb_sum - n as i64;
    for slot in counts.iter_mut() {
        if remain <= 0 {
            break;
        }
        let give = if remain <= 1 {
            remain
        } else {
            (rng.gen::<f64>() * (remain + 1) as f64) as i64
        };
        *slot += give;
        remain -= give;
    }

    let mut out = Vec::with_capacity(n);
    for (i, cnt) in counts.iter().enumerate() {
        let pool = match rng.gen_range(0..3usize) {
            0 => &land,
            1 => &air,
            _ => &sea,
        };
        let pool = if pool.is_empty() {
            if land.is_empty() {
                &fallback
            } else {
                &land
            }
        } else {
            pool
        };
        let ty = pool[rng.gen_range(0..pool.len())];
        let cat = cfg
            .troops
            .iter()
            .find(|d| d["id"].as_i64() == Some(ty))
            .and_then(|d| d["category"].as_str())
            .unwrap_or("land");
        let cat_label = match cat {
            "air" => "空军",
            "sea" => "海军",
            _ => "陆军",
        };
        // 兵力被切完的残臂：Java 会带 0/负数兵力入列，引擎同样视作无战力，这里直接跳过。
        if *cnt <= 0 {
            continue;
        }
        out.push(Unit {
            troop_type: ty as i32,
            count: *cnt,
            label: Some(format!("{}【{}】", LIMB_LABELS[i % 4], cat_label)),
            atk_override: Some(avg[0]),
            armor_override: Some(avg[1]),
            speed_override: Some(avg[2]),
            hp_override: Some(avg[3]),
            range_override: Some(avg[4]),
            vs_ground_override: Some(avg[5]),
            vs_air_override: Some(avg[6]),
            vs_sea_override: Some(avg[7]),
            vs_fort_override: Some(avg[8]),
        });
    }
    out
}

/// Java `allowedSkills`：1..=12，跳过黑名单；5 需空军、6 需陆军、7 需海军。
fn allowed_skills(cfg: &Config, limbs: &[Unit], c: &PhantomCfg) -> Vec<i32> {
    let mut cats: HashSet<String> = HashSet::new();
    for u in limbs {
        if let Some(d) = cfg
            .troops
            .iter()
            .find(|t| t["id"].as_i64() == Some(u.troop_type as i64))
        {
            if let Some(cat) = d["category"].as_str() {
                cats.insert(cat.to_string());
            }
        }
    }
    let mut out = Vec::new();
    for id in 1..=12i32 {
        if c.skill_blacklist.contains(&id) {
            continue;
        }
        let ok = match id {
            5 => cats.contains("air"),
            6 => cats.contains("land"),
            7 => cats.contains("sea"),
            _ => true,
        };
        if ok {
            out.push(id);
        }
    }
    out
}

/// 参战军官的引擎侧投影（Java `officerSnapshot` 的 mil/scholar/logi/skills + 展示名）。
#[derive(Debug, Clone)]
struct OfficerInfo {
    name: String,
    mil: i32,
    scholar: i32,
    logi: i32,
    skills: Vec<Skill>,
}

/// 带队军官（Java `officerMapper.findByCityAndStatus(cityId, 2)` + `findById`）：
/// 必须在参谋部在编（status=2）且不是市长，否则「军官不空闲，无法带队」。
async fn fetch_officer(
    state: &Ctx,
    city_id: i64,
    officer_id: Option<i64>,
) -> Result<Option<OfficerInfo>, ApiError> {
    let Some(oid) = officer_id else {
        return Ok(None);
    };
    let rows = sqlx::query(
        "SELECT id, name, nickname, logi::bigint AS logi, mil::bigint AS mil, \
         scholar::bigint AS scholar, skills::text AS skills, is_mayor \
         FROM officer WHERE city_id = $1 AND status = $2",
    )
    .bind(city_id)
    .bind(2i16)
    .fetch_all(&state.pool)
    .await?;
    let Some(r) = rows
        .iter()
        .find(|r| r.get::<i64, _>("id") == oid && !r.get::<bool, _>("is_mayor"))
    else {
        return Err(ApiError::new(
            error::PARAM_ERROR,
            "参数错误: 军官不空闲，无法带队",
        ));
    };
    Ok(Some(OfficerInfo {
        name: officer_display_name(r),
        mil: r.get::<i64, _>("mil") as i32,
        scholar: r.get::<i64, _>("scholar") as i32,
        logi: r.get::<i64, _>("logi") as i32,
        skills: parse_skills(r.get::<Option<String>, _>("skills")),
    }))
}

fn parse_skills(s: Option<String>) -> Vec<Skill> {
    let v: Value = s
        .and_then(|x| serde_json::from_str(&x).ok())
        .unwrap_or_else(|| json!([]));
    v.as_array()
        .map(|arr| {
            arr.iter()
                .map(|n| Skill {
                    id: n["id"].as_i64().unwrap_or(0) as i32,
                    level: n["level"].as_i64().unwrap_or(1) as i32,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn officer_display_name(r: &PgRow) -> String {
    let nick: Option<String> = r.get("nickname");
    match nick.filter(|s| !s.trim().is_empty()) {
        Some(n) => n,
        None => r.get::<String, _>("name"),
    }
}

/// 统计命中躯体（`防守方·幻影躯体`）的攻击次数与真实伤害（Java `finishHook` 口径）。
fn tally(report: &BattleReport) -> (i64, i64) {
    let mut attacks = 0i64;
    let mut damage = 0i64;
    let prefix = format!("防守方·{BODY_LABEL}");
    for round in &report.rounds {
        for a in &round.actions {
            if !a.action.starts_with("攻击") {
                continue;
            }
            let Some(t) = a.target.as_deref() else { continue };
            if !t.starts_with(&prefix) {
                continue;
            }
            if let Some(calc) = a.calc.as_ref() {
                let real = calc.real.unwrap_or(0);
                if real > 0 {
                    attacks += 1;
                    damage += real;
                }
            }
        }
    }
    (attacks, damage)
}

// ------------------------------------------------------------------ 杂项

fn game_day_at(at: DateTime<Utc>, reset_hour: i64) -> NaiveDate {
    let local = at + Duration::seconds(TZ_OFFSET_SECS);
    let d = local.date_naive();
    if (local.hour() as i64) < reset_hour {
        d.pred_opt().unwrap_or(d)
    } else {
        d
    }
}

fn zone_today() -> NaiveDate {
    (Utc::now() + Duration::seconds(TZ_OFFSET_SECS)).date_naive()
}

fn return_back_sec(c: &PhantomCfg, rng: &mut impl Rng) -> i64 {
    let span = (c.return_max_sec - c.return_min_sec + 1).max(1);
    c.return_min_sec + rng.gen_range(0..span)
}

async fn daily_race_id(state: &Ctx, day: NaiveDate) -> Result<i64, ApiError> {
    if let Some(v) = sqlx::query_scalar::<_, i64>(
        "SELECT race_id::bigint FROM phantom_daily_race WHERE game_day = $1",
    )
    .bind(day)
    .fetch_optional(&state.pool)
    .await?
    {
        return Ok(v);
    }
    let mut rng = rand::rngs::StdRng::from_entropy();
    let picked: i64 = rng.gen_range(1..4);
    sqlx::query(
        "INSERT INTO phantom_daily_race(game_day, race_id) VALUES($1, $2) ON CONFLICT (game_day) DO NOTHING",
    )
    .bind(day)
    .bind(picked as i32)
    .execute(&state.pool)
    .await?;
    let v: Option<i64> = sqlx::query_scalar(
        "SELECT race_id::bigint FROM phantom_daily_race WHERE game_day = $1",
    )
    .bind(day)
    .fetch_optional(&state.pool)
    .await?;
    Ok(v.unwrap_or(picked))
}

/// 单支兵力上限（Java `ArmyCapacityService.unitCap`，与 expedition.rs 同公式）。
async fn unit_cap(state: &Ctx, city: &db::CityRow, hq_level: i64) -> Result<i64, ApiError> {
    if hq_level < 1 {
        return Ok(0);
    }
    let idx = (hq_level.min(10) as usize) - 1;
    let tech = calc::effective_level(state, city, TECH_MARCH)
        .await
        .clamp(0, 10);
    let race_mult = match db::player_race(&state.pool, city.player_id).await? {
        Some(rid) => state
            .cfg
            .race(rid)
            .and_then(|r| r["marchUnitCapMult"].as_f64())
            .unwrap_or(1.0),
        None => 1.0,
    };
    let cap = (HQ_UNIT_CAP[idx] as f64 * (1.0 + 0.10 * tech as f64) * race_mult).round() as i64;
    Ok(cap.max(1))
}

/// 行军后即时刷新战力快照（Java 侧由 15 分钟定时任务全量重算）。
async fn refresh_power_snapshot(state: &Ctx, player_id: i64) -> Result<(), ApiError> {
    let v = crate::power::live(state, player_id)
        .await
        .map_err(|e| ApiError::internal(e))?;
    let num = |k: &str| v.get(k).and_then(Value::as_i64).unwrap_or(0);
    sqlx::query(
        "INSERT INTO player_power_snapshot(player_id, power, power_army, power_tech, power_defense, \
         power_officer, power_formation, computed_at) VALUES($1, $2, $3, $4, $5, $6, $7, now()) \
         ON CONFLICT (player_id) DO UPDATE SET power = EXCLUDED.power, \
         power_army = EXCLUDED.power_army, power_tech = EXCLUDED.power_tech, \
         power_defense = EXCLUDED.power_defense, power_officer = EXCLUDED.power_officer, \
         power_formation = EXCLUDED.power_formation, computed_at = now()",
    )
    .bind(player_id)
    .bind(num("power"))
    .bind(num("army"))
    .bind(num("tech"))
    .bind(num("defense"))
    .bind(num("officer"))
    .bind(num("formation"))
    .execute(&state.pool)
    .await?;
    Ok(())
}
