package com.ag.application;

import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.CollectJewelLogMapper;
import com.ag.infra.mapper.JewelMapper;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.springframework.stereotype.Service;

import java.time.Instant;
import java.time.OffsetDateTime;
import java.time.ZoneOffset;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ThreadLocalRandom;

/**
 * 珠宝栏（12-珠宝与官职系统）。
 * 珠宝独立于五种资源，不占负重/仓库；采集取消/召回时按 12.2 一次性判定发放。
 *
 * 12.2 口径（本次修正）：
 * - 每满 8h 一次独立 p=20% 判定，最多 3 次（24h 封顶），t&lt;8h 不判；
 * - 逐次判定结果全部落 collect_jewel_log，可回溯「60 小时到底摇了几次」；
 * - 满 24h 且 3 次全不中时，才补 1 颗随机珠宝兜底（不是无条件额外附赠）。
 */
@Service
public class JewelService {

    private static final int JEWEL_ROLL_HOURS = 8;
    private static final double JEWEL_ROLL_CHANCE = 0.20;
    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final JewelMapper jewelMapper;
    private final CollectJewelLogMapper logMapper;

    public JewelService(JewelMapper jewelMapper, CollectJewelLogMapper logMapper) {
        this.jewelMapper = jewelMapper;
        this.logMapper = logMapper;
    }

    /** 一次采集结算的完整结果：逐次判定明细 + 兜底 + 聚合发放（jewels 保持旧契约）。 */
    public static class CollectResult {
        public long elapsedHours;
        public int rollCount;
        public int hitCount;
        public boolean guaranteed;
        public Map<String, Object> guaranteedJewel;
        public List<Map<String, Object>> rolls = new ArrayList<>();
        public List<Map<String, Object>> jewels = new ArrayList<>();
    }

    /** 当前玩家的珠宝栏：只返回持有量 > 0 的类别。 */
    public List<Map<String, Object>> my(long playerId) {
        List<Map<String, Object>> data = new ArrayList<>();
        for (JewelMapper.PlayerJewel row : jewelMapper.findByPlayer(playerId)) {
            GameConfigHolder.JewelDef def = GameConfigHolder.jewel(row.jewelType);
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("type", def.id);
            m.put("name", def.name);
            m.put("icon", def.icon);
            m.put("desc", def.desc);
            m.put("price", def.price);
            m.put("count", row.count);
            data.add(m);
        }
        return data;
    }

    /** 该地形可能产出的珠宝目录（供采集面板预览）。 */
    public List<Map<String, Object>> candidates(int terrain) {
        List<Map<String, Object>> data = new ArrayList<>();
        for (GameConfigHolder.JewelDef def : GameConfigHolder.jewels()) {
            if (def.terrain == null || !def.terrain.contains(terrain)) continue;
            data.add(jewelDto(def));
        }
        return data;
    }

    /** 采集摇奖记录（倒序，detail 为 JSONB 原文，前端自行解析逐次判定）。 */
    public List<Map<String, Object>> collectLogs(long playerId, int limit) {
        List<Map<String, Object>> data = new ArrayList<>();
        for (CollectJewelLogMapper.Log l : logMapper.findByPlayer(playerId, Math.max(1, Math.min(limit, 50)))) {
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("id", l.id);
            m.put("tileId", l.tileId);
            m.put("terrain", l.terrain);
            m.put("startAt", l.startAt == null ? null : l.startAt.toInstant().toEpochMilli());
            m.put("endAt", l.endAt == null ? null : l.endAt.toInstant().toEpochMilli());
            m.put("elapsedHours", l.elapsedHours);
            m.put("rollCount", l.rollCount);
            m.put("hitCount", l.hitCount);
            m.put("guaranteed", l.guaranteed);
            try {
                m.put("detail", MAPPER.readValue(l.detail == null ? "{}" : l.detail, Map.class));
            } catch (Exception e) {
                m.put("detail", Map.of());
            }
            data.add(m);
        }
        return data;
    }

