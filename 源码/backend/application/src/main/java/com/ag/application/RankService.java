package com.ag.application;

import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.JewelMapper;
import com.ag.infra.mapper.PlayerMapper;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;

/**
 * 官职与品级（12.3 / 12.4）：玩家级进度，只解锁可拥有城市名额，不加成产出/战斗。
 * 从九品 rankCode=1 → 正一品 rankCode=18；逐级提交珠宝，不可跳级、不可回退、无失败。
 */
@Service
public class RankService {

    private static final String[] NAMES = {
            "从九品", "正九品", "从八品", "正八品", "从七品", "正七品",
            "从六品", "正六品", "从五品", "正五品", "从四品", "正四品",
            "从三品", "正三品", "从二品", "正二品", "从一品", "正一品"
    };

    /** 与品级一一对应的可拥有城市名额：从品不增，正品 +1。 */
    private static final int[] CITY_SLOTS = {
            1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10
    };

    /** 升到下一品所需珠宝：type, count 交替；最后一级为空。 */
    private static final int[][] NEXT_COSTS = {
            {1, 10},
            {2, 5},
            {1, 3, 2, 2},
            {3, 6, 1, 4},
            {2, 6, 3, 4},
            {1, 12, 2, 8},
            {3, 12, 1, 8},
            {4, 20, 2, 20},
            {5, 20, 3, 20},
            {1, 30, 2, 30, 3, 20},
            {4, 30, 5, 30, 2, 20},
            {3, 100, 1, 80, 4, 60},
            {5, 100, 2, 80, 3, 60},
            {4, 250, 5, 200, 1, 150},
            {3, 250, 4, 200, 2, 150},
            {5, 600, 3, 500, 1, 400},
            {1, 300, 2, 300, 3, 300, 4, 300, 5, 300},
            {}
    };

    /** 官名查询（官职榜等外部展示复用）；越界按 1~18 收敛。 */
    public static String rankName(int code) {
        int c = Math.max(1, Math.min(NAMES.length, code));
        return NAMES[c - 1];
    }

    private final PlayerMapper playerMapper;
    private final JewelMapper jewelMapper;
    private final CityMapper cityMapper;

    public RankService(PlayerMapper playerMapper, JewelMapper jewelMapper, CityMapper cityMapper) {
        this.playerMapper = playerMapper;
        this.jewelMapper = jewelMapper;
        this.cityMapper = cityMapper;
    }

    /** 当前官职、下一级奖励、升品消耗与持有量。 */
    public Map<String, Object> view(long playerId) {
        PlayerMapper.Player player = playerMapper.findById(playerId);
        if (player == null) throw new BizException(ErrorCode.UNAUTHORIZED);
        int code = clampCode(player.rankCode);
        int cityCount = cityMapper.countByPlayer(playerId);
        Map<Integer, Integer> owned = ownedJewels(playerId);

        Map<String, Object> data = new LinkedHashMap<>();
        data.put("rankCode", code);
        data.put("rankName", NAMES[code - 1]);
        data.put("citySlots", CITY_SLOTS[code - 1]);
        data.put("cityCount", cityCount);
        data.put("maxRank", code >= NAMES.length);

        if (code < NAMES.length) {
            int nextCode = code + 1;
            int nextSlots = CITY_SLOTS[nextCode - 1];
            int gain = nextSlots - CITY_SLOTS[code - 1];
            List<Map<String, Object>> costs = costDtos(NEXT_COSTS[code - 1], owned);
            boolean canPromote = costs.stream().allMatch(c -> (boolean) c.get("enough"));
            List<String> missing = new ArrayList<>();
            for (Map<String, Object> c : costs) {
                if (!(boolean) c.get("enough")) {
                    int need = ((Number) c.get("need")).intValue();
                    int have = ((Number) c.get("owned")).intValue();
                    missing.add(c.get("name") + " 缺 " + (need - have) + " 颗");
                }
            }
            data.put("nextRankCode", nextCode);
            data.put("nextRankName", NAMES[nextCode - 1]);
            data.put("nextCitySlots", nextSlots);
            data.put("citySlotGain", gain);
            data.put("rewardText", gain > 0
                    ? "可拥有城市名额 +" + gain + "（最多 " + nextSlots + " 座）"
                    : "可拥有城市名额不变（仍为 " + nextSlots + " 座）");
            data.put("cost", costs);
            data.put("canPromote", canPromote);
            data.put("reason", canPromote ? null : "珠宝不足：" + String.join("、", missing));
        } else {
            data.put("rewardText", null);
            data.put("cost", List.of());
            data.put("canPromote", false);
            data.put("reason", "已至正一品（最高官职），无法继续晋升");
        }

        List<Map<String, Object>> ranks = new ArrayList<>();
        for (int i = 0; i < NAMES.length; i++) {
            Map<String, Object> r = new LinkedHashMap<>();
            r.put("code", i + 1);
            r.put("name", NAMES[i]);
            r.put("citySlots", CITY_SLOTS[i]);
            ranks.add(r);
        }
        data.put("ranks", ranks);
        return data;
    }

