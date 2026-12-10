package com.ag.application;

import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.KouMapper;
import com.ag.infra.mapper.TileMapper;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.data.redis.core.StringRedisTemplate;
import org.springframework.stereotype.Service;

import java.time.Duration;
import java.time.OffsetDateTime;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ThreadLocalRandom;

/**
 * 寇 2h 重刷（13.4/13.6、TC-KOU-001）：
 * 到点 → Redis 锁（多实例只刷一次，TC-KOU-006）→ 四重随机（守军兵种/军官/阵法/城防，相互独立）
 * → 快照整体替换 + 满血复活 → ZADD 下一个 2h。
 * GM 手动重刷走同一方法（29-GM后台设计）。
 */
@Service
public class KouRespawnService {

    private static final Logger log = LoggerFactory.getLogger(KouRespawnService.class);
    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final KouMapper kouMapper;
    private final TileMapper tileMapper;
    private final StringRedisTemplate redis;

    public KouRespawnService(KouMapper kouMapper, TileMapper tileMapper, StringRedisTemplate redis) {
        this.kouMapper = kouMapper;
        this.tileMapper = tileMapper;
        this.redis = redis;
    }

    /** 扫描到期寇并重刷；返回处理数量（供监控指标 settle_duration 使用） */
    public int respawnDue(int limit) {
        List<KouMapper.Kou> due = kouMapper.findDue(OffsetDateTime.now(), limit);
        int done = 0;
        for (KouMapper.Kou kou : due) {
            if (respawnOne(kou.tileId)) done++;
        }
        return done;
    }

    /** GM 立即重刷入口（TC-GM-003）：与系统刷新同路径 */
    public boolean respawnOne(long tileId) {
        String lockKey = com.ag.infra.redis.RedisKeys.lockKouRespawn(tileId);
        Boolean locked = redis.opsForValue()
                .setIfAbsent(lockKey, "1", Duration.ofSeconds(120));
        if (locked == null || !locked) {
            return false; // 其他实例正在刷
        }
        try {
            KouMapper.Kou kou = kouMapper.findByTile(tileId);
            if (kou == null) return false;

            int level = kou.level;
            // 寇所在地块本身是平原，但沿海寇可从 2 格内的海洋获得海军编成。
            TileMapper.Tile tile = tileMapper.findById(tileId);
            boolean coastal = tile != null && tileMapper.existsSeaNear(tile.x, tile.y, 2);
            Map<String, Object> troops = randomTroops(level, coastal); // 沿海寇按混编池生成
            Map<String, Object> officer = randomOfficer(level);     // 随机军官
            // 阵法配置有效 id 为 1~8（0 为普通阵、由无阵法方使用）；nextInt(8) 只产出 1~8，
            // 避免生成越界的 9 —— 侦察结算 buildScoutIntel 用严格版 GameConfigHolder.formation()
            // 遇到 9 会抛「未知阵法」导致出征永久卡在 MOVING。
            int formationId = 1 + ThreadLocalRandom.current().nextInt(8); // 8 选 1 固定 1 级
            Map<String, Object> defense = randomDefense(level);     // 城防 15% 空间循环抽武器

            OffsetDateTime now = OffsetDateTime.now();
            kouMapper.respawn(tileId, MAPPER.writeValueAsString(troops),
                    MAPPER.writeValueAsString(officer), formationId,
                    MAPPER.writeValueAsString(defense), now.plusHours(2), coastal);
            return true;
        } catch (Exception e) {
            log.error("寇重刷失败 tileId={}", tileId, e);
            return false;
        } finally {
            redis.delete(lockKey);
        }
    }

    /** PVE 参战兵种：陆军/空军/海军，排除不参与战斗的卡车（3）与侦察机（9）。 */
    public static boolean isPveCombatUnit(int troopType) {
        if (troopType <= 0) return false;
        try {
            GameConfigHolder.TroopDef t = GameConfigHolder.troop(troopType);
            return ("land".equals(t.category) || "air".equals(t.category) || "sea".equals(t.category))
                    && !t.recon && !"卡车".equals(t.name);
        } catch (RuntimeException ex) {
            return false;
        }
    }

