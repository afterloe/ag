package com.ag.application;

import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.BuildingMapper;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.TechMapper;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.time.OffsetDateTime;
import java.util.*;

/** 科技研究（10-科技系统）：2 账号级槽位、完成才生效、取消返还 80%、10.3 成本曲线。 */
@Service
public class TechService {
    /** 10.6.7 科研协作：L1~L10 研究时间减少百分比 */
    private static final int[] RESEARCH_REDUCE = {0, 10, 15, 20, 25, 30, 35, 40, 45, 48, 50};

    public static final int TYPE_LAB = 19; // 科研中心

    private static final double[] FACTOR = {1, 1.5, 2.25, 3.375, 5.4, 8.64, 13.824, 27.648, 60.8256, 152.064};
    private static final long[] HEAVY_RES = {2300, 4000, 7500, 15000, 40000, 55000, 70000, 120000, 200000, 350000};
    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final CityMapper cityMapper;
    private final BuildingMapper buildingMapper;
    private final TechMapper techMapper;
    private final TechEffectService techEffectService;
    private final ProductionService productionService;
    private final RaceBonusService raceBonusService;

    public TechService(CityMapper cityMapper, BuildingMapper buildingMapper, TechMapper techMapper,
                       TechEffectService techEffectService, ProductionService productionService,
                       RaceBonusService raceBonusService) {
        this.cityMapper = cityMapper;
        this.buildingMapper = buildingMapper;
        this.techMapper = techMapper;
        this.techEffectService = techEffectService;
        this.productionService = productionService;
        this.raceBonusService = raceBonusService;
    }

    /** 科技页：2 研究槽状态 + 23 项科技（等级/成本/前置/可研究） */
    @Transactional
    public Map<String, Object> view(long playerId, long cityId) {
        CityMapper.City city = owned(playerId, cityId);
        int labLevel = buildingMapper.maxLevelByType(cityId, TYPE_LAB);
        completeFinished(playerId, OffsetDateTime.now()); // 惰性完工：完成才生效（10.4）

        Map<Integer, Integer> levels = levels(playerId);
        Map<String, Integer> bLevels = buildingLevels(cityId);
        List<TechMapper.TechProject> projects = techMapper.findActiveByCity(cityId);

        List<Map<String, Object>> techs = new ArrayList<>();
        for (GameConfigHolder.TechDef def : GameConfigHolder.techs()) {
            int level = levels.getOrDefault(def.id, 0);
            int cap = capLevel(def, labLevel, bLevels);
            int next = level + 1;
            boolean queued = techMapper.countActiveOfTech(playerId, def.id) > 0;
            String reason = null;
            Map<String, Object> nextCost = null;
            if (next > cap) {
                reason = capReason(def, next, labLevel, bLevels);
            } else {
                reason = prereqReason(def, next, bLevels);
                if (reason == null && queued) reason = "该科技正在研究中（同一科技不能重复排队）";
                if (reason == null) {
                    nextCost = costOf(city, def, next);
                    if (!canAfford(city, nextCost)) reason = shortageReason(nextCost);
                }
            }
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("id", def.id);
            m.put("name", def.name);
            m.put("category", def.category);
            m.put("effect", def.effect);
            m.put("level", level);
            m.put("capLevel", cap);
            m.put("effectiveLevel", techEffectService.effectiveLevel(city, def.id));
            m.put("effectiveReason", techEffectService.limitReason(city, def, level));
            m.put("queued", queued);
            m.put("canResearch", reason == null);
            m.put("reason", reason);
            m.put("nextCost", nextCost);
            techs.add(m);
        }
        // 可研究的排前面；同组内等级低的优先，最后按科技 id 保持稳定
        techs.sort(Comparator
                .comparingInt((Map<String, Object> t) -> Boolean.TRUE.equals(t.get("canResearch")) ? 0 : 1)
                .thenComparingInt(t -> (Integer) t.get("level"))
                .thenComparingInt(t -> (Integer) t.get("id")));

        List<Map<String, Object>> projectDtos = new ArrayList<>();
        for (TechMapper.TechProject p : projects) {
            projectDtos.add(Map.of("id", p.id, "techId", p.techId,
                    "name", GameConfigHolder.tech(p.techId).name,
                    "targetLevel", p.targetLevel, "finishAt", p.finishAt.toInstant().toEpochMilli()));
        }

        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("labLevel", labLevel);
        ret.put("slots", 2);
        ret.put("projects", projectDtos);
        ret.put("techs", techs);
        ret.put("gold", city.gold);
        ret.put("raceTechCostMult", raceBonusService.techCostMult(playerId));
        ret.put("raceTechSpeedMult", raceBonusService.techSpeedMult(playerId));
        ret.put("raceName", raceBonusService.of(playerId) == null ? "" : raceBonusService.of(playerId).name);
        return ret;
    }

