package com.ag.application;

import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.BuildingMapper;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.ProductionMapper;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.time.OffsetDateTime;
import java.util.*;

/**
 * 征兵系统（04 §兵工厂与部队生产系统、08-兵种系统）：
 * 每厂 1 条串行线、队列容量 = 兵工厂等级 + 1；订单原子发放；取消全额返还；前置表解锁。
 */
@Service
public class ProductionService {

    public static final int TYPE_FACTORY = 11;
    public static final int TYPE_LIGHT = 9;
    public static final int TYPE_HEAVY = 10;
    public static final int TYPE_AIRPORT = 12;
    public static final int TYPE_DOCK = 13;
    public static final int TYPE_HQ = 16;

    private static final ObjectMapper MAPPER = new ObjectMapper();
    /** 10.6.6 快速动员：L1~L10 训练时间减少百分比 */
    private static final int[] TRAIN_REDUCE = {0, 10, 18, 26, 34, 42, 50, 58, 66, 73, 80};

    private final CityMapper cityMapper;
    private final BuildingMapper buildingMapper;
    private final ProductionMapper productionMapper;
    private final TechEffectService techEffectService;
    private final ArmyCapacityService armyCapacityService;
    private final RaceBonusService raceBonusService;

    public ProductionService(CityMapper cityMapper, BuildingMapper buildingMapper,
                             ProductionMapper productionMapper, TechEffectService techEffectService,
                             ArmyCapacityService armyCapacityService, RaceBonusService raceBonusService) {
        this.cityMapper = cityMapper;
        this.buildingMapper = buildingMapper;
        this.productionMapper = productionMapper;
        this.techEffectService = techEffectService;
        this.armyCapacityService = armyCapacityService;
        this.raceBonusService = raceBonusService;
    }

    /** 征兵页：兵工厂队列 + 17 兵种解锁状态 + 城市存量 */
    @Transactional
    public Map<String, Object> view(long playerId, long cityId) {
        CityMapper.City city = owned(playerId, cityId);
        int factoryLevel = buildingMapper.maxLevelByType(cityId, TYPE_FACTORY);
        if (factoryLevel < 1) {
            throw new BizException(ErrorCode.PARAM_INVALID, "兵工厂尚未建造（城市内政 → 建造）");
        }
        completeFinished(cityId, OffsetDateTime.now()); // 惰性完工
        reflowQueuedTrainingForCity(city, OffsetDateTime.now()); // 科技升级后补算排队订单

        Map<Long, List<ProductionMapper.UnitOrder>> byFactory = new HashMap<>();
        for (ProductionMapper.UnitOrder o : productionMapper.findActiveByCity(cityId)) {
            byFactory.computeIfAbsent(o.factoryId, k -> new ArrayList<>()).add(o);
        }
        List<Map<String, Object>> factoryList = new ArrayList<>();
        for (BuildingMapper.Building f : activeFactories(cityId)) {
            List<Map<String, Object>> orderDtos = new ArrayList<>();
            for (ProductionMapper.UnitOrder o : byFactory.getOrDefault(f.id, List.of())) {
                orderDtos.add(Map.of("id", o.id, "name", GameConfigHolder.troop(o.unitType).name,
                        "unitType", o.unitType, "count", o.unitCount,
                        "finishAt", o.finishAt.toInstant().toEpochMilli()));
            }
            factoryList.add(Map.of("id", f.id, "level", f.level,
                    "cap", f.level + 1, "used", byFactory.getOrDefault(f.id, List.of()).size(),
                    "orders", orderDtos));
        }

        Map<String, Integer> bLevels = buildingLevels(cityId);
        Map<String, Integer> techLevels = techLevels(city);
        Integer raceId = raceBonusService.raceIdOf(playerId);
        String raceKey = raceId == null ? null : String.valueOf(raceId);
        List<Map<String, Object>> troops = new ArrayList<>();
        for (GameConfigHolder.TroopDef def : GameConfigHolder.troops()) {
            if (def.retired) continue; // 软退役兵种不再出现在招募列表
            String reason = unlockReason(def, bLevels, techLevels);
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("id", def.id);
            m.put("name", def.name);
            m.put("alias", raceAlias(def, raceKey));
            m.put("lore", raceLore(def, raceKey));
            m.put("desc", def.desc);
            m.put("category", def.category);
            m.put("hp", def.hp);
            m.put("armor", def.armor);
            m.put("atk", def.atk);
            m.put("speed", def.speed);
            m.put("range", def.range);
            m.put("load", def.load);
            m.put("foodPerUnit", def.foodPerUnit);
            m.put("buildSec", trainingSeconds(city, def, 1));
            // 克制系数（第八章）：前端卡片展示具体数值
            m.put("vsAir", def.vsAir);
            m.put("vsGround", def.vsGround);
            m.put("vsSea", def.vsSea);
            m.put("vsFort", def.vsFort);
            m.put("cost", Map.of("stone", def.cost.stone * 1L, "oil", def.cost.oil * 1L,
                    "rare", def.cost.rare * 1L, "pop", def.cost.pop * 1L));
            m.put("unlocked", reason == null);
            m.put("reason", reason);
            m.put("factoryReq", def.unlock.factory);
            troops.add(m);
        }

        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("factoryLevel", factoryLevel);
        ret.put("factories", factoryList);
        ret.put("troops", troops);
        // 存量兵序列化用小写键（前端契约：unittype/unitcount）
        List<Map<String, Object>> units = new ArrayList<>();
        for (ProductionMapper.UnitRow u : productionMapper.unitsOfCity(cityId)) {
            units.add(Map.of("unittype", u.unitType, "unitcount", u.unitCount));
        }
        ret.put("units", units);
        ret.put("idlePop", city.idlePop);
        ret.put("hqLevel", armyCapacityService.hqLevel(cityId));
        ret.put("unitCap", armyCapacityService.unitCap(cityId));
        ret.put("resources", Map.of("food", city.food, "stone", city.stone, "oil", city.oil,
                "rare", city.rare, "gold", city.gold));
        return ret;
    }

