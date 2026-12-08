package com.ag.application;

import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.ItemMapper;
import com.ag.infra.mapper.PhantomMapper;
import com.ag.infra.mapper.PlayerMapper;
import com.ag.infra.mapper.ProductionMapper;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.time.LocalDate;
import java.time.OffsetDateTime;
import java.time.ZoneId;
import java.util.*;
import java.util.concurrent.ThreadLocalRandom;

/**
 * 域外黑洞结算：
 * - 返程到点：全额还兵（零战损）+ 发参与奖；
 * - 每日 10:00：按战斗结束时刻归属的游戏日聚合积分/伤害榜，发排名奖，写榜单快照（幂等）。
 */
@Service
public class PhantomRankService {

    private static final Logger log = LoggerFactory.getLogger(PhantomRankService.class);
    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final PhantomMapper phantomMapper;
    private final ProductionMapper productionMapper;
    private final ItemMapper itemMapper;
    private final PlayerMapper playerMapper;
    private final com.ag.infra.mapper.ReportMapper reportMapper;

    public PhantomRankService(PhantomMapper phantomMapper, ProductionMapper productionMapper,
                              ItemMapper itemMapper, PlayerMapper playerMapper,
                              com.ag.infra.mapper.ReportMapper reportMapper) {
        this.phantomMapper = phantomMapper;
        this.productionMapper = productionMapper;
        this.itemMapper = itemMapper;
        this.playerMapper = playerMapper;
        this.reportMapper = reportMapper;
    }

    private GameConfigHolder.PhantomConfig cfg() { return GameConfigHolder.phantomConfig(); }

    /** 返程任务：扫描到点的返程，全额还兵 + 发参与奖。 */
    @Transactional
    public int settleReturns(int limit) {
        int recovered = phantomMapper.recoverFinishedPending();
        if (recovered > 0) log.info("域外黑洞恢复已结束但未结算的返程 {} 笔", recovered);
        List<PhantomMapper.ReturnRow> rows = phantomMapper.dueReturns(limit);
        int done = 0;
        for (PhantomMapper.ReturnRow row : rows) {
            if (phantomMapper.markGranted(row.id) == 0) continue; // 幂等抢占
            // 零战损：把出征时扣掉的兵全额还回出发城市
            // 出征编成在战报里以 attacker 快照保存，这里按流水记录的比例还原各兵种。
            // 为避免额外表，还兵走「按出征 snapshot 还原」——由 PhantomService 在 finishHook 前已写 attacker 快照，
            // 这里读取 report payload 的 attacker 列表重建。
            restoreUnits(row);
            grantParticipation(row.playerId);
            done++;
        }
        if (done > 0) log.info("域外黑洞返程结算 {} 笔", done);
        return done;
    }

    /** 从战报 attacker 快照还原出征兵（每兵种 count 即出发兵数，survived 也写的是原数）。 */
    private void restoreUnits(PhantomMapper.ReturnRow row) {
        if (row.reportId == null) return;
        try {
            String payload = reportPayload(row.reportId);
            if (payload == null) return;
            com.fasterxml.jackson.databind.JsonNode root = MAPPER.readTree(payload);
            com.fasterxml.jackson.databind.JsonNode arr = root.path("attacker");
            boolean fromLive = false;
            if (!arr.isArray()) {
                arr = root.path("live").path("state").path("units");
                fromLive = true;
            }
            if (!arr.isArray()) return;
            for (com.fasterxml.jackson.databind.JsonNode u : arr) {
                if (fromLive && !"进攻方".equals(u.path("side").asText())) continue;
                int type = u.path("type").asInt();
                if (type <= 0) type = u.path("troopType").asInt();
                long count = u.path("count").asLong();
                if (fromLive) {
                    long start = u.path("startCount").asLong(0);
                    if (start > 0) count = start;
                }
                if (type > 0 && count > 0) productionMapper.addUnits(row.cityId, type, count);
            }
        } catch (Exception ex) {
            log.error("域外黑洞还兵失败 reportId={} cityId={}", row.reportId, row.cityId, ex);
        }
    }

    /** 通过 ReportMapper 查询 payload。 */
    private String reportPayload(long reportId) {
        com.ag.infra.mapper.ReportMapper.ReportRow row = reportMapper.findById(reportId);
        return row == null ? null : row.payload;
    }

