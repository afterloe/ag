package com.ag.application;

import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.ItemMapper;
import com.ag.infra.mapper.SignInMapper;
import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.time.LocalDate;
import java.time.ZoneId;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;
import java.util.concurrent.ThreadLocalRandom;

/**
 * 每日签到与注册礼包（config/signin.json）。
 * 计数口径：累计天数、断签不清零、UTC+8 自然日、28 天一轮、里程碑每轮各领一次。
 */
@Service
public class SignInService {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final SignInMapper signInMapper;
    private final ItemMapper itemMapper;

    public SignInService(SignInMapper signInMapper, ItemMapper itemMapper) {
        this.signInMapper = signInMapper;
        this.itemMapper = itemMapper;
    }

    private record Grant(int itemType, int count, String label) {}

    private GameConfigHolder.SignInConfig cfg() {
        return GameConfigHolder.signInConfig();
    }

    private LocalDate today() {
        String zone = cfg().timezone == null || cfg().timezone.isBlank() ? "Asia/Shanghai" : cfg().timezone;
        return LocalDate.now(ZoneId.of(zone));
    }

    /** 今日签到状态 + 规则预览（不发放任何奖励）。 */
    public Map<String, Object> status(long playerId) {
        return view(signInMapper.findByPlayer(playerId), today());
    }

