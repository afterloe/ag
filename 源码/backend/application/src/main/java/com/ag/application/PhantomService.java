package com.ag.application;

import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import com.ag.config.GameConfigHolder;
import com.ag.domain.battle.BattleEngine;
import com.ag.domain.battle.BattleSnapshot;
import com.ag.domain.battle.PhantomBattleEngine;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.ItemMapper;
import com.ag.infra.mapper.OfficerMapper;
import com.ag.infra.mapper.PhantomMapper;
import com.ag.infra.mapper.PlayerMapper;
import com.ag.infra.mapper.ProductionMapper;
import com.ag.infra.mapper.ReportMapper;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.boot.context.event.ApplicationReadyEvent;
import org.springframework.context.event.EventListener;
import org.springframework.core.Ordered;
import org.springframework.core.annotation.Order;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.time.LocalDate;
import java.time.OffsetDateTime;
import java.time.ZoneId;
import java.util.*;
import java.util.concurrent.ThreadLocalRandom;
import java.util.function.Consumer;

/**
 * 域外黑洞活动用例：
 * - 每天 3 次，选部队/军官/阵法出征，固定 30 秒行军后开战场（独立竞技场，不排队）；
 * - 防守方「域外幻影」= 无限血 0 护甲城墙（身体）+ 4 支随机兵种部队（四肢，兵力为玩家 60%，
 *   属性取玩家部队原始兵种属性平均），科技 = 玩家最高军事科技/2，无军官三维加成，
 *   每回合随机触发一个军官技能（黑名单+兵种系过滤），随机阵法 1~5 级；
 * - 零战损：去多少兵回多少兵，战报照常显示战损；返程随机 10~30 分钟后还兵并发参与奖；
 * - 计分只算「身体（城墙）」被真实伤害命中的次数与伤害和；满 30 回合存活=SUCCESS，全灭=FAIL。
 */
@Service
public class PhantomService {

    private static final Logger log = LoggerFactory.getLogger(PhantomService.class);
    private static final ObjectMapper MAPPER = new ObjectMapper();
    /** 战报 type 沿用征服（3），前端战报中心零改动即可看到记录。 */
    private static final int REPORT_TYPE_CONQUER = 3;
    private static final String DEF_SIDE = "防守方";
    /** 活动名（战报列表展示）。 */
    private static final String ACTIVITY_NAME = "域外黑洞";
    private static final String DEFENDER_NAME = "域外幻影";
    /** 躯体（无限血城墙）的展示名。 */
    private static final String BODY_LABEL = "幻影躯体";
    private static final String[] LIMB_LABELS = {"幻影左臂", "幻影右臂", "幻影左腿", "幻影右腿"};

    private final PhantomMapper phantomMapper;
    private final ReportMapper reportMapper;
    private final CityMapper cityMapper;
    private final PlayerMapper playerMapper;
    private final OfficerMapper officerMapper;
    private final ProductionMapper productionMapper;
    private final ItemMapper itemMapper;
    private final TechEffectService techEffectService;
    private final LiveBattleService liveBattleService;
    private final ArmyCapacityService armyCapacityService;
    private final OfficerService officerService;
    private final RaceBonusService raceBonusService;

    public PhantomService(PhantomMapper phantomMapper, ReportMapper reportMapper, CityMapper cityMapper,
                          PlayerMapper playerMapper, OfficerMapper officerMapper, ProductionMapper productionMapper,
                          ItemMapper itemMapper, TechEffectService techEffectService,
                          LiveBattleService liveBattleService, ArmyCapacityService armyCapacityService,
                          OfficerService officerService, RaceBonusService raceBonusService) {
        this.phantomMapper = phantomMapper;
        this.reportMapper = reportMapper;
        this.cityMapper = cityMapper;
        this.playerMapper = playerMapper;
        this.officerMapper = officerMapper;
        this.productionMapper = productionMapper;
        this.itemMapper = itemMapper;
        this.techEffectService = techEffectService;
        this.liveBattleService = liveBattleService;
        this.armyCapacityService = armyCapacityService;
        this.officerService = officerService;
        this.raceBonusService = raceBonusService;
    }

    private GameConfigHolder.PhantomConfig cfg() { return GameConfigHolder.phantomConfig(); }

