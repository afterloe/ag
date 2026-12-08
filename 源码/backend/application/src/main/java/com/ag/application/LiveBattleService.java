package com.ag.application;

import com.ag.domain.battle.BattleEngine;
import com.ag.domain.battle.BattleSnapshot;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.ExpeditionMapper;
import com.ag.infra.mapper.KouMapper;
import com.ag.infra.mapper.ReportMapper;
import com.ag.infra.mapper.TileMapper;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.boot.context.event.ApplicationReadyEvent;
import org.springframework.context.annotation.Lazy;
import org.springframework.context.event.EventListener;
import org.springframework.core.Ordered;
import org.springframework.core.annotation.Order;
import org.springframework.stereotype.Component;

import java.time.OffsetDateTime;
import java.util.*;
import java.util.concurrent.ConcurrentHashMap;

/**
 * 实时战斗：抵达 → 10 秒准备 → 每 30 秒推进一回合 → 结束结算。
 * 同目标地点的多支队伍按到达顺序排队，前一场结束才开下一场。
 */
@Component
public class LiveBattleService {

    private static final Logger log = LoggerFactory.getLogger(LiveBattleService.class);
    private static final ObjectMapper MAPPER = new ObjectMapper();
    public static final int PREP_SECONDS = 10;
    public static final int ROUND_SECONDS = 30;

    private final ReportMapper reportMapper;
    private final CityMapper cityMapper;
    private final ExpeditionMapper expeditionMapper;
    private final ExpeditionSettleService settlement;

    private final Map<Long, LiveBattle> active = new ConcurrentHashMap<>();
    private final Map<Long, Deque<LiveBattle>> queues = new ConcurrentHashMap<>();
    private final Map<Long, LiveBattle> byReport = new ConcurrentHashMap<>();

    public LiveBattleService(ReportMapper reportMapper, CityMapper cityMapper,
                             ExpeditionMapper expeditionMapper,
                             @Lazy ExpeditionSettleService settlement) {
        this.reportMapper = reportMapper;
        this.cityMapper = cityMapper;
        this.expeditionMapper = expeditionMapper;
        this.settlement = settlement;
    }

    /** 进程重启时内存战斗会丢失：把 FIGHTING 队伍重置为到点移动，由调度器重新开战。 */
    @Order(Ordered.HIGHEST_PRECEDENCE)
    @EventListener(ApplicationReadyEvent.class)
    public void recoverOnStartup() {
        int n = expeditionMapper.findFighting().size();
        reportMapper.markLiveInterrupted();
        expeditionMapper.resetFighting();
        if (n > 0) log.warn("实时战斗恢复：{} 支 FIGHTING 队伍重新入场", n);
    }

    public static class LiveBattle {
        public ExpeditionMapper.Expedition expedition;
        public TileMapper.Tile tile;
        public KouMapper.Kou kou;
        public BattleSnapshot snapshot;
        public long seed;
        public long reportId;
        public long cityId;
        public long playerId;
        public Map<String, Object> basePayload = new LinkedHashMap<>();
        /** 侦查报告快照（仅 TYPE_RECON，战斗结束时写入战报）。 */
        public Map<String, Object> intel;
        public BattleEngine engine = new BattleEngine(); // 活动场可替换为 PhantomBattleEngine
        public Map<String, BattleEngine.Command> pending = new LinkedHashMap<>();
        public OffsetDateTime readyAt;
        public OffsetDateTime nextRoundAt;
        public String phase = "QUEUED"; // QUEUED / PREP / ROUND
        public int queuePosition;
        /** 域外黑洞活动：独立竞技场（按 arenaKey 不排队）+ 自定义准备时长 + 结束回调。 */
        public boolean phantom;
        public long arenaKey;
        public int prepSeconds = PREP_SECONDS;
        public java.util.function.Consumer<BattleEngine.Result> finishHook;
        /** 域外黑洞：每回合落一次断点（回合号 + 本回合指挥）。 */
        public java.util.function.Consumer<Map<String, Object>> checkpoint;
    }

    /** arenaKey：活动场用 arenaKey（每场唯一，不排队），普通场用 tile.id。 */
    private long keyOf(LiveBattle lb) { return lb.phantom ? lb.arenaKey : lb.tile.id; }

    public boolean enqueue(LiveBattle lb) {
        lb.engine.init(lb.snapshot, lb.seed);
        long key = keyOf(lb);
        LiveBattle current = active.get(key);
        if (current == null || lb.phantom) {
            // 活动场每场独立并行，永不排队（phantom 直接用唯一 arenaKey 覆盖 active）。
            start(lb);
        } else {
            lb.phase = "QUEUED";
            queues.computeIfAbsent(key, k -> new ArrayDeque<>()).addLast(lb);
            lb.queuePosition = queues.get(key).size();
            byReport.put(lb.reportId, lb);
            writeReport(lb, "QUEUED");
        }
        return true;
    }

    private void start(LiveBattle lb) {
        lb.phase = "PREP";
        lb.readyAt = OffsetDateTime.now().plusSeconds(lb.prepSeconds);
        lb.nextRoundAt = lb.readyAt;
        lb.queuePosition = 0;
        active.put(keyOf(lb), lb);
        byReport.put(lb.reportId, lb);
        writeReport(lb, "PREP");
        log.info("实时战斗开始 reportId={} key={} 准备 {}s", lb.reportId, keyOf(lb), lb.prepSeconds);
    }

