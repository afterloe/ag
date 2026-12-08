package com.ag.application;

import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.ExpeditionMapper;
import com.ag.infra.mapper.OfficerMapper;
import com.ag.infra.mapper.ProductionMapper;
import com.ag.infra.mapper.TileMapper;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ArrayNode;
import com.fasterxml.jackson.databind.node.ObjectNode;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.time.OffsetDateTime;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ThreadLocalRandom;

/**
 * 我的野地（01-世界系统 §10 / 11-采集系统）。
 * 已占领野地：持续加成、驻军、派遣/运输/采集/放弃。
 * 采集不新建远征：在 ARRIVED 驻军的 carrying.collect 里记录开始时间/负重/等级/随机档，
 * 列表读取和停止时按秒懒结算，资源实时进入该驻军携带池。
 */
@Service
public class WildlandService {

    private static final ObjectMapper MAPPER = new ObjectMapper();
    private static final long COLLECT_CAP_SEC = 8 * 3600L;

    /**
     * 采集产量相对旧算法的系数：去掉 W 上限后恢复旧公式，再整体 ×0.3；
     * 仍保留 8 小时封顶，避免驻军无限挂机。
     */
    private static final double COLLECT_SCALE = 0.3;

    private final TileMapper tileMapper;
    private final CityMapper cityMapper;
    private final ExpeditionMapper expeditionMapper;
    private final OfficerMapper officerMapper;
    private final ProductionMapper productionMapper;
    private final ResourceSettleService settleService;
    private final JewelService jewelService;
    private final RankService rankService;

    public WildlandService(TileMapper tileMapper, CityMapper cityMapper,
                           ExpeditionMapper expeditionMapper, OfficerMapper officerMapper,
                           ProductionMapper productionMapper,
                           ResourceSettleService settleService, JewelService jewelService,
                           RankService rankService) {
        this.tileMapper = tileMapper;
        this.cityMapper = cityMapper;
        this.expeditionMapper = expeditionMapper;
        this.officerMapper = officerMapper;
        this.productionMapper = productionMapper;
        this.settleService = settleService;
        this.jewelService = jewelService;
        this.rankService = rankService;
    }

    @Transactional
    public Map<String, Object> list(long playerId) {
        List<CityMapper.City> cities = cityMapper.findByPlayerId(playerId);
        List<Map<String, Object>> cityRows = new ArrayList<>();
        List<Map<String, Object>> rows = new ArrayList<>();
        int total = 0;

        for (CityMapper.City city : cities) {
            // 先结算城市：让野地加成在本请求返回前生效
            settleService.settleAndLoad(city.id);
            settleCollects(city.id);
            List<TileMapper.Tile> tiles = tileMapper.findOwnedByCity(city.id);
            int cap = Math.min(11, city.townhallLevel + 1);
            total += tiles.size();
            cityRows.add(Map.of(
                    "id", city.id, "name", city.name,
                    "townhallLevel", city.townhallLevel,
                    "count", tiles.size(), "cap", cap));

            Map<Long, List<Map<String, Object>>> garrisons = garrisonsByTile(city.id);
            for (TileMapper.Tile t : tiles) {
                WildlandBonus.Bonus b = WildlandBonus.of(t.terrain, t.level);
                List<Map<String, Object>> gs = garrisons.getOrDefault(t.id, List.of());
                boolean collecting = gs.stream().anyMatch(g -> Boolean.TRUE.equals(g.get("collecting")));
                Map<String, Object> dto = new LinkedHashMap<>();
                dto.put("tileId", t.id);
                dto.put("x", t.x);
                dto.put("y", t.y);
                dto.put("terrain", t.terrain);
                dto.put("terrainName", WildlandBonus.terrainName(t.terrain));
                dto.put("level", t.level);
                dto.put("nextDecayAt", t.nextDecayAt);
                dto.put("cityId", city.id);
                dto.put("cityName", city.name);
                dto.put("bonus", Map.of(
                        "food", Math.round(b.food * 100),
                        "stone", Math.round(b.stone * 100),
                        "oil", Math.round(b.oil * 100),
                        "rare", Math.round(b.rare * 100)));
                dto.put("garrison", gs);
                dto.put("hasGarrison", !gs.isEmpty());
                dto.put("collecting", collecting);
                dto.put("jewelCandidates", jewelService.candidates(t.terrain));
                rows.add(dto);
            }
        }

        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("total", total);
        ret.put("cities", cityRows);
        ret.put("wildlands", rows);
        return ret;
    }

