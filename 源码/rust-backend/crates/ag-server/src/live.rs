//! 实时战斗（对齐 Java `LiveBattleService`）：抵达 → 10 秒准备 → 每 30 秒推进一回合 → 结束结算。
//!
//! 同一目标地块的多支队伍按到达顺序排队，前一场结束才开下一场。
//! 内存态用 `std::sync::Mutex` 保护；所有 DB 写入都在释放锁之后进行（不持锁 await）。
//!
//! 接线位置（已在 `main.rs` 完成）：
//! - `AppState.live: crate::live::LiveState`（`LiveState::new()`）；
//! - `mod live;` 与启动时 [`recover_on_startup`]；
//! - 每秒调用一次 [`tick`] 的 tokio 任务；
//! - `/api/reports/{id}/live` → `report::live` 优先返回 [`LiveState::live`]；
//! - `/api/reports/{id}/command` → `expedition_ops` 内的 [`command`]。

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Mutex, MutexGuard};

use ag_domain::{BattleEngine, BattleSnapshot, Command};
use chrono::Utc;
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::expedition::{Exp, Kou, TileInfo};
use crate::Ctx;

/// 准备阶段时长（秒）。
pub const PREP_SECONDS: i64 = 10;
/// 每回合间隔（秒）。
pub const ROUND_SECONDS: i64 = 30;

/// 一场实时战斗的内存态（字段对齐 Java `LiveBattleService.LiveBattle`）。
pub struct LiveBattle {
    pub expedition: Exp,
    pub tile: TileInfo,
    pub kou: Option<Kou>,
    pub snapshot: BattleSnapshot,
    pub seed: i64,
    pub report_id: i64,
    pub city_id: i64,
    pub player_id: i64,
    pub base_payload: Value,
    /// 侦查报告快照（仅 TYPE_RECON，战斗结束时写入战报）。
    pub intel: Option<Value>,
    pub engine: BattleEngine,
    /// 下一回合生效的指挥：key = `进攻方:<troopType>`。
    pub pending: HashMap<String, Command>,
    /// 准备结束时刻（毫秒时间戳）。
    pub ready_at: i64,
    /// 下一回合推进时刻（毫秒时间戳）。
    pub next_round_at: i64,
    /// QUEUED / PREP / ROUND / FINISHED。
    pub phase: String,
    pub queue_position: i32,
}

#[derive(Default)]
struct Inner {
    /// tile.id → 正在进行的战斗。
    active: HashMap<i64, LiveBattle>,
    /// tile.id → 等待开战的战斗（先进先出）。
    queues: HashMap<i64, VecDeque<LiveBattle>>,
    /// report.id → tile.id：观战/指挥按战报反查（含排队中的战斗）。
    by_report: HashMap<i64, i64>,
    /// 正在异步结算的 tile.id：避免 tick 重复推进同一场。
    busy: HashSet<i64>,
}

/// 实时战斗内存状态。由 `AppState.live` 持有。
pub struct LiveState {
    inner: Mutex<Inner>,
}

impl LiveState {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner::default()),
        }
    }

    /// 观战：返回 liveMap；战报不在内存中（已结束/不存在）时返回 None。
    pub fn live(&self, report_id: i64) -> Option<Value> {
        let inner = lock(self);
        let key = *inner.by_report.get(&report_id)?;
        if let Some(lb) = inner.active.get(&key) {
            if lb.report_id == report_id {
                return Some(live_map(lb));
            }
        }
        if let Some(q) = inner.queues.get(&key) {
            if let Some(lb) = q.iter().find(|l| l.report_id == report_id) {
                return Some(live_map(lb));
            }
        }
        None
    }
}

impl Default for LiveState {
    fn default() -> Self {
        Self::new()
    }
}

fn lock(state: &LiveState) -> MutexGuard<'_, Inner> {
    state.inner.lock().unwrap_or_else(|e| e.into_inner())
}

fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

// ---------------------------------------------------------------- 入队 / 开战

