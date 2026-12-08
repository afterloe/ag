package com.ag.application;

import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.BuildingMapper;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.PlayerMapper;
import com.ag.infra.mapper.ProductionMapper;
import com.ag.infra.mapper.TileMapper;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.time.OffsetDateTime;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * 建筑建造/升级（04-建筑体系）：
 * - 0→1 建造 = 1→2 成本/时间 × 0.6；城墙 0→1 为特例（3000 矿 + 三种各 300，300 秒）
 * - 升到 N 级 = 1→2 × 系数(N)；生产建筑/住宅升 N 需市政中心 ≥ N−1
 * - 市政中心升 N：城墙 ≥ floor(N/2) + 生产建筑 ≥ N 座 N−1 级 + 住宅 ≥ N 座 N 级
 * - 资源建筑建造即锁定常驻工作人口（空闲不足禁止），M1 槽位：自由 8 / 资源 6
 */
@Service
public class BuildingService {

    /** 自由地块 36 个固定（03-城市地块系统）；资源地块 = 8 + 城市等级×4（1 级 12 块，10 级 48 块） */
    private static final int FREE_SLOTS = 36;
    /** 建筑卡槽：同时施工（建造+升级）基础上限 5 个 */
    private static final int BUILD_SLOTS = 5;
    private static final int KIND_FREE = 1;
    private static final int KIND_RES = 2;
    private static final int KIND_WALL = 3;
    public static final int TYPE_TOWNHALL = 1;
    public static final int TYPE_HOUSE = 2;
    public static final int TYPE_WAREHOUSE = 3;
    public static final int TYPE_WALL = 8;
    public static final int TYPE_HOSPITAL = 20;
    /** 船坞：城市周边 2 格内必须有海洋类地块（海洋/海底森林/海底油田）。 */
    public static final int TYPE_SHIPYARD = 13;
    private static final int SHIPYARD_SEA_RANGE = 2;
    /** 重工业技术：L1 解锁船坞，升级到 N 级要求本城生效等级 ≥ N。 */
    private static final int TECH_HEAVY_INDUSTRY = 5;

    private final CityMapper cityMapper;
    private final BuildingMapper buildingMapper;
    private final TileMapper tileMapper;
    private final ResourceSettleService settleService;
    private final ProductionCalculator calculator;
    private final TechEffectService techEffectService;
    private final PlayerMapper playerMapper;
    private final ProductionMapper productionMapper;
    private final RaceService raceService;
    private final RaceBonusService raceBonusService;

    public BuildingService(CityMapper cityMapper, BuildingMapper buildingMapper, TileMapper tileMapper,
                           ResourceSettleService settleService, ProductionCalculator calculator,
                           TechEffectService techEffectService, PlayerMapper playerMapper,
                           ProductionMapper productionMapper, RaceService raceService,
                           RaceBonusService raceBonusService) {
        this.cityMapper = cityMapper;
        this.buildingMapper = buildingMapper;
        this.tileMapper = tileMapper;
        this.settleService = settleService;
        this.calculator = calculator;
        this.techEffectService = techEffectService;
        this.playerMapper = playerMapper;
        this.productionMapper = productionMapper;
        this.raceService = raceService;
        this.raceBonusService = raceBonusService;
    }

    /** 资源地块总数：每升 1 级市政中心多 4 块（1 级 12 块 → 10 级 48 块） */
    private static int resSlots(int townhallLevel) {
        return 8 + townhallLevel * 4;
    }

