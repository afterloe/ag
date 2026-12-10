package com.ag.config;

import com.fasterxml.jackson.databind.ObjectMapper;

import java.io.IOException;
import java.io.InputStream;
import java.util.List;
import java.util.Map;

/**
 * 静态数值加载器（23-技术选型）：兵种面板、阵法、科技等以 config JSON 随版本发布，
 * 版本号经统一响应 configVersion 下发前端；数值改动走评审可回滚，不做运营热更。
 */
public class GameConfigHolder {

    /** 18 兵种面板（08-兵种系统；id 5 轻型坦克已软退役，保留定义供存量数据使用） */
    public static class TroopDef {
        public int id;
        public String name;
        public String category;   // land/air/sea
        public int hp;
        public int armor;         // 装甲
        public int speed;
        public int range;
        public int atk;
        public double vsAir, vsGround, vsSea, vsFort; // 目标类型加成（取列规则见第八章）
        public int load;          // 单兵负重
        public double oilPerKm;   // 单兵每坐标格耗油（允许 0.8 这类小数）
        public int foodPerUnit;   // 单兵每小时耗粮（= 训练人口）
        public int buildSec;      // 单兵生产时间（秒）
        public Unlock unlock;     // 兵种建设前置
        public Cost cost;         // 训练消耗（矿/油/稀 + 人口）
        public String alias;      // 默认型号命名（未选种族/旧数据回退）
        public String desc;       // 立体描述（部队立体化）
        public Map<String, String> aliases; // 种族别名：key=raceId
        public Map<String, String> lores;   // 种族故事：key=raceId
        public boolean recon;
        /** 软退役：保留定义供旧战报/存量部队解析，不再出现在招募列表，也不能下新订单 */
        public boolean retired;
    }

    public static class Unlock {
        public int factory;       // 兵工厂 ≥N
        public int light;         // 轻工厂 ≥N
        public int heavy;         // 重工厂 ≥N
        public int airport;       // 机场 ≥N
        public int dock;          // 船坞 ≥N
        public int hq;            // 指挥部 ≥N
        public Map<String, Integer> techs; // 科技名 → 已完成等级
    }

    public static class Cost {
        public int stone, oil, rare, pop;
    }

    /** 城防武器定义（第四章「城防系统」：5 类，占城防空间，单座基础值不随城墙等级提升） */
    public static class DefenseDef {
        public int id;
        public String name;
        public int space;         // 占城防空间（1 碉堡 = 1 空间）
        public int hp;
        public int armor;
        public int atk;
        public int range;
        public double vsAir, vsGround, vsSea;
        public int buildSec;      // 单座建设时间（秒）
        public DCost cost;        // 单座建设消耗（矿/油/稀，不含粮/黄金/人口）
        public String desc;
    }

    public static class DCost {
        public long stone, oil, rare;
    }

    /** 阵法效果（文档第九章：8 特殊阵法 + 普通；大克×1.10 / 小克×1.05 不随等级变化） */
    public static class FormationDef {
        public int id;
        public String name;
        public List<Integer> bigCounter;    // 大克（×1.10）的阵法 id
        public List<Integer> smallCounter;  // 小克（×1.05）的阵法 id
        public List<Map<String, Object>> levels; // 每级 {atk/def/speed/hp/range/initiative/dodge/crit}
        public Double speedMod;             // 固定速度修正（天覆 −15%，不随等级）
    }

    /** 科技定义（10-科技系统：22 项，L1 基准成本 + 标准成长曲线） */
    public static class TechDef {
        public int id;
        public String name;
        public String category;       // 生产/军事/城市
        public String effect;
        public L1Cost l1;
        public Integer prodBuilding;  // 生产科技：对应生产建筑（研究 N 级需 ≥N−1 级）
        public Integer reqBuilding;   // 研究 N 级需该建筑 ≥N
        public Map<String, Integer> reqAny; // 其它建筑前置（id → 等级）
        public Integer capBuilding;   // 等级上限受该建筑限制（侦查/反侦查 → 机场 +2）
        public Boolean heavy;         // 重工业技术专用成本表
        public Boolean labPlus;       // 快速动员/科研协作：科研中心 ≥N+1
        public Boolean goldOnly;      // 科研协作：只耗黄金
        public Boolean healing;       // 伤病治愈：上限受医院等级限制，时间=同级武器科技×3
        public Double mult;           // 黄金/时间相对武器科技的倍率
        public Long goldFloor;        // L10 单级黄金下限
        public Double l10TimeMult;    // L10 时间倍率
    }

