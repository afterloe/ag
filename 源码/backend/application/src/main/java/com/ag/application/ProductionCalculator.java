package com.ag.application;

import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.BuildingMapper;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.OfficerMapper;
import com.ag.infra.mapper.ProductionMapper;
import com.ag.infra.mapper.TileMapper;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.springframework.stereotype.Component;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * 产速/容量/人口上限计算（02-资源系统、05-市政中心、10-科技）。
 * 口径：
 * - 每小时产出 = (基础产出 + (等级-1) × 每级增量) × 市长系数 × 科技系数 × (1 + 野地加成)（乘法叠加，6.1/10.3/10.4）
 * - 市长加成：城市资源生产系数 = 1 + 市长后勤当前值 × 0.5%（07 §6）
 * - 科技系数：1 + 对应增产科技已完成等级加成（粮食增产/矿产开采/石油钻探/稀土提纯，10.2）
 * - 升级中的建筑按当前等级生效（升级完成前产出/容量不中断）
 * - 存储上限 C_i = floor((T + W)/4) + Σ该资源生产建筑容量（软上限）
 * - 黄金容量 G = T；黄金产出 = 基础值 1,000 × 税率
 * - 总人口上限 = 城市等级×100 + Σ住宅 100×L×(L+4)
 * - 粮食消耗 = 实际人口 × 0.5/小时 + 城内驻军 ×1 + 野地驻军 ×2；行军途中不耗粮
 */
@Component
public class ProductionCalculator {

    /** 仓库总容量额外倍率（需求：仓库存储再提升 35%）。 */
    private static final double WAREHOUSE_STORAGE_MULT = 1.35;

    public static class Production {
        public double laborRatio = 1.0;
        public long foodRate;
        public long stoneRate;
        public long oilRate;
        public long rareRate;
        public long goldRate;
        public long foodBase;          // 基础产出（未乘市长/科技，展示用）
        public long stoneBase;
        public long oilBase;
        public long rareBase;
        public double mayorFactor = 1.0;
        public int techFood;           // 粮食增产已完成加成 %
        public int techStone;
        public int techOil;
        public int techRare;
        public double wildFood;        // 野地加成（小数，0.30 = +30%）
        public double wildStone;
        public double wildOil;
        public double wildRare;
        public long foodConsumption;   // 每小时合计（人口 + 城内驻军 + 野地驻军）
        public int storageTech;        // 仓储扩容技术（科技 16）本城生效等级
        public long popFood;           // 人口耗粮 ×0.5（向下取整）
        public long cityGarrisonFood;  // 城内驻军 ×1（08 §部队粮食消耗规则）
        public List<Map<String, Object>> cityGarrisonUnits = new java.util.ArrayList<>();
        public List<Map<String, Object>> trainingQueue = new java.util.ArrayList<>();
        public long fieldGarrisonFood; // 野地驻军 ×2
        public List<Map<String, Object>> fieldGarrisonUnits = new java.util.ArrayList<>();
        public long officerGold;       // 军官黄金工资：Σ等级 × 10/小时
        public long popCap;
        public int popGrowthPct;       // 实际增长率 %/小时（含税率修正）
        public long foodCap;
        public long stoneCap;
        public long oilCap;
        public long rareCap;
        public long goldCap;
        public long workingPop;
    }

    /** 税率 → 人口增长影响（百分点，02 §5 税率表） */
    private static final int[] TAX_POP_EFFECT = {10, 5, 0, -5, -10, -15}; // 下标 = taxRate/5

    /** 增产科技每级加成 %（10.2：L1–L7 线性，L8–L10 断崖） */
    private static final int[] TECH_FOOD  = {12, 24, 36, 48, 60, 72, 84, 100, 125, 160};
    private static final int[] TECH_STONE = {10, 20, 30, 40, 50, 60, 70, 85, 105, 135};
    private static final int[] TECH_OIL   = {10, 20, 30, 40, 50, 60, 70, 85, 105, 135};
    private static final int[] TECH_RARE  = {8, 16, 24, 32, 40, 48, 56, 68, 84, 108};

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final OfficerMapper officerMapper;
    private final TechEffectService techEffectService;
    private final ProductionMapper productionMapper;
    private final TileMapper tileMapper;
    private final RaceBonusService raceBonusService;

    public ProductionCalculator(OfficerMapper officerMapper, TechEffectService techEffectService,
                                ProductionMapper productionMapper, TileMapper tileMapper,
                                RaceBonusService raceBonusService) {
        this.officerMapper = officerMapper;
        this.techEffectService = techEffectService;
        this.productionMapper = productionMapper;
        this.tileMapper = tileMapper;
        this.raceBonusService = raceBonusService;
    }

