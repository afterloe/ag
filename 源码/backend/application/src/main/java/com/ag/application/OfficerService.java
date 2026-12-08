package com.ag.application;

import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import com.ag.infra.mapper.BuildingMapper;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.ExpeditionMapper;
import com.ag.infra.mapper.ItemMapper;
import com.ag.infra.mapper.OfficerMapper;
import com.ag.infra.mapper.TileMapper;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ArrayNode;
import com.fasterxml.jackson.databind.node.ObjectNode;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.time.LocalDate;
import java.time.OffsetDateTime;
import java.time.ZoneId;
import java.time.ZonedDateTime;
import java.util.*;

/**
 * 军官系统（07-军官系统）：
 * - 军校推荐位：等级 N → N 个推荐位；刷新补满 N 名；招募后空缺不自动补齐（7.1/7.9）
 * - 刷新：每日 03:00（北京时间）自动刷新推荐位且不占次数；每日免费 5 次（按城市独立），
 *   用完 50×军校等级黄金；军校等级越高高星概率越高（7.2/7.3）
 * - 生成：星级(7.3 表)→类型(7.4)→上限(7.5 区间)→当前值(上限 60~80%)→技能(5.3 星级表)，名池 13.12
 * - 招募：只耗黄金 100/200/400/800/1500；进参谋部（容量=参谋部等级，7.8）
 * - 市长：后勤 → 资源生产系数 1+后勤×0.5%（7.6）
 */
@Service
public class OfficerService {

    public static final int TYPE_ACADEMY = 17;   // 军校
    public static final int TYPE_STAFF = 18;     // 参谋部
    private static final ZoneId ACADEMY_ZONE = ZoneId.of("Asia/Shanghai");
    private static final int ACADEMY_DAILY_FREE = 5;
    private static final int ACADEMY_REFRESH_HOUR = 3;

    /** 星级概率表（7.3），下标 = 军校等级-1 → {1星,2星,3星,4星,5星}（百分比） */
    private static final int[][] STAR_PCT = {
            {60, 30, 10, 0, 0}, {50, 33, 15, 2, 0}, {40, 35, 20, 5, 0}, {33, 32, 23, 10, 2},
            {25, 30, 25, 15, 5}, {20, 28, 27, 18, 7}, {15, 25, 30, 20, 10}, {13, 23, 30, 22, 12},
            {12, 22, 30, 23, 13}, {10, 20, 30, 25, 15}
    };
    /** 主/副属性上限区间（7.5），下标 = 星级-1 → {min, max} */
    private static final int[][] MAIN_RANGE = {{30, 40}, {45, 55}, {60, 70}, {75, 85}, {90, 100}};
    private static final int[][] SUB_RANGE = {{10, 20}, {15, 25}, {20, 30}, {25, 35}, {30, 40}};
    /** 招募成本（7.9），下标 = 星级-1 */
    private static final long[] RECRUIT_COST = {135, 270, 540, 1080, 2025};
    /** 生成技能概率（5.3）：1/2/3 星必得概率，4/5 星必得 1 + 追加判定 */
    private static final int[] SKILL_BASE_PCT = {5, 10, 20};
    /** 技能池 12 种（5.3，各 3 级） */
    public static final String[] SKILLS = {
            "势如破竹", "固若金汤", "要塞齐射", "军魂不灭",       // A 组
            "制空", "锋线突击", "舰阵",                           // B 组
            "一击致命", "连战", "闪转腾挪",                       // C 组
            "还击", "明察秋毫"                                    // 被动 / D 组
    };
    /** 名字池（13.12）：姓 10 + 名 16，姓 + 1~2 名（可重复取字） */
    private static final String[] SURNAMES = {
            "欧阳", "吴", "萧", "冯", "钱", "秦", "赵", "沈", "韩", "柳"
    };
    private static final String[] GIVEN = {
            "山", "朔", "镇", "岩", "霆", "枭", "鸿", "策", "岳", "川", "烈", "铭", "岚", "锋", "澜", "骁"
    };
    public static final String[] TYPE_NAMES = {"学识型", "后勤型", "军事型"};
    private static final Random RND = new Random();

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final CityMapper cityMapper;
    private final OfficerMapper officerMapper;
    private final BuildingMapper buildingMapper;
    private final ItemMapper itemMapper;
    private final ExpeditionMapper expeditionMapper;
    private final TileMapper tileMapper;

    public OfficerService(CityMapper cityMapper, OfficerMapper officerMapper,
                          BuildingMapper buildingMapper, ItemMapper itemMapper,
                          ExpeditionMapper expeditionMapper, TileMapper tileMapper) {
        this.cityMapper = cityMapper;
        this.officerMapper = officerMapper;
        this.buildingMapper = buildingMapper;
        this.itemMapper = itemMapper;
        this.expeditionMapper = expeditionMapper;
        this.tileMapper = tileMapper;
    }

    // ---------------------------------------------------------------- 军校（推荐位）

    /** 军校推荐列表 + 刷新费用信息（7.1/7.2/7.9：摘要 + 招募成本） */
    @Transactional
    public Map<String, Object> academyView(long playerId, long cityId) {
        CityMapper.City city = owned(playerId, cityId);
        int academyLevel = buildingMapper.maxLevelByType(cityId, TYPE_ACADEMY);
        if (academyLevel < 1) {
            throw new BizException(ErrorCode.PARAM_INVALID, "军校尚未建造");
        }
        int free = ensureDailyAcademy(city, academyLevel);
        List<OfficerMapper.Officer> recs = officerMapper.findByCityAndStatus(cityId, 1);
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("academyLevel", academyLevel);
        m.put("capacity", academyLevel);
        m.put("freeRefresh", free);
        m.put("refreshCost", 67L * academyLevel);
        m.put("autoRefreshAt", nextAcademyRefreshAt().toInstant().toEpochMilli());
        m.put("gold", city.gold);
        m.put("officers", recs.stream().map(o -> dto(o, true)).toList());
        return m;
    }

