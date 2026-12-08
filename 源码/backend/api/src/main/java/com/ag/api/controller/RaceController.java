package com.ag.api.controller;

import com.ag.api.CurrentUser;
import com.ag.application.RaceService;
import com.ag.common.ApiResponse;
import com.ag.config.GameConfigHolder;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RequestBody;
import org.springframework.web.bind.annotation.RestController;

import java.util.Map;

/** 账号级种族：查看资料、首次选择。改族走「换族令」道具接口。 */
@RestController
public class RaceController {

    private final RaceService raceService;

    public RaceController(RaceService raceService) {
        this.raceService = raceService;
    }

    @GetMapping("/api/race")
    public ApiResponse<Map<String, Object>> view() {
        return ApiResponse.ok(raceService.view(CurrentUser.get()), GameConfigHolder.version());
    }

    @PostMapping("/api/race/choose")
    public ApiResponse<Map<String, Object>> choose(@RequestBody Map<String, Object> body) {
        Object raw = body == null ? null : body.get("raceId");
        if (!(raw instanceof Number)) {
            throw new com.ag.common.BizException(com.ag.common.ErrorCode.PARAM_INVALID, "请选择种族");
        }
        return ApiResponse.ok(raceService.choose(CurrentUser.get(), ((Number) raw).intValue()),
                GameConfigHolder.version());
    }
}