    /** 下单：原子扣资源与人口 → 按厂拆分排队（04 §1/§2） */
    @Transactional
    public void create(long playerId, long cityId, int unitType, int count, Long factoryId) {
        CityMapper.City city = owned(playerId, cityId);
        GameConfigHolder.TroopDef def = GameConfigHolder.troop(unitType);
        if (def.retired) {
            throw new BizException(ErrorCode.PARAM_INVALID, "该兵种已退役，无法招募");
        }
        String reason = unlockReason(def, buildingLevels(cityId), techLevels(city));
        if (reason != null) {
            throw new BizException(ErrorCode.PARAM_INVALID, "兵种未解锁：" + reason);
        }

        List<BuildingMapper.Building> allFactories = activeFactories(cityId);
        if (allFactories.isEmpty()) {
            throw new BizException(ErrorCode.PARAM_INVALID, "兵工厂尚未建造");
        }
        List<BuildingMapper.Building> factories = eligibleFactories(allFactories, def);
        if (factories.isEmpty()) {
            throw new BizException(ErrorCode.PARAM_INVALID,
                    "没有达到 " + def.unlock.factory + " 级的兵工厂，无法生产" + def.name);
        }
        if (factoryId != null && allFactories.stream().noneMatch(f -> f.id == factoryId)) {
            throw new BizException(ErrorCode.PARAM_INVALID, "指定兵工厂不存在");
        }
        if (factoryId != null && factories.stream().noneMatch(f -> f.id == factoryId)) {
            throw new BizException(ErrorCode.PARAM_INVALID,
                    "该兵工厂等级不足，生产" + def.name + "需要兵工厂 " + def.unlock.factory + " 级");
        }

        // 拆分：手动指定整单进该厂；自动模式尽量平均、余数给编号靠前的厂
        List<BuildingMapper.Building> targets;
        List<Integer> portions = new ArrayList<>();
        if (factoryId != null) {
            targets = List.of(factories.stream().filter(f -> f.id == factoryId).findFirst().get());
            portions.add(count);
        } else {
            targets = factories;
            int base = count / factories.size();
            int rem = count % factories.size();
            for (int i = 0; i < factories.size(); i++) {
                portions.add(base + (i < rem ? 1 : 0));
            }
        }

        // 队列容量校验：任一不足 → 整单拒绝，不扣资源（04 §2）
        for (int i = 0; i < targets.size(); i++) {
            if (portions.get(i) > 0
                    && productionMapper.countActiveByFactory(targets.get(i).id) + 1 > targets.get(i).level + 1) {
                throw new BizException(ErrorCode.SLOT_OCCUPIED, "产能已满，不能招兵（队列容量 = 兵工厂等级 + 1）");
            }
        }

        long stone = (long) def.cost.stone * count;
        long oil = (long) def.cost.oil * count;
        long rare = (long) def.cost.rare * count;
        long popCost = (long) def.cost.pop * count;
        if (city.stone < stone || city.oil < oil || city.rare < rare) {
            throw new BizException(ErrorCode.RESOURCE_SHORTAGE,
                    "资源不足（需 矿" + stone + " / 油" + oil + " / 稀" + rare + "）");
        }
        if (city.idlePop < popCost) {
            throw new BizException(ErrorCode.POPULATION_SHORTAGE,
                    "空闲人口不足（当前 " + city.idlePop + "，需 " + popCost + "），请等待人口恢复");
        }
        OffsetDateTime now = OffsetDateTime.now();
        cityMapper.settle(cityId, city.food, city.stone - stone, city.oil - oil,
                city.rare - rare, city.gold, city.idlePop - popCost, now);
        cityMapper.updatePops(cityId, city.population - popCost, city.workingPop, city.idlePop - popCost);

        for (int i = 0; i < targets.size(); i++) {
            int portion = portions.get(i);
            if (portion <= 0) continue;
            BuildingMapper.Building f = targets.get(i);
            OffsetDateTime end = productionMapper.queueEnd(f.id, now)
                    .plusSeconds(trainingSeconds(city, def, portion));
            ProductionMapper.UnitOrder o = new ProductionMapper.UnitOrder();
            o.cityId = cityId;
            o.factoryId = f.id;
            o.unitType = unitType;
            o.unitCount = portion;
            o.finishAt = end;
            try {
                o.costSnapshot = MAPPER.writeValueAsString(Map.of(
                        "stone", stone * portion / count, "oil", oil * portion / count,
                        "rare", rare * portion / count, "pop", popCost * portion / count));
            } catch (Exception e) {
                throw new IllegalStateException(e);
            }
            productionMapper.insert(o);
        }
    }