    public static class L1Cost {
        public int food, stone, oil, rare, gold, timeSec;
    }

    /** 道具定义（7.5.2 军官道具 / 7.5.4 宝箱 / 阵法 §5）：category = 军官道具/宝箱/阵法道具 */
    public static class ItemDef {
        public int id;
        public String category;
        public String name;
        public String icon;
        public String desc;
    }

    /** 签到与注册奖励配置（config/signin.json）：28 天一轮，注册礼包只发一次。 */
    public static class SignInConfig {
        public int cycleDays;
        public String timezone;
        public List<RewardDef> registrationRewards;
        public List<RewardDef> dailyRewards;
        public List<MilestoneDef> milestones;
    }

    /** 域外黑洞活动配置（config/phantom.json）：继承 BattleEngine 的独立战场规则。 */
    public static class PhantomConfig {
        public String timezone;
        public int resetHour;
        public int dailyAttempts;
        public int marchSec;
        public int returnMinSec;
        public int returnMaxSec;
        public int limbRatioPercent;
        public int limbCount;
        /** 幻影总兵力上限；<=0 表示不限制。 */
        public long limbMaxTotal;
        public int techDivisor;
        public List<Integer> skillLevels;
        public List<Integer> skillBlacklist;
        public int formationLevelMin;
        public int formationLevelMax;
        public long wallHp;
        public long wallArmor;
        public int maxRounds;
        /** 四肢全灭满 N 回合后开始按概率复活。 */
        public int reviveAfterRounds;
        /** 首次复活概率（%）。 */
        public int reviveBaseChancePercent;
        /** 每次未触发复活，下回合概率提升（%）。 */
        public int reviveChanceStepPercent;
        /** 第 N 回合起躯体可触发反震。 */
        public int reflectStartRound;
        /** 每次躯体受击触发反震的概率（%）。 */
        public int reflectChancePercent;
        /** 反震反弹伤害比例（%）。 */
        public int reflectRatioPercent;
        public List<RewardDef> participationRewards;
        public List<RankRewardDef> rankRewards;
    }

    /** 名次区间奖励：minRank~maxRank 命中即发 rewards。 */
    public static class RankRewardDef {
        public int minRank;
        public int maxRank;
        public List<RewardDef> rewards;
    }

    /** 里程碑：累计达到 day 天时可领一次；每轮重置后可重新领。 */
    public static class MilestoneDef {
        public int day;
        public List<RewardDef> rewards;
    }

    /**
     * 单条奖励规则，三种口径：
     * count 固定数量；min/max 闭区间等概率随机；itemPool/picks 从池中等概率随机抽取指定次数（可重复）。
     */
    public static class RewardDef {
        public int itemType;
        public List<Integer> itemPool;
        public int count;
        public int min;
        public int max;
        public int picks;
        public String label;
    }

    /** 种族配置（config/races.json）：三族相克，账号级选择，数值全部走配置。 */
    public static class RaceConfig {
        public int unlockTownhallLevel;
        public int changeItemId;
        public List<RaceDef> races;
    }

    /** 单个种族：bonusTexts 直接给前端展示，其余字段为服务端计算系数。 */
    public static class RaceDef {
        public int id;
        public String key;
        public String name;
        public String color;
        public String desc;
        public int counters;          // 被本族克制的种族 id
        public String counterName;
        public String branch;         // land/air/sea
        public String branchName;
        public double finalDamageBonus;
        public double branchAttrMult;
        public double marchUnitCapMult;
        public double marchOilMult;
        public double critRateAdd;
        public double dodgeRateAdd;
        public double productionMult;
        public double buildCostMult;
        public double techSpeedMult;
        public double techCostMult;
        public double rangeMult;
        public List<String> bonusTexts;
    }