    /** 开始研究：扣黄金 + 指定资源（10.1） */
    @Transactional
    public void start(long playerId, long cityId, int techId) {
        CityMapper.City city = owned(playerId, cityId);
        int labLevel = buildingMapper.maxLevelByType(cityId, TYPE_LAB);
        if (labLevel < 1) throw new BizException(ErrorCode.PARAM_INVALID, "科研中心尚未建造");
        if (techMapper.countActiveByCity(cityId) >= 2) {
            throw new BizException(ErrorCode.SLOT_OCCUPIED, "本城研究槽已满（每城固定 2 个，10.1）");
        }
        if (techMapper.countActiveOfTech(playerId, techId) > 0) {
            throw new BizException(ErrorCode.SLOT_OCCUPIED, "同一科技不能重复排队（10.4）");
        }
        GameConfigHolder.TechDef def = GameConfigHolder.tech(techId);
        int next = levels(playerId).getOrDefault(techId, 0) + 1;
        Map<String, Integer> bLevels = buildingLevels(cityId);
        if (next > capLevel(def, labLevel, bLevels)) {
            throw new BizException(ErrorCode.STATE_CONFLICT, capReason(def, next, labLevel, bLevels));
        }
        String reason = prereqReason(def, next, bLevels);
        if (reason != null) throw new BizException(ErrorCode.STATE_CONFLICT, reason);

        Map<String, Object> cost = costOf(city, def, next);
        long food = num(cost.get("food")), stone = num(cost.get("stone")), oil = num(cost.get("oil")),
                rare = num(cost.get("rare")), gold = num(cost.get("gold"));
        if (city.gold < gold || city.stone < stone || city.oil < oil || city.rare < rare || city.food < food) {
            throw new BizException(ErrorCode.RESOURCE_SHORTAGE,
                    "资源不足（需 金" + gold + " / 矿" + stone + " / 油" + oil + " / 稀" + rare + " / 粮" + food + "）");
        }
        OffsetDateTime now = OffsetDateTime.now();
        cityMapper.settle(cityId, city.food - food, city.stone - stone, city.oil - oil,
                city.rare - rare, city.gold - gold, city.idlePop, now);

        TechMapper.TechProject p = new TechMapper.TechProject();
        p.playerId = playerId;
        p.cityId = cityId;
        p.techId = techId;
        p.targetLevel = next;
        p.finishAt = now.plusSeconds(num(cost.get("timeSec")));
        try {
            p.costSnapshot = MAPPER.writeValueAsString(cost);
        } catch (Exception e) {
            throw new IllegalStateException(e);
        }
        techMapper.insert(p);
    }