    @Transactional
    public Map<String, Object> signIn(long playerId) {
        LocalDate today = today();
        SignInMapper.SignIn row = signInMapper.findForUpdate(playerId);
        if (row == null) {
            signInMapper.init(playerId);
            row = signInMapper.findForUpdate(playerId);
        }
        if (today.equals(row.lastSignDate)) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "今日已签到，明天再来");
        }

        long cycle = row.cycle;
        int cycleDays = row.cycleDays + 1;
        Set<Integer> claimed = parseClaimed(row.claimedMilestones);
        if (cycleDays > cfg().cycleDays) {
            cycle += 1;
            cycleDays = 1;
            claimed.clear();
        }

        List<Grant> rewards = new ArrayList<>(resolve(cfg().dailyRewards));
        List<Grant> dailyGrants = List.copyOf(rewards);
        Map<Integer, List<Grant>> milestoneLogs = new LinkedHashMap<>();
        for (GameConfigHolder.MilestoneDef milestone : cfg().milestones) {
            if (cycleDays >= milestone.day && !claimed.contains(milestone.day)) {
                List<Grant> milestoneGrants = resolve(milestone.rewards);
                rewards.addAll(milestoneGrants);
                claimed.add(milestone.day);
                milestoneLogs.put(milestone.day, milestoneGrants);
            }
        }

        grantAll(playerId, rewards);
        signInMapper.log(playerId, today, cycleDays, "DAILY", null, json(dailyGrants));
        final int signedCycleDays = cycleDays;
        milestoneLogs.forEach((day, grants) ->
                signInMapper.log(playerId, today, signedCycleDays, "MILESTONE", day, json(grants)));

        row.cycle = cycle;
        row.cycleDays = cycleDays;
        row.totalDays = row.totalDays + 1;
        row.lastSignDate = today;
        row.claimedMilestones = joinClaimed(claimed);
        signInMapper.update(playerId, cycle, row.totalDays, cycleDays, today, row.claimedMilestones);

        Map<String, Object> result = view(row, today);
        result.put("signedToday", true);
        result.put("rewards", grantViews(rewards));
        return result;
    }

    /** 注册礼包：注册事务内调用，奖励固定无随机；发一次并记日志。 */
    @Transactional
    public void grantRegistration(long playerId) {
        List<Grant> rewards = resolve(cfg().registrationRewards);
        grantAll(playerId, rewards);
        signInMapper.log(playerId, today(), 0, "REGISTER", null, json(rewards));
    }

    private List<Grant> resolve(List<GameConfigHolder.RewardDef> defs) {
        if (defs == null) return List.of();
        List<Grant> out = new ArrayList<>();
        for (GameConfigHolder.RewardDef def : defs) {
            if (def.itemPool != null && !def.itemPool.isEmpty()) {
                Map<Integer, Integer> merged = new TreeMap<>();
                for (int i = 0; i < def.picks; i++) {
                    int type = def.itemPool.get(ThreadLocalRandom.current().nextInt(def.itemPool.size()));
                    merged.merge(type, 1, Integer::sum);
                }
                merged.forEach((type, count) ->
                        out.add(new Grant(type, count, GameConfigHolder.item(type).name + " ×" + count)));
            } else if (def.max > def.min) {
                int count = ThreadLocalRandom.current().nextInt(def.min, def.max + 1);
                out.add(new Grant(def.itemType, count, def.label));
            } else {
                out.add(new Grant(def.itemType, Math.max(1, def.count), def.label));
            }
        }
        return out;
    }

    private void grantAll(long playerId, List<Grant> rewards) {
        for (Grant reward : rewards) {
            itemMapper.grant(playerId, reward.itemType, reward.count);
        }
    }

    private Map<String, Object> view(SignInMapper.SignIn row, LocalDate today) {
        int cycleDays = row == null ? 0 : row.cycleDays;
        Set<Integer> claimed = parseClaimed(row == null ? null : row.claimedMilestones);
        Map<String, Object> data = new LinkedHashMap<>();
        data.put("today", today.toString());
        data.put("signedToday", row != null && today.equals(row.lastSignDate));
        data.put("cycle", row == null ? 1 : row.cycle);
        data.put("cycleDays", cycleDays);
        data.put("cycleDaysMax", cfg().cycleDays);
        data.put("totalDays", row == null ? 0 : row.totalDays);
        data.put("lastSignDate", row == null || row.lastSignDate == null ? null : row.lastSignDate.toString());
        data.put("daily", preview(cfg().dailyRewards));
        data.put("registration", preview(cfg().registrationRewards));
        data.put("milestones", milestoneViews(cycleDays, claimed));
        return data;
    }

    private List<Map<String, Object>> milestoneViews(int cycleDays, Set<Integer> claimed) {
        List<Map<String, Object>> list = new ArrayList<>();
        for (GameConfigHolder.MilestoneDef milestone : cfg().milestones) {
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("day", milestone.day);
            item.put("claimed", claimed.contains(milestone.day));
            item.put("unlocked", cycleDays >= milestone.day);
            item.put("rewards", preview(milestone.rewards));
            list.add(item);
        }
        return list;
    }

    private List<Map<String, Object>> preview(List<GameConfigHolder.RewardDef> defs) {
        List<Map<String, Object>> list = new ArrayList<>();
        if (defs == null) return list;
        for (GameConfigHolder.RewardDef def : defs) {
            Map<String, Object> item = new LinkedHashMap<>();
            boolean randomized = def.max > def.min || (def.itemPool != null && !def.itemPool.isEmpty());
            item.put("itemType", def.itemType);
            item.put("label", def.label);
            item.put("randomized", randomized);
            list.add(item);
        }
        return list;
    }

    private List<Map<String, Object>> grantViews(List<Grant> rewards) {
        List<Map<String, Object>> list = new ArrayList<>();
        for (Grant reward : rewards) {
            GameConfigHolder.ItemDef def = GameConfigHolder.item(reward.itemType);
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("itemType", reward.itemType);
            item.put("count", reward.count);
            item.put("label", reward.label);
            item.put("name", def.name);
            item.put("icon", def.icon);
            list.add(item);
        }
        return list;
    }

    private static Set<Integer> parseClaimed(String raw) {
        Set<Integer> result = new TreeSet<>();
        if (raw == null || raw.isBlank()) return result;
        for (String part : raw.split(",")) {
            try {
                if (!part.isBlank()) result.add(Integer.parseInt(part.trim()));
            } catch (NumberFormatException ignored) {
                // 容忍历史脏数据
            }
        }
        return result;
    }

    private static String joinClaimed(Set<Integer> claimed) {
        return String.join(",", claimed.stream().map(String::valueOf).toList());
    }

    private String json(List<Grant> rewards) {
        List<Map<String, Object>> list = new ArrayList<>();
        for (Grant reward : rewards) {
            list.add(Map.of("itemType", reward.itemType, "count", reward.count, "label", reward.label));
        }
        try {
            return MAPPER.writeValueAsString(list);
        } catch (JsonProcessingException e) {
            throw new IllegalStateException("签到奖励日志序列化失败", e);
        }
    }
}
