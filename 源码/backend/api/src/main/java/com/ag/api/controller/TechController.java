package com.ag.api.controller;

import com.ag.api.CurrentUser;
import com.ag.common.ApiResponse;
import com.ag.config.GameConfigHolder;
import com.ag.application.TechService;
import org.springframework.web.bind.annotation.*;

import java.util.Map;

/** 科技研究（10-科技系统）：2 槽查看 / 开始 / 取消。 */
@RestController
public class TechController {

    private final TechService techService;

    public TechController(TechService techService) {
        this.techService = techService;
    }

    @GetMapping("/api/cities/{id}/tech")
    public ApiResponse<Map<String, Object>> view(@PathVariable long id) {
        return ApiResponse.ok(techService.view(CurrentUser.get(), id), GameConfigHolder.version());
    }

    @PostMapping("/api/cities/{id}/tech/{techId}/start")
    public ApiResponse<Void> start(@PathVariable long id, @PathVariable int techId) {
        techService.start(CurrentUser.get(), id, techId);
        return ApiResponse.ok(null, GameConfigHolder.version());
    }

    @PostMapping("/api/tech/projects/{projectId}/cancel")
    public ApiResponse<Void> cancel(@PathVariable long projectId) {
        techService.cancel(CurrentUser.get(), projectId);
        return ApiResponse.ok(null, GameConfigHolder.version());
    }
}
