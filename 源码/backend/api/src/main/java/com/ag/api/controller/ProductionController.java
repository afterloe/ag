package com.ag.api.controller;

import com.ag.api.CurrentUser;
import com.ag.common.ApiResponse;
import com.ag.config.GameConfigHolder;
import com.ag.application.ProductionService;
import org.springframework.web.bind.annotation.*;

import java.util.Map;

/** 征兵（04 §兵工厂与部队生产系统）：队列查看 / 下单 / 取消。 */
@RestController
public class ProductionController {

    private final ProductionService productionService;

    public ProductionController(ProductionService productionService) {
        this.productionService = productionService;
    }

    @GetMapping("/api/cities/{id}/production")
    public ApiResponse<Map<String, Object>> view(@PathVariable long id) {
        return ApiResponse.ok(productionService.view(CurrentUser.get(), id), GameConfigHolder.version());
    }

    @PostMapping("/api/cities/{id}/production")
    public ApiResponse<Void> create(@PathVariable long id, @RequestBody Map<String, Object> body) {
        int unitType = ((Number) body.get("unitType")).intValue();
        int count = ((Number) body.get("count")).intValue();
        Long factoryId = body.get("factoryId") == null ? null : ((Number) body.get("factoryId")).longValue();
        productionService.create(CurrentUser.get(), id, unitType, count, factoryId);
        return ApiResponse.ok(null, GameConfigHolder.version());
    }

    /** 快速暴兵：每个空闲队列槽各下 1 单，填满所有兵工厂卡槽；全满直接拒绝。 */
    @PostMapping("/api/cities/{id}/production/rapid")
    public ApiResponse<Map<String, Object>> rapid(@PathVariable long id, @RequestBody Map<String, Object> body) {
        int unitType = ((Number) body.get("unitType")).intValue();
        int count = ((Number) body.get("count")).intValue();
        return ApiResponse.ok(productionService.createRapid(CurrentUser.get(), id, unitType, count),
                GameConfigHolder.version());
    }

    /** 重新调配：把现有订单分配到所有达标兵工厂，尽量让每座厂并行生产。 */
    @PostMapping("/api/cities/{id}/production/reallocate")
    public ApiResponse<Map<String, Object>> reallocate(@PathVariable long id) {
        return ApiResponse.ok(productionService.reallocate(CurrentUser.get(), id),
                GameConfigHolder.version());
    }

    /** 主动解散：按当前兵数返还人口（02 §5） */
    @PostMapping("/api/cities/{id}/production/disband")
    public ApiResponse<Map<String, Object>> disband(@PathVariable long id, @RequestBody Map<String, Object> body) {
        int unitType = ((Number) body.get("unitType")).intValue();
        long count = ((Number) body.get("count")).longValue();
        return ApiResponse.ok(productionService.disband(CurrentUser.get(), id, unitType, count),
                GameConfigHolder.version());
    }

    @PostMapping("/api/production/orders/{orderId}/cancel")
    public ApiResponse<Void> cancel(@PathVariable long orderId) {
        productionService.cancel(CurrentUser.get(), orderId);
        return ApiResponse.ok(null, GameConfigHolder.version());
    }
}