    /**
     * 快速暴兵：每个空闲队列槽各下 1 单，一次填满所有兵工厂卡槽。
     * 全部队列已满时直接拒绝，不允许排到队列后面。
     */
    @Transactional
    public Map<String, Object> createRapid(long playerId, long cityId, int unitType, int count) {
        if (count <= 0) throw new BizException(ErrorCode.PARAM_INVALID, "每槽数量必须大于 0");
        CityMapper.City city = owned(playerId, cityId);
        GameConfigHolder.TroopDef def = GameConfigHolder.troop(unitType);
        if (def.retired) {
            throw new BizException(ErrorCode.PARAM_INVALID, "该兵种已退役，无法招募");
        }
        String reason = unlockReason(def, buildingLevels(cityId), techLevels(city));
        if (reason != null) {
            throw new BizException(ErrorCode.PARAM_INVALID, "兵种未解锁：" + reason);
        }

        List<BuildingMapper.Building> allFactories = activeFactories(cityId);
        if (allFactories.isEmpty()) {
            throw new BizException(ErrorCode.PARAM_INVALID, "兵工厂尚未建造");
        }
        List<BuildingMapper.Building> factories = eligibleFactories(allFactories, def);
        if (factories.isEmpty()) {
            throw new BizException(ErrorCode.PARAM_INVALID,
                    "没有达到 " + def.unlock.factory + " 级的兵工厂，无法快速暴兵");
        }
        OffsetDateTime now = OffsetDateTime.now();
        completeFinished(cityId, now); // 先把到点订单发放，避免把已完成的槽误判为占用

        // 每个空槽都占 1 个订单；同一座厂可能出现多次，保证所有卡槽用满
        List<BuildingMapper.Building> slots = new ArrayList<>();
        for (BuildingMapper.Building f : factories) {
            int used = productionMapper.countActiveByFactory(f.id);
            int free = Math.max(0, f.level + 1 - used);
            for (int i = 0; i < free; i++) slots.add(f);
        }
        if (slots.isEmpty()) {
            throw new BizException(ErrorCode.SLOT_OCCUPIED,
                    "所有兵工厂队列已满，无法快速暴兵（新订单直接拒绝）");
        }

        long totalCount = (long) count * slots.size();
        long stone = (long) def.cost.stone * totalCount;
        long oil = (long) def.cost.oil * totalCount;
        long rare = (long) def.cost.rare * totalCount;
        long popCost = (long) def.cost.pop * totalCount;
        if (city.stone < stone || city.oil < oil || city.rare < rare) {
            throw new BizException(ErrorCode.RESOURCE_SHORTAGE,
                    "资源不足（需 矿" + stone + " / 油" + oil + " / 稀" + rare + "）");
        }
        if (city.idlePop < popCost) {
            throw new BizException(ErrorCode.POPULATION_SHORTAGE,
                    "空闲人口不足（当前 " + city.idlePop + "，需 " + popCost + "），请等待人口恢复");
        }

        cityMapper.settle(cityId, city.food, city.stone - stone, city.oil - oil,
                city.rare - rare, city.gold, city.idlePop - popCost, now);
        cityMapper.updatePops(cityId, city.population - popCost, city.workingPop, city.idlePop - popCost);

        long perSlotStone = (long) def.cost.stone * count;
        long perSlotOil = (long) def.cost.oil * count;
        long perSlotRare = (long) def.cost.rare * count;
        long perSlotPop = (long) def.cost.pop * count;
        for (BuildingMapper.Building f : slots) {
            OffsetDateTime end = productionMapper.queueEnd(f.id, now)
                    .plusSeconds(trainingSeconds(city, def, count));
            ProductionMapper.UnitOrder o = new ProductionMapper.UnitOrder();
            o.cityId = cityId;
            o.factoryId = f.id;
            o.unitType = unitType;
            o.unitCount = count;
            o.finishAt = end;
            try {
                o.costSnapshot = MAPPER.writeValueAsString(Map.of(
                        "stone", perSlotStone, "oil", perSlotOil,
                        "rare", perSlotRare, "pop", perSlotPop));
            } catch (Exception e) {
                throw new IllegalStateException(e);
            }
            productionMapper.insert(o);
        }

        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("orders", slots.size());
        ret.put("totalCount", totalCount);
        ret.put("perSlot", count);
        return ret;
    }

