package com.ag.api.controller;

import com.ag.api.CurrentUser;
import com.ag.application.TradeService;
import com.ag.common.ApiResponse;
import com.ag.config.GameConfigHolder;
import org.springframework.web.bind.annotation.*;

import java.util.Map;

/** 资源交易中心：资源买入/卖出、珠宝卖出、挂单与配送。 */
@RestController
public class TradeController {

    private final TradeService tradeService;

    public TradeController(TradeService tradeService) {
        this.tradeService = tradeService;
    }

    @GetMapping("/api/cities/{cityId}/trade")
    public ApiResponse<Map<String, Object>> view(@PathVariable long cityId) {
        return ApiResponse.ok(tradeService.view(CurrentUser.get(), cityId), GameConfigHolder.version());
    }

    @PostMapping("/api/cities/{cityId}/trade/orders")
    public ApiResponse<Map<String, Object>> create(@PathVariable long cityId,
                                                   @RequestBody Map<String, Object> body) {
        return ApiResponse.ok(tradeService.create(CurrentUser.get(), cityId, body), GameConfigHolder.version());
    }

    @PostMapping("/api/trade/orders/{orderId}/cancel")
    public ApiResponse<Map<String, Object>> cancel(@PathVariable long orderId) {
        return ApiResponse.ok(tradeService.cancel(CurrentUser.get(), orderId), GameConfigHolder.version());
    }
}