    /** 珠宝定义（12-珠宝与官职系统）：terrain 为可产出的地形 id，price 为系统收购价 */
    public static class JewelDef {
        public int id;
        public String name;
        public String icon;
        public String desc;
        public int price;
        public List<Integer> terrain;
    }

    /** 建筑定义（04-建筑体系 / 02-资源系统）：kind = townhall/free/res/wall */
    public static class BuildingDef {
        public int id;
        public String name;
        public String kind;
        public String res;            // 资源建筑的产出资源 key：food/stone/oil/rare
        public int maxCount;
        public String desc;           // 悬浮描述
        public Map<String, Long> cost; // 1→2 基础成本
        public int baseTime;           // 1→2 基础时间（秒）
        public long rateBase;          // 1级/小时产出
        public long ratePer;           // 每级增量
        public long capBase;           // 1级存储容量
        public long capPer;            // 每级容量增量
        public long workerBase;        // 1级常驻工作人口
        public long workerPer;         // 每级增量
    }

    /** 升级时间系数（04-建筑体系：L1-L4 ×1.5、L5-L7 ×1.6、L8-L10 ×2.0/2.2/2.5），按目标等级 */
    public static final Map<Integer, Double> COST_FACTOR = Map.of(
            2, 1.0, 3, 1.5, 4, 2.25, 5, 3.6, 6, 5.76,
            7, 9.22, 8, 18.43, 9, 40.55, 10, 101.38);

    /** 升级资源系数：1~3 维持；4~6 每级 ×1.25；7~10 每级 ×2。资源与时间从此分开。 */
    public static final Map<Integer, Double> BUILD_COST_FACTOR = Map.of(
            2, 1.0, 3, 1.5,
            4, 1.5 * 1.25, 5, 1.5 * 1.25 * 1.25, 6, 1.5 * 1.25 * 1.25 * 1.25,
            7, 1.5 * 1.25 * 1.25 * 1.25 * 2,
            8, 1.5 * 1.25 * 1.25 * 1.25 * 2 * 2,
            9, 1.5 * 1.25 * 1.25 * 1.25 * 2 * 2 * 2,
            10, 1.5 * 1.25 * 1.25 * 1.25 * 2 * 2 * 2 * 2);

    /** 仓库基础容量：单仓 = 78,000 × 等级（旧版 13,000 的 6 倍，即上次 5 倍后再提高 20%）。 */
    public static final long WAREHOUSE_BASE_CAPACITY = 78_000L;

    /** 资源建筑等级产出倍率：1~3 不变，4/5/6/7/8/9/10 逐级提高，7 起断崖。 */
    private static final double[] RES_RATE_FACTOR = {1.0, 1.0, 1.0, 1.4, 1.9, 2.6, 4.0, 6.0, 9.0, 12.0};

    public static double resourceRateFactor(int level) {
        int lv = Math.max(1, Math.min(10, level));
        return RES_RATE_FACTOR[lv - 1];
    }

    /** 市政中心基础存储总量 T（05-市政中心：每级 = round(上一级×1.2)），黄金容量 G=T */
    public static final long[] TOWNHALL_CAPACITY = {0,
            50000, 60000, 72000, 86400, 103680, 124416, 149299, 179159, 214991, 257989};

    /** 城墙 0→1 特例（04-建筑体系）：9000 矿 + 三种各 900，300 秒（基础成本 ×3） */
    public static final Map<String, Long> WALL_BUILD_COST =
            Map.of("food", 900L, "stone", 9000L, "oil", 900L, "rare", 900L);

    private static final String CONFIG_VERSION = "0.1.6";
    private static final ObjectMapper MAPPER = new ObjectMapper();

    private static List<TroopDef> troops;
    private static List<FormationDef> formations;
    private static List<TechDef> techs;
    private static List<BuildingDef> buildings;
    private static List<ItemDef> items;
    private static SignInConfig signInConfig;
    private static PhantomConfig phantomConfig;
    private static RaceConfig raceConfig;
    private static List<JewelDef> jewels;
    private static List<DefenseDef> defenses;

