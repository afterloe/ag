package com.ag.api.controller;

import com.ag.api.CurrentUser;
import com.ag.common.ApiResponse;
import com.ag.application.FormationService;
import com.ag.config.GameConfigHolder;
import org.springframework.web.bind.annotation.*;

import java.util.Map;

/** 阵法系统（09）：学习、升级、查看已掌握阵法；入口在指挥部。 */
@RestController
public class FormationController {

    private final FormationService formationService;

    public FormationController(FormationService formationService) {
        this.formationService = formationService;
    }

    @GetMapping("/api/formations")
    public ApiResponse<Map<String, Object>> view() {
        return ApiResponse.ok(formationService.view(CurrentUser.get()), GameConfigHolder.version());
    }

    @PostMapping("/api/formations/learn")
    public ApiResponse<Map<String, Object>> learn() {
        return ApiResponse.ok(formationService.learn(CurrentUser.get()), GameConfigHolder.version());
    }

    @PostMapping("/api/formations/learn-specific")
    public ApiResponse<Map<String, Object>> learnSpecific(@RequestBody Map<String, Object> body) {
        int formationId = Integer.parseInt(String.valueOf(body.getOrDefault("formationId", "0")));
        int replaceId = Integer.parseInt(String.valueOf(body.getOrDefault("replaceId", "0")));
        return ApiResponse.ok(formationService.learnSpecific(CurrentUser.get(), formationId, replaceId),
                GameConfigHolder.version());
    }

    @PostMapping("/api/formations/upgrade")
    public ApiResponse<Map<String, Object>> upgrade(@RequestBody Map<String, Object> body) {
        int formationId = Integer.parseInt(String.valueOf(body.getOrDefault("formationId", "0")));
        return ApiResponse.ok(formationService.upgrade(CurrentUser.get(), formationId),
                GameConfigHolder.version());
    }
}
