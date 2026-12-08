package com.ag.api.controller;

import com.ag.api.CurrentUser;
import com.ag.application.JewelService;
import com.ag.common.ApiResponse;
import com.ag.config.GameConfigHolder;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.RequestParam;
import org.springframework.web.bind.annotation.RestController;

import java.util.List;
import java.util.Map;

/** 珠宝栏：与道具共用「我的包裹」页面。 */
@RestController
public class JewelController {

    private final JewelService jewelService;

    public JewelController(JewelService jewelService) {
        this.jewelService = jewelService;
    }

    @GetMapping("/api/jewels")
    public ApiResponse<List<Map<String, Object>>> myJewels() {
        return ApiResponse.ok(jewelService.my(CurrentUser.get()), GameConfigHolder.version());
    }

    /** 12.2 采集摇奖记录：逐次判定明细，可回溯「60 小时摇了几次」。 */
    @GetMapping("/api/jewels/collect-logs")
    public ApiResponse<List<Map<String, Object>>> collectLogs(
            @RequestParam(defaultValue = "20") int limit) {
        return ApiResponse.ok(jewelService.collectLogs(CurrentUser.get(), limit), GameConfigHolder.version());
    }
}