    /**
     * 开始采集：使用该野地已有驻军（不需要从城市再派兵）。
     * 每块野地同时只允许 1 个采集任务；开始后资源按秒累计进驻军携带池。
     */
    @Transactional
    public Map<String, Object> startCollect(long playerId, long tileId, Long expeditionId, Long officerId) {
        OwnedWildland owned = requireOwned(playerId, tileId);
        List<ExpeditionMapper.Expedition> garrisons = expeditionMapper.findArrivedAt(owned.city.id, tileId);
        ExpeditionMapper.Expedition target = null;
        for (ExpeditionMapper.Expedition g : garrisons) {
            if (units(g.composition).isEmpty()) continue;
            if (hasCollect(g)) {
                throw new BizException(ErrorCode.STATE_CONFLICT, "该野地已经在采集中，请先停止当前采集");
            }
            if (target == null || (expeditionId != null && g.id == expeditionId)) target = g;
        }
        if (target == null) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "该野地没有可采集的驻军，请先派遣部队");
        }
        if (expeditionId != null && target.id != expeditionId) {
            throw new BizException(ErrorCode.PARAM_INVALID, "指定的驻军不在该野地");
        }

        // 采集负责军官必须来自该驻军的驻扎军官；有驻扎军官时必须指定，不能远程从参谋部空降。
        Long stationedId = officerIdOf(target.composition);
        if (stationedId != null && officerId == null) {
            throw new BizException(ErrorCode.PARAM_INVALID, "该驻军有驻扎军官，请勾选该军官后再开始采集");
        }
        if (stationedId == null && officerId != null) {
            throw new BizException(ErrorCode.PARAM_INVALID, "该驻军没有驻扎军官，不能从参谋部远程指定采集军官");
        }
        if (stationedId != null && !stationedId.equals(officerId)) {
            throw new BizException(ErrorCode.PARAM_INVALID, "采集军官必须是该驻军的驻扎军官");
        }
        OfficerMapper.Officer collectOfficer = officerId == null ? null : officerMapper.findById(officerId);
        if (officerId != null && collectOfficer == null) {
            throw new BizException(ErrorCode.PARAM_INVALID, "采集军官不存在");
        }

        WildlandBonus.Bonus bonus = WildlandBonus.of(owned.tile.terrain, owned.tile.level);
        List<String> resourceKeys = bonusResources(bonus);
        if (resourceKeys.isEmpty()) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "该地形没有可采集的资源");
        }
        long W = totalLoad(target.composition);
        if (W <= 0) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "驻军没有可计算采集产量的负重");
        }

        ObjectNode root = parseObject(target.carrying);
        ObjectNode collect = MAPPER.createObjectNode();
        long now = System.currentTimeMillis();
        collect.put("startAt", now);
        collect.put("lastSettle", now);
        collect.put("credited", 0L);
        collect.put("W", W);
        collect.put("L", owned.tile.level);
        collect.put("Lg", collectOfficer == null ? 0 : collectOfficer.logi);
        if (collectOfficer != null) {
            collect.put("officerId", collectOfficer.id);
            collect.put("officerName", officerName(collectOfficer));
        } else {
            collect.putNull("officerId");
            collect.putNull("officerName");
        }
        collect.put("N", resourceKeys.size());
        // 档位随机：先按地形决定少量/大量档，再在该档内随机；不能跨档随机。
        // 平原/海洋=少量 0.10~0.35，山脉/草原/森林/沼泽/海底森林/海底油田=大量 0.80~0.90。
        double r = WildlandBonus.largeCollectionTier(owned.tile.terrain)
                ? 0.80 + ThreadLocalRandom.current().nextDouble() * 0.10
                : 0.10 + ThreadLocalRandom.current().nextDouble() * 0.25;
        collect.put("R", r);
        ArrayNode keys = MAPPER.createArrayNode();
        for (String k : resourceKeys) keys.add(k);
        collect.set("keys", keys);
        root.set("collect", collect);
        if (!root.has("loot") || !root.get("loot").isObject()) {
            root.set("loot", MAPPER.createObjectNode());
        }
        expeditionMapper.updateCarrying(target.id, root.toString());

        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("tileId", tileId);
        ret.put("expeditionId", target.id);
        ret.put("collecting", true);
        ret.put("collect", collectDto(collect, now, W));
        return ret;
    }

    /** 停止采集：先补齐尾数资源，再把 collect 从携带物里移除；部队与资源留在驻军池。 */
    @Transactional
    public Map<String, Object> stopCollect(long playerId, long tileId, Long expeditionId) {
        OwnedWildland owned = requireOwned(playerId, tileId);
        List<ExpeditionMapper.Expedition> garrisons = expeditionMapper.findArrivedAt(owned.city.id, tileId);
        ExpeditionMapper.Expedition target = null;
        for (ExpeditionMapper.Expedition g : garrisons) {
            if (!hasCollect(g)) continue;
            if (expeditionId == null || g.id == expeditionId) {
                target = g;
                break;
            }
        }
        if (target == null) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "该野地当前没有采集任务");
        }
        long now = System.currentTimeMillis();
        long startAt = parseObject(target.carrying).path("collect").path("startAt").asLong(0);
        ObjectNode root = settleCollect(target);
        JewelService.CollectResult jewelResult = jewelService.grantForCollect(
                owned.city.playerId, tileId, owned.tile.terrain, startAt, now);
        if (root != null) {
            root.remove("collect");
            expeditionMapper.updateCarrying(target.id, root.toString());
        }
        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("tileId", tileId);
        ret.put("expeditionId", target.id);
        ret.put("collecting", false);
        ret.put("resources", resources(root == null ? target.carrying : root.toString()));
        ret.put("jewels", jewelResult.jewels);
        // 12.2 逐次判定明细：前端按「摇三次」逐次播放，不再只看聚合的 1 颗兜底
        ret.put("jewelElapsedHours", jewelResult.elapsedHours);
        ret.put("jewelRollCount", jewelResult.rollCount);
        ret.put("jewelHitCount", jewelResult.hitCount);
        ret.put("jewelRolls", jewelResult.rolls);
        ret.put("jewelGuaranteed", jewelResult.guaranteed);
        ret.put("jewelGuaranteedJewel", jewelResult.guaranteedJewel);
        return ret;
    }

    /** 放弃：先结算城市（旧加成），再释放名额；有驻军时要求先召回，避免出现无归属的驻军。 */
    @Transactional
    public Map<String, Object> abandon(long playerId, long tileId) {
        TileMapper.Tile tile = tileMapper.findById(tileId);
        if (tile == null || tile.status != 3 || tile.ownerCityId == null) {
            throw new BizException(ErrorCode.TILE_OCCUPIED, "该地块不是你的已占领野地");
        }
        CityMapper.City city = cityMapper.findById(tile.ownerCityId);
        if (city == null || city.playerId != playerId) {
            throw new BizException(ErrorCode.FORBIDDEN);
        }
        if (!garrisonsByTile(city.id).getOrDefault(tileId, List.of()).isEmpty()) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "该野地仍有驻军，请先在「我的野地」召回驻军后再放弃");
        }
        settleService.settleAndLoad(city.id); // 结算到放弃前，避免按新归属回溯旧产出
        tileMapper.updateStatus(tileId, 1, null, OffsetDateTime.now());
        return Map.of("tileId", tileId, "released", true);
    }

    // ---------------------------------------------------------------- 采集结算

    /** 懒结算：把从上次结算到现在的增量写进驻军 carrying.loot；返回更新后的 carrying（无任务则 null）。 */
    private void settleCollects(long cityId) {
        for (ExpeditionMapper.Expedition e : expeditionMapper.findActiveByCity(cityId)) {
            if (!"ARRIVED".equals(e.status) || !hasCollect(e)) continue;
            settleCollect(e);
        }
    }

    private ObjectNode settleCollect(ExpeditionMapper.Expedition e) {
        ObjectNode root = parseObject(e.carrying);
        JsonNode collect = root.path("collect");
        if (!collect.isObject()) return null;

        long startAt = collect.path("startAt").asLong(0);
        if (startAt <= 0) return null;
        long now = System.currentTimeMillis();
        double hours = Math.min(COLLECT_CAP_SEC, Math.max(0, now - startAt) / 1000.0) / 3600.0;
        long W = Math.max(0, collect.path("W").asLong(0));
        int L = collect.path("L").asInt(1);
        double Lg = collect.path("Lg").asDouble(0);
        double R = collect.path("R").asDouble(0);
        JsonNode keyNode = collect.path("keys");
        if (!keyNode.isArray() || keyNode.isEmpty()) return root;
        int N = keyNode.size();
        long credited = collect.path("credited").asLong(0);

        // 旧采集任务可能仍存 workbuddy 的 W=100000 封顶值；按当前驻军负重纠正，保证恢复旧产量。
        long actualW = totalLoad(e.composition);
        if (W <= 100_000L && actualW > W) {
            W = actualW;
            ((ObjectNode) collect).put("W", W);
        }
        long total = (long) Math.floor(0.01 * hours * W * L * (1 + Lg * 0.02) * R * COLLECT_SCALE);
        long delta = total - credited;
        if (delta > 0) {
            long per = delta / N;
            if (per > 0) {
                ObjectNode loot = root.has("loot") && root.get("loot").isObject()
                        ? (ObjectNode) root.get("loot") : MAPPER.createObjectNode();
                for (JsonNode k : keyNode) {
                    String key = k.asText();
                    if (key.isEmpty()) continue;
                    loot.put(key, loot.path(key).asLong(0) + per);
                }
                root.set("loot", loot);
                ((ObjectNode) collect).put("credited", credited + per * N);
                ((ObjectNode) collect).put("lastSettle", now);
                expeditionMapper.updateCarrying(e.id, root.toString());
            }
        }
        return root;
    }

    /** 供召回等其它入口调用：结算并清除采集标记，资源留在驻军池。 */
    @Transactional
    public void cancelCollectForExpedition(long expeditionId) {
        ExpeditionMapper.Expedition source = expeditionMapper.findById(expeditionId);
        if (source == null) return;
        for (ExpeditionMapper.Expedition e : expeditionMapper.findActiveByCity(source.cityId)) {
            if (e.id != expeditionId || !hasCollect(e)) continue;
            long now = System.currentTimeMillis();
            long startAt = parseObject(e.carrying).path("collect").path("startAt").asLong(0);
            ObjectNode root = settleCollect(e);
            CityMapper.City city = cityMapper.findById(source.cityId);
            TileMapper.Tile tile = tileMapper.findById(source.toTileId);
            if (root != null) {
                if (city != null && tile != null) {
                    jewelService.grantForCollect(city.playerId, e.toTileId, tile.terrain, startAt, now);
                }
                root.remove("collect");
                expeditionMapper.updateCarrying(e.id, root.toString());
            }
            return;
        }
    }

    private boolean hasCollect(ExpeditionMapper.Expedition e) {
        return parseObject(e.carrying).path("collect").isObject();
    }

    /** 编成快照里的驻扎军官 id（没有则为 null）。 */
    private Long officerIdOf(String composition) {
        try {
            long id = MAPPER.readTree(composition == null ? "{}" : composition)
                    .path("attackerOfficerId").asLong(0);
            return id > 0 ? id : null;
        } catch (Exception ignored) {
            return null;
        }
    }

    private String officerName(OfficerMapper.Officer o) {
        return o.nickname != null && !o.nickname.isBlank() ? o.nickname : o.name;
    }

    private Map<String, Object> collectDto(JsonNode collect, long now, long knownLoad) {
        long startAt = collect.path("startAt").asLong(0);
        long elapsed = startAt <= 0 ? 0 : Math.max(0, (now - startAt) / 1000);
        long W = Math.max(0, collect.path("W").asLong(0));
        if (W <= 100_000L && knownLoad > W) W = knownLoad;
        int L = collect.path("L").asInt(1);
        int N = collect.path("N").asInt(1);
        double R = collect.path("R").asDouble(0);
        double Lg = collect.path("Lg").asDouble(0);
        long projectedTotal = (long) Math.floor(
                0.01 * 8.0 * W * L * (1 + Lg * 0.02) * R * COLLECT_SCALE);
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("startAt", startAt);
        m.put("elapsedSec", elapsed);
        m.put("credited", collect.path("credited").asLong(0));
        m.put("W", W);
        m.put("L", L);
        m.put("N", N);
        m.put("R", R);
        m.put("Lg", Lg);
        m.put("keys", collect.path("keys"));
        m.put("projectedTotal", projectedTotal);
        m.put("projectedPer", N > 0 ? projectedTotal / N : 0L);
        m.put("officerId", collect.hasNonNull("officerId") ? collect.get("officerId").asLong() : null);
        m.put("officerName", collect.hasNonNull("officerName") ? collect.get("officerName").asText() : null);
        m.put("capped", elapsed >= COLLECT_CAP_SEC);
        return m;
    }

    // ---------------------------------------------------------------- 野地/驻军读取

    /** 按地块聚合 ARRIVED（征服后留驻）部队；当前版本没有独立驻军表，用它承载驻军。 */
    private Map<Long, List<Map<String, Object>>> garrisonsByTile(long cityId) {
        Map<Long, List<Map<String, Object>>> out = new HashMap<>();
        for (ExpeditionMapper.Expedition e : expeditionMapper.findActiveByCity(cityId)) {
            if (!"ARRIVED".equals(e.status)) continue;
            List<Map<String, Object>> units = units(e.composition);
            if (units.isEmpty()) continue; // 无幸存部队的残留 ARRIVED 不视为驻军
            Map<String, Object> g = new LinkedHashMap<>();
            g.put("expeditionId", e.id);
            g.put("units", units);
            g.put("resources", resources(e.carrying));
            boolean collecting = hasCollect(e);
            g.put("collecting", collecting);
            if (collecting) {
                JsonNode collect = parseObject(e.carrying).path("collect");
                g.put("collect", collectDto(collect, System.currentTimeMillis(), totalLoad(e.composition)));
            }
            Long officerId = officerIdOf(e.composition);
            if (officerId != null) {
                OfficerMapper.Officer o = officerMapper.findById(officerId);
                if (o != null) {
                    Map<String, Object> om = new LinkedHashMap<>();
                    om.put("id", o.id);
                    om.put("name", officerName(o));
                    om.put("logi", o.logi);
                    g.put("officer", om);
                }
            }
            out.computeIfAbsent(e.toTileId, k -> new ArrayList<>()).add(g);
        }
        return out;
    }

    private List<Map<String, Object>> units(String composition) {
        List<Map<String, Object>> list = new ArrayList<>();
        try {
            JsonNode root = MAPPER.readTree(composition == null ? "{}" : composition);
            JsonNode arr = root.path("attacker").path("units");
            if (arr.isArray()) {
                for (JsonNode u : arr) {
                    int type = u.path("troopType").asInt();
                    long count = u.path("count").asLong();
                    if (count <= 0) continue;
                    list.add(Map.of("unitType", type,
                            "name", GameConfigHolder.troop(type).name,
                            "count", count));
                }
            }
        } catch (Exception ignored) {
        }
        return list;
    }

    /** 驻军总负重 W：采集公式里只作为产量乘数。 */
    private long totalLoad(String composition) {
        long total = 0;
        try {
            JsonNode root = MAPPER.readTree(composition == null ? "{}" : composition);
            JsonNode arr = root.path("attacker").path("units");
            if (arr.isArray()) {
                for (JsonNode u : arr) {
                    int type = u.path("troopType").asInt();
                    long count = u.path("count").asLong();
                    if (count <= 0) continue;
                    total += (long) GameConfigHolder.troop(type).load * count;
                }
            }
        } catch (Exception ignored) {
        }
        return total;
    }

    private Map<String, Long> resources(String carrying) {
        Map<String, Long> r = new LinkedHashMap<>();
        r.put("food", 0L);
        r.put("stone", 0L);
        r.put("oil", 0L);
        r.put("rare", 0L);
        r.put("gold", 0L);
        try {
            JsonNode loot = MAPPER.readTree(carrying == null ? "{}" : carrying).path("loot");
            for (String k : r.keySet()) r.put(k, loot.path(k).asLong(0));
        } catch (Exception ignored) {
        }
        return r;
    }

    private List<String> bonusResources(WildlandBonus.Bonus b) {
        List<String> keys = new ArrayList<>();
        if (b.food > 0) keys.add("food");
        if (b.stone > 0) keys.add("stone");
        if (b.oil > 0) keys.add("oil");
        if (b.rare > 0) keys.add("rare");
        return keys;
    }

    private ObjectNode parseObject(String json) {
        try {
            JsonNode node = MAPPER.readTree(json == null || json.isBlank() ? "{}" : json);
            return node.isObject() ? (ObjectNode) node : MAPPER.createObjectNode();
        } catch (Exception ex) {
            return MAPPER.createObjectNode();
        }
    }

    /**
     * 12.5 建城：平原野地 + 驻军携带五类资源各 5,000（含黄金）+ 官职城市名额。
     * 新城为 1 级市政中心、人口 100；扣除建城成本后的资源、驻军部队与军官全部转入新城。
     */
    @Transactional
    public Map<String, Object> foundCity(long playerId, long tileId, String name, String troopAbbr) {
        OwnedWildland owned = requireOwned(playerId, tileId);
        if (owned.tile.terrain != 1) {
            throw new BizException(ErrorCode.PARAM_INVALID, "只有平原可以建城，其他地形只能采集");
        }
        int slots = ((Number) rankService.view(playerId).get("citySlots")).intValue();
        int cityCount = cityMapper.countByPlayer(playerId);
        if (cityCount >= slots) {
            throw new BizException(ErrorCode.STATE_CONFLICT,
                    "城市名额已满（" + cityCount + "/" + slots + "），请先晋升官职解锁名额");
        }

        List<ExpeditionMapper.Expedition> garrisons = expeditionMapper.findArrivedAt(owned.city.id, tileId);
        ExpeditionMapper.Expedition target = null;
        Map<String, Long> carried = null;
        for (ExpeditionMapper.Expedition g : garrisons) {
            if (hasCollect(g)) continue;
            Map<String, Long> r = resources(g.carrying);
            if (r.getOrDefault("food", 0L) >= 5_000
                    && r.getOrDefault("stone", 0L) >= 5_000
                    && r.getOrDefault("oil", 0L) >= 5_000
                    && r.getOrDefault("rare", 0L) >= 5_000
                    && r.getOrDefault("gold", 0L) >= 5_000) {
                target = g;
                carried = r;
                break;
            }
        }
        if (target == null) {
            throw new BizException(ErrorCode.RESOURCE_SHORTAGE,
                    "建城需要驻军携带粮食、矿产、石油、稀土、黄金各 5,000；请先派遣卡车并携带资源");
        }

        Map<String, Long> left = new LinkedHashMap<>();
        for (String k : List.of("food", "stone", "oil", "rare", "gold")) {
            left.put(k, Math.max(0L, carried.getOrDefault(k, 0L) - 5_000));
        }
        ObjectNode carrying = parseObject(target.carrying);
        ObjectNode loot = carrying.has("loot") && carrying.get("loot").isObject()
                ? (ObjectNode) carrying.get("loot")
                : carrying.putObject("loot");
        for (String k : left.keySet()) loot.put(k, left.get(k));
        expeditionMapper.updateCarrying(target.id, carrying.toString());

        String cityName = name == null || name.isBlank()
                ? "新城" + owned.tile.x + "." + owned.tile.y
                : name.trim();
        String abbr = troopAbbr == null || troopAbbr.isBlank() ? "新" : troopAbbr.trim();
        cityMapper.insertFounded(playerId, cityName, abbr, tileId,
                left.get("food"), left.get("stone"), left.get("oil"), left.get("rare"),
                left.get("gold"), OffsetDateTime.now());
        CityMapper.City created = cityMapper.findByTileId(tileId);
        if (created == null) {
            throw new BizException(ErrorCode.SYSTEM_ERROR, "新城创建失败");
        }

        // 驻军部队与军官随建城转入新城。
        for (Map.Entry<Integer, Long> entry : survivors(target).entrySet()) {
            if (entry.getValue() > 0) productionMapper.addUnits(created.id, entry.getKey(), entry.getValue());
        }
        long officerId = attackerOfficerId(target);
        if (officerId > 0) officerMapper.transferToCity(officerId, created.id);
        expeditionMapper.finish(target.id);
        tileMapper.updateStatus(tileId, 2, null, OffsetDateTime.now());

        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("cityId", created.id);
        ret.put("name", created.name);
        ret.put("tileId", tileId);
        ret.put("food", left.get("food"));
        ret.put("stone", left.get("stone"));
        ret.put("oil", left.get("oil"));
        ret.put("rare", left.get("rare"));
        ret.put("gold", left.get("gold"));
        ret.put("population", 100);
        ret.put("troops", survivors(target));
        return ret;
    }

    private Map<Integer, Long> survivors(ExpeditionMapper.Expedition e) {
        Map<Integer, Long> out = new LinkedHashMap<>();
        ObjectNode carrying = parseObject(e.carrying);
        JsonNode survived = carrying.path("survived");
        if (survived.isObject()) {
            var it = survived.fields();
            while (it.hasNext()) {
                var en = it.next();
                try {
                    long n = en.getValue().asLong(0);
                    if (n > 0) out.merge(Integer.parseInt(en.getKey()), n, Long::sum);
                } catch (NumberFormatException ignored) {
                }
            }
        }
        if (!out.isEmpty()) return out;
        JsonNode units = parseObject(e.composition).path("attacker").path("units");
        if (units.isArray()) {
            for (JsonNode u : units) {
                int type = u.path("troopType").asInt(0);
                long count = u.path("count").asLong(0);
                if (type > 0 && count > 0) out.merge(type, count, Long::sum);
            }
        }
        return out;
    }

    private long attackerOfficerId(ExpeditionMapper.Expedition e) {
        return parseObject(e.composition).path("attackerOfficerId").asLong(0);
    }

    private OwnedWildland requireOwned(long playerId, long tileId) {
        TileMapper.Tile tile = tileMapper.findById(tileId);
        if (tile == null || tile.status != 3 || tile.ownerCityId == null) {
            throw new BizException(ErrorCode.TILE_OCCUPIED, "该地块不是你的已占领野地");
        }
        CityMapper.City city = cityMapper.findById(tile.ownerCityId);
        if (city == null || city.playerId != playerId) {
            throw new BizException(ErrorCode.FORBIDDEN);
        }
        return new OwnedWildland(tile, city);
    }

    private record OwnedWildland(TileMapper.Tile tile, CityMapper.City city) {
    }
}
