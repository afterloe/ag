package com.ag.api.controller;

import com.ag.api.CurrentUser;
import com.ag.application.ItemService;
import com.ag.common.ApiResponse;
import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.ItemMapper;
import org.springframework.web.bind.annotation.*;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/** 道具背包（情报中心 → 我的道具）：名称/数量 + 悬浮描述。 */
@RestController
public class ItemController {

    private final ItemMapper itemMapper;
    private final ItemService itemService;

    public ItemController(ItemMapper itemMapper, ItemService itemService) {
        this.itemMapper = itemMapper;
        this.itemService = itemService;
    }

    @GetMapping("/api/items/queues")
    public ApiResponse<List<Map<String, Object>>> queues(@RequestParam long cityId) {
        return ApiResponse.ok(itemService.queues(CurrentUser.get(), cityId), GameConfigHolder.version());
    }

    @PostMapping("/api/items/use")
    public ApiResponse<Map<String, Object>> use(@RequestBody Map<String, Object> body) {
        long playerId = CurrentUser.get();
        long cityId = body.get("cityId") instanceof Number n ? n.longValue() : 0;
        int itemType = body.get("itemType") instanceof Number n ? n.intValue() : 0;
        return ApiResponse.ok(itemService.use(playerId, cityId, itemType, body), GameConfigHolder.version());
    }

    @GetMapping("/api/items")
    public ApiResponse<List<Map<String, Object>>> myItems() {
        long playerId = CurrentUser.get();
        List<Map<String, Object>> data = new ArrayList<>();
        for (ItemMapper.PlayerItem row : itemMapper.findByPlayer(playerId)) {
            GameConfigHolder.ItemDef def = GameConfigHolder.item(row.itemType);
            data.add(Map.of(
                    "type", row.itemType,
                    "category", def.category,
                    "name", def.name,
                    "icon", def.icon,
                    "desc", def.desc,
                    "count", row.count));
        }
        return ApiResponse.ok(data, GameConfigHolder.version());
    }
}