    /** 重启恢复：engine 已由 PhantomService 重放到断点，不再 init、不再走准备阶段。 */
    public void resume(LiveBattle lb) {
        if (lb.engine.isFinished()) {
            lb.phase = "ROUND";
            finish(lb);
            return;
        }
        lb.phase = "ROUND";
        lb.readyAt = OffsetDateTime.now();
        lb.nextRoundAt = lb.readyAt;
        lb.queuePosition = 0;
        active.put(keyOf(lb), lb);
        byReport.put(lb.reportId, lb);
        writeReport(lb, "ROUND");
        log.info("实时战斗恢复 reportId={} round={} key={}", lb.reportId, lb.engine.currentRoundNo(), keyOf(lb));
    }

    /** 调度器每 5 秒调用：准备倒计时、按 30 秒推进回合、结束结算并放出排队队伍。 */
    public void tick() {
        OffsetDateTime now = OffsetDateTime.now();
        for (LiveBattle lb : new ArrayList<>(active.values())) {
            try {
                if ("PREP".equals(lb.phase) && !now.isBefore(lb.readyAt)) {
                    lb.phase = "ROUND";
                    lb.nextRoundAt = now;
                }
                if ("ROUND".equals(lb.phase) && !now.isBefore(lb.nextRoundAt)) {
                    Map<String, BattleEngine.Command> cmds = new LinkedHashMap<>(lb.pending);
                    lb.pending.clear();
                    Map<String, Object> rd = lb.engine.step(cmds);
                    if (lb.checkpoint != null) {
                        Map<String, Object> ev = new LinkedHashMap<>();
                        ev.put("round", lb.engine.currentRoundNo());
                        ev.put("commands", cmds);
                        try {
                            lb.checkpoint.accept(ev);
                        } catch (Exception ex) {
                            log.warn("战斗断点写入失败 reportId={}", lb.reportId, ex);
                        }
                    }
                    if (lb.engine.isFinished() || rd == null) {
                        finish(lb);
                    } else {
                        lb.nextRoundAt = now.plusSeconds(ROUND_SECONDS);
                        writeReport(lb, "ROUND");
                    }
                } else {
                    writeReport(lb, lb.phase);
                }
            } catch (Exception ex) {
                log.error("实时战斗推进失败 reportId={}", lb.reportId, ex);
            }
        }
    }

    private void finish(LiveBattle lb) {
        lb.phase = "FINISHED";
        BattleEngine.Result result = lb.engine.result();
        try {
            if (lb.finishHook != null) {
                // 域外黑洞：交给活动服务结算（零战损、计分、参与奖），不走普通战斗结算。
                lb.finishHook.accept(result);
            } else {
                settlement.settleLiveBattle(lb, result);
            }
        } catch (Exception ex) {
            log.error("实时战斗结算失败 reportId={}", lb.reportId, ex);
        }
        long key = keyOf(lb);
        active.remove(key, lb);
        byReport.remove(lb.reportId);
        Deque<LiveBattle> q = queues.get(key);
        if (q != null && !q.isEmpty()) {
            LiveBattle next = q.pollFirst();
            if (next != null) start(next);
        }
    }

    /** 玩家指挥：只接受进攻方；下一回合生效。 */
    public Map<String, Object> command(long reportId, long playerId, List<BattleEngine.Command> cmds) {
        LiveBattle lb = byReport.get(reportId);
        if (lb == null) return Map.of("ok", false, "reason", "战斗已结束或不存在");
        if (lb.playerId != playerId) return Map.of("ok", false, "reason", "不是你的战斗");
        for (BattleEngine.Command c : cmds) {
            if (c == null) continue;
            String action = c.action == null ? "ADVANCE" : c.action.toUpperCase(Locale.ROOT);
            BattleEngine.Command copy = new BattleEngine.Command();
            copy.troopType = c.troopType;
            copy.action = action;
            copy.targetType = c.targetType;
            if (c.troopType != null) lb.pending.put("进攻方:" + c.troopType, copy);
        }
        writeReport(lb, lb.phase);
        return Map.of("ok", true, "queued", lb.pending.size(), "phase", lb.phase,
                "nextRoundAt", lb.nextRoundAt == null ? 0 : lb.nextRoundAt.toInstant().toEpochMilli());
    }

    public Map<String, Object> live(long reportId) {
        LiveBattle lb = byReport.get(reportId);
        if (lb == null) return null;
        return liveMap(lb);
    }

    private Map<String, Object> liveMap(LiveBattle lb) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("status", "FINISHED".equals(lb.phase) ? "FINISHED" : (lb.phase.equals("QUEUED") ? "QUEUED" : "BATTLE"));
        m.put("phase", lb.phase);
        m.put("prepSeconds", PREP_SECONDS);
        m.put("roundSeconds", ROUND_SECONDS);
        m.put("readyAt", lb.readyAt == null ? 0 : lb.readyAt.toInstant().toEpochMilli());
        m.put("nextRoundAt", lb.nextRoundAt == null ? 0 : lb.nextRoundAt.toInstant().toEpochMilli());
        m.put("queuePosition", lb.queuePosition);
        m.put("state", lb.engine.state());
        m.put("round", lb.engine.currentRoundNo());
        m.put("maxRounds", lb.snapshot.maxRounds);
        m.put("winner", lb.engine.winner());
        return m;
    }

    private void writeReport(LiveBattle lb, String phase) {
        try {
            Map<String, Object> p = new LinkedHashMap<>(lb.basePayload);
            Map<String, Object> state = lb.engine.state();
            p.put("winner", lb.engine.winner());
            p.put("totalRounds", lb.engine.currentRoundNo());
            p.put("rounds", state.get("rounds"));
            p.put("units", state.get("units"));
            p.put("wall", state.get("wall"));
            p.put("panels", state.get("panels"));
            p.put("battlefield", state.get("battlefield"));
            p.put("live", liveMap(lb));
            reportMapper.updatePayload(lb.reportId, MAPPER.writeValueAsString(p));
        } catch (Exception ex) {
            log.warn("实时战报写入失败 reportId={}", lb.reportId, ex);
        }
    }
}
