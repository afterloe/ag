package com.ag.api.controller;

import com.ag.api.CurrentUser;
import com.ag.application.PhantomRankService;
import com.ag.application.PhantomService;
import com.ag.common.ApiResponse;
import com.ag.config.GameConfigHolder;
import org.springframework.web.bind.annotation.*;

import java.util.Map;

/** 域外黑洞活动：状态、出征、榜单、配置。观战/指挥复用 /api/reports 的 live/command。 */
@RestController
public class PhantomController {

    private final PhantomService phantomService;
    private final PhantomRankService rankService;

    public PhantomController(PhantomService phantomService, PhantomRankService rankService) {
        this.phantomService = phantomService;
        this.rankService = rankService;
    }

    @GetMapping("/api/phantom/status")
    public ApiResponse<Map<String, Object>> status() {
        return ApiResponse.ok(phantomService.status(CurrentUser.get()), GameConfigHolder.version());
    }

    @SuppressWarnings("unchecked")
    @PostMapping("/api/phantom/start")
    public ApiResponse<Map<String, Object>> start(@RequestBody Map<String, Object> body) {
        long playerId = CurrentUser.get();
        long cityId = ((Number) body.get("cityId")).longValue();
        Long officerId = body.get("officerId") == null ? null : ((Number) body.get("officerId")).longValue();
        Integer formationId = body.get("formationId") == null ? null : ((Number) body.get("formationId")).intValue();
        Map<String, Number> rawUnits = (Map<String, Number>) body.get("units");
        Map<Integer, Long> units = new java.util.TreeMap<>();
        if (rawUnits == null || rawUnits.isEmpty()) {
            throw new com.ag.common.BizException(com.ag.common.ErrorCode.PARAM_INVALID, "编队为空");
        }
        rawUnits.forEach((k, v) -> units.put(Integer.parseInt(k), v.longValue()));
        return ApiResponse.ok(phantomService.start(playerId, cityId, units, officerId, formationId),
                GameConfigHolder.version());
    }

    @GetMapping("/api/phantom/rank")
    public ApiResponse<Map<String, Object>> rank(@RequestParam(required = false) String day,
                                                 @RequestParam(defaultValue = "1") int page,
                                                 @RequestParam(defaultValue = "30") int size) {
        return ApiResponse.ok(rankService.rank(CurrentUser.get(), day, page, size), GameConfigHolder.version());
    }

    /** 活动规则配置（前端展示，不含内部字段）。 */
    @GetMapping("/api/phantom/config")
    public ApiResponse<Map<String, Object>> config() {
        GameConfigHolder.PhantomConfig c = GameConfigHolder.phantomConfig();
        Map<String, Object> m = new java.util.LinkedHashMap<>();
        m.put("dailyAttempts", c.dailyAttempts);
        m.put("resetHour", c.resetHour);
        m.put("marchSec", c.marchSec);
        m.put("returnMinSec", c.returnMinSec);
        m.put("returnMaxSec", c.returnMaxSec);
        m.put("limbRatioPercent", c.limbRatioPercent);
        m.put("limbMaxTotal", c.limbMaxTotal);
        m.put("maxRounds", c.maxRounds);
        m.put("reviveAfterRounds", c.reviveAfterRounds);
        m.put("reviveBaseChancePercent", c.reviveBaseChancePercent);
        m.put("reviveChanceStepPercent", c.reviveChanceStepPercent);
        m.put("reflectStartRound", c.reflectStartRound);
        m.put("reflectChancePercent", c.reflectChancePercent);
        m.put("reflectRatioPercent", c.reflectRatioPercent);
        m.put("participationRewards", c.participationRewards);
        m.put("rankRewards", c.rankRewards);
        return ApiResponse.ok(m, GameConfigHolder.version());
    }
}