    /** 参与奖：从配置随机的道具直接入包。 */
    private void grantParticipation(long playerId) {
        List<GameConfigHolder.RewardDef> rewards = cfg().participationRewards;
        if (rewards == null) return;
        for (GameConfigHolder.RewardDef r : rewards) {
            int count = r.itemType > 0 && r.count > 0 ? r.count
                    : (r.min > 0 ? r.min + ThreadLocalRandom.current().nextInt(Math.max(1, r.max - r.min + 1)) : 0);
            if (count > 0 && r.itemType > 0) itemMapper.grant(playerId, r.itemType, count);
        }
    }

    /** 10:00 结算：结算「昨天」游戏日（10:00 前结束的战斗归属前一天）。 */
    @Transactional
    public Map<String, Object> settleRank() {
        ZoneId zone = ZoneId.of(cfg().timezone == null ? "Asia/Shanghai" : cfg().timezone);
        LocalDate yesterday = OffsetDateTime.now().atZoneSameInstant(zone).toLocalDate().minusDays(1);
        return settleRankOf(yesterday);
    }

    /** 幂等：重复结算同一天不会产生重复奖励（榜单 UPSERT + 明细 reward_items 覆盖）。 */
    public Map<String, Object> settleRankOf(LocalDate day) {
        List<PhantomMapper.ScoreRow> scores = phantomMapper.scoresOfDay(day);
        // 按玩家聚合：积分=身体命中次数之和，伤害=伤害之和，次数=战斗次数
        Map<Long, int[]> agg = new LinkedHashMap<>(); // [attacks, battles]
        Map<Long, Long> dmg = new LinkedHashMap<>();
        for (PhantomMapper.ScoreRow s : scores) {
            int[] a = agg.computeIfAbsent(s.playerId, k -> new int[2]);
            a[0] += s.attacks; a[1] += 1;
            dmg.merge(s.playerId, s.damage, Long::sum);
        }
        // 排序：积分降序 → 伤害降序 → 玩家 id 升序
        List<Long> order = new ArrayList<>(agg.keySet());
        order.sort((x, y) -> {
            int c = Integer.compare(agg.get(y)[0], agg.get(x)[0]);
            if (c != 0) return c;
            c = Long.compare(dmg.getOrDefault(y, 0L), dmg.getOrDefault(x, 0L));
            return c != 0 ? c : Long.compare(x, y);
        });
        int rank = 0, prevAttacks = -1;
        long prevDamage = -1;
        int granted = 0;
        for (int i = 0; i < order.size(); i++) {
            long pid = order.get(i);
            int attacks = agg.get(pid)[0];
            long damage = dmg.getOrDefault(pid, 0L);
            // 并列同名次（积分+伤害都相同）
            if (attacks != prevAttacks || damage != prevDamage) { rank = i + 1; prevAttacks = attacks; prevDamage = damage; }
            List<GameConfigHolder.RewardDef> rewards = rewardsFor(rank);
            String rewardJson = "[]";
            try { rewardJson = MAPPER.writeValueAsString(rewards); } catch (Exception ignored) { }
            phantomMapper.upsertRank(day, pid, rank, attacks, damage, agg.get(pid)[1], rewardJson);
            // 发奖幂等：只有首次结算能抢到（重复结算/重启补算不会重复发放）。
            if (phantomMapper.claimReward(day, pid) == 0) continue;
            for (GameConfigHolder.RewardDef r : rewards) {
                int count = r.itemType > 0 && r.count > 0 ? r.count
                        : (r.min > 0 ? r.min + ThreadLocalRandom.current().nextInt(Math.max(1, r.max - r.min + 1)) : 0);
                if (count > 0 && r.itemType > 0) itemMapper.grant(pid, r.itemType, count);
            }
            granted++;
        }
        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("gameDay", day.toString());
        ret.put("players", order.size());
        ret.put("granted", granted);
        log.info("域外黑洞榜单结算 gameDay={} 玩家{} 发奖{}", day, order.size(), granted);
        return ret;
    }

    private List<GameConfigHolder.RewardDef> rewardsFor(int rank) {
        List<GameConfigHolder.RankRewardDef> tiers = cfg().rankRewards;
        if (tiers == null) return List.of();
        for (GameConfigHolder.RankRewardDef tier : tiers) {
            if (rank >= tier.minRank && (tier.maxRank <= 0 || rank <= tier.maxRank)) {
                return tier.rewards == null ? List.of() : tier.rewards;
            }
        }
        return List.of();
    }