/// 抵达后进入实时战斗：同地块已有战斗则排队，否则立即开战（10 秒准备）。
pub async fn enqueue(state: &Ctx, mut lb: LiveBattle) -> Result<(), ApiError> {
    lb.engine.init(&lb.snapshot, lb.seed);
    let key = lb.tile.id;
    let now = now_ms();
    let report_id = lb.report_id;
    let kind = lb.expedition.kind;

    let payload = {
        let mut inner = lock(&state.live);
        // 该地块正在异步结算（busy）时，即使 active 已空也必须排队，避免新队伍与结算后的队首互相覆盖。
        let occupied = inner.busy.contains(&key) || inner.active.contains_key(&key);
        if !occupied {
            lb.phase = "PREP".to_string();
            lb.ready_at = now + PREP_SECONDS * 1000;
            lb.next_round_at = lb.ready_at;
            lb.queue_position = 0;
            let p = report_payload(&lb);
            inner.by_report.insert(report_id, key);
            inner.active.insert(key, lb);
            p
        } else {
            let pos = inner.queues.get(&key).map(|q| q.len()).unwrap_or(0) as i32 + 1;
            lb.phase = "QUEUED".to_string();
            lb.queue_position = pos;
            let p = report_payload(&lb);
            inner.queues.entry(key).or_default().push_back(lb);
            inner.by_report.insert(report_id, key);
            p
        }
    };

    if let Err(e) = update_payload(state, report_id, &payload).await {
        tracing::warn!("实时战报写入失败 reportId={report_id}: {}", e.message);
    }
    let _ = state
        .ws_tx
        .send(json!({ "id": report_id, "type": kind }).to_string());
    Ok(())
}

// ---------------------------------------------------------------- 调度推进

/// 调度器每秒调用：准备倒计时、按 30 秒推进回合、结束结算并放出排队队伍。
pub async fn tick(state: &Ctx) {
    let now = now_ms();
    let mut finished: Vec<LiveBattle> = Vec::new();
    let mut payloads: Vec<(i64, Value)> = Vec::new();

    {
        let mut inner = lock(&state.live);
        let keys: Vec<i64> = inner.active.keys().copied().collect();
        for key in keys {
            if inner.busy.contains(&key) {
                continue;
            }
            let mut done = false;
            {
                let Some(lb) = inner.active.get_mut(&key) else {
                    continue;
                };
                if lb.phase == "PREP" && now >= lb.ready_at {
                    lb.phase = "ROUND".to_string();
                    lb.next_round_at = now;
                }
                if lb.phase == "ROUND" && now >= lb.next_round_at {
                    let cmds = std::mem::take(&mut lb.pending);
                    let rd = lb.engine.step(&cmds);
                    if lb.engine.is_finished() || rd.is_none() {
                        lb.phase = "FINISHED".to_string();
                        done = true;
                    } else {
                        lb.next_round_at = now + ROUND_SECONDS * 1000;
                        payloads.push((lb.report_id, report_payload(lb)));
                    }
                } else {
                    payloads.push((lb.report_id, report_payload(lb)));
                }
            }
            if done {
                inner.busy.insert(key);
                if let Some(lb) = inner.active.remove(&key) {
                    finished.push(lb);
                }
            }
        }
    }

    for (report_id, payload) in payloads {
        if let Err(e) = update_payload(state, report_id, &payload).await {
            tracing::warn!("实时战报写入失败 reportId={report_id}: {}", e.message);
        }
    }
    for lb in finished {
        finish(state, lb).await;
    }
}

