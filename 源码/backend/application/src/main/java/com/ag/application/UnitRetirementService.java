package com.ag.application;

import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.ItemMapper;
import com.ag.infra.mapper.ProductionMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.boot.ApplicationArguments;
import org.springframework.boot.ApplicationRunner;
import org.springframework.stereotype.Component;
import org.springframework.transaction.annotation.Transactional;

import java.time.OffsetDateTime;

/**
 * 停用兵种回收：摩托化步兵、特战队已从兵种表下线。
 * 摩托化存量按资源箱补偿；特战队存量按原训练资源 + 人口返还；已排队订单取消并全额返还。
 * 该任务幂等：处理完 city_unit / unit_order 后不再有对应 type 记录，后续启动不会重复发放。
 */
@Component
public class UnitRetirementService implements ApplicationRunner {

    private static final Logger log = LoggerFactory.getLogger(UnitRetirementService.class);
    private static final int MOTORIZED = 2;
    private static final int SPECIAL = 12;
    private static final int RESOURCE_BOX_SMALL = 8;
    private static final int UNITS_PER_BOX = 100;
    private static final int MOTORIZED_POP = 11;
    private static final int SPECIAL_POP = 22;
    private static final int SPECIAL_STONE = 2430;
    private static final int SPECIAL_OIL = 1458;
    private static final int SPECIAL_RARE = 2916;

    private final CityMapper cityMapper;
    private final ProductionMapper productionMapper;
    private final ItemMapper itemMapper;
    private final ProductionService productionService;

    public UnitRetirementService(CityMapper cityMapper, ProductionMapper productionMapper,
                                 ItemMapper itemMapper, ProductionService productionService) {
        this.cityMapper = cityMapper;
        this.productionMapper = productionMapper;
        this.itemMapper = itemMapper;
        this.productionService = productionService;
    }

    @Override
    @Transactional
    public void run(ApplicationArguments args) {
        retireLegacyOrders(MOTORIZED);
        retireLegacyOrders(SPECIAL);
        retireMotorizedUnits();
        retireSpecialUnits();
    }

    /** 旧队列：取消并全额返还资源/人口；未完成订单不重复发资源箱。 */
    private void retireLegacyOrders(int unitType) {
        for (Long cityId : productionMapper.citiesWithActiveOrders(unitType)) {
            CityMapper.City city = cityMapper.findById(cityId);
            if (city == null) continue;
            for (ProductionMapper.UnitOrder order : productionMapper.findActiveByCity(cityId)) {
                if (order.unitType != unitType) continue;
                productionService.cancel(city.playerId, order.id);
                log.info("停用兵种回收：取消{}订单 cityId={} orderId={} count={}",
                        name(unitType), cityId, order.id, order.unitCount);
            }
        }
    }

    /** 摩托化存量：每 100 辆折 1 个资源箱·小（四资源各 3 万），同时返还训练人口。 */
    private void retireMotorizedUnits() {
        for (ProductionMapper.UnitRow row : productionMapper.unitsByType(MOTORIZED)) {
            CityMapper.City city = cityMapper.findById(row.cityId);
            if (city == null || row.unitCount <= 0) continue;
            long count = row.unitCount;
            long boxes = Math.max(1, (count + UNITS_PER_BOX - 1) / UNITS_PER_BOX);
            long pop = count * MOTORIZED_POP;
            if (productionMapper.deductUnits(city.id, MOTORIZED, count) == 0) continue;
            productionMapper.purgeZero(city.id);
            itemMapper.grant(city.playerId, RESOURCE_BOX_SMALL, (int) Math.min(Integer.MAX_VALUE, boxes));
            cityMapper.settle(city.id, city.food, city.stone, city.oil, city.rare, city.gold,
                    city.idlePop + pop, OffsetDateTime.now());
            cityMapper.updatePops(city.id, city.population + pop, city.workingPop, city.idlePop + pop);
            log.info("停用兵种回收：cityId={} 摩托化步兵×{} -> 资源箱·小×{}，返还人口 {}",
                    city.id, count, boxes, pop);
        }
    }

    /** 特战队存量：按原训练资源全额折返，并返还训练人口。 */
    private void retireSpecialUnits() {
        for (ProductionMapper.UnitRow row : productionMapper.unitsByType(SPECIAL)) {
            CityMapper.City city = cityMapper.findById(row.cityId);
            if (city == null || row.unitCount <= 0) continue;
            long count = row.unitCount;
            long pop = count * SPECIAL_POP;
            if (productionMapper.deductUnits(city.id, SPECIAL, count) == 0) continue;
            productionMapper.purgeZero(city.id);
            cityMapper.updateResources(city.id,
                    city.food,
                    city.stone + count * SPECIAL_STONE,
                    city.oil + count * SPECIAL_OIL,
                    city.rare + count * SPECIAL_RARE,
                    city.gold);
            cityMapper.updatePops(city.id, city.population + pop, city.workingPop, city.idlePop + pop);
            log.info("停用兵种回收：cityId={} 特战队×{} -> 返还矿{} 油{} 稀{}，人口 {}",
                    city.id, count, count * SPECIAL_STONE, count * SPECIAL_OIL,
                    count * SPECIAL_RARE, pop);
        }
    }

    private static String name(int unitType) {
        return unitType == SPECIAL ? "特战队" : "摩托化步兵";
    }
}