    /**
     * 采集取消/召回时的一次性珠宝判定：
     * t = floor(T/3600)，每满 8h 一次 20% 判定（最多 3 次），逐次记录；
     * t>=24h 且 3 次全不中才补 1 颗随机兜底。每次命中在该地形候选中等概率随机。
     */
    public CollectResult grantForCollect(long playerId, long tileId, int terrain, long startAt, long now) {
        CollectResult res = new CollectResult();
        if (startAt <= 0) return res;
        long t = Math.max(0, now - startAt) / 1000L / 3600L;
        res.elapsedHours = t;
        if (t < JEWEL_ROLL_HOURS) {
            saveLog(playerId, tileId, terrain, startAt, now, res);
            return res;
        }

        int rolls = (int) Math.min(t / JEWEL_ROLL_HOURS, 3);
        res.rollCount = rolls;
        List<GameConfigHolder.JewelDef> candidates = GameConfigHolder.jewels().stream()
                .filter(j -> j.terrain != null && j.terrain.contains(terrain))
                .toList();
        if (candidates.isEmpty()) {
            saveLog(playerId, tileId, terrain, startAt, now, res);
            return res;
        }

        Map<Integer, Integer> won = new LinkedHashMap<>();
        for (int i = 0; i < rolls; i++) {
            boolean hit = ThreadLocalRandom.current().nextDouble() < JEWEL_ROLL_CHANCE;
            Map<String, Object> r = new LinkedHashMap<>();
            r.put("index", i + 1);
            r.put("hours", (i + 1) * JEWEL_ROLL_HOURS);
            r.put("hit", hit);
            if (hit) {
                GameConfigHolder.JewelDef def = pick(candidates);
                won.merge(def.id, 1, Integer::sum);
                r.put("jewel", jewelDto(def));
                res.hitCount++;
            } else {
                r.put("jewel", null);
            }
            res.rolls.add(r);
        }

        // 兜底：挂满 24h 且 3 次判定全部落空，才随机补 1 颗
        if (t >= 24 && res.hitCount == 0) {
            GameConfigHolder.JewelDef def = pick(candidates);
            won.merge(def.id, 1, Integer::sum);
            res.guaranteed = true;
            res.guaranteedJewel = jewelDto(def);
        }

        for (Map.Entry<Integer, Integer> e : won.entrySet()) {
            if (e.getValue() <= 0) continue;
            jewelMapper.grant(playerId, e.getKey(), e.getValue());
            GameConfigHolder.JewelDef def = GameConfigHolder.jewel(e.getKey());
            Map<String, Object> m = new LinkedHashMap<>(jewelDto(def));
            m.put("count", e.getValue());
            res.jewels.add(m);
        }
        saveLog(playerId, tileId, terrain, startAt, now, res);
        return res;
    }

    private void saveLog(long playerId, long tileId, int terrain, long startAt, long now, CollectResult res) {
        try {
            Map<String, Object> detail = new LinkedHashMap<>();
            detail.put("rolls", res.rolls);
            detail.put("guaranteedJewel", res.guaranteedJewel);
            detail.put("jewels", res.jewels);

            CollectJewelLogMapper.Log row = new CollectJewelLogMapper.Log();
            row.id = 0;
            row.playerId = playerId;
            row.tileId = tileId;
            row.terrain = terrain;
            row.startAt = startAt <= 0 ? null
                    : OffsetDateTime.ofInstant(Instant.ofEpochMilli(startAt), ZoneOffset.UTC);
            row.endAt = OffsetDateTime.ofInstant(Instant.ofEpochMilli(now), ZoneOffset.UTC);
            row.elapsedHours = res.elapsedHours;
            row.rollCount = res.rollCount;
            row.hitCount = res.hitCount;
            row.guaranteed = res.guaranteed;
            row.detail = MAPPER.writeValueAsString(detail);
            logMapper.insert(row);
        } catch (Exception e) {
            // 记录写入失败不阻断发放（记录是可查日志，不是结算主链路）
            org.slf4j.LoggerFactory.getLogger(JewelService.class)
                    .warn("采集珠宝记录写入失败 playerId={} tileId={}", playerId, tileId, e);
        }
    }

    private GameConfigHolder.JewelDef pick(List<GameConfigHolder.JewelDef> candidates) {
        return candidates.get(ThreadLocalRandom.current().nextInt(candidates.size()));
    }

    private Map<String, Object> jewelDto(GameConfigHolder.JewelDef def) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("type", def.id);
        m.put("name", def.name);
        m.put("icon", def.icon);
        m.put("price", def.price);
        return m;
    }
}
