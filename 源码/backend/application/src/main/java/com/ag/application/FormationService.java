package com.ag.application;

import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.FormationMapper;
import com.ag.infra.mapper.ItemMapper;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.util.*;
import java.util.concurrent.ThreadLocalRandom;

/**
 * 阵法系统（09-战斗系统）：
 * - 残卷：随机 1~8 阵法；随机到已掌握阵法时不升级、不消耗，仅提示本次不变；未掌握时最多掌握 4 个，满 4 随机忘掉一个。
 * - 秘典：消耗 1 残卷 + 1 秘典，可指定学习一个未掌握阵法（满 4 时需指定遗忘一个），或指定已掌握阵法 +1 级。
 * - 阵法等级是账号级，与城市/部队无关。
 */
@Service
public class FormationService {

    public static final int ITEM_SCROLL = 21;
    public static final int ITEM_BOOK = 22;
    private static final int MAX_SLOTS = 4;
    private static final int MAX_LEVEL = 5;

    private final FormationMapper formationMapper;
    private final ItemMapper itemMapper;

    public FormationService(FormationMapper formationMapper, ItemMapper itemMapper) {
        this.formationMapper = formationMapper;
        this.itemMapper = itemMapper;
    }

    public Map<String, Object> view(long playerId) {
        Map<Integer, Integer> levels = levels(playerId);
        List<Map<String, Object>> all = new ArrayList<>();
        for (GameConfigHolder.FormationDef f : GameConfigHolder.formations()) {
            if (f.id <= 0) continue;
            int lv = levels.getOrDefault(f.id, 0);
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("id", f.id);
            m.put("name", f.name);
            m.put("learned", lv > 0);
            m.put("level", lv);
            m.put("maxLevel", MAX_LEVEL);
            m.put("effect", effectText(f, Math.max(1, lv)));
            m.put("nextEffect", lv > 0 && lv < MAX_LEVEL ? effectText(f, lv + 1) : null);
            m.put("bigNames", names(f.bigCounter));
            m.put("smallNames", names(f.smallCounter));
            m.put("speedMod", f.speedMod);
            all.add(m);
        }
        List<Map<String, Object>> learned = new ArrayList<>();
        for (Map<String, Object> m : all) if (Boolean.TRUE.equals(m.get("learned"))) learned.add(m);

        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("learned", learned);
        ret.put("all", all);
        ret.put("slots", MAX_SLOTS);
        ret.put("used", learned.size());
        ret.put("maxLevel", MAX_LEVEL);
        ret.put("scroll", itemMapper.countOf(playerId, ITEM_SCROLL));
        ret.put("book", itemMapper.countOf(playerId, ITEM_BOOK));
        return ret;
    }

    @Transactional
    public Map<String, Object> learn(long playerId) {
        if (itemMapper.countOf(playerId, ITEM_SCROLL) <= 0) {
            throw new BizException(ErrorCode.RESOURCE_SHORTAGE, "没有阵法残卷");
        }
        List<FormationMapper.PlayerFormation> rows = formationMapper.findByPlayer(playerId);
        int picked = 1 + ThreadLocalRandom.current().nextInt(8);
        GameConfigHolder.FormationDef def = GameConfigHolder.formation(picked);
        if (def == null) throw new BizException(ErrorCode.PARAM_INVALID, "阵法配置不存在");

        FormationMapper.PlayerFormation existing = rows.stream()
                .filter(r -> r.formationId == picked).findFirst().orElse(null);
        Map<String, Object> learned = new LinkedHashMap<>();
        learned.put("id", def.id);
        learned.put("name", def.name);
        Map<String, Object> forgotten = null;

        if (existing != null) {
            learned.put("level", existing.level);
            return result("随机到已掌握的「" + def.name + "」，本次不变，残卷未消耗", learned, null);
        }

        if (rows.size() >= MAX_SLOTS) {
            FormationMapper.PlayerFormation drop = rows.get(ThreadLocalRandom.current().nextInt(rows.size()));
            GameConfigHolder.FormationDef dropDef = GameConfigHolder.formation(drop.formationId);
            formationMapper.remove(playerId, drop.formationId);
            forgotten = new LinkedHashMap<>();
            forgotten.put("id", drop.formationId);
            forgotten.put("name", dropDef == null ? ("阵法" + drop.formationId) : dropDef.name);
        }
        formationMapper.grant(playerId, picked, 1);
        learned.put("level", 1);
        itemMapper.consume(playerId, ITEM_SCROLL);
        String msg = "习得「" + def.name + "」1 级";
        if (forgotten != null) msg += "；阵法已满 4 个，随机忘掉「" + forgotten.get("name") + "」";
        return result(msg, learned, forgotten);
    }