    /** 城市详情聚合：资源/产速/人口/建筑列表/可建清单（供城市页一次拉取） */
    @Transactional
    public Map<String, Object> detail(long playerId, long cityId) {
        CityMapper.City city = owned(playerId, cityId);
        List<BuildingMapper.Building> buildings = buildingMapper.findByCity(cityId);
        ProductionCalculator.Production prod = calculator.compute(city, buildings);

        Map<String, Object> m = baseCityDto(city, prod);

        // 建筑列表 + 升级预览
        List<Map<String, Object>> list = new ArrayList<>();
        for (BuildingMapper.Building b : buildings) {
            GameConfigHolder.BuildingDef def = GameConfigHolder.building(b.buildingType);
            Map<String, Object> dto = new LinkedHashMap<>();
            dto.put("id", b.id);
            dto.put("type", b.buildingType);
            dto.put("name", def.name);
            dto.put("kind", def.kind);
            dto.put("desc", def.desc);
            dto.put("level", b.level);
            if ("res".equals(def.kind)) {
                long needed = def.workerBase + def.workerPer * (b.level - 1);
                dto.put("workPop", needed);
                dto.put("neededPop", needed);
                long fullRate = Math.round((def.rateBase + def.ratePer * (b.level - 1))
                        * GameConfigHolder.resourceRateFactor(b.level));
                dto.put("fullRate", fullRate);
                dto.put("nextFullRate", b.level < 10 ? Math.round((def.rateBase + def.ratePer * b.level)
                        * GameConfigHolder.resourceRateFactor(b.level + 1)) : fullRate);
                dto.put("rate", Math.round(fullRate * prod.laborRatio));
            } else {
                dto.put("workPop", b.workPop);
            }
            // 成长参数：供前端渲染「当前 → 升级后」对比卡片（02/04 章公式）
            dto.put("rateBase", def.rateBase);
            dto.put("ratePer", def.ratePer);
            dto.put("capBase", def.capBase);
            dto.put("capPer", def.capPer);
            dto.put("workerBase", def.workerBase);
            dto.put("workerPer", def.workerPer);
            if (b.upgradingTo != null) {
                dto.put("upgradingTo", b.upgradingTo);
                dto.put("finishAt", b.finishAt.toInstant().toEpochMilli());
            } else {
                dto.putAll(preview(city, def, b.level + 1));
            }
            list.add(dto);
        }
        m.put("buildings", list);

        // 市政中心
        Map<String, Object> th = new LinkedHashMap<>();
        th.put("level", city.townhallLevel);
        if (city.townhallUpgradingTo != null) {
            th.put("upgradingTo", city.townhallUpgradingTo);
            th.put("finishAt", city.townhallFinishAt.toInstant().toEpochMilli());
        } else {
            GameConfigHolder.BuildingDef def = GameConfigHolder.building(TYPE_TOWNHALL);
            Map<String, Object> pv = preview(city, def, city.townhallLevel + 1);
            th.putAll(pv);
            th.put("reason", townhallBlockReason(city, city.townhallLevel + 1));
            th.put("canUpgrade", townhallBlockReason(city, city.townhallLevel + 1) == null);
        }
        m.put("townhall", th);

        // 可建清单（0→1）
        int resUsed = buildingMapper.countByKind(cityId, KIND_RES);
        int freeUsed = buildingMapper.countByKind(cityId, KIND_FREE);
        m.put("slots", Map.of(
                "free", Map.of("used", freeUsed, "total", FREE_SLOTS),
                "res", Map.of("used", resUsed, "total", resSlots(city.townhallLevel))));
        java.time.OffsetDateTime boostUntil = playerMapper.builderBoostUntil(city.playerId);
        boolean boosted = boostUntil != null && boostUntil.isAfter(java.time.OffsetDateTime.now());
        Map<String, Object> buildSlots = new LinkedHashMap<>();
        buildSlots.put("used", buildSlotsUsed(city));
        buildSlots.put("total", buildSlotLimit(city));
        buildSlots.put("base", BUILD_SLOTS);
        buildSlots.put("boost", boosted ? 5 : 0);
        buildSlots.put("boostUntil", boosted ? boostUntil.toInstant().toEpochMilli() : null);
        m.put("buildSlots", buildSlots);
        List<Map<String, Object>> buildable = new ArrayList<>();
        for (GameConfigHolder.BuildingDef def : GameConfigHolder.buildings()) {
            if ("townhall".equals(def.kind)) continue;
            String block = buildBlockReason(city, def, resUsed, freeUsed);
            Map<String, Object> dto = new LinkedHashMap<>();
            dto.put("type", def.id);
            dto.put("name", def.name);
            dto.put("kind", def.kind);
            dto.put("desc", def.desc);
            dto.putAll(buildCost(def, city));
            dto.put("workerNeed", def.workerBase);
            dto.put("canBuild", block == null);
            dto.put("reason", block);
            buildable.add(dto);
        }
        m.put("buildable", buildable);
        return m;
    }