/// 结束一场战斗：结算 → 从内存移除 → 放出同地块队首（重新进入 10 秒准备）。
pub async fn finish(state: &Ctx, mut lb: LiveBattle) {
    let key = lb.tile.id;
    let report_id = lb.report_id;
    let result = lb.engine.result();
    lb.phase = "FINISHED".to_string();
    if let Err(e) = crate::expedition::settle_live_battle(state, &lb, &result).await {
        tracing::error!("实时战斗结算失败 reportId={report_id}: {}", e.message);
    }

    let mut started: Option<(i64, i64, Value)> = None;
    {
        let mut inner = lock(&state.live);
        inner.busy.remove(&key);
        inner.active.remove(&key);
        inner.by_report.remove(&report_id);
        let next = inner.queues.get_mut(&key).and_then(|q| q.pop_front());
        if let Some(mut next) = next {
            if inner.active.contains_key(&key) {
                // 极端竞态兜底：该地块已被新战斗占用，放回队首继续等待。
                next.phase = "QUEUED".to_string();
                next.queue_position = 1;
                inner.queues.entry(key).or_default().push_front(next);
            } else {
                let now = now_ms();
                next.phase = "PREP".to_string();
                next.ready_at = now + PREP_SECONDS * 1000;
                next.next_round_at = next.ready_at;
                next.queue_position = 0;
                let next_id = next.report_id;
                let kind = next.expedition.kind;
                let payload = report_payload(&next);
                inner.by_report.insert(next_id, key);
                inner.active.insert(key, next);
                started = Some((next_id, kind, payload));
            }
        }
    }
    if let Some((next_id, kind, payload)) = started {
        if let Err(e) = update_payload(state, next_id, &payload).await {
            tracing::warn!("实时战报写入失败 reportId={next_id}: {}", e.message);
        }
        let _ = state
            .ws_tx
            .send(json!({ "id": next_id, "type": kind }).to_string());
        tracing::info!("实时战斗开始 reportId={next_id} key={key} 准备 {PREP_SECONDS}s");
    }
}

// ---------------------------------------------------------------- 指挥

/// 玩家指挥：只接受进攻方；下一回合生效（对齐 Java `LiveBattleService.command`，含即时写报）。
pub async fn command(state: &Ctx, report_id: i64, player_id: i64, cmds: &[Value]) -> Value {
    // 第一段：只读定位 + 归属校验（锁内不做 await）。
    // 对齐 Java：只认 active 中同一 report 的战斗；排队中的战斗不接收指挥，
    // 返回「战斗已结束或不存在」（Java 用 `b.reportId != id` 落到同一分支）。
    let (key, owner) = {
        let inner = lock(&state.live);
        let Some(key) = inner.by_report.get(&report_id).copied() else {
            return json!({ "ok": false, "reason": "战斗已结束或不存在" });
        };
        match inner.active.get(&key) {
            Some(lb) if lb.report_id == report_id => (key, lb.player_id),
            _ => return json!({ "ok": false, "reason": "战斗已结束或不存在" }),
        }
    };
    if owner != player_id {
        return json!({ "ok": false, "reason": "不是你的战斗" });
    }

    // 第二段：写入 pending 并生成 liveMap 快照，随后释放锁再落库（对齐 Java 的即时 writeReport）。
    let (resp, payload) = {
        let mut inner = lock(&state.live);
        let Some(lb) = inner.active.get_mut(&key) else {
            return json!({ "ok": false, "reason": "战斗已结束或不存在" });
        };
        if lb.report_id != report_id {
            return json!({ "ok": false, "reason": "战斗已结束或不存在" });
        }
        apply_commands(lb, cmds);
        let resp = json!({
            "ok": true,
            "queued": lb.pending.len(),
            "phase": lb.phase,
            "nextRoundAt": lb.next_round_at,
        });
        (resp, report_payload(lb))
    };
    if let Err(e) = update_payload(state, report_id, &payload).await {
        tracing::warn!("实时战报写入失败 reportId={report_id}: {}", e.message);
    }
    resp
}

fn apply_commands(lb: &mut LiveBattle, cmds: &[Value]) {
    for c in cmds {
        let Some(troop_type) = c["troopType"].as_i64() else {
            continue;
        };
        let action = c["action"]
            .as_str()
            .map(|s| s.to_uppercase())
            .unwrap_or_else(|| "ADVANCE".to_string());
        let target_type = c["targetType"].as_i64().map(|v| v as i32);
        let command = Command {
            troop_type: Some(troop_type as i32),
            action: Some(action),
            target_type,
        };
        lb.pending
            .insert(format!("进攻方:{troop_type}"), command);
    }
}

