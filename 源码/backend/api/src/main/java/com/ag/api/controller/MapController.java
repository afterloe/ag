package com.ag.api.controller;

import com.ag.api.CurrentUser;
import com.ag.application.JewelService;
import com.ag.application.KouRespawnService;
import com.ag.application.WildlandBonus;
import com.ag.common.ApiResponse;
import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.TileMapper;
import org.springframework.web.bind.annotation.*;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * 世界地图（01-世界系统 / 26-前端设计）：视口窗口查询。
 * terrain: 1 平原 2 山地 3 海洋；status: 1 无主 2 玩家城市 3 已占领野地 4 寇。
 */
@RestController
@RequestMapping("/api/map")
public class MapController {

    private final TileMapper tileMapper;
    private final CityMapper cityMapper;
    private final JewelService jewelService;

    public MapController(TileMapper tileMapper, CityMapper cityMapper, JewelService jewelService) {
        this.tileMapper = tileMapper;
        this.cityMapper = cityMapper;
        this.jewelService = jewelService;
    }

    /** 全服城市概览：地图图例/玩家列表与悬停战力使用，不随视口裁剪。 */
    @GetMapping("/cities")
    public ApiResponse<List<CityMapper.MapCity>> cities() {
        CurrentUser.get();
        return ApiResponse.ok(cityMapper.findMapCities(), GameConfigHolder.version());
    }

    @GetMapping("/tiles")
    public ApiResponse<List<TileMapper.Tile>> tiles(
            @RequestParam(defaultValue = "0") int minX,
            @RequestParam(defaultValue = "0") int minY,
            @RequestParam(defaultValue = "99") int maxX,
            @RequestParam(defaultValue = "99") int maxY) {
        CurrentUser.get(); // 登录即可查
        minX = Math.max(0, minX); minY = Math.max(0, minY);
        maxX = Math.min(99, maxX); maxY = Math.min(99, maxY);
        List<TileMapper.Tile> tiles = tileMapper.findWindow(minX, minY, maxX, maxY);
        for (TileMapper.Tile tile : tiles) {
            // 寇据点不是普通野地：不返回地形加成/采集珠宝，前端显示寇描述与侦查/掠夺。
            if (tile.status == 1 || tile.status == 3) {
                WildlandBonus.Bonus b = WildlandBonus.of(tile.terrain, tile.level);
                Map<String, Object> bonus = new LinkedHashMap<>();
                bonus.put("food", Math.round(b.food * 100));
                bonus.put("stone", Math.round(b.stone * 100));
                bonus.put("oil", Math.round(b.oil * 100));
                bonus.put("rare", Math.round(b.rare * 100));
                tile.bonus = bonus;
                tile.jewelCandidates = jewelService.candidates(tile.terrain);
            }
            // 无主野地守军预览：科技、兵种上限与减半后的兵力区间；寇据点仍按寇的高难度，不展示这套低配数值
            if (tile.status == 1) {
                long[] range = KouRespawnService.wildlandTroopRange(tile.level);
                tile.defenderTech = KouRespawnService.wildlandTechLevel(tile.level);
                tile.defenderMaxTypes = KouRespawnService.wildlandMaxTroopTypes(tile.level);
                tile.defenderMinCount = range[0];
                tile.defenderMaxCount = range[1];
            }
        }
        return ApiResponse.ok(tiles, GameConfigHolder.version());
    }
}