    /** 守军兵数：按可参战兵种循环抽兵累加（完整算法见 13.6）；战斗结算兜底复用（无寇记录野地） */
    public Map<String, Object> randomTroops(int level) {
        return randomTroops(level, false);
    }

    /**
     * 沿海寇：保证 25%~40% 兵力为海军，其余仍按陆地/空军池混编。
     * 寇所在地块是平原，因此海军来源是“周边 2 格内有海洋”的沿海标记。
     */
    public Map<String, Object> randomTroops(int level, boolean coastal) {
        Map<String, Object> m = new HashMap<>();
        ThreadLocalRandom r = ThreadLocalRandom.current();
        int lv = Math.max(1, Math.min(10, level));
        List<Integer> pool = new ArrayList<>();
        for (int id : WILDLAND_POOLS[lv - 1]) pool.add(id);
        if (pool.isEmpty()) pool.add(1);
        long total = KOU_COUNTS[lv - 1][0]
                + r.nextLong(KOU_COUNTS[lv - 1][1]
                - KOU_COUNTS[lv - 1][0] + 1);
        if (coastal) {
            int[] seaPool = COASTAL_SEA_POOLS[lv - 1];
            int seaType = seaPool[r.nextInt(seaPool.length)];
            long seaCount = Math.max(1, Math.round(total * (0.25 + r.nextDouble() * 0.15)));
            seaCount = Math.min(total, seaCount);
            m.put(String.valueOf(seaType), seaCount);
            total -= seaCount;
        }
        while (total > 0) {
            int type = pool.get(r.nextInt(pool.size()));
            long cap = Math.min(total, 100L);
            long n = 1 + r.nextLong(cap);
            m.merge(String.valueOf(type), n, (a, b) -> ((Number) a).longValue() + ((Number) b).longValue());
            total -= n;
        }
        return m;
    }

    /** 沿海寇海军池：按等级递进，保证沿海寇至少有海军参与。 */
    private static final int[][] COASTAL_SEA_POOLS = {
            {13, 14}, {13, 14}, {14, 15}, {15, 16}, {16, 17},
            {16, 17}, {17}, {17}, {17}, {17}
    };

    /** 寇守军兵力区间（13.6）：与野地守军分开，1 级 2,000~2,500。 */
    private static final long[][] KOU_COUNTS = {
            {2_000, 2_500}, {3_500, 4_500}, {6_000, 7_500}, {9_000, 11_000}, {12_000, 15_000},
            {14_000, 17_000}, {15_000, 19_000}, {15_000, 20_000}, {27_800, 37_000}, {51_300, 68_500}
    };

    /**
     * 野地守军基础兵数区间（第一章守军生成表）。
     * 野地与寇分开：野地在减半基础上再整体 ×1.25；寇仍走 {@link #KOU_COUNTS}。
     * 3 级起再乘 {@link #wildlandStrengthMultiplier(int)}，基础值 10 级为 9,375~12,500。
     */
    private static final long[][] WILDLAND_COUNTS = {
            {19, 31}, {34, 56}, {63, 106}, {119, 200}, {219, 375},
            {406, 688}, {750, 1_250}, {1_375, 2_313}, {2_500, 4_375}, {9_375, 12_500}
    };

    /**
     * 野地兵力政策（游戏委员会 2026-12-07）：3~6 级 +50%，7~9 级 +80%，10 级 +100%；
     * 1~2 级维持原值。只影响无主野地，不影响寇据点。
     */
    private static double wildlandStrengthMultiplier(int level) {
        if (level <= 2) return 1.0;
        if (level <= 6) return 1.5;
        if (level <= 9) return 1.8;
        return 2.0;
    }