    /**
     * 重新调配：把当前进行中的训练订单重新分配到所有“达到该兵种兵工厂等级要求”的厂房，
     * 让空闲厂房并行生产。订单数量、成本快照、资源与人口都不变，只调整 factory_id 与完成时间。
     * 完成时间 = 目标厂当前队列末尾 + 订单剩余进度（不超过重新生产的完整时长），
     * 因此快完成的订单不会被重置成满时长，排队等待则通过换到空闲厂被消除。
     */

    /**
     * 快速动员科技升级后：当前正在生产的第一单保持其完成时间，后面排队中的订单按新科技
     * 重新计算单量时长并顺延；只缩短、不延长，避免覆盖加速券已经缩短的订单。
     */
    private void reflowQueuedTrainingForCity(CityMapper.City city, OffsetDateTime now) {
        completeFinished(city.id, now);
        Map<Long, List<ProductionMapper.UnitOrder>> byFactory = new HashMap<>();
        for (ProductionMapper.UnitOrder o : productionMapper.findActiveByCity(city.id)) {
            byFactory.computeIfAbsent(o.factoryId, k -> new ArrayList<>()).add(o);
        }
        for (List<ProductionMapper.UnitOrder> queue : byFactory.values()) {
            if (queue.size() <= 1) continue;
            OffsetDateTime cursor = queue.get(0).finishAt;
            for (int i = 1; i < queue.size(); i++) {
                ProductionMapper.UnitOrder o = queue.get(i);
                GameConfigHolder.TroopDef def = GameConfigHolder.troop(o.unitType);
                long needSec = trainingSeconds(city, def, o.unitCount);
                long gapSec = java.time.Duration.between(cursor, o.finishAt).getSeconds();
                if (gapSec > needSec + 1) {
                    OffsetDateTime next = cursor.plusSeconds(needSec);
                    productionMapper.reschedule(o.id, o.factoryId, next);
                    cursor = next;
                } else {
                    // 已经是当前科技的速度（或更短），保持原时间，避免覆盖加速券效果
                    cursor = o.finishAt;
                }
            }
        }
    }