    /**
     * 重启恢复：把 PENDING 的域外黑洞战斗按 snapshot + seed + 每回合指挥重放到断点，
     * 再交回 LiveBattleService 继续实时推进。必须排在 LiveBattleService 的通用恢复之后。
     */
    @Order(Ordered.LOWEST_PRECEDENCE)
    @EventListener(ApplicationReadyEvent.class)
    public void resumePendingBattles() {
        List<PhantomMapper.ResumeRow> rows;
        try {
            int legacy = phantomMapper.recoverUnresumable();
            if (legacy > 0) log.warn("域外黑洞旧数据无快照，标记 VOID 并走返程：{} 场", legacy);
            rows = phantomMapper.findResumable();
        } catch (Exception ex) {
            log.error("域外黑洞恢复扫描失败", ex);
            return;
        }
        if (rows == null || rows.isEmpty()) return;
        int resumed = 0;
        for (PhantomMapper.ResumeRow row : rows) {
            try {
                if (resumeOne(row)) resumed++;
            } catch (Exception ex) {
                log.error("域外黑洞恢复失败 battleId={} reportId={}", row.id, row.reportId, ex);
            }
        }
        if (resumed > 0) log.warn("域外黑洞重启恢复：{} 场战斗已续战", resumed);
    }

    private boolean resumeOne(PhantomMapper.ResumeRow row) throws Exception {
        if (row.reportId == null || row.snapshotJson == null || row.snapshotJson.isBlank()) return false;
        BattleSnapshot snap = MAPPER.readValue(row.snapshotJson, BattleSnapshot.class);
        GameConfigHolder.PhantomConfig c = cfg();

        PhantomBattleEngine engine = new PhantomBattleEngine();
        engine.configureSkills(allowedSkills(snap.defender.units, c), c.skillLevels);
        engine.configureRevive(c.reviveAfterRounds, c.reviveBaseChancePercent, c.reviveChanceStepPercent);
        engine.configureReflect(c.reflectStartRound, c.reflectChancePercent, c.reflectRatioPercent);
        engine.init(snap, row.seed);

        List<Map<String, Object>> commandLog = parseCommandLog(row.commandsJson);
        int rounds = Math.max(0, row.roundsDone);
        for (int i = 0; i < rounds; i++) {
            Map<String, BattleEngine.Command> cmds = i < commandLog.size()
                    ? toCommands(commandLog.get(i)) : Map.of();
            Map<String, Object> rd = engine.step(cmds);
            if (engine.isFinished() || rd == null) break;
        }

        LiveBattleService.LiveBattle lb = new LiveBattleService.LiveBattle();
        lb.phantom = true;
        lb.arenaKey = row.reportId;
        lb.prepSeconds = c.marchSec;
        lb.reportId = row.reportId;
        lb.cityId = row.cityId;
        lb.playerId = row.playerId;
        lb.seed = row.seed;
        lb.snapshot = snap;
        lb.basePayload = basePayload(snap);
        lb.engine = engine;
        lb.finishHook = finishHook(row.id, row.playerId, row.cityId, row.reportId, snap, row.gameDay);
        String snapJson = MAPPER.writeValueAsString(snap);
        List<Map<String, Object>> log = new ArrayList<>(commandLog);
        lb.checkpoint = ev -> {
            log.add(ev);
            saveCheckpoint(row.id, snapJson, row.seed, log, ((Number) ev.get("round")).intValue());
        };
        liveBattleService.resume(lb);
        return true;
    }

    private List<Map<String, Object>> parseCommandLog(String json) {
        List<Map<String, Object>> out = new ArrayList<>();
        if (json == null || json.isBlank()) return out;
        try {
            com.fasterxml.jackson.databind.JsonNode arr = MAPPER.readTree(json);
            for (com.fasterxml.jackson.databind.JsonNode n : arr) {
                Map<String, Object> ev = new LinkedHashMap<>();
                ev.put("round", n.path("round").asInt());
                @SuppressWarnings("unchecked")
                Map<String, Object> cmds = MAPPER.convertValue(n.path("commands"), Map.class);
                ev.put("commands", cmds == null ? Map.of() : cmds);
                out.add(ev);
            }
        } catch (Exception ex) {
            log.warn("域外黑洞指挥日志解析失败，将从空指挥恢复", ex);
        }
        return out;
    }