    /** 野地守军按等级逐级开放兵种：高等级会淘汰低阶兵，L9 起最低为突击炮，L10 只保留重型/高阶兵。 */
    private static final int[][] WILDLAND_POOLS = {
            {1, 19},
            {1, 19, 4},
            {19, 4},
            {19, 4, 6},
            {4, 6, 7, 10},
            {6, 7, 8, 10, 11},
            {6, 7, 8, 10, 11},
            {6, 7, 8, 10, 11},
            {6, 7, 8, 10, 11},
            {7, 8, 10, 11}
    };

    /** 海洋野地守军池（01 §4）：只刷海军 + 空军，按等级逐级开放，与陆地池分开。 */
    private static final int[][] OCEAN_WILDLAND_POOLS = {
            {13, 14},
            {13, 14, 10},
            {13, 14, 15, 10},
            {15, 16, 10, 11},
            {15, 16, 11},
            {15, 16, 11},
            {16, 17, 11},
            {16, 17, 11},
            {16, 17, 11},
            {16, 17, 11}
    };

    /** 野地守军科技：1~5 级无科技，6~10 级为 Lv1~Lv5（低于寇的满科技）。 */
    public static int wildlandTechLevel(int level) {
        int lv = Math.max(1, Math.min(10, level));
        return lv <= 5 ? 0 : lv - 5;
    }

    /** 野地守军兵种上限：6 级以上最多 4 个，1~5 级最多 2 个。 */
    public static int wildlandMaxTroopTypes(int level) {
        int lv = Math.max(1, Math.min(10, level));
        return lv >= 6 ? 4 : 2;
    }

    /** 野地守军总兵力区间（已含 3 级起的新政策），供地图弹窗预览与实际生成共用。 */
    public static long[] wildlandTroopRange(int level) {
        int lv = Math.max(1, Math.min(10, level));
        long[] base = WILDLAND_COUNTS[lv - 1];
        double mult = wildlandStrengthMultiplier(lv);
        if (mult == 1.0) return base.clone();
        return new long[]{Math.round(base[0] * mult), Math.round(base[1] * mult)};
    }

    /**
     * 按野地等级生成守军：总兵力取减半后再 ×1.25、并按 3 级起新政加成的区间，先随机选出 N 个不同兵种，
     * 再把总兵力随机切成 N 份（每份至少 1）；兵种满了以后只随机数字。
     * 6 级以上 N≤4，1~5 级 N≤2；步兵只允许 1~2 级；机器狗作为新的低阶装甲兵进入野地池。寇不使用此方法。
     */
    public Map<String, Object> randomWildlandTroops(int level) {
        return randomWildlandTroops(level, 1);
    }

    /**
     * 按野地等级和地形生成守军。海洋（3/7/8）只从海军 + 空军池取兵；
     * 陆地仍使用陆军 + 空军池，保持 1~5 级最多 2 种、6~10 级最多 4 种。
     */
    public Map<String, Object> randomWildlandTroops(int level, int terrain) {
        int lv = Math.max(1, Math.min(10, level));
        boolean ocean = isOceanTerrain(terrain);
        long[] range = wildlandTroopRange(lv);
        ThreadLocalRandom r = ThreadLocalRandom.current();
        long total = range[0] + r.nextLong(range[1] - range[0] + 1);

        List<Integer> candidates = new ArrayList<>();
        for (int id : (ocean ? OCEAN_WILDLAND_POOLS : WILDLAND_POOLS)[lv - 1]) candidates.add(id);
        if (!ocean && lv >= 3) candidates.removeIf(id -> id == 1); // 步兵只允许陆地 1~2 级野地出现
        if (candidates.isEmpty()) candidates.add(ocean ? 13 : (lv >= 3 ? 19 : 1));
        Collections.shuffle(candidates, r);
        int typeCount = Math.min(wildlandMaxTroopTypes(lv), candidates.size());

        Map<String, Object> m = new HashMap<>();
        if (total < typeCount) {
            for (int i = 0; i < total; i++) m.put(String.valueOf(candidates.get(i)), 1L);
            return m;
        }
        long[] shares = randomShares(total, typeCount, r);
        for (int i = 0; i < typeCount; i++) {
            m.put(String.valueOf(candidates.get(i)), shares[i]);
        }
        return m;
    }

