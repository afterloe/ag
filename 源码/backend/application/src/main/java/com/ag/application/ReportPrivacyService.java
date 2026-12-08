package com.ag.application;

import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.TileMapper;
import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.springframework.stereotype.Service;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * 战报隐私：PVP 战报只向查看者暴露自己一侧的科技、军官与部队属性；
 * 对手的面板保留存在/数量/战损等公开信息，但移除科技、兵种属性与加成明细。
 */
@Service
public class ReportPrivacyService {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final TileMapper tileMapper;
    private final CityMapper cityMapper;

    public ReportPrivacyService(TileMapper tileMapper, CityMapper cityMapper) {
        this.tileMapper = tileMapper;
        this.cityMapper = cityMapper;
    }

    /**
     * 补齐目标城市元数据，并按 reportType/viewerSide 脱敏。
     * 旧战报没有 target 字段，也在这里用 tileId 回查。
     */
    public Map<String, Object> decorate(Map<String, Object> source, int reportType) {
        if (source == null) return null;
        Map<String, Object> payload = mutable(source);
        enrichTarget(payload, reportType);
        if (!Boolean.TRUE.equals(payload.get("pvp"))) return payload;

        String viewerSide = "DEFENDER".equals(payload.get("viewerSide")) ? "DEFENDER" : "ATTACKER";
        payload.put("viewerSide", viewerSide);
        payload.put("privacyHidden", true);
        redactPanels(payload.get("panels"), viewerSide);
        redactUnits(payload.get("units"), viewerSide);
        return payload;
    }

    /** 实时观战状态与战报 payload 使用同一套脱敏规则。 */
    public Map<String, Object> decorateLive(Map<String, Object> source, Map<String, Object> payload) {
        if (source == null || payload == null || !Boolean.TRUE.equals(payload.get("pvp"))) return source;
        Map<String, Object> live = mutable(source);
        String viewerSide = "DEFENDER".equals(payload.get("viewerSide")) ? "DEFENDER" : "ATTACKER";
        Object stateObj = live.get("state");
        if (stateObj instanceof Map<?, ?> stateRaw) {
            @SuppressWarnings("unchecked")
            Map<String, Object> state = (Map<String, Object>) stateRaw;
            redactPanels(state.get("panels"), viewerSide);
            redactUnits(state.get("units"), viewerSide);
        }
        live.put("privacyHidden", true);
        live.put("pvp", true);
        live.put("viewerSide", viewerSide);
        return live;
    }

    private void enrichTarget(Map<String, Object> payload, int reportType) {
        Object tileIdObj = payload.get("tileId");
        if (!(tileIdObj instanceof Number n)) return;
        TileMapper.Tile tile = tileMapper.findById(n.longValue());
        if (tile == null) return;

        CityMapper.City targetCity = cityMapper.findByTileId(tile.id);
        CityMapper.City ownerCity = targetCity;
        if (ownerCity == null && tile.ownerCityId != null) {
            ownerCity = cityMapper.findById(tile.ownerCityId);
        }

        String targetKind = targetCity != null ? "city"
                : tile.status == 4 ? "kou"
                : tile.ownerCityId != null ? "ownedWildland"
                : "wildland";
        String targetKindLabel = switch (targetKind) {
            case "city" -> "玩家城市";
            case "kou" -> "寇据点";
            case "ownedWildland" -> "有主野地";
            default -> "无主野地";
        };

        Map<String, Object> target = new LinkedHashMap<>();
        target.put("tileId", tile.id);
        target.put("tileX", tile.x);
        target.put("tileY", tile.y);
        target.put("terrain", tile.terrain);
        target.put("terrainName", WildlandBonus.terrainName(tile.terrain));
        target.put("targetKind", targetKind);
        target.put("targetKindLabel", targetKindLabel);
        if (ownerCity != null) {
            target.put("cityId", ownerCity.id);
            target.put("cityName", ownerCity.name);
            target.put("cityCode", "#" + ownerCity.id);
            target.put("playerId", ownerCity.playerId);
            target.put("townhallLevel", ownerCity.townhallLevel);
            String playerName = null;
            for (CityMapper.MapCity mc : cityMapper.findMapCities()) {
                if (mc.cityId == ownerCity.id) {
                    playerName = mc.playerName;
                    break;
                }
            }
            target.put("playerName", playerName);
        }
        payload.put("target", target);
        boolean pvp = targetCity != null && tile.status == 2 && reportType != 1;
        payload.put("pvp", pvp);
        payload.put("pvpLabel", pvp ? "PVP" : null);
    }

    @SuppressWarnings("unchecked")
    private void redactPanels(Object panelsObj, String viewerSide) {
        if (!(panelsObj instanceof List<?> panels)) return;
        for (Object raw : panels) {
            if (!(raw instanceof Map<?, ?> rawMap)) continue;
            Map<String, Object> panel = (Map<String, Object>) rawMap;
            String side = String.valueOf(panel.get("side"));
            boolean opponent = isOpponent(side, viewerSide);
            if (!opponent) continue;

            panel.put("hidden", true);
            panel.put("hiddenLabel", "PVP 对手信息已隐藏");
            panel.remove("techs");
            panel.remove("officerStats");
            panel.remove("officerSkills");
            panel.remove("formationBonus");
            panel.remove("formationCounter");

            Object unitsObj = panel.get("units");
            if (unitsObj instanceof List<?> units) {
                for (Object u : units) {
                    if (!(u instanceof Map<?, ?> rawUnit)) continue;
                    Map<String, Object> unit = (Map<String, Object>) rawUnit;
                    unit.put("hidden", true);
                    for (String key : List.of("atk", "armor", "hp", "speed", "range",
                            "atkParts", "armorParts", "hpParts", "speedParts", "rangeParts",
                            "atkFormula", "breakdown")) {
                        unit.remove(key);
                    }
                }
            }
            Object defenseObj = panel.get("defense");
            if (defenseObj instanceof List<?> defenses) {
                for (Object d : defenses) {
                    if (!(d instanceof Map<?, ?> rawDefense)) continue;
                    Map<String, Object> defense = (Map<String, Object>) rawDefense;
                    for (String key : List.of("atk", "armor", "hp", "range")) {
                        defense.remove(key);
                    }
                }
            }
        }
    }

    @SuppressWarnings("unchecked")
    private void redactUnits(Object unitsObj, String viewerSide) {
        if (!(unitsObj instanceof List<?> units)) return;
        for (Object raw : units) {
            if (!(raw instanceof Map<?, ?> rawUnit)) continue;
            Map<String, Object> unit = (Map<String, Object>) rawUnit;
            String side = String.valueOf(unit.get("side"));
            if (!isOpponent(side, viewerSide)) continue;
            unit.put("hidden", true);
            for (String key : List.of("atk", "armor", "hp", "speed", "range", "atkParts",
                    "armorParts", "hpParts", "speedParts", "rangeParts", "atkFormula", "breakdown")) {
                unit.remove(key);
            }
        }
    }

    private Map<String, Object> mutable(Map<String, Object> source) {
        return MAPPER.convertValue(source, new TypeReference<LinkedHashMap<String, Object>>() {});
    }

    private boolean isOpponent(String side, String viewerSide) {
        if (side.startsWith("防守方")) return "ATTACKER".equals(viewerSide);
        if (side.startsWith("进攻方")) return "DEFENDER".equals(viewerSide);
        return false;
    }
}