    @SuppressWarnings("unchecked")
    private Map<String, BattleEngine.Command> toCommands(Map<String, Object> event) {
        Map<String, BattleEngine.Command> out = new LinkedHashMap<>();
        Object raw = event == null ? null : event.get("commands");
        if (!(raw instanceof Map<?, ?> m)) return out;
        for (Map.Entry<?, ?> e : m.entrySet()) {
            if (!(e.getValue() instanceof Map<?, ?> c)) continue;
            BattleEngine.Command cmd = new BattleEngine.Command();
            Object tt = c.get("troopType");
            if (tt instanceof Number n) cmd.troopType = n.intValue();
            Object target = c.get("targetType");
            if (target instanceof Number n) cmd.targetType = n.intValue();
            Object action = c.get("action");
            cmd.action = action == null ? null : String.valueOf(action);
            out.put(String.valueOf(e.getKey()), cmd);
        }
        return out;
    }

    private void saveCheckpoint(long battleId, String snapJson, long seed,
                                List<Map<String, Object>> entries, int roundsDone) {
        try {
            phantomMapper.saveCheckpoint(battleId, snapJson, seed, MAPPER.writeValueAsString(entries), roundsDone);
        } catch (Exception ex) {
            log.warn("域外黑洞断点写入失败 battleId={} round={}", battleId, roundsDone, ex);
        }
    }

    /** 战报基础字段（出征与恢复共用）。 */
    private Map<String, Object> basePayload(BattleSnapshot snap) {
        Map<String, Object> p = new LinkedHashMap<>();
        p.put("phantom", true);
        p.put("actionType", REPORT_TYPE_CONQUER);
        p.put("activityName", ACTIVITY_NAME);
        p.put("defenderName", DEFENDER_NAME);
        p.put("target", Map.of("targetKindLabel", ACTIVITY_NAME));
        p.put("tileLevel", 0);
        List<Map<String, Object>> attackerSnapshot = new ArrayList<>();
        for (BattleSnapshot.Unit u : snap.attacker.units) {
            attackerSnapshot.add(Map.of(
                    "type", u.troopType,
                    "name", GameConfigHolder.troop(u.troopType).name,
                    "count", u.count,
                    "loss", 0L,
                    "survived", u.count));
        }
        p.put("attacker", attackerSnapshot);
        return p;
    }

    /** 游戏日：Asia/Shanghai 10:00 之前算前一天，之后算当天。 */
    LocalDate gameDay(OffsetDateTime at) {
        ZoneId zone = ZoneId.of(cfg().timezone == null ? "Asia/Shanghai" : cfg().timezone);
        java.time.ZonedDateTime z = at.atZoneSameInstant(zone);
        return z.getHour() < cfg().resetHour ? z.toLocalDate().minusDays(1) : z.toLocalDate();
    }

    /** 当日幻影种族：全服共用，按游戏日持久化；首次访问随机，10:00 换日后重新随机。 */
    private int dailyRaceId() {
        LocalDate day = gameDay(OffsetDateTime.now());
        Integer existing = phantomMapper.findDailyRace(day);
        if (existing != null) return existing;
        int picked = ThreadLocalRandom.current().nextInt(1, 4); // 1朝蟒 / 2夕鸮 / 3夜兔
        phantomMapper.insertDailyRace(day, picked);
        Integer stored = phantomMapper.findDailyRace(day);
        return stored == null ? picked : stored;
    }

    /** 幻影总兵力：玩家总兵力 × 比例，并受活动上限约束（默认 2 万）。 */
    private long limbTotal(long total, GameConfigHolder.PhantomConfig c) {
        long raw = Math.max(1L, total * c.limbRatioPercent / 100);
        return c.limbMaxTotal > 0 ? Math.min(raw, c.limbMaxTotal) : raw;
    }

    /** 活动状态：今日次数、今日即时积分/伤害、榜单引用。 */
    public Map<String, Object> status(long playerId) {
        LocalDate day = gameDay(OffsetDateTime.now());
        Integer rawUsed = phantomMapper.attemptsOf(playerId, day);
        int used = rawUsed == null ? 0 : rawUsed;
        int attacks = phantomMapper.liveAttacks(day, playerId);
        long damage = phantomMapper.liveDamage(day, playerId);
        PhantomMapper.RankRow mine = phantomMapper.myRank(day, playerId);
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("gameDay", day.toString());
        m.put("resetHour", cfg().resetHour);
        m.put("dailyAttempts", cfg().dailyAttempts);
        m.put("used", used);
        m.put("remaining", Math.max(0, cfg().dailyAttempts - used));
        m.put("liveAttacks", attacks);
        m.put("liveDamage", damage);
        m.put("rank", mine == null ? null : mine.rankNo);
        int raceId = dailyRaceId();
        GameConfigHolder.RaceDef race = GameConfigHolder.race(raceId);
        m.put("raceId", raceId);
        m.put("raceName", race == null ? "未选择" : race.name);
        m.put("raceKey", race == null ? null : race.key);
        return m;
    }

