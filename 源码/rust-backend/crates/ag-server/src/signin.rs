//! 每日签到（`config/signin.json`）：对齐 Java `SignInService` / `SignInMapper`（V27 + V29）。
//!
//! 口径：
//! - 累计天数只增不减、断签不清零；按配置时区（Asia/Shanghai，UTC+8 无夏令时）取自然日；
//! - 28 天一轮，第 29 天进入下一轮并清空里程碑领取标记；里程碑每轮各领一次；
//! - 奖励规则三态：固定 `count` / `min~max` 闭区间等概率 / `itemPool`+`picks` 池内可重复随机；
//! - 同一个自然日只发一次（`SELECT ... FOR UPDATE` + `last_sign_date` 判重）。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use rand::Rng;
use serde_json::{json, Map, Value};
use sqlx::Row;

use crate::auth::Player;
use crate::error::{self, ApiError};

pub fn routes() -> Router<Arc<crate::AppState>> {
    Router::new().route("/api/signin", get(status).post(sign_in))
}

// ---------------------------------------------------------------------------
// 配置：config.rs 未加载 signin.json，这里按与 main.rs 相同的目录规则自读并缓存。
// ---------------------------------------------------------------------------

fn config() -> &'static Value {
    static CFG: OnceLock<Value> = OnceLock::new();
    CFG.get_or_init(|| {
        let dir = std::env::var("AG_CONFIG_DIR").unwrap_or_else(|_| {
            let base = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
            base.join("../../../backend/config/src/main/resources/config")
                .to_string_lossy()
                .to_string()
        });
        std::fs::read_to_string(std::path::PathBuf::from(dir).join("signin.json"))
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .unwrap_or_else(|| {
                json!({
                    "cycleDays": 28,
                    "timezone": "Asia/Shanghai",
                    "registrationRewards": [],
                    "dailyRewards": [],
                    "milestones": []
                })
            })
    })
}

fn cycle_days_max() -> i64 {
    config()["cycleDays"].as_i64().unwrap_or(28)
}

/// 配置时区固定为 Asia/Shanghai（UTC+8，无夏令时）。
fn today() -> chrono::NaiveDate {
    let tz = chrono::FixedOffset::east_opt(8 * 3600).expect("UTC+8 固定时区");
    chrono::Utc::now().with_timezone(&tz).date_naive()
}

// ---------------------------------------------------------------------------
// 签到记录行
// ---------------------------------------------------------------------------

struct SignRow {
    cycle: i64,
    total_days: i32,
    cycle_days: i32,
    last_sign_date: Option<chrono::NaiveDate>,
    claimed: String,
}

const ROW_SQL: &str = "SELECT cycle, total_days, cycle_days, last_sign_date, claimed_milestones \
                       FROM player_sign_in WHERE player_id = $1";
const ROW_SQL_LOCK: &str = "SELECT cycle, total_days, cycle_days, last_sign_date, claimed_milestones \
                            FROM player_sign_in WHERE player_id = $1 FOR UPDATE";

fn from_row(r: &sqlx::postgres::PgRow) -> SignRow {
    SignRow {
        cycle: r.get::<i64, _>("cycle"),
        total_days: r.get::<i32, _>("total_days"),
        cycle_days: r.get::<i32, _>("cycle_days"),
        last_sign_date: r.get::<Option<chrono::NaiveDate>, _>("last_sign_date"),
        claimed: r.get::<String, _>("claimed_milestones"),
    }
}

// ---------------------------------------------------------------------------
// 奖励解析
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct Grant {
    item_type: i64,
    count: i64,
    label: String,
}

fn item_name(cfg: &crate::config::Config, id: i64) -> String {
    cfg.items
        .iter()
        .find(|i| i["id"].as_i64() == Some(id))
        .and_then(|i| i["name"].as_str())
        .unwrap_or("道具")
        .to_string()
}