// ---------------------------------------------------------------- 战报

/// 按 Java `writeReport` 写实时战报：基础字段 + 引擎实时状态 + liveMap。
pub async fn write_report(state: &Ctx, lb: &LiveBattle) -> Result<(), ApiError> {
    update_payload(state, lb.report_id, &report_payload(lb)).await
}

async fn update_payload(state: &Ctx, report_id: i64, payload: &Value) -> Result<(), ApiError> {
    // 与 Java 不同：Rust 不在持锁期间 await，command 的即时回写与 tick/finish 可能交错。
    // 已 FINISHED 的战报不再允许被旧快照覆盖，避免结算结果被迟到的一帧冲掉。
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

fn report_payload(lb: &LiveBattle) -> Value {
    let state = lb.engine.state();
    let mut p = lb.base_payload.clone();
    if let Some(obj) = p.as_object_mut() {
        // Java 用 engine.winner() 而非 state 里的 winner，保持同源。
        obj.insert("winner".to_string(), json!(lb.engine.winner()));
        obj.insert(
            "totalRounds".to_string(),
            json!(lb.engine.current_round_no()),
        );
        for key in ["rounds", "units", "wall", "panels", "battlefield"] {
            obj.insert(
                key.to_string(),
                state.get(key).cloned().unwrap_or(Value::Null),
            );
        }
        obj.insert("live".to_string(), live_map(lb));
    }
    p
}

fn live_map(lb: &LiveBattle) -> Value {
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
        "prepSeconds": PREP_SECONDS,
        "roundSeconds": ROUND_SECONDS,
        "readyAt": lb.ready_at,
        "nextRoundAt": lb.next_round_at,
        "queuePosition": lb.queue_position,
        "state": lb.engine.state(),
        "round": lb.engine.current_round_no(),
        "maxRounds": lb.snapshot.max_rounds,
        "winner": lb.engine.winner(),
    })
}

// ---------------------------------------------------------------- 重启恢复

/// 进程重启：内存战斗丢失。按 Java 顺序——统计 FIGHTING → 标记未结束战报被中断 →
/// 把 FIGHTING 队伍重置为「到点移动」，由调度器重新开战。
pub async fn recover_on_startup(state: &Ctx) -> Result<(), ApiError> {
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM expedition WHERE status = 'FIGHTING'",
    )
    .fetch_one(&state.pool)
    .await?;

    // 等价 Java `ReportMapper.markLiveInterrupted`（SQL 与 Java 逐字一致）：
    // 未结束（BATTLE/QUEUED）且非域外黑洞的战报，live.status/live.phase 置 FINISHED。
    sqlx::query(
        "UPDATE battle_report SET payload = jsonb_set(jsonb_set(payload, '{live,status}', \
         to_jsonb('FINISHED'::text), true), '{live,phase}', to_jsonb('FINISHED'::text), true) \
         WHERE payload#>>'{live,status}' IN ('BATTLE', 'QUEUED') \
         AND COALESCE(payload->>'phantom','false') <> 'true'",
    )
    .execute(&state.pool)
    .await?;

    sqlx::query("UPDATE expedition SET status = 'MOVING', arrive_at = now() WHERE status = 'FIGHTING'")
        .execute(&state.pool)
        .await?;

    // 结算中途崩溃的半认领状态：退回 MOVING，由调度器重新到点结算。
    sqlx::query("UPDATE expedition SET status = 'MOVING' WHERE status = 'ARRIVING'")
        .execute(&state.pool)
        .await?;

    if n > 0 {
        tracing::warn!("实时战斗恢复：{n} 支 FIGHTING 队伍重新入场");
    }
    Ok(())
}
