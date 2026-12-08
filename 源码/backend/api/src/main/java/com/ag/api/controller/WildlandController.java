package com.ag.api.controller;

import com.ag.api.CurrentUser;
import com.ag.application.WildlandService;
import com.ag.common.ApiResponse;
import com.ag.config.GameConfigHolder;
import org.springframework.web.bind.annotation.*;

import java.util.Map;

/** 我的野地（01 §10）：查看已占领野地、放弃；召回复用 /expeditions/{id}/retreat。 */
@RestController
@RequestMapping("/api/wildlands")
public class WildlandController {

    private final WildlandService wildlandService;

    public WildlandController(WildlandService wildlandService) {
        this.wildlandService = wildlandService;
    }

    @GetMapping
    public ApiResponse<Map<String, Object>> list() {
        return ApiResponse.ok(wildlandService.list(CurrentUser.get()), GameConfigHolder.version());
    }

    @PostMapping("/{tileId}/abandon")
    public ApiResponse<Map<String, Object>> abandon(@PathVariable long tileId) {
        return ApiResponse.ok(wildlandService.abandon(CurrentUser.get(), tileId), GameConfigHolder.version());
    }

    /** 12.5 建城：平原已占领野地 + 驻军五类资源各 5,000（含黄金）+ 官职城市名额；剩余资源、部队与军官转入新城。 */
    @PostMapping("/{tileId}/found-city")
    public ApiResponse<Map<String, Object>> foundCity(@PathVariable long tileId,
                                                       @RequestBody(required = false) Map<String, Object> body) {
        String name = body == null || body.get("name") == null ? null : body.get("name").toString();
        String troopAbbr = body == null || body.get("troopAbbr") == null ? null : body.get("troopAbbr").toString();
        return ApiResponse.ok(wildlandService.foundCity(CurrentUser.get(), tileId, name, troopAbbr),
                GameConfigHolder.version());
    }

    /** 开始采集：用该野地已有驻军，不要求城市再派兵。 */
    @PostMapping("/{tileId}/collect/start")
    public ApiResponse<Map<String, Object>> startCollect(@PathVariable long tileId,
                                                         @RequestBody(required = false) Map<String, Object> body) {
        Long expeditionId = parseLong(body == null ? null : body.get("expeditionId"));
        Long officerId = parseLong(body == null ? null : body.get("officerId"));
        return ApiResponse.ok(wildlandService.startCollect(CurrentUser.get(), tileId, expeditionId, officerId),
                GameConfigHolder.version());
    }

    /** 停止采集：结算资源并释放任务；资源留在驻军携带池，等召回带回城市。 */
    @PostMapping("/{tileId}/collect/stop")
    public ApiResponse<Map<String, Object>> stopCollect(@PathVariable long tileId,
                                                        @RequestBody(required = false) Map<String, Object> body) {
        Long expeditionId = parseLong(body == null ? null : body.get("expeditionId"));
        return ApiResponse.ok(wildlandService.stopCollect(CurrentUser.get(), tileId, expeditionId),
                GameConfigHolder.version());
    }

    private Long parseLong(Object v) {
        if (v == null) return null;
        try {
            return Long.parseLong(v.toString());
        } catch (NumberFormatException ex) {
            return null;
        }
    }
}
