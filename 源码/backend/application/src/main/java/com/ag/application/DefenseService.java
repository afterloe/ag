package com.ag.application;

import com.ag.config.GameConfigHolder;
import com.ag.config.GameConfigHolder.DefenseDef;
import com.ag.infra.mapper.BuildingMapper;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.DefenseMapper;
import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.time.OffsetDateTime;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * 城防建设（第四章「城防系统」）：
 * - 城防空间 = 10,000 × 城墙等级，城防空间科技（10.6.4，id 19）每级 +15%；
 * - 5 类武器按单座成本（矿/油/稀，不含粮/黄金/人口）与建设时间串行排队；
 * - 建成后不耗粮不耗油；被打没即清空、按成本重建。
 */
@Service
public class DefenseService {

    /** 城防空间科技 id（techs.json 10.6.4） */
    private static final int TECH_DEF_SPACE = 19;

    private final CityMapper cityMapper;
    private final BuildingMapper buildingMapper;
    private final TechEffectService techEffectService;
    private final DefenseMapper defenseMapper;

    public DefenseService(CityMapper cityMapper, BuildingMapper buildingMapper,
                          TechEffectService techEffectService, DefenseMapper defenseMapper) {
        this.cityMapper = cityMapper;
        this.buildingMapper = buildingMapper;
        this.techEffectService = techEffectService;
        this.defenseMapper = defenseMapper;
    }

    /** 城防空间上限：floor(10,000 × 城墙等级 × (1 + 0.15 × 科技等级))，城墙 0 级为 0 */
    public long defenseSpace(long playerId, long cityId) {
        int wallLv = buildingMapper.maxLevelByType(cityId, 8);
        if (wallLv < 1) return 0;
        Integer techLv = techEffectService.effectiveLevel(playerId, cityId, TECH_DEF_SPACE);
        double factor = 1 + 0.15 * (techLv == null ? 0 : techLv);
        return (long) Math.floor(10_000L * wallLv * factor);
    }

    /** 已占用空间：Σ 在场座数 × 单座占空间 */
    public long usedSpace(long cityId) {
        long used = 0;
        for (DefenseMapper.DefenseRow r : defenseMapper.listDefense(cityId)) {
            used += r.count * GameConfigHolder.defense(r.weapon).space;
        }
        return used;
    }

    /** 城防页视图：武器目录 + 存量 + 队列 + 空间账 */
    @Transactional
    public Map<String, Object> view(long playerId, long cityId) {
        CityMapper.City city = owned(playerId, cityId);
        completeFinished(cityId, OffsetDateTime.now());

        long space = defenseSpace(playerId, cityId);
        long used = usedSpace(cityId);

        Map<Integer, Long> stock = new LinkedHashMap<>();
        for (DefenseMapper.DefenseRow r : defenseMapper.listDefense(cityId)) {
            stock.put(r.weapon, r.count);
        }
        List<Map<String, Object>> weapons = new ArrayList<>();
        for (DefenseDef d : GameConfigHolder.defenses()) {
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("id", d.id);
            m.put("name", d.name);
            m.put("desc", d.desc);
            m.put("space", d.space);
            m.put("hp", d.hp);
            m.put("armor", d.armor);
            m.put("atk", d.atk);
            m.put("range", d.range);
            m.put("vsAir", d.vsAir);
            m.put("vsGround", d.vsGround);
            m.put("vsSea", d.vsSea);
            m.put("buildSec", d.buildSec);
            m.put("cost", Map.of("stone", d.cost.stone, "oil", d.cost.oil, "rare", d.cost.rare));
            m.put("count", stock.getOrDefault(d.id, 0L));
            weapons.add(m);
        }
        List<Map<String, Object>> orders = new ArrayList<>();
        for (DefenseMapper.DefenseOrder o : defenseMapper.listOrders(cityId)) {
            orders.add(Map.of("id", o.id, "weapon", o.weapon,
                    "name", GameConfigHolder.defense(o.weapon).name, "count", o.count,
                    "finishAt", o.finishAt.toInstant().toEpochMilli()));
        }
        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("wallLevel", buildingMapper.maxLevelByType(cityId, 8));
        ret.put("space", space);
        ret.put("used", used);
        ret.put("weapons", weapons);
        ret.put("orders", orders);
        ret.put("resources", Map.of("stone", city.stone, "oil", city.oil, "rare", city.rare));
        return ret;
    }