    /** 建筑卡槽占用：施工中建筑数 + 市政中心升级占用的 1 槽 */
    private int buildSlotsUsed(CityMapper.City city) {
        return buildingMapper.countUpgrading(city.id)
                + (city.townhallUpgradingTo != null ? 1 : 0);
    }

    /** 施工队上限：基础 5；道具「施工队扩编」为账号级全城生效，有效期内所有城市提升到 10。 */
    private int buildSlotLimit(CityMapper.City city) {
        java.time.OffsetDateTime until = playerMapper.builderBoostUntil(city.playerId);
        return until != null && until.isAfter(java.time.OffsetDateTime.now()) ? BUILD_SLOTS + 5 : BUILD_SLOTS;
    }

    private void checkBuildSlot(CityMapper.City city) {
        int limit = buildSlotLimit(city);
        if (buildSlotsUsed(city) >= limit) {
            throw new BizException(ErrorCode.SLOT_OCCUPIED,
                    "建筑卡槽已满（" + limit + " 个施工队），等待其中一个完工后再操作");
        }
    }

    @Transactional
    public Map<String, Object> build(long playerId, long cityId, int buildingType) {
        CityMapper.City city = owned(playerId, cityId);
        checkBuildSlot(city);
        GameConfigHolder.BuildingDef def = GameConfigHolder.building(buildingType);
        if ("townhall".equals(def.kind)) {
            throw new BizException(ErrorCode.PARAM_INVALID, "市政中心随城市创建，不可新建");
        }
        int resUsed = buildingMapper.countByKind(cityId, KIND_RES);
        int freeUsed = buildingMapper.countByKind(cityId, KIND_FREE);
        String block = buildBlockReason(city, def, resUsed, freeUsed);
        if (block != null) {
            throw new BizException(ErrorCode.SLOT_OCCUPIED, block);
        }
        Map<String, Long> cost = buildCost0(def);
        long workerNeed = "res".equals(def.kind) ? def.workerBase : 0;
        // 建造不再消耗/校验空闲人口；生产建筑按满编岗位记录需求。
        deduct(city, cost, 0);

        int slotKind = "res".equals(def.kind) ? KIND_RES : ("wall".equals(def.kind) ? KIND_WALL : KIND_FREE);
        int slotNo = buildingMapper.nextFreeSlot(cityId, slotKind);
        if (slotNo <= 0) {
            throw new BizException(ErrorCode.SLOT_OCCUPIED, "该分区没有空闲地块，无法建造");
        }
        long seconds = buildTime0(def);
        buildingMapper.insert(cityId, slotNo,
                slotKind, buildingType, (int) workerNeed,
                OffsetDateTime.now().plusSeconds(seconds));
        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("finishAt", OffsetDateTime.now().plusSeconds(seconds).toInstant().toEpochMilli());
        return ret;
    }

    @Transactional
    public Map<String, Object> upgrade(long playerId, long cityId, long buildingId) {
        CityMapper.City city = owned(playerId, cityId);
        BuildingMapper.Building b = buildingMapper.findById(buildingId);
        if (b == null || b.cityId != cityId) {
            throw new BizException(ErrorCode.PARAM_INVALID, "建筑不存在");
        }
        if (b.upgradingTo != null) {
            throw new BizException(ErrorCode.SLOT_OCCUPIED, "该建筑升级进行中");
        }
        checkBuildSlot(city);
        GameConfigHolder.BuildingDef def = GameConfigHolder.building(b.buildingType);
        int maxLevel = "wall".equals(def.kind) ? 11 : 10;
        if (b.level >= maxLevel) {
            throw new BizException(ErrorCode.STATE_CONFLICT, def.kind.equals("wall")
                    ? "城墙已达 11 级上限" : "建筑已达 10 级上限");
        }
        int target = b.level + 1;
        if (b.buildingType == TYPE_SHIPYARD) {
            String techBlock = shipyardTechReason(city, target);
            if (techBlock != null) {
                throw new BizException(ErrorCode.STATE_CONFLICT, techBlock);
            }
        }
        // 生产建筑/住宅升 N 级：市政中心 ≥ N−1（N=1 时 ≥1）
        if (("res".equals(def.kind) || b.buildingType == TYPE_HOUSE) && city.townhallLevel < Math.max(1, target - 1)) {
            throw new BizException(ErrorCode.STATE_CONFLICT,
                    "升 " + target + " 级需要市政中心 ≥ " + Math.max(1, target - 1) + " 级");
        }
        Map<String, Long> cost = costFor(def, target);
        long workerNeed = "res".equals(def.kind) ? def.workerBase + def.workerPer * (target - 1) : 0;
        // 升级建筑不消耗人口；生产建筑升级后按新等级自动增加满编岗位需求。
        deduct(city, cost, 0);
        long seconds = timeFor(def, target);
        buildingMapper.setUpgrading(b.id, (int) workerNeed, target,
                OffsetDateTime.now().plusSeconds(seconds));
        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("finishAt", OffsetDateTime.now().plusSeconds(seconds).toInstant().toEpochMilli());
        return ret;
    }