    /** 榜单查询。 */
    public Map<String, Object> rank(long playerId, String dayStr, int page, int size) {
        ZoneId zone = ZoneId.of(cfg().timezone == null ? "Asia/Shanghai" : cfg().timezone);
        LocalDate day = dayStr == null || dayStr.isBlank()
                ? currentGameDay(zone)
                : LocalDate.parse(dayStr);
        int p = Math.max(1, page), s = Math.max(1, Math.min(100, size));
        // 今日榜从 phantom_battle 实时聚合；昨日及更早读 10:00 结算后的快照。
        if (day.equals(currentGameDay(zone))) {
            return liveRank(playerId, day, p, s);
        }
        List<Map<String, Object>> list = new ArrayList<>();
        for (PhantomMapper.RankRow r : phantomMapper.rankPage(day, s, (p - 1) * s)) {
            PlayerMapper.Player pl = playerMapper.findById(r.playerId);
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("rank", r.rankNo);
            m.put("playerId", r.playerId);
            m.put("username", pl == null ? "玩家" + r.playerId : pl.username);
            m.put("attacks", r.attacks);
            m.put("damage", r.damage);
            m.put("battles", r.battles);
            m.put("me", r.playerId == playerId);
            list.add(m);
        }
        PhantomMapper.RankRow mine = phantomMapper.myRank(day, playerId);
        Map<String, Object> me = new LinkedHashMap<>();
        if (mine != null) {
            me.put("rank", mine.rankNo); me.put("attacks", mine.attacks);
            me.put("damage", mine.damage); me.put("battles", mine.battles);
        }
        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("gameDay", day.toString());
        ret.put("page", p); ret.put("size", s);
        ret.put("total", phantomMapper.rankCount(day));
        ret.put("list", list);
        ret.put("me", me.isEmpty() ? null : me);
        return ret;
    }

    /** 活动游戏日：按 phantom.resetHour 划分，未结算的今日榜直接由 phantom_battle 聚合。 */
    private LocalDate currentGameDay(ZoneId zone) {
        java.time.ZonedDateTime z = OffsetDateTime.now().atZoneSameInstant(zone);
        return z.getHour() < cfg().resetHour ? z.toLocalDate().minusDays(1) : z.toLocalDate();
    }

    private Map<String, Object> liveRank(long playerId, LocalDate day, int p, int s) {
        List<PhantomMapper.ScoreRow> scores = phantomMapper.scoresOfDay(day);
        Map<Long, int[]> agg = new LinkedHashMap<>(); // [attacks, battles]
        Map<Long, Long> dmg = new LinkedHashMap<>();
        for (PhantomMapper.ScoreRow score : scores) {
            int[] a = agg.computeIfAbsent(score.playerId, k -> new int[2]);
            a[0] += score.attacks;
            a[1] += 1;
            dmg.merge(score.playerId, score.damage, Long::sum);
        }
        List<Long> order = new ArrayList<>(agg.keySet());
        order.sort((x, y) -> {
            int c = Integer.compare(agg.get(y)[0], agg.get(x)[0]);
            if (c != 0) return c;
            c = Long.compare(dmg.getOrDefault(y, 0L), dmg.getOrDefault(x, 0L));
            return c != 0 ? c : Long.compare(x, y);
        });
        Map<Long, Integer> ranks = new HashMap<>();
        int rank = 0, prevAttacks = -1;
        long prevDamage = -1;
        for (int i = 0; i < order.size(); i++) {
            long pid = order.get(i);
            int attacks = agg.get(pid)[0];
            long damage = dmg.getOrDefault(pid, 0L);
            if (attacks != prevAttacks || damage != prevDamage) {
                rank = i + 1;
                prevAttacks = attacks;
                prevDamage = damage;
            }
            ranks.put(pid, rank);
        }
        List<Map<String, Object>> list = new ArrayList<>();
        int from = (p - 1) * s;
        for (int i = from; i < Math.min(order.size(), from + s); i++) {
            long pid = order.get(i);
            PlayerMapper.Player pl = playerMapper.findById(pid);
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("rank", ranks.get(pid));
            m.put("playerId", pid);
            m.put("username", pl == null ? "玩家" + pid : pl.username);
            m.put("attacks", agg.get(pid)[0]);
            m.put("damage", dmg.getOrDefault(pid, 0L));
            m.put("battles", agg.get(pid)[1]);
            m.put("me", pid == playerId);
            list.add(m);
        }
        Map<String, Object> me = new LinkedHashMap<>();
        Integer myRank = ranks.get(playerId);
        if (myRank != null) {
            me.put("rank", myRank);
            me.put("attacks", agg.get(playerId)[0]);
            me.put("damage", dmg.getOrDefault(playerId, 0L));
            me.put("battles", agg.get(playerId)[1]);
        }
        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("gameDay", day.toString());
        ret.put("page", p);
        ret.put("size", s);
        ret.put("total", order.size());
        ret.put("list", list);
        ret.put("me", me.isEmpty() ? null : me);
        ret.put("live", true);
        return ret;
    }
}
