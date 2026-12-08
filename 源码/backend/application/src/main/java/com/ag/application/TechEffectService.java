package com.ag.application;

import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.BuildingMapper;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.TechMapper;
import org.springframework.stereotype.Service;

import java.util.Collection;
import java.util.LinkedHashMap;
import java.util.Map;

/**
 * 科技在本城的实际生效等级（10.4.1）。
 *
 * <p>科技等级是账号级（player_tech），但一座城市只有在科研中心建成后，
 * 才能使用已研究的科技；实际生效等级 =
 * min(已研究等级, 本城科研中心等级, 该科技对应前置建筑等级)。</p>
 *
 * <p>科研中心 0 级（未建/建造中）时，本城科技一律为 0；
 * 建筑升级中按当前 level 生效，升级完成后才提升科技上限。</p>
 */
@Service
public class TechEffectService {

    /** 科研中心 */
    public static final int TYPE_LAB = 19;

    private final TechMapper techMapper;
    private final BuildingMapper buildingMapper;
    private final CityMapper cityMapper;

    public TechEffectService(TechMapper techMapper, BuildingMapper buildingMapper, CityMapper cityMapper) {
        this.techMapper = techMapper;
        this.buildingMapper = buildingMapper;
        this.cityMapper = cityMapper;
    }

    /** 本城科技实际生效等级；城市无科研中心时恒为 0。 */
    public int effectiveLevel(CityMapper.City city, int techId) {
        if (city == null) return 0;
        Integer researched = techMapper.levelOf(city.playerId, techId);
        if (researched == null || researched <= 0) return 0;

        int lab = buildingMapper.maxLevelByType(city.id, TYPE_LAB);
        if (lab <= 0) return 0;

        int cap = Math.min(researched, lab);
        GameConfigHolder.TechDef def = GameConfigHolder.tech(techId);
        Integer gate = def.prodBuilding != null ? def.prodBuilding : def.reqBuilding;
        if (gate != null) {
            cap = Math.min(cap, buildingMapper.maxLevelByType(city.id, gate));
        } else if (def.capBuilding != null) {
            // 侦查/反侦查：机场等级 +2 为可研究上限，实际生效同样受此限制
            cap = Math.min(cap, buildingMapper.maxLevelByType(city.id, def.capBuilding) + 2);
        }
        return Math.max(0, cap);
    }

    public int effectiveLevel(long playerId, long cityId, int techId) {
        CityMapper.City city = cityMapper.findById(cityId);
        if (city == null || city.playerId != playerId) return 0;
        return effectiveLevel(city, techId);
    }

    public Map<String, Integer> effectiveLevels(CityMapper.City city, Collection<Integer> techIds) {
        Map<String, Integer> out = new LinkedHashMap<>();
        for (Integer id : techIds) {
            out.put(String.valueOf(id), effectiveLevel(city, id));
        }
        return out;
    }

    /** 本城生效等级低于账号已研究等级时的原因（用于科技页提示）。 */
    public String limitReason(CityMapper.City city, GameConfigHolder.TechDef def, int researched) {
        if (researched <= 0) return null;
        int lab = buildingMapper.maxLevelByType(city.id, TYPE_LAB);
        if (lab <= 0) return "本城科研中心未建成，科技不生效";
        int cap = lab;
        String reason = lab < researched ? "本城科研中心仅 " + lab + " 级，最高生效 " + lab + " 级" : null;
        Integer gate = def.prodBuilding != null ? def.prodBuilding : def.reqBuilding;
        if (gate != null) {
            int lv = buildingMapper.maxLevelByType(city.id, gate);
            if (lv < cap) {
                cap = lv;
                reason = "本城「" + GameConfigHolder.building(gate).name + "」仅 " + lv + " 级，最高生效 " + lv + " 级";
            }
        } else if (def.capBuilding != null) {
            int lv = buildingMapper.maxLevelByType(city.id, def.capBuilding);
            int airCap = lv + 2;
            if (airCap < cap) {
                cap = airCap;
                reason = "本城「" + GameConfigHolder.building(def.capBuilding).name + "」仅 " + lv
                        + " 级，最高生效 " + airCap + " 级";
            }
        }
        return cap < researched ? reason : null;
    }
}