fn item_icon(cfg: &crate::config::Config, id: i64) -> String {
    cfg.items
        .iter()
        .find(|i| i["id"].as_i64() == Some(id))
        .and_then(|i| i["icon"].as_str())
        .unwrap_or("")
        .to_string()
}

/// 对齐 `SignInService.resolve`：池抽按道具合并且按 type 升序输出。
fn resolve(cfg: &crate::config::Config, defs: &Value) -> Vec<Grant> {
    let mut out = Vec::new();
    let Some(list) = defs.as_array() else {
        return out;
    };
    for def in list {
        let pool = def["itemPool"].as_array().filter(|p| !p.is_empty());
        if let Some(pool) = pool {
            let picks = def["picks"].as_i64().unwrap_or(0).max(0);
            let mut merged: BTreeMap<i64, i64> = BTreeMap::new();
            let mut rng = rand::thread_rng();
            for _ in 0..picks {
                let idx = rng.gen_range(0..pool.len());
                if let Some(t) = pool[idx].as_i64() {
                    *merged.entry(t).or_insert(0) += 1;
                }
            }
            for (t, c) in merged {
                out.push(Grant {
                    item_type: t,
                    count: c,
                    label: format!("{} ×{}", item_name(cfg, t), c),
                });
            }
        } else {
            let min = def["min"].as_i64().unwrap_or(0);
            let max = def["max"].as_i64().unwrap_or(0);
            let item_type = def["itemType"].as_i64().unwrap_or(0);
            let label = def["label"].as_str().unwrap_or("").to_string();
            if max > min {
                let count = rand::thread_rng().gen_range(min..=max);
                out.push(Grant { item_type, count, label });
            } else {
                let count = def["count"].as_i64().unwrap_or(0).max(1);
                out.push(Grant { item_type, count, label });
            }
        }
    }
    out
}

fn grants_json(grants: &[Grant]) -> Value {
    Value::Array(
        grants
            .iter()
            .map(|g| json!({ "itemType": g.item_type, "count": g.count, "label": g.label }))
            .collect(),
    )
}

fn grant_views(cfg: &crate::config::Config, grants: &[Grant]) -> Value {
    Value::Array(
        grants
            .iter()
            .map(|g| {
                json!({
                    "itemType": g.item_type,
                    "count": g.count,
                    "label": g.label,
                    "name": item_name(cfg, g.item_type),
                    "icon": item_icon(cfg, g.item_type),
                })
            })
            .collect(),
    )
}

