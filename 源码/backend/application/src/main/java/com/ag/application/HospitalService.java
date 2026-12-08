package com.ag.application;

import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.BuildingMapper;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.HospitalMapper;
import com.ag.infra.mapper.ProductionMapper;
import com.ag.infra.mapper.TechMapper;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.time.OffsetDateTime;
import java.util.*;

/**
 * 医院：记录玩家在城市防守/出征中的损失，按「基础10% + 伤病治愈科技×5%」进入战损池，
 * 24 小时内可用黄金恢复。医院等级本身不限制池容量，只作为伤病治愈科技的前置。
 */
@Service
public class HospitalService {

    public static final int TYPE_HOSPITAL = 20;
    public static final int TYPE_HEALING_TECH = 23;
    public static final double BASE_RATE = 0.10;
    public static final double RATE_PER_TECH = 0.05;
    public static final int WINDOW_HOURS = 24;

    private final HospitalMapper hospitalMapper;
    private final CityMapper cityMapper;
    private final BuildingMapper buildingMapper;
    private final TechMapper techMapper;
    private final ProductionMapper productionMapper;

    public HospitalService(HospitalMapper hospitalMapper, CityMapper cityMapper,
                           BuildingMapper buildingMapper, TechMapper techMapper,
                           ProductionMapper productionMapper) {
        this.hospitalMapper = hospitalMapper;
        this.cityMapper = cityMapper;
        this.buildingMapper = buildingMapper;
        this.techMapper = techMapper;
        this.productionMapper = productionMapper;
    }

    public int hospitalLevel(long cityId) {
        return buildingMapper.maxLevelByType(cityId, TYPE_HOSPITAL);
    }

    public int healingTechLevel(long playerId) {
        Integer level = techMapper.levelOf(playerId, TYPE_HEALING_TECH);
        return level == null ? 0 : level;
    }

    public double healRate(int techLevel) {
        return Math.min(1.0, BASE_RATE + RATE_PER_TECH * Math.max(0, techLevel));
    }

    /** 战斗结束后调用：按损失和医院科技比例写入战损池；没医院则不记录。 */
    @Transactional
    public void recordLosses(long cityId, Map<Integer, Long> losses, OffsetDateTime at) {
        if (losses == null || losses.isEmpty()) return;
        CityMapper.City city = cityMapper.findById(cityId);
        if (city == null || hospitalLevel(cityId) < 1) return;
        double rate = healRate(healingTechLevel(city.playerId));
        if (rate <= 0) return;
        for (Map.Entry<Integer, Long> e : losses.entrySet()) {
            long loss = e.getValue() == null ? 0 : e.getValue();
            if (loss <= 0) continue;
            GameConfigHolder.TroopDef troop = GameConfigHolder.troop(e.getKey());
            if (troop == null) continue;
            long wounded = Math.max(1, Math.round(loss * rate));
            wounded = Math.min(wounded, loss);
            hospitalMapper.insert(cityId, city.playerId, e.getKey(), wounded, at);
        }
    }

    /** 医院面板：近 24 小时战损，按兵种汇总（损失时间取该兵种最近一次）。 */
    @Transactional
    public Map<String, Object> view(long playerId, long cityId) {
        CityMapper.City city = owned(playerId, cityId);
        int hospital = hospitalLevel(cityId);
        if (hospital < 1) {
            throw new BizException(ErrorCode.PARAM_INVALID, "医院尚未建造");
        }
        int techLevel = healingTechLevel(playerId);
        double rate = healRate(techLevel);
        OffsetDateTime since = OffsetDateTime.now().minusHours(WINDOW_HOURS);
        List<HospitalMapper.HospitalLoss> rows = hospitalMapper.findRecent(cityId, since);

        Map<Integer, long[]> countByType = new LinkedHashMap<>();
        Map<Integer, OffsetDateTime> lastByType = new HashMap<>();
        for (HospitalMapper.HospitalLoss row : rows) {
            countByType.computeIfAbsent(row.troopType, k -> new long[1])[0] += row.count;
            lastByType.merge(row.troopType, row.lostAt,
                    (a, b) -> a.isAfter(b) ? a : b);
        }
        List<Map<String, Object>> losses = new ArrayList<>();
        long totalGold = 0;
        for (Map.Entry<Integer, long[]> e : countByType.entrySet()) {
            GameConfigHolder.TroopDef troop = GameConfigHolder.troop(e.getKey());
            if (troop == null) continue;
            long count = e.getValue()[0];
            long goldPerUnit = goldPerUnit(troop);
            long gold = count * goldPerUnit;
            totalGold += gold;
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("troopType", troop.id);
            m.put("name", troop.name);
            m.put("count", count);
            m.put("goldPerUnit", goldPerUnit);
            m.put("gold", gold);
            m.put("lastLostAt", lastByType.get(troop.id).toInstant().toEpochMilli());
            losses.add(m);
        }
        losses.sort((a, b) -> Long.compare((Long) b.get("gold"), (Long) a.get("gold")));

        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("cityId", city.id);
        ret.put("hospitalLevel", hospital);
        ret.put("techLevel", techLevel);
        ret.put("ratePct", Math.round(rate * 100));
        ret.put("windowHours", WINDOW_HOURS);
        ret.put("losses", losses);
        ret.put("totalGold", totalGold);
        ret.put("gold", city.gold);
        ret.put("canHeal", !losses.isEmpty() && city.gold >= totalGold);
        ret.put("reason", losses.isEmpty() ? "近24小时没有可治疗部队"
                : (city.gold < totalGold ? "黄金不足，还需要 " + (totalGold - city.gold) : null));
        return ret;
    }