    /** 晋升一品：扣当前品级所需珠宝，立即生效；不消耗黄金/资源/人口。 */
    @Transactional
    public Map<String, Object> promote(long playerId) {
        PlayerMapper.Player player = playerMapper.lockById(playerId);
        if (player == null) throw new BizException(ErrorCode.UNAUTHORIZED);
        int code = clampCode(player.rankCode);
        if (code >= NAMES.length) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "已至正一品，无法继续晋升");
        }

        Map<Integer, Integer> owned = ownedJewels(playerId);
        List<Map<String, Object>> costs = costDtos(NEXT_COSTS[code - 1], owned);
        List<String> missing = new ArrayList<>();
        for (Map<String, Object> c : costs) {
            if (!(boolean) c.get("enough")) {
                missing.add(c.get("name") + " 缺 "
                        + (((Number) c.get("need")).intValue() - ((Number) c.get("owned")).intValue()) + " 颗");
            }
        }
        if (!missing.isEmpty()) {
            throw new BizException(ErrorCode.RESOURCE_SHORTAGE, "升品珠宝不足：" + String.join("、", missing));
        }
        for (Map<String, Object> c : costs) {
            int type = ((Number) c.get("type")).intValue();
            int need = ((Number) c.get("need")).intValue();
            if (jewelMapper.consume(playerId, type, need) == 0) {
                throw new BizException(ErrorCode.RESOURCE_SHORTAGE,
                        "升品珠宝不足：" + c.get("name"));
            }
        }
        playerMapper.updateRank(playerId, code + 1);
        return view(playerId);
    }

    private int clampCode(int code) {
        return Math.max(1, Math.min(NAMES.length, code));
    }

    private Map<Integer, Integer> ownedJewels(long playerId) {
        Map<Integer, Integer> owned = new LinkedHashMap<>();
        for (JewelMapper.PlayerJewel row : jewelMapper.findByPlayer(playerId)) {
            owned.put(row.jewelType, row.count);
        }
        return owned;
    }

    private List<Map<String, Object>> costDtos(int[] pairs, Map<Integer, Integer> owned) {
        Map<Integer, Integer> sorted = new TreeMap<>();
        for (int i = 0; i + 1 < pairs.length; i += 2) {
            sorted.put(pairs[i], pairs[i + 1]);
        }
        List<Map<String, Object>> list = new ArrayList<>();
        for (Map.Entry<Integer, Integer> e : sorted.entrySet()) {
            GameConfigHolder.JewelDef def = GameConfigHolder.jewel(e.getKey());
            int have = owned.getOrDefault(e.getKey(), 0);
            Map<String, Object> c = new LinkedHashMap<>();
            c.put("type", e.getKey());
            c.put("name", def.name);
            c.put("icon", def.icon);
            c.put("need", e.getValue());
            c.put("owned", have);
            c.put("enough", have >= e.getValue());
            list.add(c);
        }
        return list;
    }
}