/// 注册礼包（对齐 Java `SignInService.grantRegistration`）：发 `registrationRewards`，
/// 并写一条 `REGISTER` 日志（cycle_days=0、milestone_day=NULL）。调用方负责事务。
pub async fn grant_registration(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    cfg: &crate::config::Config,
    player_id: i64,
) -> Result<(), ApiError> {
    let grants = resolve(cfg, &config()["registrationRewards"]);
    for g in &grants {
        sqlx::query(
            "INSERT INTO player_item(player_id, item_type, count) VALUES($1, $2, $3) \
             ON CONFLICT (player_id, item_type) DO UPDATE SET count = player_item.count + EXCLUDED.count",
        )
        .bind(player_id)
        .bind(g.item_type as i16)
        .bind(g.count as i32)
        .execute(&mut **tx)
        .await?;
    }
    let text = serde_json::to_string(&grants_json(&grants)).unwrap_or_else(|_| "[]".into());
    sqlx::query(
        "INSERT INTO player_sign_in_log(player_id, sign_date, cycle_days, reward_type, milestone_day, reward_items) \
         VALUES($1, $2, $3, $4, $5, $6::jsonb)",
    )
    .bind(player_id)
    .bind(today())
    .bind(0i32)
    .bind("REGISTER")
    .bind(None::<i32>)
    .bind(&text)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

fn parse_claimed(raw: &str) -> BTreeSet<i64> {    raw.split(',').filter_map(|p| p.trim().parse::<i64>().ok()).collect()
}

fn join_claimed(claimed: &BTreeSet<i64>) -> String {
    claimed.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(",")
}

// ---------------------------------------------------------------------------
// 视图
// ---------------------------------------------------------------------------

fn preview(defs: &Value) -> Value {
    let mut list = Vec::new();
    if let Some(arr) = defs.as_array() {
        for def in arr {
            let has_pool = def["itemPool"].as_array().is_some_and(|p| !p.is_empty());
            let randomized = def["max"].as_i64().unwrap_or(0) > def["min"].as_i64().unwrap_or(0) || has_pool;
            list.push(json!({
                "itemType": def["itemType"].as_i64().unwrap_or(0),
                "label": def["label"].as_str().unwrap_or(""),
                "randomized": randomized,
            }));
        }
    }
    Value::Array(list)
}

fn milestone_views(cycle_days: i64, claimed: &BTreeSet<i64>) -> Value {
    let mut list = Vec::new();
    if let Some(arr) = config()["milestones"].as_array() {
        for m in arr {
            let day = m["day"].as_i64().unwrap_or(0);
            list.push(json!({
                "day": day,
                "claimed": claimed.contains(&day),
                "unlocked": cycle_days >= day,
                "rewards": preview(&m["rewards"]),
            }));
        }
    }
    Value::Array(list)
}

fn view(row: Option<&SignRow>, day: chrono::NaiveDate) -> Map<String, Value> {
    let cycle_days = row.map(|r| r.cycle_days as i64).unwrap_or(0);
    let claimed = parse_claimed(row.map(|r| r.claimed.as_str()).unwrap_or(""));
    let signed_today = row.and_then(|r| r.last_sign_date) == Some(day);
    let mut m = Map::new();
    m.insert("today".into(), json!(day.to_string()));
    m.insert("signedToday".into(), json!(signed_today));
    m.insert("cycle".into(), json!(row.map(|r| r.cycle).unwrap_or(1)));
    m.insert("cycleDays".into(), json!(cycle_days));
    m.insert("cycleDaysMax".into(), json!(cycle_days_max()));
    m.insert("totalDays".into(), json!(row.map(|r| r.total_days as i64).unwrap_or(0)));
    m.insert(
        "lastSignDate".into(),
        match row.and_then(|r| r.last_sign_date) {
            Some(d) => json!(d.to_string()),
            None => Value::Null,
        },
    );
    m.insert("daily".into(), preview(&config()["dailyRewards"]));
    m.insert("registration".into(), preview(&config()["registrationRewards"]));
    m.insert("milestones".into(), milestone_views(cycle_days, &claimed));
    m
}

// ---------------------------------------------------------------------------
// Handler
// ---------------------------------------------------------------------------

/// `GET /api/signin`：今日状态 + 规则预览（不发放任何奖励）。
async fn status(
    State(state): State<Arc<crate::AppState>>,
    player: Player,
) -> Result<Json<Value>, ApiError> {
    let row = sqlx::query(ROW_SQL)
        .bind(player.id)
        .fetch_optional(&state.pool)
        .await?;
    let row = row.as_ref().map(from_row);
    Ok(error::ok(Value::Object(view(row.as_ref(), today()))))
}

/// `POST /api/signin`：签到并领取当日 + 已达成的里程碑奖励（同一自然日只发一次）。
async fn sign_in(
    State(state): State<Arc<crate::AppState>>,
    player: Player,
) -> Result<Json<Value>, ApiError> {
    let day = today();
    let cfg = state.cfg.as_ref();
    let mut tx = state.pool.begin().await?;

    let mut row = sqlx::query(ROW_SQL_LOCK)
        .bind(player.id)
        .fetch_optional(&mut *tx)
        .await?;
    if row.is_none() {
        sqlx::query(
            "INSERT INTO player_sign_in(player_id, cycle, total_days, cycle_days, last_sign_date, claimed_milestones) \
             VALUES($1, 1, 0, 0, NULL, '') ON CONFLICT (player_id) DO NOTHING",
        )
        .bind(player.id)
        .execute(&mut *tx)
        .await?;
        row = sqlx::query(ROW_SQL_LOCK)
            .bind(player.id)
            .fetch_optional(&mut *tx)
            .await?;
    }
    let row = row.ok_or_else(|| ApiError::internal("签到记录初始化失败"))?;
    let cur = from_row(&row);

    if cur.last_sign_date == Some(day) {
        return Err(ApiError::new(
            error::STATE_ERROR,
            "状态冲突: 今日已签到，明天再来",
        ));
    }

    let mut cycle = cur.cycle;
    let mut cycle_days = cur.cycle_days as i64 + 1;
    let mut claimed = parse_claimed(&cur.claimed);
    if cycle_days > cycle_days_max() {
        cycle += 1;
        cycle_days = 1;
        claimed.clear();
    }

    let daily = resolve(cfg, &config()["dailyRewards"]);
    let mut rewards = daily.clone();
    let mut milestone_logs: Vec<(i64, Vec<Grant>)> = Vec::new();
    if let Some(list) = config()["milestones"].as_array() {
        for m in list {
            let day_no = m["day"].as_i64().unwrap_or(0);
            if cycle_days >= day_no && !claimed.contains(&day_no) {
                let grants = resolve(cfg, &m["rewards"]);
                rewards.extend(grants.iter().cloned());
                claimed.insert(day_no);
                milestone_logs.push((day_no, grants));
            }
        }
    }

    for g in &rewards {
        sqlx::query(
            "INSERT INTO player_item(player_id, item_type, count) VALUES($1, $2, $3) \
             ON CONFLICT (player_id, item_type) DO UPDATE SET count = player_item.count + EXCLUDED.count",
        )
        .bind(player.id)
        .bind(g.item_type as i16)
        .bind(g.count as i32)
        .execute(&mut *tx)
        .await?;
    }

    let daily_json = serde_json::to_string(&grants_json(&daily)).unwrap_or_else(|_| "[]".into());
    sqlx::query(
        "INSERT INTO player_sign_in_log(player_id, sign_date, cycle_days, reward_type, milestone_day, reward_items) \
         VALUES($1, $2, $3, $4, $5, $6::jsonb)",
    )
    .bind(player.id)
    .bind(day)
    .bind(cycle_days as i32)
    .bind("DAILY")
    .bind(None::<i32>)
    .bind(&daily_json)
    .execute(&mut *tx)
    .await?;
    for (day_no, grants) in &milestone_logs {
        let text = serde_json::to_string(&grants_json(grants)).unwrap_or_else(|_| "[]".into());
        sqlx::query(
            "INSERT INTO player_sign_in_log(player_id, sign_date, cycle_days, reward_type, milestone_day, reward_items) \
             VALUES($1, $2, $3, $4, $5, $6::jsonb)",
        )
        .bind(player.id)
        .bind(day)
        .bind(cycle_days as i32)
        .bind("MILESTONE")
        .bind(Some(*day_no as i32))
        .bind(&text)
        .execute(&mut *tx)
        .await?;
    }

    let claimed_text = join_claimed(&claimed);
    sqlx::query(
        "UPDATE player_sign_in SET cycle = $2, total_days = $3, cycle_days = $4, \
         last_sign_date = $5, claimed_milestones = $6, updated_at = now() WHERE player_id = $1",
    )
    .bind(player.id)
    .bind(cycle)
    .bind(cur.total_days + 1)
    .bind(cycle_days as i32)
    .bind(day)
    .bind(&claimed_text)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    let updated = SignRow {
        cycle,
        total_days: cur.total_days + 1,
        cycle_days: cycle_days as i32,
        last_sign_date: Some(day),
        claimed: claimed_text,
    };
    let mut m = view(Some(&updated), day);
    m.insert("signedToday".into(), json!(true));
    m.insert("rewards".into(), grant_views(cfg, &rewards));
    Ok(error::ok(Value::Object(m)))
}
