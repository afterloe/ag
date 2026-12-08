package com.ag.application;

import com.ag.infra.mapper.BuildingMapper;
import com.ag.infra.mapper.CityMapper;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.time.Duration;
import java.time.OffsetDateTime;
import java.util.List;

/**
 * 惰性生产结算（24 §5.2、02-资源系统）：
 * 请求触发时按 last_calc_time 补算产出/税收/人口；超软上限保留不丢失、停止自然增长；
 * 同事务先完成到点建筑/市政中心升级，再按完工后建筑计算产速。
 */
@Service
public class ResourceSettleService {

    private final CityMapper cityMapper;
    private final BuildingMapper buildingMapper;
    private final ProductionCalculator calculator;

    public ResourceSettleService(CityMapper cityMapper, BuildingMapper buildingMapper,
                                 ProductionCalculator calculator) {
        this.cityMapper = cityMapper;
        this.buildingMapper = buildingMapper;
        this.calculator = calculator;
    }

    @Transactional
    public CityMapper.City settleAndLoad(long cityId) {
        CityMapper.City city = cityMapper.lockById(cityId);
        OffsetDateTime now = OffsetDateTime.now();
        if (city.lastCalcTime == null) {
            city.lastCalcTime = now;
            return city;
        }

        // 到点完工（原子）：市政中心 + 普通建筑
        cityMapper.completeTownhall(cityId, now);
        buildingMapper.completeDue(cityId, now);
        city = cityMapper.findById(cityId); // 完工后刷新等级

        List<BuildingMapper.Building> buildings = buildingMapper.findByCity(cityId);
        ProductionCalculator.Production prod = calculator.compute(city, buildings);

        // 按秒结算：前端 5 秒轮询一次，若按整分钟截断，数字会长时间不动再跳变
        long seconds = Math.max(0, Duration.between(city.lastCalcTime, now).getSeconds());
        if (seconds == 0) {
            city.workingPop = prod.workingPop;
            // 满编岗位可能高于实际人口，空闲人口允许为负；同步一次供前端显示。
            city.idlePop = city.population - prod.workingPop;
            cityMapper.updatePops(city.id, city.population, city.workingPop, city.idlePop);
            return city;
        }
        double hours = seconds / 3600.0;

        long food = grow(city.food, prod.foodRate * hours - prod.foodConsumption * hours, prod.foodCap);
        long stone = grow(city.stone, prod.stoneRate * hours, prod.stoneCap);
        long oil = grow(city.oil, prod.oilRate * hours, prod.oilCap);
        long rare = grow(city.rare, prod.rareRate * hours, prod.rareCap);
        // 黄金：产出 − 军官工资，可降可升（工资大于税收时扣减），下限 0；超上限时正增长冻结，负增长仍扣
        long goldDelta = (long) Math.floor((prod.goldRate - prod.officerGold) * hours);
        long gold = goldDelta >= 0
                ? (city.gold >= prod.goldCap ? city.gold : Math.min(prod.goldCap, city.gold + goldDelta))
                : Math.max(0, city.gold + goldDelta);

        // 人口：按总人口上限 × 实际增长率 逐小时增长（固定增量非复利），税率 25% 时流失。
        // 软上限：外部/测试导入的人口可高于住房容量，不因一次结算被强制夹回；自然增长仍不超过上限。
        long pop = city.population;
        if (prod.popGrowthPct >= 0) {
            if (pop < prod.popCap) {
                pop = Math.min(prod.popCap, pop + (long) Math.floor(prod.popCap * prod.popGrowthPct / 100.0 * hours));
            }
        } else {
            pop = Math.max(0, pop - (long) Math.floor(prod.popCap * -prod.popGrowthPct / 100.0 * hours));
        }
        long idle = pop - prod.workingPop; // 满编岗位超过实际人口时为负，训练/征兵据此阻断

        cityMapper.settle(city.id, food, stone, oil, rare, gold, idle, now);
        cityMapper.updatePops(city.id, pop, prod.workingPop, idle);

        city.food = food; city.stone = stone; city.oil = oil; city.rare = rare; city.gold = gold;
        city.lastCalcTime = now;
        city.workingPop = prod.workingPop;
        city.population = pop;
        city.idlePop = idle;
        return city;
    }

    /** 软上限保护：持有量可超上限、超出保留不丢失但停止自然增长；消耗仍按 delta 扣减（02） */
    private long grow(long current, double delta, long cap) {
        long whole = (long) Math.floor(delta);
        if (whole >= 0) {
            if (current >= cap) return current;
            return Math.min(cap, current + whole);
        }
        // 负增长（消耗）：从实际存量扣，不能因为超过软上限就瞬间夹到 cap
        return Math.max(0, current + whole);
    }
}