    /** 把总数随机拆成 n 份正整数，并打乱顺序，避免第一兵种永远拿最多。 */
    private static long[] randomShares(long total, int n, ThreadLocalRandom r) {
        long[] shares = new long[n];
        long remaining = total;
        for (int i = 0; i < n; i++) {
            int left = n - i - 1;
            if (left == 0) {
                shares[i] = remaining;
                break;
            }
            long max = remaining - left; // 给后面的每份至少留 1
            long share = 1 + r.nextLong(Math.max(1, max));
            shares[i] = share;
            remaining -= share;
        }
        for (int i = n - 1; i > 0; i--) {
            int j = r.nextInt(i + 1);
            long tmp = shares[i];
            shares[i] = shares[j];
            shares[j] = tmp;
        }
        return shares;
    }

    /** 低等级旧快照兼容：只保留该等级已开放的兵种（默认陆地）。 */
    public static boolean isWildlandTroopAllowed(int troopType, int level) {
        return isWildlandTroopAllowed(troopType, level, 1);
    }

    /** 按地形校验守军快照：海洋只允许海军/空军池，陆地只允许陆军/空军池。 */
    public static boolean isWildlandTroopAllowed(int troopType, int level, int terrain) {
        int lv = Math.max(1, Math.min(10, level));
        boolean ocean = isOceanTerrain(terrain);
        if (!ocean && lv >= 3 && troopType == 1) return false;
        for (int id : (ocean ? OCEAN_WILDLAND_POOLS : WILDLAND_POOLS)[lv - 1]) {
            if (id == troopType) return true;
        }
        return false;
    }

    /** 海洋类地形：海洋 3 / 海底森林 7 / 海底油田 8。 */
    public static boolean isOceanTerrain(int terrain) {
        return terrain == 3 || terrain == 7 || terrain == 8;
    }

    /** 随机临时军官（13.12）：野地/寇守军指挥官，战斗结算兜底复用；技能按 07 §5.3 星级表生成 */
    public Map<String, Object> randomOfficer(int level) {
        Map<String, Object> m = new HashMap<>();
        ThreadLocalRandom r = ThreadLocalRandom.current();
        m.put("name", "寇将·" + (char) ('甲' + r.nextInt(10)) + (level));
        int star = Math.min(5, 1 + level / 2);
        m.put("star", star);
        m.put("str", 10 + level * 8);
        m.put("wis", 10 + level * 5);
        m.put("lead", 10 + level * 8);
        int count = 0;
        if (star <= 3) {
            count = r.nextInt(100) < new int[]{5, 10, 20}[star - 1] ? 1 : 0;
        } else {
            count = 1;
            if (star == 4 && r.nextInt(100) < 20) count++;
            if (star == 5) {
                if (r.nextInt(100) < 40) count++;
                if (r.nextInt(100) < 15) count++;
            }
        }
        List<Integer> pool = new ArrayList<>();
        for (int i = 1; i <= OfficerService.SKILLS.length; i++) pool.add(i);
        java.util.Collections.shuffle(pool, r);
        List<Map<String, Object>> skills = new ArrayList<>();
        for (int i = 0; i < Math.min(3, count); i++) {
            skills.add(Map.of("id", pool.get(i), "level", 1));
        }
        m.put("skills", skills);
        return m;
    }

    /** 城防规模（04 表 / 13 章）：按等级分布 5 类城防武器，城墙等级 = 寇等级；战斗结算兜底复用 */
    public Map<String, Object> randomDefense(int level) {
        Map<String, Object> m = new HashMap<>();
        m.put("wallLevel", level);
        Map<String, Integer> weapons = new java.util.LinkedHashMap<>();
        weapons.put("碉堡", level * 150);
        weapons.put("反坦克炮", level * 250);
        weapons.put("防空炮", level * 250);
        weapons.put("榴弹炮阵地", level * 200);
        weapons.put("岸防导弹", level * 50);
        m.put("weapons", weapons);
        return m;
    }
}
