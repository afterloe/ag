package com.ag.api.controller;

import com.ag.api.CurrentUser;
import com.ag.application.LeaderboardService;
import com.ag.common.ApiResponse;
import com.ag.config.GameConfigHolder;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.RequestParam;
import org.springframework.web.bind.annotation.RestController;

import java.util.Map;

/** 全区排行榜（新增）：战斗力榜（快照分页）+ 官职榜（同品级按战力决序）+ 我的实时战绩。 */
@RestController
public class LeaderboardController {

    private final LeaderboardService leaderboardService;

    public LeaderboardController(LeaderboardService leaderboardService) {
        this.leaderboardService = leaderboardService;
    }

    @GetMapping("/api/leaderboard/power")
    public ApiResponse<Map<String, Object>> power(@RequestParam(defaultValue = "1") int page,
                                                  @RequestParam(defaultValue = "30") int size) {
        return ApiResponse.ok(leaderboardService.powerPage(CurrentUser.get(), page, size),
                GameConfigHolder.version());
    }

    @GetMapping("/api/leaderboard/official")
    public ApiResponse<Map<String, Object>> official(@RequestParam(defaultValue = "1") int page,
                                                     @RequestParam(defaultValue = "30") int size) {
        return ApiResponse.ok(leaderboardService.officialPage(CurrentUser.get(), page, size),
                GameConfigHolder.version());
    }

    @GetMapping("/api/leaderboard/me")
    public ApiResponse<Map<String, Object>> me() {
        return ApiResponse.ok(leaderboardService.me(CurrentUser.get()), GameConfigHolder.version());
    }
}