    /** 下单建设：城墙 ≥1、剩余空间够、三资源够；单城 1 条串行线（完成时间累加） */
    @Transactional
    public void build(long playerId, long cityId, int weapon, int count) {
        CityMapper.City city = owned(playerId, cityId);
        DefenseDef def = GameConfigHolder.defense(weapon);
        int wallLv = buildingMapper.maxLevelByType(cityId, 8);
        if (wallLv < 1) {
            throw new BizException(ErrorCode.PARAM_INVALID, "尚未建造城墙，无法建设城防武器");
        }
        if (count < 1) {
            throw new BizException(ErrorCode.PARAM_INVALID, "建设座数至少 1 座");
        }
        long needSpace = (long) def.space * count;
        long free = defenseSpace(playerId, cityId) - usedSpace(cityId)
                - queuedSpace(cityId);
        if (needSpace > free) {
            throw new BizException(ErrorCode.SLOT_OCCUPIED,
                    "城防空间不足：还需 " + needSpace + "，剩余 " + Math.max(0, free)
                            + "（基础空间 = 10,000 × 城墙等级，可研究城防空间科技提升）");
        }
        long stone = def.cost.stone * count;
        long oil = def.cost.oil * count;
        long rare = def.cost.rare * count;
        if (city.stone < stone || city.oil < oil || city.rare < rare) {
            throw new BizException(ErrorCode.RESOURCE_SHORTAGE,
                    "资源不足：需 矿 " + stone + " / 油 " + oil + " / 稀 " + rare);
        }
        cityMapper.settle(city.id, city.food, city.stone - stone, city.oil - oil,
                city.rare - rare, city.gold, city.idlePop, OffsetDateTime.now());

        OffsetDateTime now = OffsetDateTime.now();
        OffsetDateTime finish = now.plusSeconds((long) def.buildSec * count);
        List<DefenseMapper.DefenseOrder> running = defenseMapper.listOrders(cityId);
        if (!running.isEmpty()) {
            finish = running.get(running.size() - 1).finishAt.plusSeconds((long) def.buildSec * count);
        }
        DefenseMapper.DefenseOrder o = new DefenseMapper.DefenseOrder();
        o.cityId = cityId;
        o.weapon = weapon;
        o.count = count;
        o.finishAt = finish;
        o.status = 1;
        defenseMapper.insertOrder(o);
    }

    /** 取消：全额返还（矿/油/稀） */
    @Transactional
    public void cancel(long playerId, long orderId) {
        DefenseMapper.DefenseOrder o = defenseMapper.findOrder(orderId);
        if (o == null || o.status != 1) {
            throw new BizException(ErrorCode.PARAM_INVALID, "订单不存在或已完工");
        }
        CityMapper.City city = owned(playerId, o.cityId);
        DefenseDef def = GameConfigHolder.defense(o.weapon);
        cityMapper.settle(city.id, city.food, city.stone + def.cost.stone * o.count,
                city.oil + def.cost.oil * o.count, city.rare + def.cost.rare * o.count,
                city.gold, city.idlePop, OffsetDateTime.now());
        defenseMapper.cancelOrder(orderId);
    }

    /** 惰性完工：到点订单一次性入存量 */
    public int completeFinished(long cityId, OffsetDateTime now) {
        int n = 0;
        for (DefenseMapper.DefenseOrder o : defenseMapper.listOrders(cityId)) {
            if (o.finishAt.isAfter(now)) break;
            defenseMapper.addDefense(cityId, o.weapon, o.count);
            defenseMapper.completeOrder(o.id);
            n++;
        }
        return n;
    }

    /** 排队订单占用空间（空间校验含未完工队列） */
    private long queuedSpace(long cityId) {
        long used = 0;
        for (DefenseMapper.DefenseOrder o : defenseMapper.listOrders(cityId)) {
            used += (long) GameConfigHolder.defense(o.weapon).space * o.count;
        }
        return used;
    }

    private CityMapper.City owned(long playerId, long cityId) {
        CityMapper.City city = cityMapper.lockById(cityId);
        if (city == null || city.playerId != playerId) {
            throw new BizException(ErrorCode.FORBIDDEN);
        }
        return city;
    }
}