    public Production compute(CityMapper.City city, List<BuildingMapper.Building> buildings) {
        Production p = new Production();

        long t = GameConfigHolder.TOWNHALL_CAPACITY[city.townhallLevel];
        long warehouse = 0;
        long[] resCap = new long[4]; // food/stone/oil/rare 由生产建筑追加

        // 市长后勤加成（07 §6）：只作用于四种资源产出，不影响黄金/人口
        OfficerMapper.Officer mayor = officerMapper.findMayor(city.id);
        p.mayorFactor = mayor != null ? 1 + mayor.logi * 0.005 : 1.0;

        // 科技加成（10.2/10.4.1）：按本城实际生效等级，乘法叠加
        int lv1 = techEffectService.effectiveLevel(city, 1);
        int lv2 = techEffectService.effectiveLevel(city, 2);
        int lv3 = techEffectService.effectiveLevel(city, 3);
        int lv4 = techEffectService.effectiveLevel(city, 4);
        p.techFood  = lv1 <= 0 ? 0 : TECH_FOOD[Math.min(lv1, 10) - 1];
        p.techStone = lv2 <= 0 ? 0 : TECH_STONE[Math.min(lv2, 10) - 1];
        p.techOil   = lv3 <= 0 ? 0 : TECH_OIL[Math.min(lv3, 10) - 1];
        p.techRare  = lv4 <= 0 ? 0 : TECH_RARE[Math.min(lv4, 10) - 1];
        double[] techFactor = {1 + p.techFood / 100.0, 1 + p.techStone / 100.0,
                1 + p.techOil / 100.0, 1 + p.techRare / 100.0};

        // 野地加成（01 §10.3/10.4）：只看归属、逐块相加、按资源分别计算；不需要驻军
        for (TileMapper.Tile tile : tileMapper.findOwnedByCity(city.id)) {
            WildlandBonus.Bonus b = WildlandBonus.of(tile.terrain, tile.level);
            p.wildFood += b.food;
            p.wildStone += b.stone;
            p.wildOil += b.oil;
            p.wildRare += b.rare;
        }
        double[] wildFactor = {1 + p.wildFood, 1 + p.wildStone, 1 + p.wildOil, 1 + p.wildRare};

        // 仓储扩容技术（10.4.1 / 科技 16）：仓库与生产建筑自带容量均 ×(1 + 15%/级)
        p.storageTech = techEffectService.effectiveLevel(city, 16);
        double storageFactor = 1 + p.storageTech * 0.15;

        // 生产建筑统一按“满编岗位”占用人口；实际劳动力比例由全城人口自动决定，
        // 不足时 idlePop 为负、所有生产建筑同比例降产，人口恢复后自动回到 100%。
        long totalNeeded = 0;
        for (BuildingMapper.Building b : buildings) {
            GameConfigHolder.BuildingDef def = GameConfigHolder.building(b.buildingType);
            if ("res".equals(def.kind)) {
                totalNeeded += Math.max(0, def.workerBase + def.workerPer * (b.level - 1));
            }
        }
        p.workingPop = totalNeeded;
        p.laborRatio = totalNeeded > 0
                ? Math.max(0.1, Math.min(1.0, (double) city.population / totalNeeded)) : 1.0;

        for (BuildingMapper.Building b : buildings) {
            // 升级中的建筑按当前等级继续生效（完工后才切换新等级）
            GameConfigHolder.BuildingDef def = GameConfigHolder.building(b.buildingType);
            if ("res".equals(def.kind)) {
                int idx = resIndex(def.res);
                long rawCap = def.capBase + def.capPer * (b.level - 1);
                resCap[idx] += (long) Math.floor(rawCap * storageFactor);
                double levelFactor = GameConfigHolder.resourceRateFactor(b.level);
                long base = Math.round((def.rateBase + def.ratePer * (b.level - 1)) * levelFactor * p.laborRatio);
                // 夜兔：资源生产结果 +10%（只作用于四资源产率，不改基础值/容量）
                long rate = (long) Math.floor(base * p.mayorFactor * techFactor[idx] * wildFactor[idx]
                        * raceBonusService.productionMult(city.playerId));
                switch (idx) {
                    case 0 -> { p.foodBase += base; p.foodRate += rate; }
                    case 1 -> { p.stoneBase += base; p.stoneRate += rate; }
                    case 2 -> { p.oilBase += base; p.oilRate += rate; }
                    case 3 -> { p.rareBase += base; p.rareRate += rate; }
                }
            } else if (b.buildingType == 3) { // 仓库：单仓存储量 = 78,000×L
                warehouse += GameConfigHolder.WAREHOUSE_BASE_CAPACITY * b.level;
            } else if (b.buildingType == 2) { // 住宅：80×L×(L+4)
                p.popCap += 80L * b.level * (b.level + 4);
            }
        }

        // 仓库容量同样 ×(1 + 15%/级)，再与市政中心容量相加。
        long effectiveWarehouse = (long) Math.floor(warehouse * storageFactor * WAREHOUSE_STORAGE_MULT);
        long storageTotal = t + effectiveWarehouse;
        // 仓库四资源配比：由玩家按城市设置，总和 100；生产建筑自带容量仍归属对应资源。
        int pctFood = clampPct(city.storeFoodPct);
        int pctStone = clampPct(city.storeStonePct);
        int pctOil = clampPct(city.storeOilPct);
        int pctRare = clampPct(city.storeRarePct);
        p.foodCap = baseQuota(storageTotal, pctFood) + resCap[0];
        p.stoneCap = baseQuota(storageTotal, pctStone) + resCap[1];
        p.oilCap = baseQuota(storageTotal, pctOil) + resCap[2];
        p.rareCap = baseQuota(storageTotal, pctRare) + resCap[3];
        p.goldCap = t;                        // G = T（独立一套）

        // 10.6.2 高密度居住：住宅人口容量 +10%/级（市政中心提供的人口不乘）
        int homeTech = Math.max(0, Math.min(10, techEffectService.effectiveLevel(city, 17)));
        p.popCap = Math.round(p.popCap * (1 + 0.10 * homeTech));
        p.popCap += (long) city.townhallLevel * 100;
        int baseGrowth = 10 + TAX_POP_EFFECT[city.taxRate / 5];
        // 追赶增长：实际人口低于总人口上限 80% 时，正增长速率 ×3，尽快补足城市人口。
        double popRatio = p.popCap <= 0 ? 1.0 : (double) city.population / p.popCap;
        p.popGrowthPct = baseGrowth > 0 && popRatio < 0.80 ? baseGrowth * 3 : baseGrowth;
        p.goldRate = city.population * city.taxRate / 100; // 人口 × 税率：1 万人口 15% = 1,500/小时

        // 粮食消耗拆分（08 §部队粮食消耗规则）：人口 ×1 + 城内驻军 ×1 + 野地驻军 ×2
        p.popFood = city.population / 2;
        for (ProductionMapper.UnitRow u : productionMapper.unitsOfCity(city.id)) {
            long food = u.unitCount * GameConfigHolder.troop(u.unitType).foodPerUnit;
            p.cityGarrisonFood += food;
            p.cityGarrisonUnits.add(Map.of(
                    "unitType", u.unitType,
                    "name", GameConfigHolder.troop(u.unitType).name,
                    "count", u.unitCount,
                    "food", food));
        }
        // 训练队列只展示，不进入耗粮：单位要完工写入 city_unit 后才开始吃粮。
        for (ProductionMapper.UnitOrder o : productionMapper.findActiveByCity(city.id)) {
            p.trainingQueue.add(Map.of(
                    "unitType", o.unitType,
                    "name", GameConfigHolder.troop(o.unitType).name,
                    "count", o.unitCount,
                    "finishAt", o.finishAt.toInstant().toEpochMilli()));
        }
        Map<Integer, long[]> fieldAgg = new LinkedHashMap<>();
        List<Map<String, Object>> fieldRows = new ArrayList<>();
        fieldRows.addAll(productionMapper.fieldUnitSnapshots(city.id));
        fieldRows.addAll(productionMapper.phantomSnapshots(city.id));
        for (Map<String, Object> row : fieldRows) {
            try {
                JsonNode snap = MAPPER.readTree((String) row.get("snap"));
                // 战斗快照为 {"attacker":{"units":[{"troopType":..,"count":..}]}}；
                // 域外黑洞快照为 {"attacker":[{"type":..,"count":..}]}；
                // 兼容旧结构 {"units":[...]} 或直接数组。
                JsonNode arr = snap.path("attacker").path("units");
                if (!arr.isArray()) arr = snap.path("attacker");
                if (!arr.isArray()) arr = snap.path("units");
                if (!arr.isArray()) arr = snap;
                if (arr.isArray()) {
                    for (JsonNode u : arr) {
                        int type = u.path("troopType").asInt();
                        if (type <= 0) type = u.path("type").asInt();
                        long count = u.path("count").asLong(0);
                        if (count <= 0) continue;
                        long food = count * GameConfigHolder.troop(type).foodPerUnit * 2;
                        p.fieldGarrisonFood += food;
                        long[] agg = fieldAgg.computeIfAbsent(type, k -> new long[2]);
                        agg[0] += count;
                        agg[1] += food;
                    }
                }
            } catch (Exception ignored) {
            }
        }
        for (Map.Entry<Integer, long[]> en : fieldAgg.entrySet()) {
            p.fieldGarrisonUnits.add(Map.of(
                    "unitType", en.getKey(),
                    "name", GameConfigHolder.troop(en.getKey()).name,
                    "count", en.getValue()[0],
                    "food", en.getValue()[1]));
        }
        p.foodConsumption = p.popFood + p.cityGarrisonFood + p.fieldGarrisonFood;

        // 军官黄金工资：参谋部在编每人每小时 10 × 等级
        p.officerGold = officerMapper.goldSalary(city.id) * 10L;

        // 黄金存储上限 = 四种资源存储上限之和（市政中心 + 仓库 + 生产建筑）
        p.goldCap = p.foodCap + p.stoneCap + p.oilCap + p.rareCap;
        return p;
    }

    private int resIndex(String res) {
        return switch (res) { case "food" -> 0; case "stone" -> 1; case "oil" -> 2; case "rare" -> 3;
            default -> throw new IllegalArgumentException("未知资源: " + res); };
    }

    private static int clampPct(int value) {
        return Math.max(0, Math.min(100, value));
    }

    private static long baseQuota(long total, int pct) {
        return (long) Math.floor(total * pct / 100.0);
    }
}