    @Transactional
    public Map<String, Object> learnSpecific(long playerId, int formationId, int replaceId) {
        GameConfigHolder.FormationDef def = GameConfigHolder.formation(formationId);
        if (def == null || formationId <= 0) {
            throw new BizException(ErrorCode.PARAM_INVALID, "阵法配置不存在");
        }
        List<FormationMapper.PlayerFormation> rows = formationMapper.findByPlayer(playerId);
        if (rows.stream().anyMatch(r -> r.formationId == formationId)) {
            throw new BizException(ErrorCode.PARAM_INVALID, "已掌握该阵法，升级请使用阵法秘典");
        }
        if (itemMapper.countOf(playerId, ITEM_SCROLL) <= 0) {
            throw new BizException(ErrorCode.RESOURCE_SHORTAGE, "没有阵法残卷");
        }
        if (itemMapper.countOf(playerId, ITEM_BOOK) <= 0) {
            throw new BizException(ErrorCode.RESOURCE_SHORTAGE, "没有阵法秘典");
        }

        Map<String, Object> forgotten = null;
        if (rows.size() >= MAX_SLOTS) {
            if (replaceId <= 0) {
                throw new BizException(ErrorCode.PARAM_INVALID, "阵法已满 4 个，请选择要遗忘的阵法");
            }
            FormationMapper.PlayerFormation drop = rows.stream()
                    .filter(r -> r.formationId == replaceId).findFirst().orElse(null);
            if (drop == null) {
                throw new BizException(ErrorCode.PARAM_INVALID, "要遗忘的阵法尚未掌握");
            }
            GameConfigHolder.FormationDef dropDef = GameConfigHolder.formation(drop.formationId);
            formationMapper.remove(playerId, drop.formationId);
            forgotten = new LinkedHashMap<>();
            forgotten.put("id", drop.formationId);
            forgotten.put("name", dropDef == null ? ("阵法" + drop.formationId) : dropDef.name);
        }

        if (itemMapper.consume(playerId, ITEM_SCROLL) == 0 || itemMapper.consume(playerId, ITEM_BOOK) == 0) {
            throw new BizException(ErrorCode.RESOURCE_SHORTAGE, "阵法材料不足");
        }
        formationMapper.grant(playerId, formationId, 1);
        Map<String, Object> learned = new LinkedHashMap<>();
        learned.put("id", def.id);
        learned.put("name", def.name);
        learned.put("level", 1);
        String msg = "指定习得「" + def.name + "」1 级";
        if (forgotten != null) msg += "；已遗忘「" + forgotten.get("name") + "」";
        return result(msg, learned, forgotten);
    }

    @Transactional
    public Map<String, Object> upgrade(long playerId, int formationId) {
        FormationMapper.PlayerFormation row = formationMapper.findByPlayer(playerId).stream()
                .filter(r -> r.formationId == formationId).findFirst().orElse(null);
        if (row == null) throw new BizException(ErrorCode.PARAM_INVALID, "尚未掌握该阵法");
        if (row.level >= MAX_LEVEL) throw new BizException(ErrorCode.PARAM_INVALID, "阵法已达 5 级");
        if (itemMapper.countOf(playerId, ITEM_SCROLL) <= 0) {
            throw new BizException(ErrorCode.RESOURCE_SHORTAGE, "阵法秘典需要 1 个阵法残卷作材料");
        }
        if (itemMapper.countOf(playerId, ITEM_BOOK) <= 0) {
            throw new BizException(ErrorCode.RESOURCE_SHORTAGE, "没有阵法秘典");
        }
        if (itemMapper.consume(playerId, ITEM_SCROLL) == 0 || itemMapper.consume(playerId, ITEM_BOOK) == 0) {
            throw new BizException(ErrorCode.RESOURCE_SHORTAGE, "阵法材料不足");
        }
        formationMapper.grant(playerId, formationId, row.level + 1);
        GameConfigHolder.FormationDef def = GameConfigHolder.formation(formationId);
        Map<String, Object> learned = new LinkedHashMap<>();
        learned.put("id", formationId);
        learned.put("name", def == null ? ("阵法" + formationId) : def.name);
        learned.put("level", row.level + 1);
        return result("「" + learned.get("name") + "」升至 " + (row.level + 1) + " 级", learned, null);
    }

    private Map<String, Object> result(String message, Map<String, Object> learned, Map<String, Object> forgotten) {
        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("message", message);
        ret.put("learned", learned);
        ret.put("forgotten", forgotten);
        return ret;
    }

    private Map<Integer, Integer> levels(long playerId) {
        Map<Integer, Integer> m = new HashMap<>();
        for (FormationMapper.PlayerFormation r : formationMapper.findByPlayer(playerId)) m.put(r.formationId, r.level);
        return m;
    }

    private List<String> names(List<Integer> ids) {
        List<String> out = new ArrayList<>();
        if (ids == null) return out;
        for (Integer id : ids) {
            GameConfigHolder.FormationDef f = GameConfigHolder.formation(id);
            if (f != null) out.add(f.name);
        }
        return out;
    }

    private String effectText(GameConfigHolder.FormationDef f, int level) {
        List<String> parts = new ArrayList<>();
        if (f.levels != null && level >= 1 && level <= f.levels.size()) {
            for (Map.Entry<String, Object> e : f.levels.get(level - 1).entrySet()) {
                String k = switch (e.getKey()) {
                    case "atk" -> "攻击";
                    case "def" -> "防御";
                    case "speed" -> "速度";
                    case "hp" -> "血量";
                    case "range" -> "射程";
                    case "initiative" -> "出手";
                    case "dodge" -> "闪避";
                    case "crit" -> "暴击";
                    default -> e.getKey();
                };
                if (e.getValue() instanceof Number n) {
                    if ("range".equals(e.getKey())) parts.add(k + " +" + n.intValue());
                    else parts.add(k + " +" + Math.round(n.doubleValue() * 100) + "%");
                }
            }
        }
        if (f.speedMod != null) parts.add("速度 " + Math.round(f.speedMod * 100) + "%");
        return String.join(" · ", parts);
    }
}