    /** 降级：等级 -1；1 级时拆除并释放地块。降级不返还已投入资源。 */
    @Transactional
    public Map<String, Object> downgrade(long playerId, long cityId, long buildingId) {
        CityMapper.City city = owned(playerId, cityId);
        BuildingMapper.Building b = buildingMapper.findById(buildingId);
        if (b == null || b.cityId != cityId) {
            throw new BizException(ErrorCode.PARAM_INVALID, "建筑不存在");
        }
        GameConfigHolder.BuildingDef def = GameConfigHolder.building(b.buildingType);
        if ("townhall".equals(def.kind)) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "市政中心不能降级或拆除");
        }
        if (b.upgradingTo != null) {
            throw new BizException(ErrorCode.SLOT_OCCUPIED, "该建筑升级进行中，完工后再操作");
        }
        if (b.level <= 0) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "建筑尚未完成，不能降级");
        }
        if (b.level == 1 && productionMapper.countActiveByFactory(b.id) > 0) {
            throw new BizException(ErrorCode.SLOT_OCCUPIED, "该兵工厂还有训练队列，请等完成或取消后再拆除");
        }
        int target = b.level - 1;
        boolean demolished = target <= 0;
        int workPop = b.workPop;
        if ("res".equals(def.kind)) {
            int needed = (int) (def.workerBase + def.workerPer * Math.max(0, target - 1));
            workPop = Math.min(workPop, Math.max(0, needed));
        }
        if (demolished) {
            buildingMapper.delete(b.id);
        } else {
            buildingMapper.downgrade(b.id, target, workPop);
        }
        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("id", b.id);
        ret.put("name", def.name);
        ret.put("level", target);
        ret.put("demolished", demolished);
        ret.put("message", demolished ? def.name + " 已拆除，地块已释放" : def.name + " 已降级到 " + target + " 级");
        return ret;
    }

    @Transactional
    public Map<String, Object> upgradeTownhall(long playerId, long cityId) {
        CityMapper.City city = owned(playerId, cityId);
        if (city.townhallUpgradingTo != null) {
            throw new BizException(ErrorCode.SLOT_OCCUPIED, "市政中心升级进行中");
        }
        checkBuildSlot(city);
        int target = city.townhallLevel + 1;
        // 种族门禁：市政中心首次升 4 前必须先选族（前端提前弹窗，这里兜底防绕过）
        if (target == GameConfigHolder.raceConfig().unlockTownhallLevel) {
            raceService.requireBeforeTownhall4(playerId);
        }
        if (target > 10) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "城市已达 10 级上限");
        }
        String block = townhallBlockReason(city, target);
        if (block != null) {
            throw new BizException(ErrorCode.STATE_CONFLICT, block);
        }
        GameConfigHolder.BuildingDef def = GameConfigHolder.building(TYPE_TOWNHALL);
        Map<String, Long> cost = costFor(def, target);
        deduct(city, cost, 0);
        long seconds = timeFor(def, target);
        cityMapper.setTownhallUpgrading(cityId, target, OffsetDateTime.now().plusSeconds(seconds));
        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("finishAt", OffsetDateTime.now().plusSeconds(seconds).toInstant().toEpochMilli());
        return ret;
    }

    /** 生产建筑自动满编；不再允许手动调整工作人口。 */
    @Transactional
    public void setWorkers(long playerId, long cityId, long buildingId, int workPop) {
        owned(playerId, cityId);
        throw new BizException(ErrorCode.STATE_CONFLICT,
                "工作人口由生产建筑满编自动占用，产率随全城人口自动调节，无需手动调整");
    }

    /** 仓库四资源存储比例（总和 100）。 */
    @Transactional
    public Map<String, Object> setStorageRatio(long playerId, long cityId,
                                               int food, int stone, int oil, int rare) {
        CityMapper.City city = owned(playerId, cityId);
        if (food < 0 || stone < 0 || oil < 0 || rare < 0 || food + stone + oil + rare != 100) {
            throw new BizException(ErrorCode.PARAM_INVALID, "四项存储比例必须为 0~100，且总和为 100");
        }
        cityMapper.updateStorageRatio(city.id, food, stone, oil, rare);
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("message", "存储配比已更新");
        m.put("storeFoodPct", food);
        m.put("storeStonePct", stone);
        m.put("storeOilPct", oil);
        m.put("storeRarePct", rare);
        return m;
    }

    // ---------------------------------------------------------------- 内部

    private CityMapper.City owned(long playerId, long cityId) {
        CityMapper.City city = settleService.settleAndLoad(cityId);
        if (city.playerId != playerId) {
            throw new BizException(ErrorCode.FORBIDDEN);
        }
        return city;
    }

    /** 扣资源 + 锁定工作人口（软上限内余额校验，02） */
    private void deduct(CityMapper.City city, Map<String, Long> originalCost, long workerDelta) {
        Map<String, Long> cost = withRaceCost(city, originalCost);
        if (workerDelta > 0 && city.idlePop < workerDelta) {
            throw new BizException(ErrorCode.POPULATION_SHORTAGE,
                    "空闲人口不足（需 " + workerDelta + "）");
        }
        if (city.food < cost.get("food") || city.stone < cost.get("stone")
                || city.oil < cost.get("oil") || city.rare < cost.get("rare")) {
            throw new BizException(ErrorCode.RESOURCE_SHORTAGE);
        }
        cityMapper.settle(city.id,
                city.food - cost.get("food"), city.stone - cost.get("stone"),
                city.oil - cost.get("oil"), city.rare - cost.get("rare"),
                city.gold, city.idlePop - workerDelta, city.lastCalcTime);
    }

    private Map<String, Object> preview(CityMapper.City city, GameConfigHolder.BuildingDef def, int target) {
        Map<String, Object> m = new LinkedHashMap<>();
        int maxLevel = "wall".equals(def.kind) ? 11 : 10;
        if (target > maxLevel) {
            m.put("nextCost", null);
            m.put("nextTimeSec", 0);
            m.put("reason", "已达到最高等级");
            return m;
        }
        m.put("nextCost", withRaceCost(city, costFor(def, target)));
        m.put("raceBuildCostMult", raceBonusService.buildCostMult(city.playerId));
        m.put("nextTimeSec", timeFor(def, target));
        if (target > 1) {
            String reason = def.kind.equals("townhall")
                    ? townhallBlockReason(city, target)
                    : ("res".equals(def.kind) || def.id == TYPE_HOUSE) && city.townhallLevel < Math.max(1, target - 1)
                    ? "升 " + target + " 级需要市政中心 ≥ " + Math.max(1, target - 1) + " 级" : null;
            if (def.id == TYPE_SHIPYARD) {
                String techBlock = shipyardTechReason(city, target);
                if (techBlock != null) reason = techBlock;
            }
            m.put("reason", reason);
        }
        return m;
    }

    /** 船坞等级受本城重工业技术生效等级限制：建造 1 级需 ≥1，升 N 级需 ≥N。 */
    private String shipyardTechReason(CityMapper.City city, int target) {
        int techLevel = techEffectService.effectiveLevel(city, TECH_HEAVY_INDUSTRY);
        if (techLevel >= target) return null;
        String action = target <= 1 ? "建造船坞" : "船坞升 " + target + " 级";
        return action + "需要重工业技术本城生效 ≥ " + target + " 级（当前 " + techLevel + " 级）";
    }

    /** 0→1 建造成本（城墙特例） */
    private Map<String, Long> buildCost0(GameConfigHolder.BuildingDef def) {
        Map<String, Long> cost = new LinkedHashMap<>();
        if ("wall".equals(def.kind)) {
            GameConfigHolder.WALL_BUILD_COST.forEach((k, v) -> cost.put(k, Math.round(v * 1.25)));
            return cost;
        }
        def.cost.forEach((k, v) -> cost.put(k, Math.round(v * 0.6 * 1.25)));
        return cost;
    }

    /** 0→1 建造时间 = 1→2 × 0.6（城墙 300 秒特例） */
    private long buildTime0(GameConfigHolder.BuildingDef def) {
        return "wall".equals(def.kind) ? 375 : Math.round(def.baseTime * 0.6 * 1.25);
    }

    /** buildable 清单项的成本/时间预览 */
    private Map<String, Object> buildCost(GameConfigHolder.BuildingDef def, CityMapper.City city) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("cost", withRaceCost(city, buildCost0(def)));
        m.put("raceBuildCostMult", raceBonusService.buildCostMult(city.playerId));
        m.put("timeSec", buildTime0(def));
        return m;
    }

    /** 夜兔种族：建筑新建/升级成本 -10%（向上取整，最低 1），时间不变。 */
    private Map<String, Long> withRaceCost(CityMapper.City city, Map<String, Long> raw) {
        double mult = raceBonusService.buildCostMult(city.playerId);
        if (mult == 1.0) return raw;
        Map<String, Long> cost = new LinkedHashMap<>();
        for (Map.Entry<String, Long> e : raw.entrySet()) {
            // 种族折扣只对非零成本生效；0 成本不能因为“最低 1”而被抬成 1（例如建筑粮食成本）。
            long value = e.getValue() == null ? 0L : e.getValue();
            cost.put(e.getKey(), value <= 0 ? 0L : Math.max(1L, (long) Math.ceil(value * mult)));
        }
        return cost;
    }

    /** 升到 target 级的成本/时间 = 1→2 × 系数(target)（04-建筑体系） */
    private Map<String, Long> costFor(GameConfigHolder.BuildingDef def, int target) {
        double baseFactor = GameConfigHolder.BUILD_COST_FACTOR.getOrDefault(target, target >= 11 ? 46.875 : 1.0);
        // 7~10 级资源成本在当前曲线基础上再翻倍（时间不变）
        double levelResourceExtra = (target >= 7 && target <= 10) ? 2.0 : 1.0;
        double factor = baseFactor * 1.25 * highCostExtra(target) * levelResourceExtra;
        Map<String, Long> cost = new LinkedHashMap<>();
        def.cost.forEach((k, v) -> cost.put(k, Math.round(v * factor)));
        return cost;
    }

    private long timeFor(GameConfigHolder.BuildingDef def, int target) {
        long base = def.baseTime;
        if (target == 7) return Math.max(7_200L, Math.round(base * 30.0));
        if (target == 8) return Math.min(36_000L, Math.max(10_800L, Math.round(base * 45.0)));
        if (target == 9) return Math.min(36_000L, Math.max(10_800L, Math.round(base * 60.0)));
        if (target >= 10) return Math.max(86_400L, Math.round(base * 120.0));
        return Math.round(base * GameConfigHolder.COST_FACTOR.getOrDefault(target, 1.0) * 1.25);
    }

    private double highCostExtra(int target) {
        return switch (target) {
            case 6 -> 1.2;
            case 7 -> 1.4;
            case 8 -> 1.6;
            case 9 -> 1.8;
            case 10, 11 -> 2.0;
            default -> 1.0;
        };
    }

    private String buildBlockReason(CityMapper.City city, GameConfigHolder.BuildingDef def,
                                    int resUsed, int freeUsed) {
        switch (def.kind) {
            case "res" -> {
                if (resUsed >= resSlots(city.townhallLevel)) {
                    return "资源地块已满（" + resSlots(city.townhallLevel) + " 块）";
                }
                if (city.townhallLevel < 1) return "需要市政中心 1 级";
            }
            case "free" -> {
                if (freeUsed >= FREE_SLOTS) return "自由地块已满（" + FREE_SLOTS + " 块）";
                if (buildingMapper.countByType(city.id, def.id) >= def.maxCount) {
                    return def.name + " 达到可建数量上限（" + def.maxCount + "）";
                }
                if (def.id == TYPE_SHIPYARD) {
                    if (!tileMapper.existsSeaNear(city.tileX, city.tileY, SHIPYARD_SEA_RANGE)) {
                        return "城市周边 2 格内没有海洋地块，无法建造船坞（需海洋/海底森林/海底油田）";
                    }
                    String techBlock = shipyardTechReason(city, 1);
                    if (techBlock != null) {
                        return techBlock;
                    }
                }
                if (def.id == TYPE_HOSPITAL) {
                    int light = buildingMapper.maxLevelByType(city.id, 9);
                    int houses = buildingMapper.countByTypeMinLevel(city.id, TYPE_HOUSE, 2);
                    if (city.townhallLevel < 2) return "建造医院需要市政中心 ≥2 级";
                    if (light < 3) return "建造医院需要轻工厂 ≥3 级（当前 " + light + "）";
                    if (houses < 2) return "建造医院需要至少 2 座 ≥2 级住宅（当前 " + houses + " 座）";
                }
            }
            case "wall" -> {
                if (buildingMapper.countByType(city.id, TYPE_WALL) > 0) return "城墙已建造";
            }
            default -> { return null; }
        }
        return null;
    }

    /** 市政中心升 N 级前置（04-城市升级与建筑等级前置） */
    private String townhallBlockReason(CityMapper.City city, int target) {
        if (target > 10) return "城市已达 10 级上限";
        int wallLevel = wallLevel(city.id);
        // 5 级以后每级：城墙 = 目标等级−1，任意非城墙建筑 = 目标等级，数量 = 目标等级。
        if (target >= 6) {
            if (wallLevel < target - 1) return "需要城墙 ≥ " + (target - 1) + " 级";
            int count = buildingMapper.countBuildingsMinLevel(city.id, target);
            if (count < target) {
                return "需要 " + target + " 座 ≥" + target + " 级建筑（当前 " + count + " 座）";
            }
            return null;
        }
        if (wallLevel < target / 2) return "需要城墙 ≥ " + (target / 2) + " 级";
        if (buildingMapper.countByTypeMinLevel(city.id, 4, target - 1)
                + buildingMapper.countByTypeMinLevel(city.id, 5, target - 1)
                + buildingMapper.countByTypeMinLevel(city.id, 6, target - 1)
                + buildingMapper.countByTypeMinLevel(city.id, 7, target - 1) < target) {
            return "需要生产建筑 ≥ " + target + " 座（每座 ≥ " + (target - 1) + " 级）";
        }
        if (buildingMapper.countByTypeMinLevel(city.id, TYPE_HOUSE, target) < target) {
            return "需要住宅 ≥ " + target + " 座（每座 ≥ " + target + " 级）";
        }
        return null;
    }

    private int wallLevel(long cityId) {
        List<BuildingMapper.Building> walls = buildingMapper.findByCity(cityId).stream()
                .filter(b -> b.buildingType == TYPE_WALL).toList();
        return walls.isEmpty() ? 0 : walls.get(0).level;
    }

    /** 达到/超过软上限后，该资源的自然产出按 0 展示（存量本身保留，02） */
    private long capped(long current, long rate, long cap) {
        return current >= cap ? 0 : rate;
    }

    private Map<String, Object> baseCityDto(CityMapper.City c, ProductionCalculator.Production prod) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("id", c.id);
        m.put("name", c.name);
        m.put("tileId", c.tileId);
        m.put("tileX", c.tileX);
        m.put("tileY", c.tileY);
        m.put("townhallLevel", c.townhallLevel);
        m.put("taxRate", c.taxRate);
        m.put("resources", Map.of(
                "food", c.food, "stone", c.stone, "oil", c.oil, "rare", c.rare, "gold", c.gold));
        m.put("caps", Map.of(
                "food", prod.foodCap, "stone", prod.stoneCap, "oil", prod.oilCap,
                "rare", prod.rareCap, "gold", prod.goldCap));
        // 软上限：其他资源满仓后自然产出显示为 +0；粮食满仓时产出仍优先抵扣消耗。
        long foodProduce = prod.foodRate;
        long stoneProduce = capped(c.stone, prod.stoneRate, prod.stoneCap);
        long oilProduce = capped(c.oil, prod.oilRate, prod.oilCap);
        long rareProduce = capped(c.rare, prod.rareRate, prod.rareCap);
        long goldProduce = capped(c.gold, prod.goldRate, prod.goldCap);
        long foodRawNet = prod.foodRate - prod.foodConsumption;
        long foodNet;
        if (c.food >= prod.foodCap) {
            // 满仓时产出不进仓库，但先抵扣消耗；产出大于消耗时多余部分浪费。
            foodNet = Math.min(0, foodRawNet);
        } else {
            long room = Math.max(0, prod.foodCap - c.food);
            foodNet = foodRawNet >= 0 ? Math.min(foodRawNet, room) : foodRawNet;
        }
        m.put("rates", Map.of(
                "food", foodNet,
                "stone", stoneProduce, "oil", oilProduce,
                "rare", rareProduce, "gold", goldProduce - prod.officerGold,
                "foodProduce", foodProduce, "foodConsumption", prod.foodConsumption));
        // 产速拆分：基础产出 / 市长系数 / 科技加成 / 野地加成 / 粮食消耗（前端明细展示）
        m.put("ratesDetail", Map.ofEntries(
                Map.entry("base", Map.of("food", prod.foodBase, "stone", prod.stoneBase,
                        "oil", prod.oilBase, "rare", prod.rareBase)),
                Map.entry("mayorFactor", prod.mayorFactor),
                Map.entry("tech", Map.of("food", prod.techFood, "stone", prod.techStone,
                        "oil", prod.techOil, "rare", prod.techRare)),
                Map.entry("wild", Map.of("food", Math.round(prod.wildFood * 100),
                        "stone", Math.round(prod.wildStone * 100),
                        "oil", Math.round(prod.wildOil * 100),
                        "rare", Math.round(prod.wildRare * 100))),
                Map.entry("raceFactor", raceBonusService.productionMult(c.playerId)),
                Map.entry("raceName", raceBonusService.of(c.playerId) == null ? "" : raceBonusService.of(c.playerId).name),
                Map.entry("atCap", Map.of("food", c.food >= prod.foodCap, "stone", c.stone >= prod.stoneCap,
                        "oil", c.oil >= prod.oilCap, "rare", c.rare >= prod.rareCap,
                        "gold", c.gold >= prod.goldCap)),
                Map.entry("storageTech", prod.storageTech),
                Map.entry("foodConsume", prod.foodConsumption),
                Map.entry("popFood", prod.popFood),
                Map.entry("cityGarrisonFood", prod.cityGarrisonFood),
                Map.entry("cityGarrisonUnits", prod.cityGarrisonUnits),
                Map.entry("trainingQueue", prod.trainingQueue),
                Map.entry("fieldGarrisonFood", prod.fieldGarrisonFood),
                Map.entry("fieldGarrisonUnits", prod.fieldGarrisonUnits),
                Map.entry("officerGold", prod.officerGold)));
        m.put("population", c.population);
        m.put("workingPop", prod.workingPop);
        m.put("idlePop", c.idlePop);
        m.put("laborRatio", prod.laborRatio);
        m.put("storeFoodPct", c.storeFoodPct);
        m.put("storeStonePct", c.storeStonePct);
        m.put("storeOilPct", c.storeOilPct);
        m.put("storeRarePct", c.storeRarePct);
        m.put("popCap", prod.popCap);
        m.put("popGrowthPct", prod.popGrowthPct);
        m.put("wallBroken", c.wallBroken);
        return m;
    }
}
