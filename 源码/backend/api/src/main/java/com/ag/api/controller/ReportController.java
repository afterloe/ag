package com.ag.api.controller;

import com.ag.api.CurrentUser;
import com.ag.application.LiveBattleService;
import com.ag.application.ReportPrivacyService;
import com.ag.common.ApiResponse;
import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import com.ag.config.GameConfigHolder;
import com.ag.domain.battle.BattleEngine;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.ReportMapper;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.springframework.web.bind.annotation.*;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** 战报中心（T26）：城市维度倒序；payload JSONB 解析为对象下发（否则前端拿到的是字符串）。 */
@RestController
@RequestMapping("/api/reports")
public class ReportController {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final ReportMapper reportMapper;
    private final CityMapper cityMapper;
    private final LiveBattleService liveBattleService;
    private final ReportPrivacyService reportPrivacyService;

    public ReportController(ReportMapper reportMapper, CityMapper cityMapper,
                            LiveBattleService liveBattleService,
                            ReportPrivacyService reportPrivacyService) {
        this.reportMapper = reportMapper;
        this.cityMapper = cityMapper;
        this.liveBattleService = liveBattleService;
        this.reportPrivacyService = reportPrivacyService;
    }

    @GetMapping
    public ApiResponse<List<Map<String, Object>>> list(@RequestParam long cityId,
                                                       @RequestParam(defaultValue = "50") int limit) {
        long playerId = CurrentUser.get();
        CityMapper.City city = cityMapper.findById(cityId);
        if (city == null || city.playerId != playerId) {
            throw new BizException(ErrorCode.FORBIDDEN);
        }
        List<Map<String, Object>> out = new ArrayList<>();
        for (ReportMapper.ReportRow r : reportMapper.findByCity(cityId, Math.min(limit, 100))) {
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("id", r.id);
            m.put("type", r.type);
            m.put("seed", r.seed);
            m.put("createdAt", r.createdAt == null ? 0 : r.createdAt.toInstant().toEpochMilli());
            try {
                Map<String, Object> payload = MAPPER.readValue(r.payload, Map.class);
                m.put("payload", reportPrivacyService.decorate(payload, r.type));
            } catch (Exception e) {
                m.put("payload", Map.of());
            }
            out.add(m);
        }
        return ApiResponse.ok(out, GameConfigHolder.version());
    }

    /** 观战：拉取实时战场状态（含当前回合、双方存活、位置和事件）。 */
    @GetMapping("/{id}/live")
    public ApiResponse<Map<String, Object>> live(@PathVariable long id) {
        ReportMapper.ReportRow row = ownedReport(id);
        Map<String, Object> payload;
        try {
            payload = reportPrivacyService.decorate(MAPPER.readValue(row.payload, Map.class), row.type);
        } catch (Exception e) {
            payload = new LinkedHashMap<>();
        }
        Map<String, Object> live = liveBattleService.live(id);
        if (live != null) {
            return ApiResponse.ok(reportPrivacyService.decorateLive(live, payload), GameConfigHolder.version());
        }
        // 已结束的战斗直接从战报 payload 回放
        Object l = payload.get("live");
        if (l instanceof Map<?, ?> m) {
            @SuppressWarnings("unchecked") Map<String, Object> out = (Map<String, Object>) m;
            Map<String, Object> decorated = reportPrivacyService.decorateLive(out, payload);
            return ApiResponse.ok(decorated, GameConfigHolder.version());
        }
        return ApiResponse.ok(Map.of("status", "FINISHED", "phase", "FINISHED"), GameConfigHolder.version());
    }

    /**
     * 观战指挥：body {commands:[{troopType:3,action:"HOLD"|"BACK"|"TARGET",targetType:5}]}
     * 只允许战报所属城市的玩家；下一回合生效。
     */
    @PostMapping("/{id}/command")
    public ApiResponse<Map<String, Object>> command(@PathVariable long id, @RequestBody Map<String, Object> body) {
        ReportMapper.ReportRow row = ownedReport(id);
        List<BattleEngine.Command> cmds = new ArrayList<>();
        Object raw = body == null ? null : body.get("commands");
        if (raw instanceof List<?> list) {
            for (Object o : list) {
                if (!(o instanceof Map<?, ?> m)) continue;
                BattleEngine.Command c = new BattleEngine.Command();
                Object tt = m.get("troopType");
                Object at = m.get("action");
                Object target = m.get("targetType");
                c.troopType = tt instanceof Number n ? n.intValue() : null;
                c.action = at == null ? "ADVANCE" : String.valueOf(at);
                c.targetType = target instanceof Number n ? n.intValue() : null;
                if (c.troopType != null) cmds.add(c);
            }
        }
        Map<String, Object> result = liveBattleService.command(id, CurrentUser.get(), cmds);
        return ApiResponse.ok(result, GameConfigHolder.version());
    }

    private ReportMapper.ReportRow ownedReport(long id) {
        ReportMapper.ReportRow row = reportMapper.findById(id);
        if (row == null) throw new BizException(ErrorCode.PARAM_INVALID, "战报不存在");
        CityMapper.City city = cityMapper.findById(row.cityId);
        if (city == null || city.playerId != CurrentUser.get()) {
            throw new BizException(ErrorCode.FORBIDDEN);
        }
        return row;
    }
}
