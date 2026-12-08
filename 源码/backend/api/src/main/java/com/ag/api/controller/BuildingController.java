package com.ag.api.controller;

import com.ag.api.CurrentUser;
import com.ag.application.BuildingService;
import com.ag.common.ApiResponse;
import com.ag.config.GameConfigHolder;
import org.springframework.web.bind.annotation.*;

import java.util.Map;

/**
 * 建筑接口（04-建筑体系 / 25-API设计规范）：
 * GET  /api/cities/{id}/detail                  城市聚合详情（资源/产速/建筑）
 * POST /api/cities/{id}/buildings               建造（0→1）
 * POST /api/cities/{id}/buildings/{bid}/upgrade 升级
 * POST /api/cities/{id}/townhall/upgrade        市政中心升级
 */
@RestController
@RequestMapping("/api/cities/{id}")
public class BuildingController {

    private final BuildingService buildingService;

    public BuildingController(BuildingService buildingService) {
        this.buildingService = buildingService;
    }

    @GetMapping("/detail")
    public ApiResponse<Map<String, Object>> detail(@PathVariable long id) {
        long playerId = CurrentUser.get();
        return ApiResponse.ok(buildingService.detail(playerId, id), GameConfigHolder.version());
    }

    @PostMapping("/buildings")
    public ApiResponse<Map<String, Object>> build(@PathVariable long id,
                                                  @RequestBody Map<String, Object> body) {
        long playerId = CurrentUser.get();
        int type = ((Number) body.get("buildingType")).intValue();
        return ApiResponse.ok(buildingService.build(playerId, id, type), GameConfigHolder.version());
    }

    @PostMapping("/buildings/{buildingId}/upgrade")
    public ApiResponse<Map<String, Object>> upgrade(@PathVariable long id, @PathVariable long buildingId) {
        long playerId = CurrentUser.get();
        return ApiResponse.ok(buildingService.upgrade(playerId, id, buildingId), GameConfigHolder.version());
    }

    /** 降级/拆除：1 级时拆除并释放地块 */
    @PostMapping("/buildings/{buildingId}/downgrade")
    public ApiResponse<Map<String, Object>> downgrade(@PathVariable long id, @PathVariable long buildingId) {
        long playerId = CurrentUser.get();
        return ApiResponse.ok(buildingService.downgrade(playerId, id, buildingId), GameConfigHolder.version());
    }

    /** 调整生产建筑常驻工作人口（市政中心 → 生产建筑弹窗） */
    @PostMapping("/buildings/{buildingId}/workers")
    public ApiResponse<Void> setWorkers(@PathVariable long id, @PathVariable long buildingId,
                                        @RequestBody Map<String, Object> body) {
        long playerId = CurrentUser.get();
        int workPop = ((Number) body.get("workPop")).intValue();
        buildingService.setWorkers(playerId, id, buildingId, workPop);
        return ApiResponse.ok(null, GameConfigHolder.version());
    }

    /** 仓库四资源存储比例（总和 100） */
    @PostMapping("/storage-ratio")
    public ApiResponse<Map<String, Object>> storageRatio(@PathVariable long id,
                                                         @RequestBody Map<String, Object> body) {
        long playerId = CurrentUser.get();
        int food = ((Number) body.getOrDefault("food", 25)).intValue();
        int stone = ((Number) body.getOrDefault("stone", 25)).intValue();
        int oil = ((Number) body.getOrDefault("oil", 25)).intValue();
        int rare = ((Number) body.getOrDefault("rare", 25)).intValue();
        return ApiResponse.ok(buildingService.setStorageRatio(playerId, id, food, stone, oil, rare),
                GameConfigHolder.version());
    }

    @PostMapping("/townhall/upgrade")
    public ApiResponse<Map<String, Object>> upgradeTownhall(@PathVariable long id) {
        long playerId = CurrentUser.get();
        return ApiResponse.ok(buildingService.upgradeTownhall(playerId, id), GameConfigHolder.version());
    }
}