    @Transactional
    public void reflowQueuedTraining(long playerId) {
        OffsetDateTime now = OffsetDateTime.now();
        for (CityMapper.City city : cityMapper.findByPlayerId(playerId)) {
            reflowQueuedTrainingForCity(city, now);
        }
    }

    @Transactional
    public Map<String, Object> reallocate(long playerId, long cityId) {
        CityMapper.City city = owned(playerId, cityId);
        OffsetDateTime now = OffsetDateTime.now();
        completeFinished(cityId, now);

        List<ProductionMapper.UnitOrder> orders = productionMapper.findActiveByCity(cityId);
        List<BuildingMapper.Building> factories = activeFactories(cityId);
        if (orders.isEmpty()) {
            throw new BizException(ErrorCode.PARAM_INVALID, "当前没有进行中的训练订单");
        }
        if (factories.isEmpty()) {
            throw new BizException(ErrorCode.PARAM_INVALID, "兵工厂尚未建造");
        }

        record Work(ProductionMapper.UnitOrder order, GameConfigHolder.TroopDef def, long remainingSec) {}
        List<Work> work = new ArrayList<>();
        for (ProductionMapper.UnitOrder o : orders) {
            GameConfigHolder.TroopDef def;
            try {
                def = GameConfigHolder.troop(o.unitType);
            } catch (Exception e) {
                throw new BizException(ErrorCode.PARAM_INVALID, "订单兵种不存在，无法重新调配");
            }
            int need = Math.max(1, def.unlock.factory);
            if (factories.stream().noneMatch(f -> f.level >= need)) {
                throw new BizException(ErrorCode.PARAM_INVALID,
                        "订单「" + def.name + "」没有达到 " + need + " 级的兵工厂，无法重新调配");
            }
            long fullSec = Math.max(1L, (long) def.buildSec * Math.max(1, o.unitCount));
            long remain = Math.max(1L, java.time.Duration.between(now, o.finishAt).getSeconds());
            work.add(new Work(o, def, Math.min(fullSec, remain)));
        }
        // 长订单优先分配到预计最早空闲的达标厂，避免短订单占满空位导致长订单无处可去。
        work.sort((a, b) -> Long.compare(b.remainingSec, a.remainingSec));

        Map<Long, OffsetDateTime> cursor = new HashMap<>();
        Map<Long, Integer> used = new HashMap<>();
        for (BuildingMapper.Building f : factories) {
            cursor.put(f.id, now);
            used.put(f.id, 0);
        }
        record Placed(ProductionMapper.UnitOrder order, BuildingMapper.Building factory, OffsetDateTime finish) {}
        List<Placed> placed = new ArrayList<>();
        for (Work w : work) {
            int need = Math.max(1, w.def.unlock.factory);
            BuildingMapper.Building best = null;
            for (BuildingMapper.Building f : factories) {
                if (f.level < need) continue;
                if (used.getOrDefault(f.id, 0) >= f.level + 1) continue;
                if (best == null || cursor.get(f.id).isBefore(cursor.get(best.id))) best = f;
            }
            if (best == null) {
                throw new BizException(ErrorCode.SLOT_OCCUPIED,
                        "达标兵工厂的队列卡槽不足，无法重新调配全部订单");
            }
            OffsetDateTime finish = cursor.get(best.id).plusSeconds(w.remainingSec);
            cursor.put(best.id, finish);
            used.put(best.id, used.getOrDefault(best.id, 0) + 1);
            placed.add(new Placed(w.order, best, finish));
        }
        for (Placed p : placed) {
            productionMapper.reschedule(p.order.id, p.factory.id, p.finish);
        }
        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("moved", placed.size());
        ret.put("factories", factories.size());
        ret.put("message", "已重新调配 " + placed.size() + " 个订单，达标兵工厂已并行生产");
        return ret;
    }