    /** 取消研究：返还 80% 黄金 + 资源（10.4），槽位立即释放 */
    @Transactional
    public void cancel(long playerId, long projectId) {
        TechMapper.TechProject p = techMapper.findById(projectId);
        if (p == null || p.playerId != playerId) {
            throw new BizException(ErrorCode.PARAM_INVALID, "研究项目不存在");
        }
        if (techMapper.cancel(projectId) == 0) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "研究已完成，无法取消");
        }
        CityMapper.City city = cityMapper.lockById(p.cityId);
        if (city == null || city.playerId != playerId) {
            throw new BizException(ErrorCode.PARAM_INVALID, "研究项目所属城市不存在");
        }
        Map<?, ?> cost = readCost(p.costSnapshot);
        OffsetDateTime now = OffsetDateTime.now();
        cityMapper.settle(city.id,
                city.food + (long) (num(cost.get("food")) * 0.8),
                city.stone + (long) (num(cost.get("stone")) * 0.8),
                city.oil + (long) (num(cost.get("oil")) * 0.8),
                city.rare + (long) (num(cost.get("rare")) * 0.8),
                city.gold + (long) (num(cost.get("gold")) * 0.8),
                city.idlePop, now);
    }

    /** 惰性完工：完成才生效（10.4），等级全账号共享（10.4.1） */
    @Transactional
    public void completeFinished(long playerId, OffsetDateTime now) {
        boolean mobilisationUpgraded = false;
        for (Map<String, Object> row : techMapper.lockFinished(playerId, now)) {
            int techId = ((Number) row.get("techid")).intValue();
            techMapper.setLevel(playerId, techId, ((Number) row.get("targetlevel")).intValue());
            techMapper.complete(((Number) row.get("id")).longValue());
            if (techId == 21) mobilisationUpgraded = true;
        }
        if (mobilisationUpgraded) {
            productionService.reflowQueuedTraining(playerId);
        }
    }

    // ---------------------------------------------------------------- 成本与上限

    /** 单级成本/时间（10.3 曲线 + 各科技特例） */
    private boolean canAfford(CityMapper.City city, Map<String, Object> cost) {
        return city.gold >= num(cost.get("gold")) && city.stone >= num(cost.get("stone"))
                && city.oil >= num(cost.get("oil")) && city.rare >= num(cost.get("rare"))
                && city.food >= num(cost.get("food"));
    }

    private String shortageReason(Map<String, Object> cost) {
        long food = num(cost.get("food")), stone = num(cost.get("stone")), oil = num(cost.get("oil")),
                rare = num(cost.get("rare")), gold = num(cost.get("gold"));
        return "资源不足（需 金" + gold + " / 矿" + stone + " / 油" + oil + " / 稀" + rare + " / 粮" + food + "）";
    }

    private Map<String, Object> costOf(CityMapper.City city, GameConfigHolder.TechDef def, int level) {
        double f = FACTOR[level - 1];
        double mult = def.mult == null ? 1.0 : def.mult;
        GameConfigHolder.L1Cost l1 = def.l1;
        Map<String, Object> m = new LinkedHashMap<>();
        if (Boolean.TRUE.equals(def.heavy)) { // 10.2.1 专用资源表，黄金/时间仍走曲线
            m.put("food", 0L);
            m.put("stone", Math.round(HEAVY_RES[level - 1] * mult));
            m.put("oil", Math.round(HEAVY_RES[level - 1] * mult));
            m.put("rare", Math.round(HEAVY_RES[level - 1] * mult));
        } else if (Boolean.TRUE.equals(def.goldOnly)) { // 科研协作只耗黄金
            m.put("food", 0L);
            m.put("stone", 0L);
            m.put("oil", 0L);
            m.put("rare", 0L);
        } else {
            m.put("food", Math.round(l1.food * f));
            m.put("stone", Math.round(l1.stone * f));
            m.put("oil", Math.round(l1.oil * f));
            m.put("rare", Math.round(l1.rare * f));
        }
        long gold = Math.round(l1.gold * f * mult);
        long timeSec = Math.round(l1.timeSec * f * mult);
        // 4) 科技研究消耗整体 ×2.5；时间基础 +25%，7~10 级额外延长。
        double techCostMult = 2.5;
        m.replaceAll((k, v) -> k.equals("timeSec") ? v : Math.round(((Number) v).longValue() * techCostMult));
        gold = Math.round(gold * techCostMult);
        if (Boolean.TRUE.equals(def.labPlus) || Boolean.TRUE.equals(def.goldOnly)) {
            if (level == 8) { gold = Math.round(gold * 1.25); timeSec = Math.round(timeSec * 1.25); }
            if (level == 9) { gold = Math.round(gold * 1.5); timeSec = Math.round(timeSec * 1.5); }
        }
        if (level == 10) { // L10 黄金下限与时间特例（10.1）
            if (def.goldFloor != null) gold = Math.max(gold, def.goldFloor);
            else if (!"生产".equals(def.category)) gold = Math.max(gold, 500000L);
            if (def.l10TimeMult != null) timeSec = Math.round(l1.timeSec * FACTOR[9] * mult * def.l10TimeMult);
        }
        double techTimeMult = switch (level) {
            case 7 -> 1.5;
            case 8 -> 1.75;
            case 9 -> 2.0;
            case 10 -> 2.25;
            default -> 1.25;
        };
        timeSec = Math.round(timeSec * techTimeMult);
        // 10.6.7：只影响之后新开始的研究；科研协作自身不享受自己的加速
        if (def.id != 22) {
            int lv = Math.max(0, Math.min(10, techEffectService.effectiveLevel(city, 22)));
            timeSec = Math.max(1L, Math.round(timeSec * (100 - RESEARCH_REDUCE[lv]) / 100.0));
        }
        if (Boolean.TRUE.equals(def.healing)) {
            // 伤病治愈：时间固定为「同级武器科技」的 3 倍；只消耗黄金。
            Map<String, Object> weapon = costOf(city, GameConfigHolder.tech(6), level);
            timeSec = Math.max(1L, ((Number) weapon.get("timeSec")).longValue() * 3);
            m.put("food", 0L);
            m.put("stone", 0L);
            m.put("oil", 0L);
            m.put("rare", 0L);
        }
        // 夕鸮：科技成本 -10%、研究速度 +10%（向下取整时间，避免 0；只影响新开始的研究）
        double raceCost = raceBonusService.techCostMult(city.playerId);
        double raceSpeed = raceBonusService.techSpeedMult(city.playerId);
        if (raceCost != 1.0) {
            for (String k : List.of("food", "stone", "oil", "rare")) {
                if (m.containsKey(k)) {
                    long base = ((Number) m.get(k)).longValue();
                    m.put(k, base <= 0 ? 0L : Math.max(1L, (long) Math.ceil(base * raceCost)));
                }
            }
            gold = Math.max(1L, (long) Math.ceil(gold * raceCost));
        }
        if (raceSpeed != 1.0) timeSec = Math.max(1L, (long) Math.ceil(timeSec / raceSpeed));
        m.put("gold", gold);
        m.put("timeSec", timeSec);
        return m;
    }

    /** 实际可研究等级 = min(科研中心, 对应生产建筑, 各额外上限, 10)（10.1） */
    private int capLevel(GameConfigHolder.TechDef def, int labLevel, Map<String, Integer> bLevels) {
        int cap = labLevel;
        if (Boolean.TRUE.equals(def.labPlus)) cap = Math.min(cap, labLevel - 1); // 中心 ≥N+1
        if (def.prodBuilding != null) cap = Math.min(cap, bLevels.getOrDefault("b" + def.prodBuilding, 0));
        if (def.capBuilding != null) cap = Math.min(cap, bLevels.getOrDefault("b" + def.capBuilding, 0) + 2);
        if (Boolean.TRUE.equals(def.healing)) cap = Math.min(cap, bLevels.getOrDefault("b20", 0));
        return Math.max(0, cap);
    }

    private String capReason(GameConfigHolder.TechDef def, int next, int labLevel, Map<String, Integer> bLevels) {
        if (Boolean.TRUE.equals(def.labPlus) && labLevel < next + 1) {
            return "需「科研中心」≥ " + (next + 1) + " 级（快速动员/科研协作要求科研中心等级 ≥ 目标级+1，10.1）";
        }
        if (labLevel < next) {
            return "需「科研中心」≥ " + next + " 级（研究等级不能超过本城科研中心等级）";
        }
        if (def.prodBuilding != null && bLevels.getOrDefault("b" + def.prodBuilding, 0) < next) {
            return "需「" + GameConfigHolder.building(def.prodBuilding).name + "」≥ " + next
                    + " 级（生产科技研究等级不能超过对应生产建筑等级）";
        }
        if (def.capBuilding != null && bLevels.getOrDefault("b" + def.capBuilding, 0) + 2 < next) {
            return "需「" + GameConfigHolder.building(def.capBuilding).name + "」≥ " + (next - 2)
                    + " 级（侦查/反侦查可研究上限受机场限制）";
        }
        if (Boolean.TRUE.equals(def.healing) && bLevels.getOrDefault("b20", 0) < next) {
            return "需「医院」≥ " + next + " 级（伤病治愈科技等级不能超过医院等级）";
        }
        return "研究等级受本城建筑等级限制（10.1）";
    }

    /** 研究前置（10.1/10.2/10.5）：reqBuilding ≥N / 其它指定建筑 */
    private String prereqReason(GameConfigHolder.TechDef def, int next, Map<String, Integer> bLevels) {
        if (def.reqBuilding != null && bLevels.getOrDefault("b" + def.reqBuilding, 0) < next) {
            return "研究 " + next + " 级需「" + GameConfigHolder.building(def.reqBuilding).name + "」≥ " + next + " 级";
        }
        if (def.reqAny != null) {
            for (Map.Entry<String, Integer> e : def.reqAny.entrySet()) {
                if (bLevels.getOrDefault("b" + e.getKey(), 0) < e.getValue()) {
                    return "需前置建筑「" + GameConfigHolder.building(Integer.parseInt(e.getKey())).name + "」≥ " + e.getValue() + " 级";
                }
            }
        }
        return null;
    }

    // ---------------------------------------------------------------- 内部工具

    private Map<Integer, Integer> levels(long playerId) {
        Map<Integer, Integer> m = new HashMap<>();
        for (Map<String, Object> row : techMapper.levelsOfPlayer(playerId)) {
            m.put(((Number) row.get("techid")).intValue(), ((Number) row.get("level")).intValue());
        }
        return m;
    }

    private Map<String, Integer> buildingLevels(long cityId) {
        Map<String, Integer> m = new HashMap<>();
        for (BuildingMapper.Building b : buildingMapper.findByCity(cityId)) {
            // 升级中按原等级生效：不因 upgradingTo 跳过
            if (b.level < 1) continue;
            m.merge("b" + b.buildingType, b.level, Math::max);
        }
        return m;
    }

    private Map<?, ?> readCost(String json) {
        try {
            return MAPPER.readValue(json, Map.class);
        } catch (Exception e) {
            throw new IllegalStateException(e);
        }
    }

    private long num(Object v) {
        return v == null ? 0 : ((Number) v).longValue();
    }

    private CityMapper.City owned(long playerId, long cityId) {
        CityMapper.City city = cityMapper.lockById(cityId);
        if (city == null || city.playerId != playerId) {
            throw new BizException(ErrorCode.FORBIDDEN);
        }
        return city;
    }
}
