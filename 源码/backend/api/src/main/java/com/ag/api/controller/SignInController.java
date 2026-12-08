package com.ag.api.controller;

import com.ag.api.CurrentUser;
import com.ag.application.SignInService;
import com.ag.common.ApiResponse;
import com.ag.config.GameConfigHolder;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RestController;

import java.util.Map;

/** 每日签到：查询今日状态、执行签到并领取当日与里程碑奖励。 */
@RestController
public class SignInController {

    private final SignInService signInService;

    public SignInController(SignInService signInService) {
        this.signInService = signInService;
    }

    @GetMapping("/api/signin")
    public ApiResponse<Map<String, Object>> status() {
        return ApiResponse.ok(signInService.status(CurrentUser.get()), GameConfigHolder.version());
    }

    @PostMapping("/api/signin")
    public ApiResponse<Map<String, Object>> signIn() {
        return ApiResponse.ok(signInService.signIn(CurrentUser.get()), GameConfigHolder.version());
    }
}
