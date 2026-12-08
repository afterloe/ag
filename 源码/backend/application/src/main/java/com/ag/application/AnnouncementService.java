package com.ag.application;

import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.AnnouncementMapper;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.ItemMapper;
import com.ag.infra.mapper.JewelMapper;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.time.DayOfWeek;
import java.time.LocalDate;
import java.time.OffsetDateTime;
import java.time.ZoneId;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * 公告 / 系统邮件（V35）：
 * 全服公告由 announcement 定义，player_announcement 记录每个玩家的附件与领取状态。
 * 奖励统一走 JSON 附件，支持资源、道具、珠宝；领取时一次性写入当前主城/背包。
 */
@Service
public class AnnouncementService {

    private static final ObjectMapper MAPPER = new ObjectMapper();
    private static final ZoneId ZONE = ZoneId.of("Asia/Shanghai");
    private static final Map<String, String> RESOURCE_NAMES = Map.of(
            "food", "粮食", "stone", "矿产", "oil", "石油", "rare", "稀土", "gold", "黄金");
    private static final Map<String, Integer> RESOURCE_ICONS = Map.of(
            "food", 1, "stone", 2, "oil", 3, "rare", 4, "gold", 5);

    private final AnnouncementMapper announcementMapper;
    private final CityMapper cityMapper;
    private final ItemMapper itemMapper;
    private final JewelMapper jewelMapper;

    public AnnouncementService(AnnouncementMapper announcementMapper, CityMapper cityMapper,
                               ItemMapper itemMapper, JewelMapper jewelMapper) {
        this.announcementMapper = announcementMapper;
        this.cityMapper = cityMapper;
        this.itemMapper = itemMapper;
        this.jewelMapper = jewelMapper;
    }

    /** 公告列表；首次访问时补齐当前有效的全服公告。 */
    public Map<String, Object> list(long playerId) {
        announcementMapper.ensureForPlayer(playerId);
        List<Map<String, Object>> items = new ArrayList<>();
        OffsetDateTime now = OffsetDateTime.now();
        for (AnnouncementMapper.PlayerAnnouncementRow row : announcementMapper.findByPlayer(playerId)) {
            items.add(view(row, now));
        }
        Map<String, Object> data = new LinkedHashMap<>();
        data.put("items", items);
        data.put("unread", announcementMapper.unreadCount(playerId));
        return data;
    }

    public int unread(long playerId) {
        announcementMapper.ensureForPlayer(playerId);
        return announcementMapper.unreadCount(playerId);
    }

    /** 打开公告即已读；未读角标随后刷新。 */
    @Transactional
    public void markRead(long playerId, long id) {
        announcementMapper.ensureForPlayer(playerId);
        announcementMapper.markRead(playerId, id);
    }

