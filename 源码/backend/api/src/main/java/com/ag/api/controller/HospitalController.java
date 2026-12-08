package com.ag.api.controller;

import com.ag.api.CurrentUser;
import com.ag.application.HospitalService;
import com.ag.common.ApiResponse;
import com.ag.config.GameConfigHolder;
import org.springframework.web.bind.annotation.*;

import java.util.Map;

@RestController
@RequestMapping("/api/cities/{cityId}/hospital")
public class HospitalController {

    private final HospitalService hospitalService;

    public HospitalController(HospitalService hospitalService) {
        this.hospitalService = hospitalService;
    }

    @GetMapping
    public ApiResponse<Map<String, Object>> view(@PathVariable long cityId) {
        long playerId = CurrentUser.get();
        return ApiResponse.ok(hospitalService.view(playerId, cityId), GameConfigHolder.version());
    }

    @PostMapping("/heal")
    public ApiResponse<Map<String, Object>> healAll(@PathVariable long cityId) {
        long playerId = CurrentUser.get();
        return ApiResponse.ok(hospitalService.healAll(playerId, cityId), GameConfigHolder.version());
    }
}