    /** 治疗全部近 24 小时战损；扣黄金后按兵种加回城市。 */
    @Transactional
    public Map<String, Object> healAll(long playerId, long cityId) {
        CityMapper.City city = cityMapper.lockById(cityId);
        if (city == null || city.playerId != playerId) throw new BizException(ErrorCode.FORBIDDEN);
        if (hospitalLevel(cityId) < 1) throw new BizException(ErrorCode.PARAM_INVALID, "医院尚未建造");
        OffsetDateTime now = OffsetDateTime.now();
        OffsetDateTime since = now.minusHours(WINDOW_HOURS);
        List<HospitalMapper.HospitalLoss> rows = hospitalMapper.findRecent(cityId, since);
        if (rows.isEmpty()) throw new BizException(ErrorCode.STATE_CONFLICT, "近24小时没有可治疗部队");

        Map<Integer, Long> heal = new LinkedHashMap<>();
        long totalGold = 0;
        for (HospitalMapper.HospitalLoss row : rows) {
            GameConfigHolder.TroopDef troop = GameConfigHolder.troop(row.troopType);
            if (troop == null) continue;
            long gold = row.count * goldPerUnit(troop);
            totalGold += gold;
            heal.merge(row.troopType, row.count, Long::sum);
        }
        if (city.gold < totalGold) {
            throw new BizException(ErrorCode.RESOURCE_SHORTAGE,
                    "黄金不足（需 " + totalGold + "，当前 " + city.gold + "）");
        }
        cityMapper.settle(city.id, city.food, city.stone, city.oil, city.rare,
                city.gold - totalGold, city.idlePop, now);
        for (Map.Entry<Integer, Long> e : heal.entrySet()) {
            productionMapper.addUnits(cityId, e.getKey(), e.getValue());
        }
        for (HospitalMapper.HospitalLoss row : rows) hospitalMapper.delete(row.id);
        hospitalMapper.purgeBefore(since);

        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("healed", heal);
        ret.put("gold", totalGold);
        ret.put("goldLeft", city.gold - totalGold);
        return ret;
    }

    /**
     * 治疗黄金 = 兵种生产资源按系统市场价折算后的 30%，不再叠加人口安置费。
     * 市场价：矿 60 / 油 100 / 稀 160（每 1,000 单位折算黄金）；训练消耗不含粮。
     * 例：护卫舰矿13,664/油10,916/稀14,808 -> 约4,281金 ×30% = 1,284金/只。
     */
    public long goldPerUnit(GameConfigHolder.TroopDef troop) {
        double resourceGold = (troop.cost.stone * 60.0
                + troop.cost.oil * 100.0 + troop.cost.rare * 160.0) / 1000.0;
        return Math.max(1L, Math.round(resourceGold * 0.30));
    }

    private CityMapper.City owned(long playerId, long cityId) {
        CityMapper.City city = cityMapper.findById(cityId);
        if (city == null || city.playerId != playerId) throw new BizException(ErrorCode.FORBIDDEN);
        return city;
    }
}