    /** 领取公告附件：资源进当前主城，道具/珠宝进背包。 */
    @Transactional
    public Map<String, Object> claim(long playerId, long id) {
        AnnouncementMapper.PlayerAnnouncementRow row = announcementMapper.lockOne(playerId, id);
        if (row == null) throw new BizException(ErrorCode.PARAM_INVALID, "公告不存在");
        if (row.claimedAt != null) throw new BizException(ErrorCode.STATE_CONFLICT, "该公告奖励已领取");
        if (!row.expireAt.isAfter(OffsetDateTime.now())) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "该公告奖励已过期");
        }

        List<Map<String, Object>> rewards = attachmentViews(row.attachments);
        if (rewards.isEmpty()) throw new BizException(ErrorCode.PARAM_INVALID, "该公告没有可领取奖励");

        CityMapper.City city = cityMapper.findRewardCity(playerId);
        if (city == null) throw new BizException(ErrorCode.STATE_CONFLICT, "请先建立城市后再领取");
        city = cityMapper.lockById(city.id);

        long food = city.food;
        long stone = city.stone;
        long oil = city.oil;
        long rare = city.rare;
        long gold = city.gold;
        for (JsonNode node : parseAttachments(row.attachments)) {
            String type = node.path("type").asText("");
            long count = node.path("amount").asLong(node.path("count").asLong(0));
            if (count <= 0) continue;
            if ("resource".equals(type)) {
                String key = node.path("key").asText("");
                switch (key) {
                    case "food" -> food += count;
                    case "stone" -> stone += count;
                    case "oil" -> oil += count;
                    case "rare" -> rare += count;
                    case "gold" -> gold += count;
                    default -> throw new BizException(ErrorCode.PARAM_INVALID, "未知资源类型: " + key);
                }
            } else if ("item".equals(type)) {
                itemMapper.grant(playerId, node.path("itemType").asInt(), (int) Math.min(Integer.MAX_VALUE, count));
            } else if ("jewel".equals(type)) {
                jewelMapper.grant(playerId, node.path("jewelType").asInt(), (int) Math.min(Integer.MAX_VALUE, count));
            } else {
                throw new BizException(ErrorCode.PARAM_INVALID, "未知附件类型: " + type);
            }
        }
        cityMapper.updateResources(city.id, food, stone, oil, rare, gold);
        if (announcementMapper.markClaimed(playerId, id) == 0) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "该公告奖励已领取");
        }
        announcementMapper.markRead(playerId, id);

        Map<String, Object> data = new LinkedHashMap<>();
        data.put("id", id);
        data.put("cityId", city.id);
        data.put("rewards", rewards);
        data.put("food", food);
        data.put("stone", stone);
        data.put("oil", oil);
        data.put("rare", rare);
        data.put("gold", gold);
        data.put("claimedAt", System.currentTimeMillis());
        return data;
    }

    /** 公告未写有效期时的默认值：发布日起 5 个工作日，末日 23:59:59。 */
    public static OffsetDateTime defaultExpireAt(OffsetDateTime publishAt) {
        LocalDate day = publishAt.atZoneSameInstant(ZONE).toLocalDate();
        int added = 0;
        while (added < 5) {
            day = day.plusDays(1);
            DayOfWeek dow = day.getDayOfWeek();
            if (dow != DayOfWeek.SATURDAY && dow != DayOfWeek.SUNDAY) added++;
        }
        return day.atTime(23, 59, 59).atZone(ZONE).toOffsetDateTime();
    }

    private Map<String, Object> view(AnnouncementMapper.PlayerAnnouncementRow row, OffsetDateTime now) {
        List<Map<String, Object>> attachments = attachmentViews(row.attachments);
        boolean expired = !row.expireAt.isAfter(now);
        boolean claimed = row.claimedAt != null;
        boolean claimable = !claimed && !expired && !attachments.isEmpty();

        Map<String, Object> item = new LinkedHashMap<>();
        item.put("id", row.id);
        item.put("announcementId", row.announcementId);
        item.put("title", row.title);
        item.put("body", row.body);
        item.put("attachments", attachments);
        item.put("publishAt", row.publishAt.toInstant().toEpochMilli());
        item.put("expireAt", row.expireAt.toInstant().toEpochMilli());
        item.put("read", row.readAt != null);
        item.put("claimed", claimed);
        item.put("expired", expired);
        item.put("claimable", claimable);
        item.put("claimedAt", claimed ? row.claimedAt.toInstant().toEpochMilli() : null);
        return item;
    }

    private List<Map<String, Object>> attachmentViews(String json) {
        List<Map<String, Object>> list = new ArrayList<>();
        for (JsonNode node : parseAttachments(json)) {
            String type = node.path("type").asText("");
            long count = node.path("amount").asLong(node.path("count").asLong(0));
            if (count <= 0) continue;
            Map<String, Object> view = new LinkedHashMap<>();
            view.put("type", type);
            view.put("count", count);
            if ("resource".equals(type)) {
                String key = node.path("key").asText("");
                view.put("key", key);
                view.put("name", RESOURCE_NAMES.getOrDefault(key, key));
                view.put("iconKind", "resources");
                view.put("iconId", RESOURCE_ICONS.getOrDefault(key, 1));
            } else if ("item".equals(type)) {
                int itemType = node.path("itemType").asInt();
                GameConfigHolder.ItemDef def = GameConfigHolder.item(itemType);
                view.put("itemType", itemType);
                view.put("name", def == null ? "道具 " + itemType : def.name);
                view.put("iconKind", "items");
                view.put("iconId", itemType);
            } else if ("jewel".equals(type)) {
                int jewelType = node.path("jewelType").asInt();
                GameConfigHolder.JewelDef def = GameConfigHolder.jewel(jewelType);
                view.put("jewelType", jewelType);
                view.put("name", def == null ? "珠宝 " + jewelType : def.name);
                view.put("iconKind", "jewels");
                view.put("iconId", jewelType);
            } else {
                continue;
            }
            list.add(view);
        }
        return list;
    }

    private JsonNode parseAttachments(String json) {
        try {
            JsonNode node = MAPPER.readTree(json == null || json.isBlank() ? "[]" : json);
            return node.isArray() ? node : MAPPER.createArrayNode();
        } catch (Exception e) {
            return MAPPER.createArrayNode();
        }
    }
}