    /** 主动解散：按当前兵数返还训练人口（02 §5 / 08 §单位归属），被歼灭不返还。 */
    @Transactional
    public Map<String, Object> disband(long playerId, long cityId, int unitType, long count) {
        if (count <= 0) throw new BizException(ErrorCode.PARAM_INVALID, "解散数量必须大于 0");
        CityMapper.City city = owned(playerId, cityId);
        GameConfigHolder.TroopDef def = GameConfigHolder.troop(unitType);
        if (productionMapper.deductUnits(cityId, unitType, count) == 0) {
            throw new BizException(ErrorCode.PARAM_INVALID, "存量不足，无法解散 " + count + " 个 " + def.name);
        }
        productionMapper.purgeZero(cityId);
        long pop = (long) def.cost.pop * count;
        OffsetDateTime now = OffsetDateTime.now();
        cityMapper.settle(cityId, city.food, city.stone, city.oil, city.rare, city.gold,
                city.idlePop + pop, now);
        cityMapper.updatePops(cityId, city.population + pop, city.workingPop, city.idlePop + pop);
        Map<String, Object> ret = new java.util.LinkedHashMap<>();
        ret.put("unitType", unitType);
        ret.put("count", count);
        ret.put("popReturned", pop);
        return ret;
    }

    /** 取消订单：全额返还资源与人口（04 §1） */
    @Transactional
    public void cancel(long playerId, long orderId) {
        ProductionMapper.UnitOrder o = productionMapper.findById(orderId);
        if (o == null) throw new BizException(ErrorCode.PARAM_INVALID, "订单不存在");
        CityMapper.City city = owned(playerId, o.cityId);
        if (productionMapper.cancel(orderId) == 0) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "订单已完成，无法取消");
        }
        Map<?, ?> cost = readCost(o.costSnapshot);
        long stone = num(cost.get("stone")), oil = num(cost.get("oil")),
                rare = num(cost.get("rare")), pop = num(cost.get("pop"));
        OffsetDateTime now = OffsetDateTime.now();
        cityMapper.settle(o.cityId, city.food, city.stone + stone, city.oil + oil,
                city.rare + rare, city.gold, city.idlePop + pop, now);
        cityMapper.updatePops(o.cityId, city.population + pop, city.workingPop, city.idlePop + pop);
    }

    /** 后台结算：扫描所有城市到点训练订单，避免进程重启/页面不打开时队列停在 0 秒。 */
    @Transactional
    public int settleDueAll() {
        OffsetDateTime now = OffsetDateTime.now();
        int cities = 0;
        for (Long cityId : productionMapper.citiesWithDueOrders(now)) {
            completeFinished(cityId, now);
            cities++;
        }
        return cities;
    }

    /** 惰性完工：到点订单一次性发放归入城市存量（04 §1：订单是原子的） */
    @Transactional
    public void completeFinished(long cityId, OffsetDateTime now) {
        for (Map<String, Object> row : productionMapper.lockFinished(cityId, now)) {
            productionMapper.addUnits(cityId,
                    ((Number) row.get("unittype")).intValue(),
                    ((Number) row.get("unitcount")).longValue());
            productionMapper.complete(((Number) row.get("id")).longValue());
        }
    }

    // ---------------------------------------------------------------- 内部工具

    private List<BuildingMapper.Building> eligibleFactories(List<BuildingMapper.Building> factories,
                                                            GameConfigHolder.TroopDef def) {
        int need = Math.max(1, def.unlock.factory);
        List<BuildingMapper.Building> list = new ArrayList<>();
        for (BuildingMapper.Building b : factories) {
            if (b.level >= need) list.add(b);
        }
        return list;
    }

    private List<BuildingMapper.Building> activeFactories(long cityId) {
        List<BuildingMapper.Building> list = new ArrayList<>();
        for (BuildingMapper.Building b : buildingMapper.findByCity(cityId)) {
            if (b.buildingType == TYPE_FACTORY && b.level >= 1) {
                // 升级中的兵工厂按当前等级继续可用（升级期间生效的是原等级）
                list.add(b);
            }
        }
        return list;
    }

    private Map<String, Integer> buildingLevels(long cityId) {
        Map<String, Integer> m = new HashMap<>();
        for (BuildingMapper.Building b : buildingMapper.findByCity(cityId)) {
            // 升级中按原等级生效：不因 upgradingTo 跳过
            if (b.level < 1) continue;
            String key = switch (b.buildingType) {
                case TYPE_FACTORY -> "factory";
                case TYPE_LIGHT -> "light";
                case TYPE_HEAVY -> "heavy";
                case TYPE_AIRPORT -> "airport";
                case TYPE_DOCK -> "dock";
                case TYPE_HQ -> "hq";
                default -> null;
            };
            if (key != null) m.merge(key, b.level, Math::max);
        }
        return m;
    }

    private Map<String, Integer> techLevels(CityMapper.City city) {
        Map<String, Integer> m = new HashMap<>();
        for (GameConfigHolder.TechDef def : GameConfigHolder.techs()) {
            m.put(String.valueOf(def.id), techEffectService.effectiveLevel(city, def.id));
        }
        return m;
    }

    /** 兵种建设前置（08 三张表）：全部满足才解锁 */
    private String unlockReason(GameConfigHolder.TroopDef def,
                                Map<String, Integer> bLevels, Map<String, Integer> techLevels) {
        GameConfigHolder.Unlock u = def.unlock;
        if (u.factory > 0 && bLevels.getOrDefault("factory", 0) < u.factory) return "需兵工厂 " + u.factory + " 级";
        if (u.light > 0 && bLevels.getOrDefault("light", 0) < u.light) return "需轻工厂 " + u.light + " 级";
        if (u.heavy > 0 && bLevels.getOrDefault("heavy", 0) < u.heavy) return "需重工厂 " + u.heavy + " 级";
        if (u.airport > 0 && bLevels.getOrDefault("airport", 0) < u.airport) return "需机场 " + u.airport + " 级";
        if (u.dock > 0 && bLevels.getOrDefault("dock", 0) < u.dock) return "需船坞 " + u.dock + " 级";
        if (u.hq > 0 && bLevels.getOrDefault("hq", 0) < u.hq) return "需指挥部 " + u.hq + " 级";
        // 科技前置：按「已完成研究等级」判定（科技名前缀匹配 troops.json 的 techs key）
        if (u.techs != null) {
            for (GameConfigHolder.TechDef td : GameConfigHolder.techs()) {
                Integer need = matchTechNeed(u.techs, td.name);
                if (need == null) continue;
                Integer have = techLevels.get(String.valueOf(td.id));
                if (have == null || have < need) return "需科技「" + td.name + "」" + need + " 级";
            }
        }
        return null;
    }

    private Integer matchTechNeed(Map<String, Integer> techs, String techName) {
        Integer best = null;
        for (Map.Entry<String, Integer> e : techs.entrySet()) {
            if (techName.startsWith(e.getKey())) {
                best = e.getValue(); // 兵种表只写直接前置，取匹配到的档位
            }
        }
        return best;
    }

    private String raceAlias(GameConfigHolder.TroopDef def, String raceKey) {
        if (raceKey != null && def.aliases != null) {
            String alias = def.aliases.get(raceKey);
            if (alias != null && !alias.isBlank()) return alias;
        }
        return def.alias;
    }

    private String raceLore(GameConfigHolder.TroopDef def, String raceKey) {
        if (raceKey != null && def.lores != null) return def.lores.get(raceKey);
        return null;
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

    /** 10.6.6：只影响新订单；实际训练时间 = max(1s, 基础时长 × (1 - 科技减时)) */
    private long trainingSeconds(CityMapper.City city, GameConfigHolder.TroopDef def, long count) {
        int lv = Math.max(0, Math.min(10, techEffectService.effectiveLevel(city, 21)));
        long base = (long) def.buildSec * Math.max(1, count);
        return Math.max(1L, Math.round(base * (100 - TRAIN_REDUCE[lv]) / 100.0));
    }

    private CityMapper.City owned(long playerId, long cityId) {
        CityMapper.City city = cityMapper.lockById(cityId);
        if (city == null || city.playerId != playerId) {
            throw new BizException(ErrorCode.FORBIDDEN);
        }
        return city;
    }
}
