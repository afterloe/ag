package com.ag.api.controller;

import com.ag.api.CurrentUser;
import com.ag.application.DefenseService;
import com.ag.common.ApiResponse;
import com.ag.config.GameConfigHolder;
import org.springframework.web.bind.annotation.*;

import java.util.Map;

/** 城防建设（第四章「城防系统」）：城防空间账 + 5 类武器建设/取消。 */
@RestController
@RequestMapping("/api/defense")
public class DefenseController {

    private final DefenseService defenseService;

    public DefenseController(DefenseService defenseService) {
        this.defenseService = defenseService;
    }

    @GetMapping
    public ApiResponse<Map<String, Object>> view(@RequestParam long cityId) {
        return ApiResponse.ok(defenseService.view(CurrentUser.get(), cityId), GameConfigHolder.version());
    }

    @PostMapping("/build")
    public ApiResponse<Void> build(@RequestBody Map<String, Object> body) {
        long playerId = CurrentUser.get();
        long cityId = ((Number) body.get("cityId")).longValue();
        int weapon = ((Number) body.get("weapon")).intValue();
        int count = ((Number) body.get("count")).intValue();
        defenseService.build(playerId, cityId, weapon, count);
        return ApiResponse.ok(null, GameConfigHolder.version());
    }

    @PostMapping("/orders/{id}/cancel")
    public ApiResponse<Void> cancel(@PathVariable long id) {
        defenseService.cancel(CurrentUser.get(), id);
        return ApiResponse.ok(null, GameConfigHolder.version());
    }
}
