package com.ag.api.controller;

import com.ag.api.CurrentUser;
import com.ag.application.ExpeditionService;
import com.ag.application.ExpeditionSettleService;
import com.ag.common.ApiResponse;
import com.ag.config.GameConfigHolder;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.web.bind.annotation.*;

import java.util.List;
import java.util.Map;

/**
 * 出征接口（25-API设计规范）：
 * POST /api/expeditions —— 携带幂等键防连点（TC-API-002）；
 * POST /api/expeditions/{id}/retreat —— 中途撤回（28-决议2）。
 */
@RestController
@RequestMapping("/api/expeditions")
public class ExpeditionController {

    private static final Logger log = LoggerFactory.getLogger(ExpeditionController.class);

    private final ExpeditionService expeditionService;
    private final ExpeditionSettleService expeditionSettleService;

    public ExpeditionController(ExpeditionService expeditionService,
                                ExpeditionSettleService expeditionSettleService) {
        this.expeditionService = expeditionService;
        this.expeditionSettleService = expeditionSettleService;
    }

    /** 出征预览：实时行军时间/油耗/负重（不扣资源，11.1/11.4） */
    @SuppressWarnings("unchecked")
    @PostMapping("/preview")
    public ApiResponse<Map<String, Object>> preview(@RequestBody Map<String, Object> body) {
        long playerId = CurrentUser.get();
        long cityId = ((Number) body.get("cityId")).longValue();
        long toTileId = ((Number) body.get("toTileId")).longValue();
        Map<String, Number> rawUnits = (Map<String, Number>) body.get("units");
        Map<Integer, Long> units = new java.util.TreeMap<>();
        rawUnits.forEach((k, v) -> units.put(Integer.parseInt(k), v.longValue()));
        return ApiResponse.ok(expeditionService.preview(playerId, cityId, toTileId, units),
                GameConfigHolder.version());
    }

    @SuppressWarnings("unchecked")
    @PostMapping
    public ApiResponse<Map<String, Object>> create(@RequestBody Map<String, Object> body) {
        long playerId = CurrentUser.get();
        int type = ((Number) body.get("type")).intValue();
        long cityId = ((Number) body.get("cityId")).longValue();
        long toTileId = ((Number) body.get("toTileId")).longValue();
        String idemKey = String.valueOf(body.get("idempotentKey"));
        Long officerId = body.get("officerId") == null ? null : ((Number) body.get("officerId")).longValue();
        Integer formationId = body.get("formationId") == null ? null : ((Number) body.get("formationId")).intValue();
        Map<String, Number> rawUnits = (Map<String, Number>) body.get("units");
        Map<String, Number> rawCargo = (Map<String, Number>) body.get("cargo");

        Map<Integer, Long> units = new java.util.TreeMap<>();
        rawUnits.forEach((k, v) -> units.put(Integer.parseInt(k), v.longValue()));
        Map<String, Long> cargo = new java.util.LinkedHashMap<>();
        if (rawCargo != null) rawCargo.forEach((k, v) -> cargo.put(k, v.longValue()));

        return ApiResponse.ok(
                expeditionService.create(playerId, cityId, type, toTileId, units, officerId, formationId, idemKey, cargo),
                GameConfigHolder.version());
    }

    @PostMapping("/{id}/retreat")
    public ApiResponse<Void> retreat(@PathVariable long id) {
        long playerId = CurrentUser.get();
        expeditionService.retreat(playerId, id);
        return ApiResponse.ok(null, GameConfigHolder.version());
    }

    /** 指挥部视图：卡槽占用 + 在途/驻扎部队 */
    @GetMapping("/active")
    public ApiResponse<Map<String, Object>> active(@RequestParam long cityId) {
        long playerId = CurrentUser.get();
        // 本地/单机运行时调度器可能未触发；指挥部轮询时补一次到点结算，避免“剩余 0 秒”卡住。
        try {
            int settled = expeditionSettleService.settleDue(20);
            if (settled > 0) log.info("指挥部轮询补结算出征 {} 笔", settled);
        } catch (Exception ex) {
            log.error("指挥部轮询补结算失败", ex);
        }
        return ApiResponse.ok(expeditionService.hqView(playerId, cityId), GameConfigHolder.version());
    }
}
