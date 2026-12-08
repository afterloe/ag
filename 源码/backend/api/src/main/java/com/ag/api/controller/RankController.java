package com.ag.api.controller;

import com.ag.api.CurrentUser;
import com.ag.application.RankService;
import com.ag.common.ApiResponse;
import com.ag.config.GameConfigHolder;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RestController;

import java.util.Map;

/** 官职/品级（12.3 / 12.4）：查看当前品级、下一级奖励与升品消耗。 */
@RestController
public class RankController {

    private final RankService rankService;

    public RankController(RankService rankService) {
        this.rankService = rankService;
    }

    @GetMapping("/api/rank")
    public ApiResponse<Map<String, Object>> view() {
        return ApiResponse.ok(rankService.view(CurrentUser.get()), GameConfigHolder.version());
    }

    @PostMapping("/api/rank/promote")
    public ApiResponse<Map<String, Object>> promote() {
        return ApiResponse.ok(rankService.promote(CurrentUser.get()), GameConfigHolder.version());
    }
}