    /** 出征：校验 → 扣兵 → 构造幻影快照 → 建战报与流水 → 入独立竞技场。 */
    @Transactional
    public Map<String, Object> start(long playerId, long cityId, Map<Integer, Long> units,
                                     Long officerId, Integer formationId) {
        GameConfigHolder.PhantomConfig c = cfg();
        CityMapper.City city = cityMapper.lockById(cityId);
        if (city == null || city.playerId != playerId) throw new BizException(ErrorCode.FORBIDDEN);

        LocalDate day = gameDay(OffsetDateTime.now());
        Integer rawUsed = phantomMapper.attemptsOf(playerId, day);
        int used = rawUsed == null ? 0 : rawUsed;
        if (used >= c.dailyAttempts) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "今日域外黑洞次数已用完（每日 " + c.dailyAttempts + " 次，10:00 重置）");
        }
        if (units == null || units.isEmpty()) throw new BizException(ErrorCode.PARAM_INVALID, "编队为空");

        // 带队军官校验（可空）：参谋部空闲军官
        OfficerMapper.Officer officer = null;
        if (officerId != null) {
            boolean free = officerMapper.findByCityAndStatus(cityId, 2).stream()
                    .anyMatch(o -> o.id == officerId.longValue() && !o.mayor);
            if (!free) throw new BizException(ErrorCode.PARAM_INVALID, "军官不空闲，无法带队");
            officer = officerMapper.findById(officerId);
        }

        // 编队校验 + 扣兵（活动免石油，不扣资源）
        List<BattleSnapshot.Unit> atkUnits = new ArrayList<>();
        long total = 0;
        for (Map.Entry<Integer, Long> e : units.entrySet()) {
            int type = e.getKey();
            long count = e.getValue();
            if (count <= 0 || troopOrNull(type) == null) continue;
            BattleSnapshot.Unit u = new BattleSnapshot.Unit();
            u.troopType = type; u.count = count;
            atkUnits.add(u);
            total += count;
        }
        if (atkUnits.isEmpty() || total <= 0) throw new BizException(ErrorCode.PARAM_INVALID, "编队为空");
        long unitCap = armyCapacityService.unitCap(cityId);
        if (unitCap > 0 && total > unitCap) {
            throw new BizException(ErrorCode.PARAM_INVALID,
                    "超过每支兵数上限（指挥部 " + armyCapacityService.hqLevel(cityId) + " 级 → " + unitCap + " 个/支）");
        }
        for (BattleSnapshot.Unit u : atkUnits) {
            if (productionMapper.deductUnits(cityId, u.troopType, u.count) == 0) {
                throw new BizException(ErrorCode.PARAM_INVALID, "兵量不足：" + GameConfigHolder.troop(u.troopType).name);
            }
        }
        int seq = used + 1;
        phantomMapper.incAttempt(playerId, day);

        // 构造幻影快照
        long seed = ThreadLocalRandom.current().nextLong();
        BattleSnapshot snap = buildSnapshot(playerId, city, atkUnits, officer, formationId, c, seed);

        // 建战报（征服 type=3）与流水
        long reportId = reportMapper.insertReturning(cityId, REPORT_TYPE_CONQUER, seed, "{}");
        OffsetDateTime now = OffsetDateTime.now();
        int backSec = c.returnMinSec + ThreadLocalRandom.current().nextInt(Math.max(1, c.returnMaxSec - c.returnMinSec + 1));
        long battleId = phantomMapper.insertBattle(playerId, cityId, reportId, day, seq,
                total, limbTotal(total, c), now, now.plusSeconds(backSec));

        // 入独立竞技场：arenaKey = reportId（每场唯一），准备 30 秒后开战，结束走活动回调。
        LiveBattleService.LiveBattle lb = new LiveBattleService.LiveBattle();
        lb.phantom = true;
        lb.arenaKey = reportId;
        lb.prepSeconds = c.marchSec;
        lb.reportId = reportId;
        lb.cityId = cityId;
        lb.playerId = playerId;
        lb.seed = seed;
        lb.snapshot = snap;
        lb.basePayload = basePayload(snap);
        // 先落快照+seed；之后每回合由 checkpoint 追加指挥与回合号，供重启重放。
        String snapJson;
        try {
            snapJson = MAPPER.writeValueAsString(snap);
        } catch (Exception ex) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "域外黑洞快照生成失败");
        }
        phantomMapper.saveCheckpoint(battleId, snapJson, seed, "[]", 0);
        List<Map<String, Object>> commandLog = new ArrayList<>();
        lb.checkpoint = ev -> {
            commandLog.add(ev);
            saveCheckpoint(battleId, snapJson, seed, commandLog, ((Number) ev.get("round")).intValue());
        };
        // 用活动子类引擎：四肢属性覆盖 + 每回合随机技能（技能池按四肢兵种系过滤）
        PhantomBattleEngine engine = new PhantomBattleEngine();
        engine.configureSkills(allowedSkills(snap.defender.units, c), c.skillLevels);
        engine.configureRevive(c.reviveAfterRounds, c.reviveBaseChancePercent, c.reviveChanceStepPercent);
        engine.configureReflect(c.reflectStartRound, c.reflectChancePercent, c.reflectRatioPercent);
        lb.engine = engine;
        lb.finishHook = finishHook(battleId, playerId, cityId, reportId, snap, day);
        liveBattleService.enqueue(lb);

        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("battleId", battleId);
        ret.put("reportId", reportId);
        ret.put("gameDay", day.toString());
        ret.put("seq", seq);
        ret.put("totalUnits", total);
        ret.put("marchSec", c.marchSec);
        ret.put("limbTotal", limbTotal(total, c));
        return ret;
    }

    /** 战斗结束回调：零战损、从战报统计身体命中积分/伤害、判定胜负、写流水、更新战报。 */
    private Consumer<BattleEngine.Result> finishHook(long battleId, long playerId, long cityId,
                                                     long reportId, BattleSnapshot snap, LocalDate startDay) {
        return r -> {
            int attacks = 0;
            long damage = 0;
            for (Map<String, Object> round : r.rounds) {
                Object acts = round.get("actions");
                if (!(acts instanceof List<?> list)) continue;
                for (Object o : list) {
                    if (!(o instanceof Map<?, ?> a)) continue;
                    String action = String.valueOf(a.get("action"));
                    String target = String.valueOf(a.get("target"));
                    if (!action.startsWith("攻击") || !target.startsWith(DEF_SIDE + "·" + BODY_LABEL)) continue;
                    Object calc = a.get("calc");
                    if (!(calc instanceof Map<?, ?> cm)) continue;
                    Object real = cm.get("real");
                    long realDmg = real instanceof Number n ? n.longValue() : 0L;
                    if (realDmg > 0) { attacks++; damage += realDmg; }
                }
            }
            // 满 30 回合存活（DRAW 或全歼四肢但城墙无限血不会提前胜利）视为 SUCCESS；进攻方全灭 FAIL。
            String result = "DEFENDER".equals(r.winner) ? "FAIL" : "SUCCESS";
            OffsetDateTime end = OffsetDateTime.now();
            LocalDate endDay = gameDay(end);
            // 返程从战斗结束起算：随机 10~30 分钟（配置），期间部队不在城内。
            GameConfigHolder.PhantomConfig c = cfg();
            int backSec = c.returnMinSec
                    + ThreadLocalRandom.current().nextInt(Math.max(1, c.returnMaxSec - c.returnMinSec + 1));
            phantomMapper.finishBattle(battleId, attacks, damage, result, end, endDay, end.plusSeconds(backSec));
            long officerExpGain = awardOfficerExp(snap, cityId, "SUCCESS".equals(result));
            updateReport(reportId, snap, r, result, attacks, damage, officerExpGain);
            log.info("域外黑洞结算 battleId={} reportId={} result={} 积分={} 伤害={} 军官经验={} gameDay={}",
                    battleId, reportId, result, attacks, damage, officerExpGain, endDay);
        };
    }

    /**
     * 域外黑洞按 L10 战斗结算带队军官经验：成功 100 + 10×20 = 300，失败 20。
     * 普通战斗仍按目标等级结算，见 ExpeditionSettleService。
     */
    private long awardOfficerExp(BattleSnapshot snap, long cityId, boolean success) {
        if (snap.attackerOfficerId == null) return 0L;
        OfficerMapper.Officer officer = officerMapper.findById(snap.attackerOfficerId);
        if (officer == null) return 0L;
        long exp = success ? 100L + 10L * 20L : 20L;
        officerService.awardExp(officer, exp, cityId);
        return exp;
    }

    /** 更新战报 payload：复用前端战报字段，标注零战损与积分。 */
    private void updateReport(long reportId, BattleSnapshot snap, BattleEngine.Result r,
                              String result, int attacks, long damage, long officerExpGain) {
        try {
            Map<String, Object> p = new LinkedHashMap<>();
            p.put("winner", "SUCCESS".equals(result) ? "ATTACKER" : "DEFENDER");
            p.put("totalRounds", r.totalRounds);
            p.put("battlefield", r.battlefield);
            p.put("panels", r.panels);
            p.put("rounds", r.rounds);
            p.put("lossReport", r.lossReport);
            p.put("defenderName", snap.defender.name);
            p.put("activityName", ACTIVITY_NAME);
            p.put("phantomBody", BODY_LABEL);
            p.put("actionType", REPORT_TYPE_CONQUER);
            p.put("phantom", true);
            p.put("phantomResult", result);
            p.put("phantomAttacks", attacks);
            p.put("phantomDamage", damage);
            p.put("officerExpGain", officerExpGain);
            p.put("phantomNote", "域外幻影：零战损，去多少兵回多少兵；仅身体（城墙）受真实伤害计分");
            List<Map<String, Object>> aUnits = new ArrayList<>();
            for (BattleSnapshot.Unit u : snap.attacker.units) {
                aUnits.add(Map.of("type", u.troopType,
                        "name", GameConfigHolder.troop(u.troopType).name,
                        "count", u.count,
                        "loss", r.attackerLossByType.getOrDefault(u.troopType, 0L),
                        "survived", u.count));
            }
            p.put("attacker", aUnits);
            Map<String, Object> live = new LinkedHashMap<>();
            live.put("status", "FINISHED");
            live.put("phase", "FINISHED");
            live.put("round", r.totalRounds);
            live.put("winner", r.winner);
            p.put("live", live);
            reportMapper.updatePayload(reportId, MAPPER.writeValueAsString(p));
        } catch (Exception ex) {
            log.error("域外黑洞战报更新失败 reportId={}", reportId, ex);
        }
    }

    /** 构造域外幻影快照：身体=无限血城墙，四肢=玩家40%兵力随机兵种，属性平均，科技折半，随机技能池，随机阵法。 */
    private BattleSnapshot buildSnapshot(long playerId, CityMapper.City city,
                                         List<BattleSnapshot.Unit> atkUnits, OfficerMapper.Officer officer,
                                         Integer formationId, GameConfigHolder.PhantomConfig c, long seed) {
        BattleSnapshot snap = new BattleSnapshot();
        snap.conquest = true;
        snap.maxRounds = c.maxRounds;
        snap.attackerOfficerId = officer == null ? null : officer.id;
        snap.attacker = BattleSnapshot.side("进攻方", atkUnits,
                formationId == null ? 0 : Math.max(0, Math.min(8, formationId)),
                formationLevel(playerId, formationId, c));
        snap.attacker.raceId = raceBonusService.raceIdOf(playerId); // 幻影无种族，只吃玩家自身加成

        // 玩家带队军官（仅进攻方加成）
        if (officer != null) {
            BattleSnapshot.Officer of = new BattleSnapshot.Officer();
            of.name = (officer.nickname != null && !officer.nickname.isBlank() ? officer.nickname : officer.name);
            of.mil = officer.mil; of.scholar = officer.scholar; of.logi = officer.logi;
            of.skills = parseSkills(officer.skills);
            snap.attacker.officer = of;
        }
        Map<String, Integer> atkTechs = new HashMap<>();
        for (int tid = 6; tid <= 10; tid++) {
            int lv = techEffectService.effectiveLevel(city, tid);
            atkTechs.put(tid == 6 ? "武器" : tid == 7 ? "装甲" : tid == 8 ? "火控" : tid == 9 ? "推进" : "生命", lv);
        }
        snap.attacker.techs = atkTechs;

        // 幻影科技：玩家最高军事科技 / 2 向下取整
        int maxTech = 0;
        for (int lv : atkTechs.values()) maxTech = Math.max(maxTech, lv);
        int phantomTech = Math.max(0, maxTech) / Math.max(1, c.techDivisor);
        Map<String, Integer> defTechs = new HashMap<>();
        for (String k : List.of("武器", "装甲", "火控", "推进", "生命")) defTechs.put(k, phantomTech);

        // 四肢：兵力=玩家总兵力×40%，随机分配到 4 支，兵种系随机，属性取玩家原始兵种属性平均
        long total = atkUnits.stream().mapToLong(u -> u.count).sum();
        long limbsTotal = limbTotal(total, c);
        List<BattleSnapshot.Unit> limbs = buildLimbs(atkUnits, limbsTotal, c.limbCount);

        // 随机阵法（id 1~8，等级 1~5）
        int defFormation = 1 + ThreadLocalRandom.current().nextInt(8);
        int defFormationLevel = c.formationLevelMin
                + ThreadLocalRandom.current().nextInt(Math.max(1, c.formationLevelMax - c.formationLevelMin + 1));

        BattleSnapshot.Side def = BattleSnapshot.side(DEFENDER_NAME, limbs, defFormation, defFormationLevel);
        def.raceId = dailyRaceId(); // 全服当天同一个幻影种族
        def.techs = defTechs;
        // 幻影军官三维与进攻方一致（技能仍由 PhantomBattleEngine 每回合随机注入）
        BattleSnapshot.Officer phantomOfficer = new BattleSnapshot.Officer();
        phantomOfficer.name = DEFENDER_NAME;
        BattleSnapshot.Officer ao = snap.attacker.officer;
        phantomOfficer.mil = ao == null ? 0 : ao.mil;
        phantomOfficer.scholar = ao == null ? 0 : ao.scholar;
        phantomOfficer.logi = ao == null ? 0 : ao.logi;
        phantomOfficer.skills = new ArrayList<>();
        def.officer = phantomOfficer;
        def.wallHp = c.wallHp;       // 躯体：无限血
        def.wallArmor = c.wallArmor; // 躯体：0 护甲
        def.wallLabel = BODY_LABEL;
        snap.defender = def;

        // 技能池在 start() 中按四肢兵种系计算后注入 PhantomBattleEngine（快照无法传引擎参数）。
        return snap;
    }

    /** 玩家带队阵法等级（取玩家已学，缺省 1）。 */
    private int formationLevel(long playerId, Integer formationId, GameConfigHolder.PhantomConfig c) {
        return 1;
    }

    /** 四肢：随机兵种系（陆/海/空）+ 兵力随机分配（每支至少 1），属性=玩家原始兵种属性按种类平均。 */
    private List<BattleSnapshot.Unit> buildLimbs(List<BattleSnapshot.Unit> atkUnits, long limbTotal, int count) {
        // 玩家原始兵种属性平均（按兵种种类去重平均，不是按兵力加权）
        Set<Integer> types = new LinkedHashSet<>();
        for (BattleSnapshot.Unit u : atkUnits) types.add(u.troopType);
        double atk = 0, armor = 0, speed = 0, hp = 0, range = 0;
        double vsG = 0, vsA = 0, vsS = 0, vsF = 0;
        for (int t : types) {
            GameConfigHolder.TroopDef d = GameConfigHolder.troop(t);
            atk += d.atk; armor += d.armor; speed += d.speed; hp += d.hp; range += d.range;
            vsG += d.vsGround; vsA += d.vsAir; vsS += d.vsSea; vsF += d.vsFort;
        }
        int n = Math.max(1, types.size());
        atk /= n; armor /= n; speed /= n; hp /= n; range /= n;
        vsG /= n; vsA /= n; vsS /= n; vsF /= n;

        // 兵力随机分配：每支先给 1，剩余随机分
        long[] counts = new long[count];
        long remain = limbTotal - count;
        for (int i = 0; i < count; i++) counts[i] = 1;
        java.util.Random rnd = new java.util.Random();
        for (int i = 0; i < count && remain > 0; i++) {
            long give = remain <= 1 ? remain : (long) (rnd.nextDouble() * (remain + 1));
            counts[i] += give; remain -= give;
        }

        // 各系兵种池（从配置读取，过滤掉卡车等非战斗单位）
        List<Integer> land = new ArrayList<>(), air = new ArrayList<>(), sea = new ArrayList<>();
        for (GameConfigHolder.TroopDef d : GameConfigHolder.troops()) {
            if (d.id == 3 || d.retired) continue; // 卡车不参战；软退役兵种不再进入幻影池
            if ("land".equals(d.category)) land.add(d.id);
            else if ("air".equals(d.category)) air.add(d.id);
            else if ("sea".equals(d.category)) sea.add(d.id);
        }
        List<List<Integer>> pools = List.of(land, air, sea);
        List<BattleSnapshot.Unit> limbs = new ArrayList<>();
        for (int i = 0; i < count; i++) {
            List<Integer> pool = pools.get(rnd.nextInt(pools.size()));
            if (pool.isEmpty()) pool = land.isEmpty() ? List.of(1) : land;
            int type = pool.get(rnd.nextInt(pool.size()));
            BattleSnapshot.Unit u = new BattleSnapshot.Unit();
            u.troopType = type; u.count = counts[i];
            // 只对外暴露「部位 + 兵种系」，不暴露具体兵种（属性仍按兵种系参与类型加成计算）
            u.label = LIMB_LABELS[i % LIMB_LABELS.length] + "【" + categoryLabel(type) + "】";
            // 属性覆盖为玩家原始兵种属性平均（引擎 prepareSide 读取，叠加科技/阵法）
            u.atkOverride = atk; u.armorOverride = armor; u.speedOverride = speed;
            u.hpOverride = hp; u.rangeOverride = range;
            u.vsGroundOverride = vsG; u.vsAirOverride = vsA; u.vsSeaOverride = vsS; u.vsFortOverride = vsF;
            limbs.add(u);
        }
        return limbs;
    }

    /** 兵种定义（未知兵种返回 null，避免客户端传非法 id 直接 500）。 */
    private GameConfigHolder.TroopDef troopOrNull(int type) {
        for (GameConfigHolder.TroopDef d : GameConfigHolder.troops()) {
            if (d.id == type) return d;
        }
        return null;
    }

    /** 兵种系中文名（对外只展示系别，不展示具体兵种）。 */
    private String categoryLabel(int troopType) {
        GameConfigHolder.TroopDef d = GameConfigHolder.troop(troopType);
        String c = d == null || d.category == null ? "" : d.category;
        return switch (c) {
            case "air" -> "空军";
            case "sea" -> "海军";
            default -> "陆军";
        };
    }

    /** 技能池：全部 12 技能 - 黑名单 - 与四肢兵种系无关的技能（5制空/6锋线突击/7舰阵）。 */
    private List<Integer> allowedSkills(List<BattleSnapshot.Unit> limbs, GameConfigHolder.PhantomConfig c) {
        Set<String> cats = new HashSet<>();
        for (BattleSnapshot.Unit u : limbs) {
            GameConfigHolder.TroopDef d = GameConfigHolder.troop(u.troopType);
            if (d != null && d.category != null) cats.add(d.category);
        }
        Set<Integer> black = new HashSet<>(c.skillBlacklist == null ? List.of() : c.skillBlacklist);
        List<Integer> out = new ArrayList<>();
        for (int id = 1; id <= 12; id++) {
            if (black.contains(id)) continue;
            if (id == 5 && !cats.contains("air")) continue;   // 制空：需空军
            if (id == 6 && !cats.contains("land")) continue;  // 锋线突击：需陆军
            if (id == 7 && !cats.contains("sea")) continue;   // 舰阵：需海军
            out.add(id);
        }
        return out;
    }

    private List<Map<String, Integer>> parseSkills(String json) {
        List<Map<String, Integer>> out = new ArrayList<>();
        try {
            com.fasterxml.jackson.databind.JsonNode arr = MAPPER.readTree(json == null ? "[]" : json);
            for (com.fasterxml.jackson.databind.JsonNode n : arr) {
                out.add(Map.of("id", n.path("id").asInt(), "level", n.path("level").asInt(1)));
            }
        } catch (Exception ignored) { }
        return out;
    }
}
