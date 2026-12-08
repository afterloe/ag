package com.ag.application;

import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.BuildingMapper;
import com.ag.infra.mapper.CityMapper;
import org.springframework.stereotype.Service;

/**
 * 指挥部出征容量：支数上限与单支兵数上限。
 * 与 ExpeditionService 的校验同源，供征兵页、域外黑洞等入口展示/校验。
 */
@Service
public class ArmyCapacityService {

    private static final int[] HQ_SLOTS = {1, 1, 2, 2, 3, 4, 5, 6, 7, 8};
    private static final long[] HQ_UNIT_CAP = {2500, 4500, 7500, 12000, 18000, 25000, 35000, 55000, 80000, 120000};
    private static final int TECH_WARTIME_ORG = 12;

    private final BuildingMapper buildingMapper;
    private final CityMapper cityMapper;
    private final TechEffectService techEffectService;
    private final RaceBonusService raceBonusService;

    public ArmyCapacityService(BuildingMapper buildingMapper, CityMapper cityMapper,
                               TechEffectService techEffectService, RaceBonusService raceBonusService) {
        this.buildingMapper = buildingMapper;
        this.cityMapper = cityMapper;
        this.techEffectService = techEffectService;
        this.raceBonusService = raceBonusService;
    }

    public int hqLevel(long cityId) {
        return buildingMapper.maxLevelByType(cityId, ProductionService.TYPE_HQ);
    }

    public int slots(long cityId) {
        int level = hqLevel(cityId);
        return level < 1 ? 0 : HQ_SLOTS[Math.min(level, 10) - 1];
    }

    /** 单支兵数上限，含「战役编组」科技 +10%/级。 */
    public long unitCap(long cityId) {
        int level = hqLevel(cityId);
        if (level < 1) return 0;
        long cap = HQ_UNIT_CAP[Math.min(level, 10) - 1];
        CityMapper.City city = cityMapper.findById(cityId);
        int tech = city == null ? 0 : Math.max(0, Math.min(10, techEffectService.effectiveLevel(city, TECH_WARTIME_ORG)));
        long playerId = city == null ? 0 : city.playerId;
        return Math.max(1L, Math.round(cap * (1 + 0.10 * tech) * raceBonusService.marchUnitCapMult(playerId)));
    }
}