    static {
        troops = load("config/troops.json",
                MAPPER.getTypeFactory().constructParametricType(List.class, TroopDef.class));
        formations = load("config/formations.json",
                MAPPER.getTypeFactory().constructParametricType(List.class, FormationDef.class));
        techs = load("config/techs.json",
                MAPPER.getTypeFactory().constructParametricType(List.class, TechDef.class));
        buildings = load("config/buildings.json",
                MAPPER.getTypeFactory().constructParametricType(List.class, BuildingDef.class));
        items = load("config/items.json",
                MAPPER.getTypeFactory().constructParametricType(List.class, ItemDef.class));
        signInConfig = load("config/signin.json", MAPPER.constructType(SignInConfig.class));
        phantomConfig = load("config/phantom.json", MAPPER.constructType(PhantomConfig.class));
        raceConfig = load("config/races.json", MAPPER.constructType(RaceConfig.class));
        jewels = load("config/jewels.json",
                MAPPER.getTypeFactory().constructParametricType(List.class, JewelDef.class));
        defenses = load("config/defenses.json",
                MAPPER.getTypeFactory().constructParametricType(List.class, DefenseDef.class));
    }

    private static <T> T load(String path, com.fasterxml.jackson.databind.JavaType type) {
        try (InputStream in = GameConfigHolder.class.getClassLoader().getResourceAsStream(path)) {
            if (in == null) {
                throw new IllegalStateException("config 缺失: " + path);
            }
            return MAPPER.readValue(in, type);
        } catch (IOException e) {
            throw new IllegalStateException("config 解析失败: " + path, e);
        }
    }

    public static String version() { return CONFIG_VERSION; }

    public static List<TroopDef> troops() { return troops; }

    public static TroopDef troop(int id) {
        return troops.stream().filter(t -> t.id == id).findFirst()
                .orElseThrow(() -> new IllegalArgumentException("未知兵种: " + id));
    }

    public static List<FormationDef> formations() { return formations; }

    public static FormationDef formation(int id) {
        return formations.stream().filter(f -> f.id == id).findFirst()
                .orElseThrow(() -> new IllegalArgumentException("未知阵法: " + id));
    }

    public static List<TechDef> techs() { return techs; }

    public static TechDef tech(int id) {
        return techs.stream().filter(t -> t.id == id).findFirst()
                .orElseThrow(() -> new IllegalArgumentException("未知科技: " + id));
    }

    public static List<BuildingDef> buildings() { return buildings; }

    public static BuildingDef building(int id) {
        return buildings.stream().filter(b -> b.id == id).findFirst()
                .orElseThrow(() -> new IllegalArgumentException("未知建筑: " + id));
    }

    public static List<ItemDef> items() { return items; }

    public static ItemDef item(int id) {
        return items.stream().filter(i -> i.id == id).findFirst()
                .orElseThrow(() -> new IllegalArgumentException("未知道具: " + id));
    }

    public static SignInConfig signInConfig() { return signInConfig; }

    public static PhantomConfig phantomConfig() { return phantomConfig; }

    public static RaceConfig raceConfig() { return raceConfig; }

    public static RaceDef race(int id) {
        if (raceConfig == null || raceConfig.races == null) return null;
        return raceConfig.races.stream().filter(r -> r.id == id).findFirst().orElse(null);
    }

    public static List<DefenseDef> defenses() { return defenses; }

    public static DefenseDef defense(int id) {
        return defenses.stream().filter(d -> d.id == id).findFirst()
                .orElseThrow(() -> new IllegalArgumentException("未知城防武器: " + id));
    }

    public static List<JewelDef> jewels() { return jewels; }

    public static JewelDef jewel(int id) {
        return jewels.stream().filter(j -> j.id == id).findFirst()
                .orElseThrow(() -> new IllegalArgumentException("未知珠宝: " + id));
    }

    /** 克制系数矩阵查询：attacker 阵法对 defender 阵法（大克 ×1.10 / 小克 ×1.05，等级不影响系数） */
    public static double counterFactor(int attackerFormationId, int defenderFormationId) {
        FormationDef f = formation(attackerFormationId);
        if (f == null || f.bigCounter == null) return 1.0;
        if (f.bigCounter.contains(defenderFormationId)) return 1.10;
        if (f.smallCounter != null && f.smallCounter.contains(defenderFormationId)) return 1.05;
        return 1.0;
    }
}