    /** 手动刷新：清空推荐位并按军校等级补满 N 名（7.1/7.2） */
    @Transactional
    public Map<String, Object> refresh(long playerId, long cityId) {
        CityMapper.City city = owned(playerId, cityId);
        int academyLevel = buildingMapper.maxLevelByType(cityId, TYPE_ACADEMY);
        if (academyLevel < 1) {
            throw new BizException(ErrorCode.PARAM_INVALID, "军校尚未建造");
        }
        int free = ensureDailyAcademy(city, academyLevel);
        long cost = 0;
        if (free > 0) {
            cityMapper.setAcademyRefresh(cityId, free - 1, academyDay());
        } else {
            cost = 67L * academyLevel;
            if (city.gold < cost) {
                throw new BizException(ErrorCode.RESOURCE_SHORTAGE,
                        "黄金不足（今日免费刷新已用完，需黄金 " + cost + "）");
            }
            cityMapper.settle(cityId, city.food, city.stone, city.oil, city.rare,
                    city.gold - cost, city.idlePop, java.time.OffsetDateTime.now());
        }
        regenerateRecommendations(cityId, academyLevel);
        Map<String, Object> m = academyView(playerId, cityId);
        m.put("costPaid", cost);
        return m;
    }

    /** 招募：扣黄金（按星级 7.9）→ 进参谋部；位置空缺不自动补齐（7.1） */
    @Transactional
    public void recruit(long playerId, long cityId, long officerId) {
        CityMapper.City city = owned(playerId, cityId);
        OfficerMapper.Officer o = officerMapper.findById(officerId);
        if (o == null || o.cityId != cityId || o.status != 1) {
            throw new BizException(ErrorCode.PARAM_INVALID, "推荐位中无此军官");
        }
        int staffLevel = buildingMapper.maxLevelByType(cityId, TYPE_STAFF);
        if (staffLevel < 1) {
            throw new BizException(ErrorCode.PARAM_INVALID, "参谋部尚未建造，无法存放军官");
        }
        if (officerMapper.countStaff(cityId) >= staffLevel) {
            throw new BizException(ErrorCode.SLOT_OCCUPIED,
                    "参谋部已满（容量 " + staffLevel + "），先解雇闲置军官腾位（7.8）");
        }
        long cost = RECRUIT_COST[o.star - 1];
        if (city.gold < cost) {
            throw new BizException(ErrorCode.RESOURCE_SHORTAGE, "黄金不足（招募需黄金 " + cost + "）");
        }
        cityMapper.settle(cityId, city.food, city.stone, city.oil, city.rare,
                city.gold - cost, city.idlePop, java.time.OffsetDateTime.now());
        if (officerMapper.recruit(officerId) == 0) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "该军官已被招募");
        }
    }

    // ---------------------------------------------------------------- 参谋部（在编）

    @Transactional
    public Map<String, Object> staffView(long playerId, long cityId) {
        CityMapper.City city = owned(playerId, cityId);
        settleMayorExp(cityId); // 市长在任经验惰性记账（07 §5.1，离线同样累计）
        int staffLevel = buildingMapper.maxLevelByType(cityId, TYPE_STAFF);
        List<OfficerMapper.Officer> staff = officerMapper.findByCityAndStatus(cityId, 2);
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("staffLevel", staffLevel);
        m.put("capacity", staffLevel);
        m.put("used", staff.size());
        m.put("mayorOfficerId", city.mayorOfficerId);
        Map<Long, Map<String, Object>> busy = busyInfo(cityId);
        List<Map<String, Object>> rows = new ArrayList<>();
        for (OfficerMapper.Officer o : staff) {
            Map<String, Object> row = dto(o, false);
            row.put("busy", busy.containsKey(o.id));
            row.put("busyInfo", busy.get(o.id));
            rows.add(row);
        }
        m.put("officers", rows);
        return m;
    }

    /** 军官跨城调动面板：本城在编军官 + 其他己方城市的参谋部空位。 */
    @Transactional
    public Map<String, Object> transferOptions(long playerId, long cityId) {
        CityMapper.City city = owned(playerId, cityId);
        int staffLevel = buildingMapper.maxLevelByType(cityId, TYPE_STAFF);
        Map<Long, Map<String, Object>> busy = busyInfo(cityId);
        List<Map<String, Object>> officers = new ArrayList<>();
        for (OfficerMapper.Officer o : officerMapper.findByCityAndStatus(cityId, 2)) {
            Map<String, Object> row = dto(o, false);
            row.put("busy", busy.containsKey(o.id));
            row.put("busyInfo", busy.get(o.id));
            officers.add(row);
        }
        List<Map<String, Object>> destinations = new ArrayList<>();
        for (CityMapper.City c : cityMapper.findByPlayerId(playerId)) {
            if (c.id == cityId) continue;
            int level = buildingMapper.maxLevelByType(c.id, TYPE_STAFF);
            int used = officerMapper.countStaff(c.id);
            Map<String, Object> d = new LinkedHashMap<>();
            d.put("id", c.id);
            d.put("name", c.name);
            d.put("tileId", c.tileId);
            d.put("staffLevel", level);
            d.put("capacity", level);
            d.put("used", used);
            d.put("free", Math.max(0, level - used));
            destinations.add(d);
        }
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("cityId", city.id);
        m.put("cityName", city.name);
        m.put("staffLevel", staffLevel);
        m.put("capacity", staffLevel);
        m.put("used", officerMapper.countStaff(cityId));
        m.put("officers", officers);
        m.put("destinations", destinations);
        return m;
    }

    /**
     * 军官跨城调动：目的城参谋部有空位即可，直接到岗，不消耗任何资源、不产生行军。
     * 市长调动时自动卸任原城市长；带队/采集中的军官需先结束任务。
     */
    @Transactional
    public Map<String, Object> transfer(long playerId, long officerId, long toCityId) {
        OfficerMapper.Officer o = mustOwn(playerId, officerId);
        if (o.status != 2) {
            throw new BizException(ErrorCode.PARAM_INVALID, "军官不在参谋部，无法调动");
        }
        if (o.cityId == toCityId) {
            throw new BizException(ErrorCode.PARAM_INVALID, "军官已经在该城市");
        }
        if (busyOfficerIds(o.cityId).contains(officerId)) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "军官正在带队或采集，结束任务后才能调动");
        }
        CityMapper.City from = cityMapper.lockById(o.cityId);
        CityMapper.City to = cityMapper.lockById(toCityId);
        if (to == null || to.playerId != playerId) {
            throw new BizException(ErrorCode.PARAM_INVALID, "目的地不是你的城市");
        }
        int capacity = buildingMapper.maxLevelByType(toCityId, TYPE_STAFF);
        if (capacity < 1) {
            throw new BizException(ErrorCode.PARAM_INVALID, "目的地参谋部尚未建造");
        }
        int used = officerMapper.countStaff(toCityId);
        if (used >= capacity) {
            throw new BizException(ErrorCode.SLOT_OCCUPIED,
                    "目的地参谋部已满（容量 " + capacity + "），先解雇闲置军官或升级参谋部");
        }
        boolean wasMayor = o.mayor;
        if (wasMayor) {
            cityMapper.setMayor(from.id, null);
        }
        if (officerMapper.transferToCity(officerId, toCityId) == 0) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "军官调动失败");
        }
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("officerId", officerId);
        m.put("officerName", o.nickname == null || o.nickname.isBlank() ? o.name : o.nickname);
        m.put("fromCityId", from.id);
        m.put("toCityId", to.id);
        m.put("toCityName", to.name);
        m.put("capacity", capacity);
        m.put("used", used + 1);
        m.put("free", Math.max(0, capacity - used - 1));
        m.put("mayorCleared", wasMayor);
        return m;
    }

    /** 市长任命：城市资源生产系数 = 1 + 市长后勤当前值 × 0.5%（7.6） */
    @Transactional
    public Map<String, Object> appointMayor(long playerId, long cityId, long officerId) {
        CityMapper.City city = owned(playerId, cityId);
        OfficerMapper.Officer o = officerMapper.findById(officerId);
        if (o == null || o.cityId != cityId || o.status != 2) {
            throw new BizException(ErrorCode.PARAM_INVALID, "军官不在本城参谋部，无法任命");
        }
        officerMapper.clearMayorOfCity(cityId);
        officerMapper.appointMayor(officerId);
        cityMapper.setMayor(cityId, officerId);
        return mayorInfo(cityId, officerMapper.findById(officerId).logi);
    }

    /** 卸任/解职：无冷却（7.8） */
    @Transactional
    public void removeMayor(long playerId, long cityId) {
        owned(playerId, cityId);
        officerMapper.clearMayorOfCity(cityId);
        cityMapper.setMayor(cityId, null);
    }

    /** 外号：仅玩家自己可见（7.3 命名注） */
    @Transactional
    public void setNickname(long playerId, long officerId, String nickname) {
        OfficerMapper.Officer o = mustOwn(playerId, officerId);
        if (nickname != null && nickname.length() > 8) {
            throw new BizException(ErrorCode.PARAM_AMOUNT_INVALID, "外号最多 8 个字");
        }
        officerMapper.setNickname(officerId, nickname == null || nickname.isBlank() ? null : nickname.trim());
        if (o.status == 1) {
            // 推荐位军官也允许备注外号
        }
    }

    /** 解雇闲置军官（7.8）：市长需先卸任 */
    @Transactional
    public void dismiss(long playerId, long officerId) {
        OfficerMapper.Officer o = mustOwn(playerId, officerId);
        if (o.mayor) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "市长需先卸任再解雇（7.8）");
        }
        if (officerMapper.dismiss(officerId) == 0) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "军官不存在或不在编");
        }
    }

    // ---------------------------------------------------------------- 养成：经验/升级/道具（07 §5.1/§5.2/§5.3）

    /** 道具 id（config/items.json） */
    public static final int ITEM_JIANGXING = 1;   // 将星令
    public static final int ITEM_BINGSHU = 2;     // 兵书残卷
    public static final int ITEM_POGE = 3;        // 破格令
    public static final int ITEM_WUDAO = 4;       // 悟道卷
    public static final int ITEM_YANWU = 5;       // 演武卷
    public static final int ITEM_ZHANGONG = 6;    // 战功簿
    public static final int ITEM_ZHENChUAN = 7;   // 真传卷

    /** 破格令额度：星级 → {主属性, 副属性}（07 §5.2 表，最多不超过该星级最大值的 50%） */
    private static final int[][] POGE_QUOTA = {{20, 10}, {27, 12}, {35, 15}, {42, 17}, {50, 20}};
    /** 将星令升星成功率：1→2 / 2→3 / 3→4 / 4→5（%） */
    private static final int[] STARUP_PCT = {100, 80, 60, 40};

    /** 市长在任经验（07 §5.1）：每在任满 1 小时 +10 点，按城市结算、离线累计，未满小时不计 */
    private void settleMayorExp(long cityId) {
        OfficerMapper.Officer mayor = officerMapper.findMayor(cityId);
        if (mayor == null) return;
        OffsetDateTime now = OffsetDateTime.now();
        OffsetDateTime since = mayor.mayorSince != null ? mayor.mayorSince : now;
        long hours = java.time.Duration.between(since, now).toHours();
        if (hours < 1) return;
        // 先结算经验（升级链路可能读 mayor），再把在任起点前移整小时数
        awardExp(mayor, hours * 10, cityId);
        officerMapper.setMayorSince(mayor.id, since.plusHours(hours));
    }

    /**
     * 发经验 + 升级链（07 §5.1）：EXP(L)=100×L，溢出带入下一级；
     * 每级三维当前值 +1（不超上限）；升级奖励固定发放（黄金/兵书残卷/破格令/将星令）+ 随机领悟技能。
     */
    @Transactional
    public void awardExp(OfficerMapper.Officer o, long exp, long cityId) {
        if (o.level >= 30 || exp <= 0) return;
        long total = o.exp + exp;
        int level = o.level;
        int logi = o.logi, mil = o.mil, scholar = o.scholar;
        CityMapper.City city = cityMapper.lockById(cityId);
        while (level < 30 && total >= 100L * level) {
            total -= 100L * level;
            level++;
            // 每升 1 级：三维当前值各 +1，不超过各自上限（含破格令额外上限）
            logi = Math.min(logi + 1, o.logiCap);
            mil = Math.min(mil + 1, o.milCap);
            scholar = Math.min(scholar + 1, o.scholarCap);
            // 固定升级奖励：黄金 100×新等级 + 兵书残卷×1
            long gold = 100L * level;
            cityMapper.settle(city.id, city.food, city.stone, city.oil, city.rare,
                    city.gold + gold, city.idlePop, OffsetDateTime.now());
            city = cityMapper.lockById(cityId); // 重读，避免覆盖同事务内的黄金变动
            itemMapper.grant(city.playerId, ITEM_BINGSHU, 1);
            // 里程碑：L5/15/25 破格令；L10/20 破格令+将星令；L30 破格令×2+将星令+黄金 5,000
            if (level == 5 || level == 15 || level == 25) itemMapper.grant(city.playerId, ITEM_POGE, 1);
            if (level == 10 || level == 20) {
                itemMapper.grant(city.playerId, ITEM_POGE, 1);
                itemMapper.grant(city.playerId, ITEM_JIANGXING, 1);
            }
            if (level == 30) {
                itemMapper.grant(city.playerId, ITEM_POGE, 2);
                itemMapper.grant(city.playerId, ITEM_JIANGXING, 1);
                cityMapper.settle(city.id, city.food, city.stone, city.oil, city.rare,
                        city.gold + 5000, city.idlePop, OffsetDateTime.now());
            }
            // 随机领悟技能（L2~L30，技能<3 时判定；概率随等级升高、随技能数降低）
            awakenSkill(o, level);
        }
        officerMapper.levelUp(o.id, level, (int) total, logi, mil, scholar);
    }

    /** 升级随机领悟（07 §5.1 表）：从未掌握技能中抽 1 个，成功得 1 级 */
    private void awakenSkill(OfficerMapper.Officer o, int newLevel) {
        List<Map<String, Integer>> skills = readSkills(o.skills);
        if (skills.size() >= 3) return;
        double base;
        if (newLevel <= 5) base = skills.isEmpty() ? 3 : skills.size() == 1 ? 1.5 : 0.5;
        else if (newLevel <= 10) base = skills.isEmpty() ? 6 : skills.size() == 1 ? 3 : 1;
        else if (newLevel <= 20) base = skills.isEmpty() ? 10 : skills.size() == 1 ? 5 : 2;
        else base = skills.isEmpty() ? 15 : skills.size() == 1 ? 8 : 3;
        if (RND.nextDouble() * 100 >= base) return;
        List<Integer> unlearned = new ArrayList<>();
        Set<Integer> owned = new HashSet<>();
        for (Map<String, Integer> s : skills) owned.add(s.get("id"));
        for (int i = 1; i <= SKILLS.length; i++) if (!owned.contains(i)) unlearned.add(i);
        if (unlearned.isEmpty()) return;
        skills.add(Map.of("id", unlearned.get(RND.nextInt(unlearned.size())), "level", 1));
        officerMapper.setSkills(o.id, writeSkills(skills));
    }

    private List<Map<String, Integer>> readSkills(String json) {
        List<Map<String, Integer>> out = new ArrayList<>();
        try {
            for (JsonNode n : MAPPER.readTree(json == null ? "[]" : json)) {
                out.add(Map.of("id", n.path("id").asInt(), "level", n.path("level").asInt(1)));
            }
        } catch (Exception ignored) {
        }
        return out;
    }

    private String writeSkills(List<Map<String, Integer>> skills) {
        ArrayNode arr = MAPPER.createArrayNode();
        for (Map<String, Integer> s : skills) {
            ObjectNode n = MAPPER.createObjectNode();
            n.put("id", s.get("id"));
            n.put("level", s.get("level"));
            arr.add(n);
        }
        return arr.toString();
    }

    /**
     * 道具使用（07 §5.2/§5.3）：参谋部军官详情页使用；失败只消耗道具的口径按各道具细则执行。
     *
     * @param attr    兵书残卷/破格令必填：logi / mil / scholar
     * @param skillId 演武卷/真传卷必填：技能 id（1~12）
     */
    @Transactional
    public Map<String, Object> useItem(long playerId, long officerId, int itemType,
                                       String attr, Integer skillId) {
        OfficerMapper.Officer o = mustOwn(playerId, officerId);
        if (o.status != 2) {
            throw new BizException(ErrorCode.PARAM_INVALID, "军官不在参谋部，无法使用道具");
        }
        CityMapper.City city = cityMapper.lockById(o.cityId);
        long pid = city.playerId;
        // 先校验"无效不消耗"类的前置，再消耗道具
        String invalid = validateUse(o, itemType, attr, skillId);
        if (invalid != null) {
            throw new BizException(ErrorCode.PARAM_INVALID, invalid);
        }
        if (itemMapper.consume(pid, itemType) == 0) {
            throw new BizException(ErrorCode.RESOURCE_SHORTAGE, "背包中没有该道具");
        }
        String msg = switch (itemType) {
            case ITEM_BINGSHU -> useBingshu(o, attr);
            case ITEM_POGE -> usePoge(o, attr);
            case ITEM_JIANGXING -> useJiangxing(o);
            case ITEM_WUDAO -> useWudao(o);
            case ITEM_YANWU -> useYanwu(o, skillId);
            case ITEM_ZHENChUAN -> useZhenchuan(o, skillId);
            case ITEM_ZHANGONG -> {
                awardExp(o, 500, o.cityId);
                yield "「战功簿」使用成功：军官获得 500 点经验";
            }
            default -> throw new BizException(ErrorCode.PARAM_INVALID, "该道具不能用于军官");
        };
        return Map.of("message", msg);
    }

    private String validateUse(OfficerMapper.Officer o, int itemType, String attr, Integer skillId) {
        return switch (itemType) {
            case ITEM_BINGSHU -> {
                int cur = curOf(o, attr), cap = capOf(o, attr);
                yield capOf(o, attr) > 0 && cur >= cap ? "该项已到上限，兵书残卷无效、不消耗" : null;
            }
            case ITEM_POGE -> {
                int quota = pogeQuota(o, attr);
                yield extraOf(o, attr) >= quota ? "破格令额度已用满，无效、不消耗" : null;
            }
            case ITEM_JIANGXING -> o.star >= 5 ? "军官已是 5 星，将星令无效、不消耗" : null;
            case ITEM_WUDAO -> readSkills(o.skills).size() >= 3 ? "已掌握 3 个技能，悟道卷无效、不消耗" : null;
            case ITEM_YANWU -> {
                Map<String, Integer> s = findSkill(o, skillId);
                yield s == null ? "未掌握该技能" : s.get("level") >= 3 ? "该技能已满级，演武卷无效、不消耗" : null;
            }
            case ITEM_ZHENChUAN -> {
                Map<String, Integer> s = findSkill(o, skillId);
                yield s != null ? "已掌握该技能，真传卷无效、不消耗"
                        : readSkills(o.skills).size() >= 3 ? "已掌握 3 个技能，真传卷无效、不消耗" : null;
            }
            case ITEM_ZHANGONG -> o.level >= 30 ? "军官已满 30 级，战功簿无效、不消耗" : null;
            default -> "该道具不能用于军官";
        };
    }

    /** 兵书残卷：未达上限时随机 +0~10（均匀取整，不超上限） */
    private String useBingshu(OfficerMapper.Officer o, String attr) {
        int gain = RND.nextInt(11);
        int cur = Math.min(curOf(o, attr) + gain, capOf(o, attr));
        setAttr(o, attr, cur);
        return gain == 0 ? "「兵书残卷」：运气不佳 +0 点（道具已消耗）"
                : "「兵书残卷」：" + attrName(attr) + " +" + gain + " → " + cur + "/" + capOf(o, attr);
    }

    /** 破格令：按已用额度占比分档成功率，成功随机 +0~5 上限（截断到额度） */
    private String usePoge(OfficerMapper.Officer o, String attr) {
        int quota = pogeQuota(o, attr);
        int used = extraOf(o, attr);
        double ratio = quota <= 0 ? 1 : used / (double) quota;
        int pct = ratio < 0.25 ? 100 : ratio < 0.5 ? 80 : ratio < 0.75 ? 60 : 40;
        if (RND.nextInt(100) >= pct) {
            return "「破格令」失败（成功率 " + pct + "%）：上限不变，道具已消耗";
        }
        int gain = Math.min(RND.nextInt(6), quota - used);
        int[] extra = {o.extraLogi, o.extraMil, o.extraScholar};
        int idx = attrIdx(attr);
        extra[idx] += gain;
        officerMapper.setExtraCaps(o.id, extra[0], extra[1], extra[2],
                o.logiCap + (idx == 0 ? gain : 0),
                o.milCap + (idx == 1 ? gain : 0),
                o.scholarCap + (idx == 2 ? gain : 0));
        return gain == 0 ? "「破格令」成功但 +0 点上限（道具已消耗）"
                : "「破格令」成功：" + attrName(attr) + "上限 +" + gain
                + " → " + (capOf(o, attr) + gain) + "（额度 " + (used + gain) + "/" + quota + "）";
    }

    /** 将星令：升星成功后按新星级重生成基础上限，额外上限保留并按新额度封顶，当前值封顶 */
    private String useJiangxing(OfficerMapper.Officer o) {
        int pct = STARUP_PCT[o.star - 1];
        if (RND.nextInt(100) >= pct) {
            return "「将星令」失败（成功率 " + pct + "%）：星级不变，道具已消耗";
        }
        int newStar = o.star + 1;
        int[] caps = rollCaps(newStar, o.type); // 重新生成基础上限（主/副区间）
        // 额外上限保留，按新星级额度重新封顶
        int[] quota = {POGE_QUOTA[newStar - 1][0], POGE_QUOTA[newStar - 1][1]};
        int eLogi = Math.min(o.extraLogi, o.type == 2 ? quota[0] : quota[1]);
        int eMil = Math.min(o.extraMil, o.type == 3 ? quota[0] : quota[1]);
        int eSch = Math.min(o.extraScholar, o.type == 1 ? quota[0] : quota[1]);
        int logiCap = caps[0] + eLogi, milCap = caps[1] + eMil, schCap = caps[2] + eSch;
        officerMapper.setStar(o.id, newStar);
        officerMapper.setCaps(o.id, logiCap, milCap, schCap);
        officerMapper.setExtraCaps(o.id, eLogi, eMil, eSch, logiCap, milCap, schCap);
        officerMapper.setAttrs(o.id, Math.min(o.logi, logiCap),
                Math.min(o.mil, milCap), Math.min(o.scholar, schCap));
        // 4 星及以上保底：无技能则补 1 个 1 级技能（07 §5.3）
        if (newStar >= 4 && readSkills(o.skills).isEmpty()) {
            int sid = 1 + RND.nextInt(SKILLS.length);
            officerMapper.setSkills(o.id, writeSkills(List.of(Map.of("id", sid, "level", 1))));
        }
        return "「将星令」成功（成功率 " + pct + "%）：军官升到 " + newStar + " 星，基础上限已按新星级重新生成";
    }

    /** 悟道卷：随机抽 1 个未掌握技能尝试领悟（30%/20%/10%，已满 3 个不可用） */
    private String useWudao(OfficerMapper.Officer o) {
        List<Map<String, Integer>> skills = readSkills(o.skills);
        double pct = switch (skills.size()) {
            case 0 -> 30;
            case 1 -> 20;
            default -> 10;
        };
        Set<Integer> owned = new HashSet<>();
        for (Map<String, Integer> s : skills) owned.add(s.get("id"));
        List<Integer> unlearned = new ArrayList<>();
        for (int i = 1; i <= SKILLS.length; i++) if (!owned.contains(i)) unlearned.add(i);
        if (RND.nextInt(100) >= pct) {
            return "「悟道卷」失败（成功率 " + pct + "%）：未领悟，道具已消耗";
        }
        int sid = unlearned.get(RND.nextInt(unlearned.size()));
        skills.add(Map.of("id", sid, "level", 1));
        officerMapper.setSkills(o.id, writeSkills(skills));
        return "「悟道卷」成功：领悟技能「" + SKILLS[sid - 1] + "」1 级";
    }

    /** 换技能（07 §5.3）：仅 3 个技能满时可用；随机消耗 1 个已学技能，
     * 从尚未掌握的技能中随机获得 1 个 1 级技能，结果不重复、不消耗道具。 */
    @Transactional
    public Map<String, Object> swapSkill(long playerId, long officerId) {
        OfficerMapper.Officer o = mustOwn(playerId, officerId);
        List<Map<String, Integer>> skills = readSkills(o.skills);
        if (skills.size() < 3) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "技能未满 3 个，请先用悟道卷/真传卷学习");
        }
        Set<Integer> owned = new HashSet<>();
        for (Map<String, Integer> s : skills) owned.add(s.get("id"));
        List<Integer> unlearned = new ArrayList<>();
        for (int i = 1; i <= SKILLS.length; i++) if (!owned.contains(i)) unlearned.add(i);
        if (unlearned.isEmpty()) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "已掌握全部技能，无法更换");
        }
        Map<String, Integer> removed = skills.remove(RND.nextInt(skills.size()));
        int sid = unlearned.get(RND.nextInt(unlearned.size()));
        skills.add(Map.of("id", sid, "level", 1));
        officerMapper.setSkills(o.id, writeSkills(skills));
        Map<String, Object> ret = new LinkedHashMap<>();
        ret.put("message", "「换技能」成功：消耗「" + SKILLS[removed.get("id") - 1] + "」"
                + removed.get("level") + "级，获得「" + SKILLS[sid - 1] + "」1级");
        ret.put("removed", Map.of("name", SKILLS[removed.get("id") - 1], "level", removed.get("level")));
        ret.put("gained", Map.of("name", SKILLS[sid - 1], "level", 1));
        return ret;
    }

    /** 演武卷：1→2 级 50%，2→3 级 25% */
    private String useYanwu(OfficerMapper.Officer o, Integer skillId) {
        List<Map<String, Integer>> skills = readSkills(o.skills);
        int idx = -1;
        if (skillId != null) {
            for (int i = 0; i < skills.size(); i++) {
                if (skills.get(i).get("id") == skillId) { idx = i; break; }
            }
        }
        if (idx < 0) {
            throw new BizException(ErrorCode.PARAM_INVALID, "未掌握该技能");
        }
        // readSkills 返回不可变 Map，复制一份再改；并写回同一列表，避免修改临时对象丢失。
        Map<String, Integer> s = new LinkedHashMap<>(skills.get(idx));
        int pct = s.get("level") == 1 ? 50 : 25;
        if (RND.nextInt(100) >= pct) {
            return "「演武卷」失败（成功率 " + pct + "%）：技能等级不变，道具已消耗";
        }
        s.put("level", s.get("level") + 1);
        skills.set(idx, s);
        officerMapper.setSkills(o.id, writeSkills(skills));
        return "「演武卷」成功：「" + SKILLS[skillId - 1] + "」升至 " + s.get("level") + " 级";
    }

    /** 真传卷：指定技能 100% 学会（1 级） */
    private String useZhenchuan(OfficerMapper.Officer o, Integer skillId) {
        List<Map<String, Integer>> skills = readSkills(o.skills);
        skills.add(Map.of("id", skillId, "level", 1));
        officerMapper.setSkills(o.id, writeSkills(skills));
        return "「真传卷」：学会技能「" + SKILLS[skillId - 1] + "」1 级";
    }

    private Map<String, Integer> findSkill(OfficerMapper.Officer o, Integer skillId) {
        if (skillId == null || skillId < 1 || skillId > SKILLS.length) return null;
        for (Map<String, Integer> s : readSkills(o.skills)) {
            if (s.get("id") == skillId) return s;
        }
        return null;
    }

    private int attrIdx(String attr) {
        return switch (attr == null ? "" : attr) {
            case "logi" -> 0;
            case "mil" -> 1;
            case "scholar" -> 2;
            default -> throw new BizException(ErrorCode.PARAM_INVALID, "请选择属性（后勤/军事/学识）");
        };
    }

    private String attrName(String attr) {
        return switch (attr) {
            case "logi" -> "后勤";
            case "mil" -> "军事";
            case "scholar" -> "学识";
            default -> attr;
        };
    }

    private int curOf(OfficerMapper.Officer o, String attr) {
        return switch (attr) {
            case "logi" -> o.logi;
            case "mil" -> o.mil;
            case "scholar" -> o.scholar;
            default -> 0;
        };
    }

    private int capOf(OfficerMapper.Officer o, String attr) {
        return switch (attr) {
            case "logi" -> o.logiCap;
            case "mil" -> o.milCap;
            case "scholar" -> o.scholarCap;
            default -> 0;
        };
    }

    private int extraOf(OfficerMapper.Officer o, String attr) {
        return switch (attr) {
            case "logi" -> o.extraLogi;
            case "mil" -> o.extraMil;
            case "scholar" -> o.extraScholar;
            default -> 0;
        };
    }

    private void setAttr(OfficerMapper.Officer o, String attr, int val) {
        switch (attr) {
            case "logi" -> officerMapper.setAttrs(o.id, val, o.mil, o.scholar);
            case "mil" -> officerMapper.setAttrs(o.id, o.logi, val, o.scholar);
            case "scholar" -> officerMapper.setAttrs(o.id, o.logi, o.mil, val);
            default -> throw new BizException(ErrorCode.PARAM_INVALID, "属性不合法");
        }
    }

    /** 破格令额度：主属性（军官类型对应项）取主额度，其余取副额度（07 §5.2） */
    private int pogeQuota(OfficerMapper.Officer o, String attr) {
        boolean main = (o.type == 2 && "logi".equals(attr))
                || (o.type == 3 && "mil".equals(attr))
                || (o.type == 1 && "scholar".equals(attr));
        return POGE_QUOTA[o.star - 1][main ? 0 : 1];
    }

    // ---------------------------------------------------------------- 生成（军校口径）

    /**
     * 野地守军临时军官：与军校推荐军官使用同一套生成逻辑（同等级军校概率表、类型、属性、技能、正常姓名池）。
     * 不落库、不进玩家参谋部，仅写入战斗快照；寇仍使用 13.12 的高属性寇将生成。
     */
    public Map<String, Object> randomFieldOfficer(int level) {
        OfficerMapper.Officer o = generate(0, 0,
                Math.min(10, Math.max(1, level)));
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("name", o.name);
        m.put("star", o.star);
        m.put("str", o.mil);
        m.put("wis", o.scholar);
        m.put("lead", o.logi);
        try {
            m.put("skills", MAPPER.readTree(o.skills == null ? "[]" : o.skills));
        } catch (Exception e) {
            m.put("skills", MAPPER.createArrayNode());
        }
        return m;
    }

    /** 军校生成：星级(7.3 表)→类型(7.4)→上限(7.5)→当前(60~80%)→技能(5.3)，名字 13.12 */
    private OfficerMapper.Officer generate(long cityId, int status, int academyLevel) {
        OfficerMapper.Officer o = new OfficerMapper.Officer();
        o.cityId = cityId;
        o.status = status;
        o.star = rollStar(academyLevel);
        o.type = rollType();
        int[] caps = rollCaps(o.star, o.type);
        o.logiCap = caps[0];
        o.milCap = caps[1];
        o.scholarCap = caps[2];
        o.logi = rollCur(o.logiCap);
        o.mil = rollCur(o.milCap);
        o.scholar = rollCur(o.scholarCap);
        o.level = 1;
        o.exp = 0;
        o.name = rollName();
        o.skills = rollSkills(o.star);
        return o;
    }

    private int rollStar(int academyLevel) {
        int[] pct = STAR_PCT[Math.min(10, Math.max(1, academyLevel)) - 1];
        int roll = RND.nextInt(100);
        for (int i = 0; i < 5; i++) {
            if (roll < pct[i]) return i + 1;
            roll -= pct[i];
        }
        return 1;
    }

    /** 类型：学识 50% / 后勤 30% / 军事 20%（7.4） */
    private int rollType() {
        int roll = RND.nextInt(100);
        if (roll < 50) return 1;
        if (roll < 80) return 2;
        return 3;
    }

    /** 三项上限：主属性取主区间，另两项取副区间，各自均匀随机（7.5） */
    private int[] rollCaps(int star, int type) {
        int[] main = MAIN_RANGE[star - 1];
        int[] sub = SUB_RANGE[star - 1];
        // 下标 0=学识(type=1) 1=后勤(type=2) 2=军事(type=3)
        int[] caps = new int[3];
        for (int i = 0; i < 3; i++) {
            int[] range = (i + 1 == type) ? main : sub;
            caps[i] = range[0] + RND.nextInt(range[1] - range[0] + 1);
        }
        // 输出 [后勤, 军事, 学识]（与库列一致）
        return new int[]{caps[1], caps[2], caps[0]};
    }

    /** 当前值 = 上限 × 60%~80% 均匀随机，向下取整（7.5 生成细则 4） */
    private int rollCur(int cap) {
        return (int) Math.floor(cap * (0.60 + 0.20 * RND.nextDouble()));
    }

    /** 名字：姓池 + 1~2 个名字（可重复取字），13.12 */
    private String rollName() {
        String surname = SURNAMES[RND.nextInt(SURNAMES.length)];
        int n = RND.nextInt(2) + 1;
        StringBuilder sb = new StringBuilder(surname);
        for (int i = 0; i < n; i++) {
            sb.append(GIVEN[RND.nextInt(GIVEN.length)]);
        }
        return sb.toString();
    }

    /** 技能（5.3 星级表）：不重复抽取，生成时一律 1 级 */
    private String rollSkills(int star) {
        List<Integer> pool = new ArrayList<>();
        for (int i = 0; i < SKILLS.length; i++) pool.add(i);
        Collections.shuffle(pool, RND);
        int count = 0;
        if (star <= 3) {
            count = RND.nextInt(100) < SKILL_BASE_PCT[star - 1] ? 1 : 0;
        } else {
            count = 1; // 4/5 星必得 1 个
            if (star == 4 && RND.nextInt(100) < 20) count++;
            if (star == 5) {
                if (RND.nextInt(100) < 40) count++;
                if (RND.nextInt(100) < 15) count++;
            }
        }
        ArrayNode arr = MAPPER.createArrayNode();
        for (int i = 0; i < Math.min(3, count); i++) {
            ObjectNode n = MAPPER.createObjectNode();
            n.put("id", pool.get(i) + 1);
            n.put("level", 1);
            arr.add(n);
        }
        return arr.toString();
    }

    // ---------------------------------------------------------------- 输出与工具

    /** 军官 DTO：推荐位带招募成本；技能解析为名称（前端不重复维护技能池） */
    private Map<String, Object> dto(OfficerMapper.Officer o, boolean recommended) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("id", o.id);
        m.put("name", o.name);
        m.put("nickname", o.nickname);
        m.put("star", o.star);
        m.put("typeName", TYPE_NAMES[o.type - 1]);
        m.put("level", o.level);
        m.put("exp", o.exp);
        m.put("expNeed", o.level >= 30 ? 0 : 100L * o.level);
        m.put("logi", o.logi);
        m.put("logiCap", o.logiCap);
        m.put("mil", o.mil);
        m.put("milCap", o.milCap);
        m.put("scholar", o.scholar);
        m.put("scholarCap", o.scholarCap);
        // 破格令额外上限与剩余额度（07 §5.2）：前端详情弹窗展示 + 使用道具按钮
        Map<String, Object> poge = new LinkedHashMap<>();
        poge.put("logi", Map.of("extra", o.extraLogi, "quota", pogeQuota(o, "logi")));
        poge.put("mil", Map.of("extra", o.extraMil, "quota", pogeQuota(o, "mil")));
        poge.put("scholar", Map.of("extra", o.extraScholar, "quota", pogeQuota(o, "scholar")));
        m.put("poge", poge);
        m.put("mayorSince", o.mayorSince == null ? null : o.mayorSince.toInstant().toEpochMilli());
        m.put("mayor", o.mayor);
        m.put("recruitCost", recommended ? RECRUIT_COST[o.star - 1] : null);
        List<Map<String, Object>> skills = new ArrayList<>();
        try {
            JsonNode arr = MAPPER.readTree(o.skills == null ? "[]" : o.skills);
            for (JsonNode n : arr) {
                int id = n.path("id").asInt();
                if (id >= 1 && id <= SKILLS.length) {
                    skills.add(Map.of("name", SKILLS[id - 1], "level", n.path("level").asInt(1)));
                }
            }
        } catch (Exception ignored) {
        }
        m.put("skills", skills);
        return m;
    }

    /** 已在出征/运输/派遣/采集编成快照里的军官，视为不空闲，并给出具体去向。 */
    private Map<Long, Map<String, Object>> busyInfo(long cityId) {
        Map<Long, Map<String, Object>> out = new LinkedHashMap<>();
        for (ExpeditionMapper.Expedition e : expeditionMapper.findActiveByCity(cityId)) {
            try {
                long id = MAPPER.readTree(e.composition == null ? "{}" : e.composition)
                        .path("attackerOfficerId").asLong(0);
                if (id <= 0) continue;
                Map<String, Object> info = new LinkedHashMap<>();
                info.put("expeditionId", e.id);
                info.put("type", e.type);
                info.put("typeName", expeditionTypeName(e.type));
                info.put("status", e.status);
                info.put("statusName", expeditionStatusName(e.status));
                info.put("tileId", e.toTileId);
                TileMapper.Tile t = tileMapper.findById(e.toTileId);
                if (t != null) {
                    info.put("tileX", t.x);
                    info.put("tileY", t.y);
                    info.put("destination", "地块 (" + t.x + "," + t.y + ")");
                } else {
                    info.put("destination", "地块 #" + e.toTileId);
                }
                if (e.departAt != null) info.put("departAt", e.departAt.toInstant().toEpochMilli());
                if (e.arriveAt != null) info.put("arriveAt", e.arriveAt.toInstant().toEpochMilli());
                // 只有返程有明确结束时间；ARRIVED 是驻守/采集，需玩家召回才会结束。
                if (e.returnAt != null) info.put("endAt", e.returnAt.toInstant().toEpochMilli());
                info.put("label", expeditionTypeName(e.type) + " · " + info.get("destination")
                        + " · " + expeditionStatusName(e.status));
                out.put(id, info);
            } catch (Exception ignored) {
            }
        }
        return out;
    }

    private static String expeditionTypeName(int type) {
        return switch (type) {
            case 1 -> "侦查";
            case 2 -> "掠夺";
            case 3 -> "征服";
            case 4 -> "派遣驻守";
            case 5 -> "资源运输";
            case 6 -> "采集";
            case 7 -> "城际调动";
            case 8 -> "城际补给";
            default -> "出征";
        };
    }

    private static String expeditionStatusName(String status) {
        if (status == null) return "任务中";
        return switch (status) {
            case "MOVING" -> "去程行军中";
            case "FIGHTING" -> "交战中";
            case "ARRIVED" -> "已抵达驻扎";
            case "RETURNING" -> "返程中";
            case "RETREATING" -> "撤回中";
            default -> status;
        };
    }

    /** 仅用于需要判断 busy 的旧调用，保留该语义，避免各处重复解析快照。 */
    private Set<Long> busyOfficerIds(long cityId) {
        return new HashSet<>(busyInfo(cityId).keySet());
    }

    /**
     * 每日 03:00（北京时间）强制刷新全部军校推荐位：不消耗手动次数，并重置 5 次免费。
     * 定时任务和玩家首次打开军校共用同一套日期判断，重复触发不会多刷。
     */
    @Transactional
    public int refreshAllAcademies() {
        int done = 0;
        for (Long cityId : officerMapper.findAcademyCityIds()) {
            CityMapper.City city = cityMapper.findById(cityId);
            if (city == null) continue;
            int academyLevel = buildingMapper.maxLevelByType(cityId, TYPE_ACADEMY);
            if (academyLevel < 1) continue;
            if (academyDay().equals(city.academyRefreshDate)) continue;
            regenerateRecommendations(cityId, academyLevel);
            cityMapper.setAcademyRefresh(cityId, ACADEMY_DAILY_FREE, academyDay());
            done++;
        }
        return done;
    }

    /** 军校“自然日”以北京时间 03:00 为边界；03:00 前仍算前一天。 */
    private LocalDate academyDay() {
        return ZonedDateTime.now(ACADEMY_ZONE).minusHours(ACADEMY_REFRESH_HOUR).toLocalDate();
    }

    /** 下一次 03:00 自动刷新时间，前端只用于显示。 */
    private ZonedDateTime nextAcademyRefreshAt() {
        ZonedDateTime now = ZonedDateTime.now(ACADEMY_ZONE);
        ZonedDateTime today = now.toLocalDate().atTime(ACADEMY_REFRESH_HOUR, 0).atZone(ACADEMY_ZONE);
        return now.isBefore(today) ? today : today.plusDays(1);
    }

    /** 跨过 03:00 后首次访问军校时兜底刷新；正常由每日定时任务完成。 */
    private int ensureDailyAcademy(CityMapper.City city, int academyLevel) {
        LocalDate day = academyDay();
        if (city.academyRefreshDate == null || !day.equals(city.academyRefreshDate)) {
            regenerateRecommendations(city.id, academyLevel);
            cityMapper.setAcademyRefresh(city.id, ACADEMY_DAILY_FREE, day);
            city.academyFreeRefresh = ACADEMY_DAILY_FREE;
            city.academyRefreshDate = day;
            return ACADEMY_DAILY_FREE;
        }
        return city.academyFreeRefresh;
    }

    private void regenerateRecommendations(long cityId, int academyLevel) {
        officerMapper.clearRecommended(cityId);
        for (int i = 0; i < academyLevel; i++) {
            officerMapper.insert(generate(cityId, 1, academyLevel));
        }
    }

    private Map<String, Object> mayorInfo(long cityId, long logi) {
        return Map.of("cityId", cityId, "productionFactor", 1 + logi * 0.005);
    }

    private CityMapper.City owned(long playerId, long cityId) {
        CityMapper.City city = cityMapper.lockById(cityId);
        if (city == null || city.playerId != playerId) {
            throw new BizException(ErrorCode.FORBIDDEN);
        }
        return city;
    }

    private OfficerMapper.Officer mustOwn(long playerId, long officerId) {
        OfficerMapper.Officer o = officerMapper.findById(officerId);
        if (o == null) throw new BizException(ErrorCode.PARAM_INVALID, "军官不存在");
        CityMapper.City city = cityMapper.lockById(o.cityId);
        if (city == null || city.playerId != playerId) {
            throw new BizException(ErrorCode.FORBIDDEN);
        }
        return o;
    }
}
