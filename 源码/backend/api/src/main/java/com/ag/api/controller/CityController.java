package com.ag.api.controller;

import com.ag.api.CurrentUser;
import com.ag.application.CityService;
import com.ag.common.ApiResponse;
import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.TileMapper;
import org.springframework.web.bind.annotation.*;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/** 城市列表（含坐标）；聚合详情见 BuildingController /api/cities/{id}/detail。 */
@RestController
@RequestMapping("/api/cities")
public class CityController {

    private final CityService cityService;
    private final com.ag.infra.mapper.BuildingMapper buildingMapper;

    public CityController(CityService cityService, com.ag.infra.mapper.BuildingMapper buildingMapper) {
        this.cityService = cityService;
        this.buildingMapper = buildingMapper;
    }

    @GetMapping
    public ApiResponse<List<Map<String, Object>>> list() {
        long playerId = CurrentUser.get();
        List<CityMapper.City> cities = cityService.listByPlayer(playerId);
        List<Map<String, Object>> data = new ArrayList<>();
        for (CityMapper.City c : cities) {
            Map<String, Object> m = new HashMap<>();
            m.put("id", c.id);
            m.put("name", c.name);
            m.put("tileId", c.tileId);
            m.put("tileX", c.tileX);
            m.put("tileY", c.tileY);
            m.put("townhallLevel", c.townhallLevel);
            // 征兵/科技导航门禁（兵工厂 11 / 科研中心 19 ≥1 才可点）
            m.put("factoryLevel", buildingMapper.maxLevelByType(c.id, 11));
            m.put("labLevel", buildingMapper.maxLevelByType(c.id, 19));
            data.add(m);
        }
        return ApiResponse.ok(data, GameConfigHolder.version());
    }

    /** 税率调节（05-市政中心 §一）；黄金/小时 = 1000×税率，人口增长按百分点修正 */
    @PostMapping("/{id}/tax")
    public ApiResponse<Map<String, Object>> setTax(@PathVariable long id,
                                                   @RequestBody Map<String, Object> body) {
        long playerId = CurrentUser.get();
        int taxRate = ((Number) body.get("taxRate")).intValue();
        CityMapper.City c = cityService.setTax(playerId, id, taxRate);
        return ApiResponse.ok(Map.of(
                "id", c.id, "taxRate", c.taxRate,
                "goldPerHour", 1000L * c.taxRate / 100,
                "popGrowthPct", 10 + new int[]{10, 5, 0, -5, -10, -15}[c.taxRate / 5]
        ), GameConfigHolder.version());
    }
}
