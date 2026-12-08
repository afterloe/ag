package com.ag.api.controller;

import com.ag.api.CurrentUser;
import com.ag.common.ApiResponse;
import com.ag.application.OfficerService;
import com.ag.config.GameConfigHolder;
import org.springframework.web.bind.annotation.*;

import java.util.Map;

/** 军官系统（07）：军校推荐/刷新/招募、参谋部、市长任命、外号/解雇。 */
@RestController
public class OfficerController {

    private final OfficerService officerService;

    public OfficerController(OfficerService officerService) {
        this.officerService = officerService;
    }

    /** 军校推荐列表（7.1/7.9） */
    @GetMapping("/api/cities/{id}/officers/academy")
    public ApiResponse<Map<String, Object>> academy(@PathVariable long id) {
        return ApiResponse.ok(officerService.academyView(CurrentUser.get(), id), GameConfigHolder.version());
    }

    /** 手动刷新推荐位（7.2：每日 03:00 自动刷新；每日免费 5 次，之后 50×军校等级黄金） */
    @PostMapping("/api/cities/{id}/officers/refresh")
    public ApiResponse<Map<String, Object>> refresh(@PathVariable long id) {
        return ApiResponse.ok(officerService.refresh(CurrentUser.get(), id), GameConfigHolder.version());
    }

    /** 招募（7.9：黄金 100~1500 按星级，进参谋部） */
    @PostMapping("/api/cities/{id}/officers/{officerId}/recruit")
    public ApiResponse<Void> recruit(@PathVariable long id, @PathVariable long officerId) {
        officerService.recruit(CurrentUser.get(), id, officerId);
        return ApiResponse.ok(null, GameConfigHolder.version());
    }

    /** 参谋部在编军官列表（7.8） */
    @GetMapping("/api/cities/{id}/officers/staff")
    public ApiResponse<Map<String, Object>> staff(@PathVariable long id) {
        return ApiResponse.ok(officerService.staffView(CurrentUser.get(), id), GameConfigHolder.version());
    }

    /** 军官跨城调动面板：本城在编军官 + 目标城参谋部空位 */
    @GetMapping("/api/cities/{id}/officers/transfer-options")
    public ApiResponse<Map<String, Object>> transferOptions(@PathVariable long id) {
        return ApiResponse.ok(officerService.transferOptions(CurrentUser.get(), id), GameConfigHolder.version());
    }

    /** 军官跨城调动：目标城参谋部有空位即可，直接到岗、不耗资源 */
    @PostMapping("/api/officers/{officerId}/transfer")
    public ApiResponse<Map<String, Object>> transfer(@PathVariable long officerId,
                                                     @RequestBody Map<String, Object> body) {
        long toCityId = Long.parseLong(String.valueOf(body.getOrDefault("toCityId", "0")));
        return ApiResponse.ok(officerService.transfer(CurrentUser.get(), officerId, toCityId),
                GameConfigHolder.version());
    }

    /** 任命市长（7.6：后勤 → 资源生产系数 1+后勤×0.5%） */
    @PostMapping("/api/cities/{id}/officers/{officerId}/mayor")
    public ApiResponse<Map<String, Object>> appointMayor(@PathVariable long id, @PathVariable long officerId) {
        return ApiResponse.ok(officerService.appointMayor(CurrentUser.get(), id, officerId), GameConfigHolder.version());
    }

    /** 卸任/解职（无冷却，7.8） */
    @DeleteMapping("/api/cities/{id}/officers/mayor")
    public ApiResponse<Void> removeMayor(@PathVariable long id) {
        officerService.removeMayor(CurrentUser.get(), id);
        return ApiResponse.ok(null, GameConfigHolder.version());
    }

    /** 外号（仅玩家自己可见，7.3） */
    @PostMapping("/api/officers/{officerId}/nickname")
    public ApiResponse<Void> nickname(@PathVariable long officerId, @RequestBody Map<String, String> body) {
        officerService.setNickname(CurrentUser.get(), officerId, body.get("nickname"));
        return ApiResponse.ok(null, GameConfigHolder.version());
    }

    /** 解雇闲置军官（7.8：市长需先卸任） */
    /** 道具使用（07 §5.2/§5.3）：兵书残卷/破格令需 attr，演武卷/真传卷需 skillId */
    @PostMapping("/api/officers/{officerId}/use-item")
    public ApiResponse<Map<String, Object>> useItem(@PathVariable long officerId,
                                                    @RequestBody Map<String, Object> body) {
        int itemType = Integer.parseInt(String.valueOf(body.getOrDefault("itemType", "0")));
        String attr = (String) body.get("attr");
        Integer skillId = body.get("skillId") == null ? null
                : Integer.parseInt(String.valueOf(body.get("skillId")));
        return ApiResponse.ok(officerService.useItem(CurrentUser.get(), officerId, itemType, attr, skillId),
                GameConfigHolder.version());
    }

    /** 换技能（07 §5.3）：3 技能满时随机消耗 1 个，随机获得未掌握 1 级技能。 */
    @PostMapping("/api/officers/{officerId}/swap-skill")
    public ApiResponse<Map<String, Object>> swapSkill(@PathVariable long officerId) {
        return ApiResponse.ok(officerService.swapSkill(CurrentUser.get(), officerId),
                GameConfigHolder.version());
    }

    @PostMapping("/api/officers/{officerId}/dismiss")
    public ApiResponse<Void> dismiss(@PathVariable long officerId) {
        officerService.dismiss(CurrentUser.get(), officerId);
        return ApiResponse.ok(null, GameConfigHolder.version());
    }
}
