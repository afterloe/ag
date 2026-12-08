package com.ag.domain.battle;

import com.ag.config.GameConfigHolder;

import java.util.*;
import java.util.concurrent.ThreadLocalRandom;

/**
 * 一维战场战斗引擎（09-战斗系统 / 阵法系统 / 城防战规则 / 07 §5.3 技能）。
 *
 * 核心口径（全部按文档公式）：
 * - 战场长度 L = 最远射程(未加成，含城防 R) + 进攻方最快速度 + 防守方最快速度 + 1；
 * - 加成后基础四维在战前准备一次性折算（军官×科技×阵法，6.1 乘法叠加）；
 * - 单兵真实伤害 = max(0, 攻击 × 距离 × 技能 × 暴击 − 目标单兵护甲)；总伤害 = 单兵真实 × 攻击方兵数 × 类型加成 × 阵法克制；
 * - 护甲按单兵结算、不乘防守方兵数；损失兵数 = 总伤害 ÷ 加成后血量（向下取整）；
 * - 溅射：歼灭主目标后溢出 ×50% 打最近敌军（城墙除外），不再判闪避/暴击；
 * - 技能：A 组第 1/4/7…回合爆发、B 组前 3 回合持续、C 组窗口内每回合判定、还击全程被动；
 * - 每个动作产出结构化事件（移动/攻击/反击/溅射/技能），供战报逐回合演练展示。
 */
public class BattleEngine {

    /** 生命强化科技系数（10.5.5 表，等级 → 倍率） */
    private static final double[] HP_TECH = {1, 1.08, 1.16, 1.25, 1.37, 1.52, 1.71, 1.95, 2.25, 2.60, 3.00};

    /** 无限耐久判定阈值：城墙耐久达到该量级视为「无限血」（域外幻影躯体）。 */
    protected static final double INFINITE_HP = 1e11;

    /** 白热化：第 28 回合起，每回合双方攻击 +10%、防御 -10%（逐回合叠乘）。 */
    private static final int HEAT_FROM_ROUND = 28;
    private static final double HEAT_ATK_MULT = 1.10;
    private static final double HEAT_ARMOR_MULT = 0.90;

    // ---------------------------------------------------------------- 战斗单位

    protected static class BUnit {
        String sideName;            // 进攻方 / 防守方
        String name;                // 兵种全名 / 城防武器名（内部判定用）
        String label;               // 展示名（活动专用，默认同 name）
        int troopType;              // 兵种 id（城防武器 = -1）
        long count;                 // 当前兵数
        long startCount;
        double startHp;             // 城墙：开场总耐久
        double pos;
        double atk, armor, speed, hp, range;  // 加成后
        // 属性分解用：基础值与军官/科技/阵法倍率（战前准备一次性折算）
        double baseAtk, baseArmor, baseSpeed, baseHp, baseRange;
        double officerAtkMult = 1, techAtkMult = 1, formationAtkMult = 1;
        double officerArmorMult = 1, techArmorMult = 1, formationArmorMult = 1;
        double officerSpeedMult = 1, techSpeedMult = 1, formationSpeedMult = 1;
        double techHpMult = 1, formationHpMult = 1;
        double techRangeMult = 1, formationRangeAdd = 0;
        double raceAttrMult = 1, raceRangeMult = 1; // 种族加成（面板展示用）
        double vsGround, vsAir, vsSea, vsFort;
        boolean truck;              // 卡车不推进
        boolean movable;            // 速度 > 0
        boolean defenseWeapon;      // 城防武器（固定射程、最后出手）
        double initiative;          // 行动排序速度

        double totalHp() { return hp * count; }
        double totalArmor() { return armor * count; }
    }

    protected final List<BUnit> units = new ArrayList<>();
    private final Random rnd = new Random();           // 种子可控（同种子同战报，TC-API-005）
    protected double L;                                  // 战场长度
    protected BUnit wall;                                // 城墙（可空）
    private BattleSnapshot snap;
    private long seed;
    private int roundNo;
    private boolean finished;
    private String finishedWinner;
    private int finishedRound;
    private Map<String, Command> commands = Map.of();
    private final List<Map<String, Object>> roundLog = new ArrayList<>();

    /** 观战指挥：按“进攻方/防守方:兵种id”下发；战术动作 HOLD/BACK/TARGET。 */
    public static class Command {
        public Integer troopType;   // 指挥的己方兵种 id
        public String action;       // null/ADVANCE、HOLD、BACK、TARGET
        public Integer targetType;  // TARGET 时指定敌方兵种 id
    }

    private static final String[] SKILLS = {
            "势如破竹", "固若金汤", "要塞齐射", "军魂不灭", "制空", "锋线突击", "舰阵",
            "一击致命", "连战", "闪转腾挪", "还击", "明察秋毫"
    };
    private static final String[] SKILL_ROMAN = {"I", "II", "III"};

    // ---------------------------------------------------------------- 对外结果

    public static class Result {
        public String winner;               // ATTACKER / DEFENDER / DRAW
        public int totalRounds;
        public Map<Integer, Long> attackerLossByType = new TreeMap<>();
        public Map<Integer, Long> defenderLossByType = new TreeMap<>();
        public Map<String, Object> battlefield;   // 战场初始化信息
        public List<Map<String, Object>> panels;  // 双方加成后面板（含分解）
        public List<Map<String, Object>> rounds;  // 逐回合演练事件
        public List<Map<String, Object>> lossReport; // 战损报告
    }

    // ---------------------------------------------------------------- 主流程

    public Result fight(BattleSnapshot snap, long seed) {
        init(snap, seed);
        while (!finished && roundNo < snap.maxRounds) {
            step(Map.of());
        }
        if (!finished) finish("DRAW", roundNo);
        return result();
    }

    /** 初始化战斗（不推进回合），供实时观战/分步结算复用。 */
    public void init(BattleSnapshot snap, long seed) {
        this.snap = snap;
        this.seed = seed;
        java.util.Random r0 = seed == 0 ? new java.util.Random() : new java.util.Random(seed);
        rnd.setSeed(r0.nextLong());
        units.clear();
        roundLog.clear();
        roundNo = 0;
        finished = false;
        finishedWinner = null;
        finishedRound = 0;
        commands = Map.of();

        prepareSide(snap.attacker, "进攻方", true);
        prepareSide(snap.defender, "防守方", false);
        // 用加成后的射程/速度算长度：保证进攻方首回合最多只能移动一次，
        // 不会出现“移动后立刻开打”；防守方仍可在敌方推进后依靠自身射程/速度反击。
        L = maxRangeBuffed() + maxSpeedBuffed("进攻方") + maxSpeedBuffed("防守方") + 1;
        for (BUnit u : units) if (u.sideName.equals("进攻方")) u.pos = L;
    }

    /** 推进一个回合；commands 是本回合下发的指挥（key=“进攻方:兵种id”）。 */
    public Map<String, Object> step(Map<String, Command> cmds) {
        if (finished) return null;
        commands = cmds == null ? Map.of() : cmds;
        if (roundNo >= snap.maxRounds) {
            finish("DRAW", roundNo);
            return null;
        }
        roundNo++;
        currentRound = roundNo;
        Map<String, Object> rd = new LinkedHashMap<>();
        rd.put("round", roundNo);
        List<String> declarations = skillDeclarations(roundNo);
        rd.put("declarations", declarations);
        applyHeat(rd, declarations);
        List<Map<String, Object>> actions = new ArrayList<>();
        rd.put("actions", actions);

        List<BUnit> order = new ArrayList<>();
        for (BUnit u : units) if (u.count > 0 && !u.defenseWeapon) order.add(u);
        order.sort((a, b) -> {
            int c = Double.compare(b.initiative, a.initiative);
            if (c != 0) return c;
            return a.sideName.equals("进攻方") ? -1 : 1;
        });
        List<BUnit> defenses = new ArrayList<>();
        for (BUnit u : units) if (u.count > 0 && u.defenseWeapon) defenses.add(u);

        for (BUnit u : order) {
            if (u.count <= 0) continue;
            if (wall != null && u == wall) continue;
            act(u, actions);
            String w = checkEnd();
            if (w != null) {
                rd.put("endState", endState());
                finish(w, roundNo);
                roundLog.add(rd);
                return rd;
            }
        }
        for (BUnit u : defenses) {
            if (u.count <= 0) continue;
            actDefense(u, actions);
            String w = checkEnd();
            if (w != null) {
                rd.put("endState", endState());
                finish(w, roundNo);
                roundLog.add(rd);
                return rd;
            }
        }
        rd.put("endState", endState());
        roundLog.add(rd);
        return rd;
    }

    /** 第 28 回合起白热化：每回合双方攻击 +10%、防御 -10%，逐回合叠乘。 */
    private void applyHeat(Map<String, Object> rd, List<String> declarations) {
        if (roundNo < HEAT_FROM_ROUND) return;
        int stacks = roundNo - HEAT_FROM_ROUND + 1;
        for (BUnit u : units) {
            if (u.count <= 0) continue;
            u.atk *= HEAT_ATK_MULT;
            u.armor *= HEAT_ARMOR_MULT;
        }
        rd.put("heat", Map.of("round", roundNo, "stacks", stacks,
                "atkMult", Math.round(Math.pow(HEAT_ATK_MULT, stacks) * 1000) / 1000.0,
                "armorMult", Math.round(Math.pow(HEAT_ARMOR_MULT, stacks) * 1000) / 1000.0));
        if (roundNo == HEAT_FROM_ROUND) {
            declarations.add("第28回合起进入白热化：每回合双方攻击 +10%、防御 -10%，回合越久差距越大。");
        }
    }

    private void finish(String winner, int rounds) {
        finished = true;
        finishedWinner = winner;
        finishedRound = rounds;
    }

    /** 当前战斗结果（战斗未结束时也可生成阶段性结果）。 */
    public Result result() {
        Result r = new Result();
        r.battlefield = battlefieldInfo();
        r.panels = panels();
        r.rounds = new ArrayList<>(roundLog);
        r.winner = finishedWinner == null ? "DRAW" : finishedWinner;
        r.totalRounds = finishedRound;
        r.lossReport = lossReport();
        for (BUnit u : units) {
            if (u.troopType < 0) continue;
            long loss = u.startCount - u.count;
            if (loss > 0) {
                if (u.sideName.equals("进攻方")) r.attackerLossByType.merge(u.troopType, loss, Long::sum);
                else r.defenderLossByType.merge(u.troopType, loss, Long::sum);
            }
        }
        return r;
    }

    public boolean isFinished() { return finished; }
    public String winner() { return finishedWinner; }
    public int currentRoundNo() { return roundNo; }

    /** 观战状态：当前回合、双方存活、位置、战场事件。 */
    public Map<String, Object> state() {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("round", roundNo);
        m.put("maxRounds", snap.maxRounds);
        m.put("finished", finished);
        m.put("winner", finishedWinner);
        m.put("battlefield", battlefieldInfo());
        m.put("units", liveUnits());
        Map<String, Object> w = new LinkedHashMap<>();
        if (wall != null) {
            w.put("name", wall.label);
            w.put("label", wall.label);
            w.put("hp", Math.round(Math.max(0, wall.hp)));
            w.put("startHp", Math.round(wall.startHp));
            w.put("infinite", wall.startHp >= INFINITE_HP);
            w.put("armor", round2(wall.armor));
            w.put("count", wall.count);
        }
        m.put("wall", w);
        m.put("rounds", roundLog);
        m.put("panels", panels());
        m.put("heatStacks", Math.max(0, roundNo - (HEAT_FROM_ROUND - 1)));
        m.put("heatActive", roundNo >= HEAT_FROM_ROUND);
        return m;
    }

    private List<Map<String, Object>> liveUnits() {
        List<Map<String, Object>> out = new ArrayList<>();
        for (BUnit u : units) {
            if (u == wall) continue;
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("side", u.sideName);
            m.put("name", u.label);
            m.put("label", u.label);
            m.put("troopType", u.troopType);
            m.put("count", u.count);
            m.put("startCount", u.startCount);
            m.put("pos", round2(u.pos));
            m.put("hp", round2(u.hp));
            m.put("armor", round2(u.armor));
            m.put("atk", round2(u.atk));
            m.put("speed", round2(u.speed));
            m.put("range", round2(u.range));
            m.put("defenseWeapon", u.defenseWeapon);
            m.put("alive", u.count > 0);
            out.add(m);
        }
        return out;
    }

    /** 结束条件（09 §8）：攻方全灭 / 征服三条件 / 平局由外层回合上限控制 */
    private String checkEnd() {
        boolean atkAlive = units.stream().anyMatch(u -> u.count > 0 && u.sideName.equals("进攻方"));
        if (!atkAlive) return "DEFENDER";
        boolean troopsAlive = units.stream().anyMatch(u -> u.count > 0 && u.sideName.equals("防守方")
                && !u.defenseWeapon && !"城墙".equals(u.name)); // 城墙不计入守军存活（耐久单独判定）
        boolean defenseAlive = units.stream().anyMatch(u -> u.count > 0 && u.defenseWeapon);
        if (snap.conquest) {
            // 征服成功：守军清空 + 城防清空 + 城墙归零（09 城防战规则）
            if (!troopsAlive && !defenseAlive && (wall == null || wall.hp <= 0)) return "ATTACKER";
        } else {
            if (!troopsAlive && !defenseAlive) return "ATTACKER";
        }
        return null;
    }

    // ---------------------------------------------------------------- 战前准备

    protected void prepareSide(BattleSnapshot.Side s, String sideName, boolean isAttacker) {
        GameConfigHolder.FormationDef f = formation(s.formationId);
        Map<String, Object> fb = formationBonus(f, s.formationLevel);
        GameConfigHolder.RaceDef race = raceOf(sideName); // 种族随快照冻结，无种族时全部系数为 1
        int techAtk = tech(s, "武器"), techAr = tech(s, "装甲"), techRg = tech(s, "火控"),
                techSp = tech(s, "推进"), techHp = tech(s, "生命");
        BattleSnapshot.Officer of = s.officer;
        double oMil = of != null ? of.mil : 0, oSch = of != null ? of.scholar : 0, oLogi = of != null ? of.logi : 0;

        double maxUnbuffedSpeed = 0;
        for (BattleSnapshot.Unit su : s.units) {
            GameConfigHolder.TroopDef t = GameConfigHolder.troop(su.troopType);
            if (t == null) continue;
            double raceAttr = race != null && t.category != null && t.category.equals(race.branch)
                    ? race.branchAttrMult : 1.0; // 陆/海/空对应系全属性 +5%
            double raceRange = race == null ? 1.0 : race.rangeMult; // 夜兔全军射程 +5%
            // 活动可覆盖基础属性（域外幻影用玩家原始兵种属性平均）；null 时保持原兵种配置。
            double baseAtk = su.atkOverride != null ? su.atkOverride : t.atk;
            double baseArmor = su.armorOverride != null ? su.armorOverride : t.armor;
            double baseSpeed = su.speedOverride != null ? su.speedOverride : t.speed;
            double baseHp = su.hpOverride != null ? su.hpOverride : t.hp;
            double baseRange = su.rangeOverride != null ? su.rangeOverride : t.range;
            BUnit u = new BUnit();
            u.sideName = sideName;
            u.name = t.name;
            u.label = su.label != null ? su.label : t.name;
            u.troopType = su.troopType;
            u.count = su.count;
            u.startCount = su.count;
            u.pos = isAttacker ? Double.NaN : 0; // 进攻方 pos 在 L 算定后统一赋值
            boolean truck = "卡车".equals(t.name);
            u.truck = truck;
            u.movable = baseSpeed > 0;
            u.vsGround = su.vsGroundOverride != null ? su.vsGroundOverride : t.vsGround;
            u.vsAir = su.vsAirOverride != null ? su.vsAirOverride : t.vsAir;
            u.vsSea = su.vsSeaOverride != null ? su.vsSeaOverride : t.vsSea;
            u.vsFort = su.vsFortOverride != null ? su.vsFortOverride : t.vsFort;
            // 加成后四维（09 战前准备：军官 × 科技 × 阵法，6.1 乘法叠加）
            u.baseAtk = baseAtk; u.baseArmor = baseArmor; u.baseSpeed = baseSpeed;
            u.baseHp = baseHp; u.baseRange = baseRange;
            u.raceAttrMult = raceAttr; u.raceRangeMult = raceRange;
            u.officerAtkMult = 1 + oMil * 0.004;
            u.techAtkMult = 1 + 0.10 * techAtk;
            u.formationAtkMult = asD(fb.get("atk"));
            u.officerArmorMult = 1 + oSch * 0.004;
            u.techArmorMult = 1 + 0.10 * techAr;
            u.formationArmorMult = asD(fb.get("def"));
            u.officerSpeedMult = 1 + oLogi * 0.003;
            u.techSpeedMult = 1 + 0.10 * techSp;
            u.formationSpeedMult = asD(fb.get("speed"));
            u.techHpMult = HP_TECH[Math.min(10, techHp)];
            u.formationHpMult = asD(fb.get("hp"));
            u.techRangeMult = 1 + 0.10 * techRg;
            u.formationRangeAdd = asD(fb.get("range"));
            u.atk = baseAtk * raceAttr * u.officerAtkMult * u.techAtkMult * u.formationAtkMult;
            u.armor = baseArmor * raceAttr * u.officerArmorMult * u.techArmorMult * u.formationArmorMult;
            u.speed = baseSpeed * raceAttr * u.officerSpeedMult * u.techSpeedMult * u.formationSpeedMult;
            if (f != null && f.speedMod != null) u.speed *= (1 + f.speedMod);
            u.hp = baseHp * raceAttr * u.techHpMult * u.formationHpMult;
            u.range = baseRange * raceRange * u.techRangeMult + u.formationRangeAdd;
            u.initiative = u.speed * (1 + asD(fb.get("initiative")));
            if (u.movable && !truck) maxUnbuffedSpeed = Math.max(maxUnbuffedSpeed, baseSpeed);
            u.defenseWeapon = false;
            units.add(u);
        }
        // 城防武器（仅征服战/寇）：固定射程、血甲攻按单座 × 座数，不吃军官/科技/阵法
        if (s.defense != null) {
            for (BattleSnapshot.DefenseWeapon dw : s.defense) {
                BUnit u = new BUnit();
                u.sideName = sideName;
                u.name = dw.name;
                u.label = dw.name;
                u.troopType = -1;
                u.count = dw.count;
                u.startCount = dw.count;
                u.pos = 0;
                u.hp = dw.hp;
                u.armor = dw.armor;
                u.atk = dw.atk;
                u.range = dw.range;
                u.speed = 0;
                u.vsGround = dw.vsGround; u.vsAir = dw.vsAir; u.vsSea = dw.vsSea;
                u.vsFort = 0;
                u.movable = false;
                u.truck = true;         // 不推进
                u.defenseWeapon = true;
                units.add(u);
            }
        }
        // 城墙（征服战）：攻击 0、不行动、单座建筑不乘兵数、不参与溅射
        if (s.wallHp > 0) {
            wall = new BUnit();
            wall.sideName = sideName;
            wall.name = "城墙";
            wall.label = s.wallLabel != null ? s.wallLabel : "城墙";
            wall.troopType = -1;
            wall.count = 1;
            wall.startCount = 1;
            wall.startHp = s.wallHp;
            wall.pos = 0;
            wall.hp = s.wallHp;         // 城墙直接用总血量（单座建筑）
            wall.armor = s.wallArmor;
            wall.atk = 0;
            wall.range = 0;
            wall.movable = false;
            wall.truck = true;
            wall.defenseWeapon = false;
            wall.vsGround = 1; wall.vsAir = 1; wall.vsSea = 1; wall.vsFort = 1;
            units.add(wall);
        }
        // 进攻方初始 pos = L 在双方就绪后统一赋值（fight 主流程）
        if (!isAttacker) {
            // 占位避免未使用告警
        }
    }

    protected double maxRangeUnbuffed() {
        double m = 0;
        for (BUnit u : units) {
            GameConfigHolder.TroopDef t = u.troopType > 0 ? GameConfigHolder.troop(u.troopType) : null;
            if (t != null) m = Math.max(m, t.range);
        }
        // 城防武器射程 R 参与 max（04 表固定值）
        for (BUnit u : units) if (u.defenseWeapon) m = Math.max(m, u.range);
        return m;
    }

    protected double maxUnbuffedSpeedOther() {
        // 防守方最快速度（无机动单位按 0）
        double m = 0;
        for (BUnit u : units) {
            if (u.sideName.equals("防守方") && u.movable && !u.truck && u.troopType > 0) {
                m = Math.max(m, GameConfigHolder.troop(u.troopType).speed);
            }
        }
        return m;
    }

    protected double maxUnbuffedSpeedAttacker() {
        double m = 0;
        for (BUnit u : units) {
            if (u.sideName.equals("进攻方") && u.movable && !u.truck && u.troopType > 0) {
                m = Math.max(m, GameConfigHolder.troop(u.troopType).speed);
            }
        }
        return m;
    }

    /** 加成后最远射程（兵种/城防），用于战场长度，避免科技/阵法射程把首回合变成直接开打。 */
    protected double maxRangeBuffed() {
        double m = 0;
        for (BUnit u : units) {
            if (u.troopType > 0 || u.defenseWeapon) m = Math.max(m, u.range);
        }
        return m;
    }

    /** 加成后一方最快可移动单位速度（不含卡车）。 */
    protected double maxSpeedBuffed(String sideName) {
        double m = 0;
        for (BUnit u : units) {
            if (u.sideName.equals(sideName) && u.movable && !u.truck && u.troopType > 0) {
                m = Math.max(m, u.speed);
            }
        }
        return m;
    }

    private Map<String, Object> battlefieldInfo() {
        Map<String, Object> m = new LinkedHashMap<>();
        double maxRange = maxRangeBuffed(), atkSpeed = maxSpeedBuffed("进攻方"), defSpeed = maxSpeedBuffed("防守方");
        m.put("length", Math.round(L * 100) / 100.0);
        m.put("maxRange", round2(maxRange));
        m.put("attackerFastest", round2(atkSpeed));
        m.put("defenderFastest", round2(defSpeed));
        StringBuilder sb = new StringBuilder();
        sb.append("战场初始化完毕：一维战场长度 ").append(fmt(L))
                .append("（加成后最远射程 ").append(fmt(maxRange))
                .append(" + 进攻方最快速度 ").append(fmt(atkSpeed))
                .append(" + 防守方最快速度 ").append(fmt(defSpeed))
                .append(" + 1）。进攻方起点 ").append(fmt(L)).append("，防守方与城防武器起点 0。首回合进攻方不攻击。");
        GameConfigHolder.FormationDef fa = formation(snap.attacker.formationId);
        GameConfigHolder.FormationDef fd = formation(snap.defender.formationId);
        if (fa != null && fd != null && fa.bigCounter != null && fa.bigCounter.contains(fd.id)) {
            sb.append(" 阵法克制：进攻方【").append(fa.name).append("】大克防守方【").append(fd.name)
                    .append("】→ 进攻方全程伤害 ×1.10。");
        } else if (fa != null && fd != null && fa.smallCounter != null && fa.smallCounter.contains(fd.id)) {
            sb.append(" 阵法克制：进攻方【").append(fa.name).append("】小克防守方【").append(fd.name)
                    .append("】→ 进攻方全程伤害 ×1.05。");
        }
        appendFormationSummary(sb, snap.attacker, "进攻方");
        appendFormationSummary(sb, snap.defender, "防守方");
        sb.append(" 第28回合起进入白热化：每回合双方攻击 +10%、防御 -10%。");
        if (snap.defender.wallLabel != null) {
            sb.append(" 本场为域外黑洞：防守方「").append(snap.defender.name).append("」的")
                    .append(snap.defender.wallLabel).append("耐久无限、护甲 0，四肢清空后才能打到躯体；")
                    .append("打满 ").append(snap.maxRounds).append(" 回合仍有部队存活即成功。");
        } else if (snap.conquest) {
            sb.append(" 本场为征服战：需清空守军与城防武器并打穿城墙。");
        }
        m.put("note", sb.toString());
        return m;
    }

    /** 准备阶段阵法加成摘要，写进 battlefield.note，便于战前验算。 */
    private void appendFormationSummary(StringBuilder sb, BattleSnapshot.Side s, String label) {
        GameConfigHolder.FormationDef f = formation(s.formationId);
        if (f == null || s.formationLevel < 1) {
            sb.append(" ").append(label).append("阵法：普通（无额外加成）。");
            return;
        }
        Map<String, Object> fb = formationBonus(f, s.formationLevel);
        List<String> parts = new ArrayList<>();
        if (asD(fb.get("atk")) != 1.0) parts.add("攻击+" + pctPart(fb.get("atk")));
        if (asD(fb.get("def")) != 1.0) parts.add("防御+" + pctPart(fb.get("def")));
        if (asD(fb.get("hp")) != 1.0) parts.add("生命+" + pctPart(fb.get("hp")));
        if (asD(fb.get("speed")) != 1.0) parts.add("速度+" + pctPart(fb.get("speed")));
        if (asD(fb.get("initiative")) != 0) parts.add("出手+" + pctPart(1 + asD(fb.get("initiative"))));
        if (asD(fb.get("range")) != 0) parts.add("射程+" + fmt(asD(fb.get("range"))));
        sb.append(" ").append(label).append("阵法【").append(f.name).append("】Lv").append(s.formationLevel)
                .append("：").append(parts.isEmpty() ? "无额外加成" : String.join("、", parts)).append("。");
    }

    private String pctPart(Object multiplier) {
        return Math.round((asD(multiplier) - 1) * 100) + "%";
    }

    /** 双方加成后面板（含各项分解，供战报展示与兵种详情复盘） */
    private List<Map<String, Object>> panels() {
        List<Map<String, Object>> out = new ArrayList<>();
        for (BattleSnapshot.Side s : List.of(snap.attacker, snap.defender)) {
            String sideName = s == snap.attacker ? "进攻方" : "防守方";
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("side", sideName);
            m.put("name", s.name);
            if (s.officer != null) {
                m.put("officer", s.officer.name + "（军事" + s.officer.mil + "/学识" + s.officer.scholar
                        + "/后勤" + s.officer.logi + "）");
                m.put("officerName", s.officer.name);
                Map<String, Object> stats = new LinkedHashMap<>();
                stats.put("mil", s.officer.mil);
                stats.put("scholar", s.officer.scholar);
                stats.put("logi", s.officer.logi);
                m.put("officerStats", stats);
                List<Map<String, Object>> skills = new ArrayList<>();
                if (s.officer.skills != null) {
                    for (Map<String, Integer> sk : s.officer.skills) {
                        Map<String, Object> one = new LinkedHashMap<>();
                        one.put("id", sk.get("id"));
                        one.put("level", sk.get("level"));
                        skills.add(one);
                    }
                }
                m.put("officerSkills", skills);
            } else {
                m.put("officer", null);
                m.put("officerName", null);
                m.put("officerStats", null);
                m.put("officerSkills", List.of());
            }
            GameConfigHolder.FormationDef f = formation(s.formationId);
            m.put("formation", (f == null ? "普通" : f.name) + " " + s.formationLevel + "级");
            m.put("formationId", s.formationId);
            m.put("formationLevel", s.formationLevel);
            m.put("formationName", f == null ? "普通" : f.name);
            m.put("formationBonus", formationBonus(f, s.formationLevel));
            m.put("formationCounter", formationCounterInfo(sideName));
            GameConfigHolder.RaceDef sideRace = raceOf(sideName);
            m.put("raceId", s.raceId);
            m.put("raceName", sideRace == null ? null : sideRace.name);
            m.put("raceBonus", sideRace == null ? Map.of()
                    : Map.of("name", sideRace.name, "branch", sideRace.branchName,
                    "branchAttrMult", sideRace.branchAttrMult, "rangeMult", sideRace.rangeMult,
                    "critRateAdd", sideRace.critRateAdd, "dodgeRateAdd", sideRace.dodgeRateAdd,
                    "counters", sideRace.counterName, "finalDamageBonus", sideRace.finalDamageBonus));
            m.put("techs", s.techs == null ? Map.of() : s.techs);
            List<Map<String, Object>> us = new ArrayList<>();
            for (BattleSnapshot.Unit su : s.units) {
                GameConfigHolder.TroopDef t = GameConfigHolder.troop(su.troopType);
                if (t == null) continue;
                BUnit bu = units.stream().filter(u -> u.troopType == su.troopType && u.sideName.equals(sideName))
                        .findFirst().orElse(null);
                if (bu == null) continue;
                Map<String, Object> um = new LinkedHashMap<>();
                um.put("troopType", su.troopType);
                um.put("name", bu.label);
                um.put("label", bu.label);
                // 活动专属（如域外幻影）：只展示属性，不暴露具体兵种与加成分解。
                um.put("phantom", su.label != null);
                um.put("count", su.count);
                um.put("atk", round2(bu.atk));
                um.put("armor", round2(bu.armor));
                um.put("speed", round2(bu.speed));
                um.put("hp", round2(bu.hp));
                um.put("range", round2(bu.range));
                if (bu.raceAttrMult != 1.0 || bu.raceRangeMult != 1.0) {
                    um.put("raceBonus", Map.of("branchAttrMult", round2(bu.raceAttrMult),
                            "rangeMult", round2(bu.raceRangeMult)));
                }
                Map<String, Object> atkParts = statParts(bu.baseAtk, bu.raceAttrMult, bu.officerAtkMult, bu.techAtkMult, bu.formationAtkMult, bu.atk);
                Map<String, Object> armorParts = statParts(bu.baseArmor, bu.raceAttrMult, bu.officerArmorMult, bu.techArmorMult, bu.formationArmorMult, bu.armor);
                Map<String, Object> hpParts = statParts(bu.baseHp, bu.raceAttrMult, 1, bu.techHpMult, bu.formationHpMult, bu.hp);
                Map<String, Object> speedParts = statParts(bu.baseSpeed, bu.raceAttrMult, bu.officerSpeedMult, bu.techSpeedMult, bu.formationSpeedMult, bu.speed);
                Map<String, Object> rangeParts = rangeParts(bu.baseRange, bu.raceRangeMult, bu.techRangeMult, bu.formationRangeAdd, bu.range);
                um.put("atkParts", atkParts);
                um.put("atkFormula", statFormula("攻击", atkParts));
                um.put("armorParts", armorParts);
                um.put("hpParts", hpParts);
                um.put("speedParts", speedParts);
                um.put("rangeParts", rangeParts);
                um.put("breakdown", Map.of(
                        "atk", statFormula("攻击", atkParts),
                        "base", Map.of("atk", t.atk, "armor", t.armor, "speed", t.speed, "hp", t.hp, "range", t.range),
                        "atkParts", atkParts,
                        "armorFormula", statFormula("装甲", armorParts),
                        "hpFormula", statFormula("生命", hpParts),
                        "speedFormula", statFormula("速度", speedParts),
                        "rangeFormula", rangeFormula(rangeParts)));
                us.add(um);
            }
            m.put("units", us);
            if (s.defense != null && !s.defense.isEmpty()) {
                List<Map<String, Object>> ds = new ArrayList<>();
                for (BattleSnapshot.DefenseWeapon dw : s.defense) {
                    ds.add(Map.of("name", dw.name, "count", dw.count, "hp", dw.hp, "armor", dw.armor,
                            "atk", dw.atk, "range", dw.range));
                }
                m.put("defense", ds);
            }
            if (s.wallHp > 0) {
                Map<String, Object> wm = new LinkedHashMap<>();
                wm.put("hp", s.wallHp);
                wm.put("armor", s.wallArmor);
                wm.put("label", s.wallLabel != null ? s.wallLabel : "城墙");
                wm.put("infinite", s.wallHp >= INFINITE_HP);
                m.put("wall", wm);
            }
            out.add(m);
        }
        return out;
    }

    /** 一项属性的分解：基础 + 种族 + 军官 + 科技 + 阵法 = 最终（贡献按乘法顺序折算成绝对值）。 */
    private Map<String, Object> statParts(double base, double raceMult, double officerMult, double techMult,
                                          double formationMult, double finalValue) {
        double racePart = base * (raceMult - 1);
        double officerPart = base * raceMult * (officerMult - 1);
        double techPart = base * raceMult * officerMult * (techMult - 1);
        double formationPart = finalValue - base - racePart - officerPart - techPart;
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("base", round2(base));
        m.put("race", round2(racePart));
        m.put("officer", round2(officerPart));
        m.put("tech", round2(techPart));
        m.put("formation", round2(formationPart));
        m.put("final", round2(finalValue));
        return m;
    }

    private Map<String, Object> rangeParts(double base, double raceMult, double techMult, double formationAdd, double finalValue) {
        double racePart = base * (raceMult - 1);
        double techPart = base * raceMult * (techMult - 1);
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("base", round2(base));
        m.put("race", round2(racePart));
        m.put("officer", 0.0);
        m.put("tech", round2(techPart));
        m.put("formation", round2(formationAdd));
        m.put("final", round2(finalValue));
        return m;
    }

    private String statFormula(String label, Map<String, Object> p) {
        return label + " " + fmt(asD(p.get("base")))
                + "（基础） + " + fmt(asD(p.get("race"))) + "（种族） + "
                + fmt(asD(p.get("officer"))) + "（军官） + "
                + fmt(asD(p.get("tech"))) + "（科技） + "
                + fmt(asD(p.get("formation"))) + "（阵法） = "
                + fmt(asD(p.get("final")));
    }

    private String rangeFormula(Map<String, Object> p) {
        return "射程 " + fmt(asD(p.get("base"))) + "（基础） + "
                + fmt(asD(p.get("race"))) + "（种族） + "
                + fmt(asD(p.get("tech"))) + "（火控科技） + "
                + fmt(asD(p.get("formation"))) + "（阵法） = "
                + fmt(asD(p.get("final")));
    }

    /** 当前方阵法对另一方阵法的克制关系（单向，给战报面板展示）。 */
    private Map<String, Object> formationCounterInfo(String sideName) {
        BattleSnapshot.Side self = "进攻方".equals(sideName) ? snap.attacker : snap.defender;
        BattleSnapshot.Side other = "进攻方".equals(sideName) ? snap.defender : snap.attacker;
        GameConfigHolder.FormationDef fa = formation(self.formationId);
        GameConfigHolder.FormationDef fd = formation(other.formationId);
        String target = fd == null ? "普通" : fd.name;
        if (fa == null || fd == null) {
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("mult", 1.0);
            m.put("kind", "无");
            m.put("target", target);
            return m;
        }
        double mult = 1.0;
        String kind = "无";
        if (fa.bigCounter != null && fa.bigCounter.contains(fd.id)) { mult = 1.10; kind = "大克"; }
        else if (fa.smallCounter != null && fa.smallCounter.contains(fd.id)) { mult = 1.05; kind = "小克"; }
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("mult", mult);
        m.put("kind", kind);
        m.put("target", target);
        return m;
    }

    private List<Map<String, Object>> lossReport() {
        List<Map<String, Object>> out = new ArrayList<>();
        for (String sideName : List.of("进攻方", "防守方")) {
            List<Map<String, Object>> lines = new ArrayList<>();
            for (BUnit u : units) {
                if (!u.sideName.equals(sideName)) continue;
                // 城墙单独用耐久展示，不能按兵数展示；城防武器按座数展示，单位战损不隐藏。
                if (u == wall) {
                    Map<String, Object> line = new LinkedHashMap<>();
                    line.put("kind", "wall");
                    line.put("name", u.label);
                    line.put("label", u.label);
                    line.put("startHp", Math.round(u.startHp));
                    line.put("endHp", Math.round(Math.max(0, u.hp)));
                    line.put("infinite", u.startHp >= INFINITE_HP);
                    line.put("armor", round2(u.armor));
                    lines.add(line);
                    continue;
                }
                if (u.defenseWeapon) {
                    Map<String, Object> line = new LinkedHashMap<>();
                    line.put("kind", "defense");
                    line.put("name", u.label);
                    line.put("start", u.startCount);
                    line.put("end", Math.max(0, u.count));
                    line.put("armor", round2(u.armor));
                    lines.add(line);
                    continue;
                }
                if (u.startCount > 0) {
                    Map<String, Object> line = new LinkedHashMap<>();
                    line.put("kind", "troop");
                    line.put("troopType", u.troopType);
                    line.put("name", u.label);
                    line.put("label", u.label);
                    line.put("start", u.startCount);
                    line.put("end", Math.max(0, u.count));
                    lines.add(line);
                }
            }
            if (!lines.isEmpty()) out.add(Map.of("side", sideName, "lines", lines));
        }
        return out;
    }

    /**
     * 活动专用钩子：身体（城墙）被命中后的附加规则（域外黑洞「反震」）。
     * 默认实现为空，普通战斗行为完全不变。
     */
    protected void onBodyHit(BUnit attacker, BUnit body, double real, Map<String, Object> action) { }

    // ---------------------------------------------------------------- 技能（07 §5.3）

    private Map<Integer, List<Map<String, Integer>>> skillsOf(String sideName) {
        BattleSnapshot.Side s = sideName.equals("进攻方") ? snap.attacker : snap.defender;
        Map<Integer, List<Map<String, Integer>>> out = new HashMap<>();
        if (s.officer != null && s.officer.skills != null) {
            for (Map<String, Integer> sk : s.officer.skills) {
                out.computeIfAbsent(sk.get("level"), k -> new ArrayList<>()).add(sk);
            }
        }
        return out;
    }

    private List<String> skillDeclarations(int round) {
        List<String> out = new ArrayList<>();
        for (String sideName : List.of("进攻方", "防守方")) {
            BattleSnapshot.Side s = sideName.equals("进攻方") ? snap.attacker : snap.defender;
            if (s.officer == null || s.officer.skills == null) continue;
            for (Map<String, Integer> sk : s.officer.skills) {
                int id = sk.get("id"), lv = sk.get("level");
                String roman = SKILL_ROMAN[Math.min(2, Math.max(0, lv - 1))];
                switch (id) {
                    case 1 -> { // 势如破竹：第 1/4/7…回合，全军攻击 +5/10/30%
                        if ((round - 1) % 3 == 0) {
                            out.add("第" + cnRound(round) + "回合 " + sideName + "军官" + s.officer.name
                                    + "发动技能【势如破竹】" + roman + "：" + sideName + "全军攻击 +"
                                    + skillPct(id, lv) + "%（本回合生效，每3回合爆发1次）");
                        }
                    }
                    case 2 -> { // 固若金汤
                        if ((round - 1) % 3 == 0) {
                            out.add("第" + cnRound(round) + "回合 " + sideName + "军官" + s.officer.name
                                    + "发动技能【固若金汤】" + roman + "：" + sideName + "全军防御 +"
                                    + skillPct(id, lv) + "%（本回合生效）");
                        }
                    }
                    case 4 -> { // 军魂不灭
                        if ((round - 1) % 3 == 0) {
                            out.add("第" + cnRound(round) + "回合 " + sideName + "军官" + s.officer.name
                                    + "发动技能【军魂不灭】" + roman + "：" + sideName + "部队战损 −"
                                    + skillPct(id, lv) + "（本回合生效）");
                        }
                    }
                    case 5, 6, 7 -> { // B 组：前 3 回合持续
                        if (round == 1) {
                            out.add("第1回合 " + sideName + "军官" + s.officer.name + "发动技能【"
                                    + SKILLS[id - 1] + "】" + roman + "：前 3 回合生效（速度 +"
                                    + (lv * 10) + "%、附加属性 +5%）");
                        }
                    }
                    case 8, 9, 10 -> { // C 组：等级回合窗口，每回合判定
                        if (round <= lv) {
                            out.add("第" + cnRound(round) + "回合 " + sideName + "军官" + s.officer.name
                                    + "的【" + SKILLS[id - 1] + "】" + roman + "进入第 " + round + "/" + lv
                                    + " 回合窗口，按 " + triggerPct(id, lv) + "% 判定本回合是否触发");
                        }
                    }
                    case 11 -> { // 还击：全程被动
                        if (round == 1) {
                            out.add(sideName + "军官" + s.officer.name + "持有全程被动【还击】" + roman
                                    + "：受到伤害时必定反击，反击伤害 ×" + counterCoef(lv));
                        }
                    }
                    default -> { }
                }
            }
        }
        return out;
    }

    private String cnRound(int r) {
        return String.valueOf(r);
    }

    private int skillPct(int id, int lv) {
        return switch (id) {
            case 1, 2 -> lv == 1 ? 5 : lv == 2 ? 10 : 30;
            case 4 -> lv == 1 ? 5 : lv == 2 ? 10 : 20;
            default -> 0;
        };
    }

    private int triggerPct(int id, int lv) {
        return switch (id) {
            case 8 -> lv == 1 ? 20 : lv == 2 ? 40 : 60;   // 一击致命
            case 9 -> lv == 1 ? 10 : lv == 2 ? 20 : 30;   // 连战
            case 10 -> lv == 1 ? 10 : lv == 2 ? 20 : 30;  // 闪转腾挪
            default -> 0;
        };
    }

    private double counterCoef(int lv) {
        return lv == 1 ? 0.6 : lv == 2 ? 0.8 : 1.0;
    }

    /** 本回合该侧 A 组技能系数（攻击/防御/减损） */
    private double skillAtkMult(String sideName, int round) {
        for (Map<String, Integer> sk : skillsFlat(sideName)) {
            if (sk.get("id") == 1 && (round - 1) % 3 == 0) return 1 + skillPct(1, sk.get("level")) / 100.0;
        }
        return 1.0;
    }

    private double skillDefMult(String sideName, int round) {
        for (Map<String, Integer> sk : skillsFlat(sideName)) {
            if (sk.get("id") == 2 && (round - 1) % 3 == 0) return 1 + skillPct(2, sk.get("level")) / 100.0;
        }
        return 1.0;
    }

    private double skillLossReduce(String sideName, int round) {
        for (Map<String, Integer> sk : skillsFlat(sideName)) {
            if (sk.get("id") == 4 && (round - 1) % 3 == 0) return skillPct(4, sk.get("level")) / 100.0;
        }
        return 0.0;
    }

    /** B 组：前 3 回合对对应兵种系的速度/攻击/防御加成（返回 null 表示无） */
    private double[] bGroupBonus(String sideName, String category, int round) {
        if (round > 3) return null;
        int wantId = category.equals("air") ? 5 : category.equals("land") ? 6 : category.equals("sea") ? 7 : -1;
        for (Map<String, Integer> sk : skillsFlat(sideName)) {
            if (sk.get("id") == wantId) {
                int lv = sk.get("level");
                return new double[]{1 + lv * 0.10, 1.05}; // [速度系数, 攻/防附加系数]
            }
        }
        return null;
    }

    private double bGroupDefBonus(String sideName, String category, int round) {
        if (round > 3) return 1.0;
        int wantId = category.equals("sea") ? 7 : -1; // 舰阵：海军防御 +5%
        for (Map<String, Integer> sk : skillsFlat(sideName)) {
            if (sk.get("id") == wantId) return 1.05;
        }
        return 1.0;
    }

    private List<Map<String, Integer>> skillsFlat(String sideName) {
        BattleSnapshot.Side s = sideName.equals("进攻方") ? snap.attacker : snap.defender;
        return s.officer != null && s.officer.skills != null ? s.officer.skills : List.of();
    }

    // ---------------------------------------------------------------- 行动

    private void act(BUnit u, List<Map<String, Object>> actions) {
        int round = currentRound;
        Command cmd = commands.get(u.sideName + ":" + u.troopType);
        String cmdAction = cmd != null && cmd.action != null ? cmd.action : "ADVANCE";
        Integer preferred = cmd != null ? cmd.targetType : null;
        double myRange = u.range * bGroupRangeFix(u, round);

        // 射程保持：当前已有可攻击目标且距离衰减 >= 0.9 时，不主动贴近。
        // 城防武器/城墙属于“贴脸目标”，不享受风筝，必须推进到面前。
        BUnit inRange = chooseTarget(u, preferred, myRange);
        boolean kiteHold = inRange != null && inRange.troopType > 0
                && shotDecay(u, inRange, myRange) >= 0.9;

        Map<String, Object> move = null;
        if (u.movable && !u.truck && !"HOLD".equals(cmdAction)) {
            double sp = u.speed;
            // B 组速度加成（前 3 回合，按兵种系）
            double[] bg = bGroupBonus(u.sideName, categoryOf(u.troopType), round);
            if (bg != null) sp *= bg[0];
            if ("BACK".equals(cmdAction)) {
                double np = u.sideName.equals("进攻方") ? u.pos + sp : u.pos - sp;
                np = Math.max(0, Math.min(L, np));
                if (np != u.pos) move = moveEvent(u, np);
            } else if (!kiteHold) {
                BUnit aim = chooseMoveTarget(u, preferred);
                if (aim != null) {
                    // 远程单位停在射程的 75% 处；城墙/城防贴脸（desired=0）。
                    double desired = aim.troopType < 0 ? 0 : Math.max(0, myRange * 0.75);
                    double np;
                    if (u.sideName.equals("进攻方")) {
                        np = Math.max(aim.pos + desired, u.pos - sp);
                        np = Math.min(u.pos, np); // 已进入理想距离则不再推进
                    } else {
                        np = Math.min(aim.pos - desired, u.pos + sp);
                        np = Math.max(u.pos, np); // 防守方同理不后退贴近
                    }
                    np = Math.max(0, Math.min(L, np));
                    if (np != u.pos) move = moveEvent(u, np);
                }
            }
        }

        // 2) 目标选择：普通守军优先于城防武器，城防武器优先于城墙；城墙被击穿后不再成为目标。
        //    同优先级仍按类型加成最高 → 总血量最低。指定攻击只接受该兵种。
        BUnit target = chooseTarget(u, preferred, myRange);

        Map<String, Object> a = new LinkedHashMap<>();
        a.put("actor", u.sideName + "·" + u.label);
        a.put("pos", round2(u.pos));
        if (cmd != null) a.put("command", cmdAction + (preferred != null ? "→" + preferred : ""));
        if (move != null) a.put("move", move);
        if (kiteHold && move == null) a.put("hold", "射程保持（距离衰减≥0.9）");
        if (target == null) {
            a.put("action", "HOLD".equals(cmdAction) ? "待机" : (preferred != null ? "移动（指定目标不在射程）" : "移动"));
            actions.add(a);
            return;
        }
        // 首回合进攻方只进入战场，不主动攻击；防守方可在敌方推进后依靠射程/速度开火。
        if (round == 1 && u.sideName.equals("进攻方")) {
            a.put("action", move != null ? "推进（首回合不攻击）" : "待机（首回合不攻击）");
            actions.add(a);
            return;
        }
        a.put("action", "攻击");
        attack(u, target, bestBonusFor(u, target), a, round, actions);
        actions.add(a);
    }

    private Map<String, Object> moveEvent(BUnit u, double np) {
        Map<String, Object> move = new LinkedHashMap<>();
        move.put("from", round2(u.pos));
        move.put("to", round2(np));
        move.put("dist", round2(Math.abs(u.pos - np)));
        u.pos = np;
        return move;
    }

    /** 从当前位置选择可攻击目标（优先级 → 类型加成 → 距离 → 总血量；同加成优先最前排）。 */
    private BUnit chooseTarget(BUnit u, Integer preferred, double myRange) {
        BUnit target = null;
        double bestBonus = -1, bestHp = Double.MAX_VALUE, bestDist = Double.MAX_VALUE;
        int bestPriority = Integer.MAX_VALUE;
        for (BUnit e : units) {
            if (e.count <= 0 || e.sideName.equals(u.sideName)) continue;
            if (preferred != null && e.troopType != preferred) continue;
            if ("城墙".equals(e.name) && e.hp <= 0) continue;
            double dist = Math.abs(u.pos - e.pos);
            if (dist > myRange) continue;
            int priority = "城墙".equals(e.name) ? 2 : (e.defenseWeapon ? 1 : 0);
            double bonus = typeBonus(u, e);
            boolean better;
            if (priority != bestPriority) {
                better = priority < bestPriority;
            } else if (bonus != bestBonus) {
                better = bonus > bestBonus;
            } else if (Math.abs(dist - bestDist) > 1e-9) {
                // 同优先级、同加成时，优先打最前排的单位，避免越过后排去打低血量后排。
                better = dist < bestDist;
            } else {
                better = e.totalHp() < bestHp;
            }
            if (better || target == null) {
                bestPriority = priority;
                bestBonus = bonus;
                bestDist = dist;
                bestHp = e.totalHp();
                target = e;
            }
        }
        return target;
    }

    private double bestBonusFor(BUnit u, BUnit target) {
        return target == null ? 1.0 : typeBonus(u, target);
    }

    /** 移动目标：优先普通守军，其次城防，最后城墙；同等优先级取最近。 */
    private BUnit chooseMoveTarget(BUnit u, Integer preferred) {
        BUnit best = null;
        int bestPriority = Integer.MAX_VALUE;
        double bestDist = Double.MAX_VALUE;
        for (BUnit e : units) {
            if (e.count <= 0 || e.sideName.equals(u.sideName)) continue;
            if (preferred != null && e.troopType != preferred) continue;
            if ("城墙".equals(e.name) && e.hp <= 0) continue;
            int priority = "城墙".equals(e.name) ? 2 : (e.defenseWeapon ? 1 : 0);
            double dist = Math.abs(u.pos - e.pos);
            if (priority < bestPriority || (priority == bestPriority && dist < bestDist)) {
                bestPriority = priority;
                bestDist = dist;
                best = e;
            }
        }
        return best;
    }

    private double shotDecay(BUnit u, BUnit target, double range) {
        if (range <= 0) return 1.2;
        double dist = Math.abs(u.pos - target.pos);
        return Math.min(1.2, Math.max(0.8, 1.2 - (dist / range) * 0.4));
    }

    /** B 组固定附加：锋线突击（陆军）射程 +5%（前 3 回合，不随等级变化） */
    private double bGroupRangeFix(BUnit u, int round) {
        if (round > 3) return 1.0;
        double[] bg = bGroupBonus(u.sideName, categoryOf(u.troopType), round);
        return "land".equals(categoryOf(u.troopType)) && bg != null ? 1.05 : 1.0;
    }

    private void actDefense(BUnit u, List<Map<String, Object>> actions) {
        int round = currentRound;
        // 要塞齐射：无视地图距离直接攻击（仅守方城防武器可用）
        boolean allRange = false;
        for (Map<String, Integer> sk : skillsFlat(u.sideName)) {
            if (sk.get("id") == 3 && (round - 1) % 3 == 0) allRange = true;
        }
        BUnit target = null;
        double bestBonus = -1, bestHp = Double.MAX_VALUE;
        double myRange = u.range;
        for (BUnit e : units) {
            if (e.count <= 0 || e.sideName.equals(u.sideName)) continue;
            double dist = Math.abs(u.pos - e.pos);
            if (!allRange && dist > myRange) continue;
            double bonus = typeBonus(u, e);
            if (bonus > bestBonus || (bonus == bestBonus && e.totalHp() < bestHp)) {
                bestBonus = bonus;
                bestHp = e.totalHp();
                target = e;
            }
        }
        Map<String, Object> a = new LinkedHashMap<>();
        a.put("actor", u.sideName + "·" + u.label + "（" + u.count + " 座）");
        if (target == null) {
            a.put("action", "待机（射程外无目标）");
            actions.add(a);
            return;
        }
        a.put("action", allRange ? "攻击（要塞齐射：无视距离）" : "攻击");
        attack(u, target, bestBonus, a, round, actions);
        actions.add(a);
    }

    /** 一次攻击结算（含闪避/暴击/反击/溅射），写入动作事件 */
    private void attack(BUnit atkUnit, BUnit target, double typeBonus,
                        Map<String, Object> a, int round, List<Map<String, Object>> actions) {
        a.put("target", target.sideName + "·" + target.label);
        double dist = Math.abs(atkUnit.pos - target.pos);
        double range = atkUnit.defenseWeapon ? atkUnit.range : atkUnit.range * bGroupRangeFix(atkUnit, round);
        // 距离衰减（09 §2）：贴脸 1.2 上限、射程边缘 0.8；射程 0（城墙/城防贴脸）按贴脸 1.2
        double decay = range > 0 ? Math.min(1.2, Math.max(0.8, 1.2 - (dist / range) * 0.4)) : 1.2;
        // 基础伤害分解：兵数 × 加成后伤害（仅用于战报展示）
        double baseDmg = atkUnit.count * atkUnit.atk;
        // 技能系数（A 组势如破竹 / B 组攻击附加）
        double skillMult = skillAtkMult(atkUnit.sideName, round);
        double skillPart = 0;
        double[] bg = bGroupBonus(atkUnit.sideName, categoryOf(atkUnit.troopType), round);
        if (bg != null) skillMult *= bg[1];
        if (skillMult > 1.0) skillPart = baseDmg * decay * typeBonus * counterMult(atkUnit, target) * (skillMult - 1);
        // 阵法克制
        double counterM = counterMult(atkUnit, target);
        // 闪避判定（先闪避后暴击）：目标闪避率 = 阵法闪避 + C 组闪转腾挪
        double dodgeRate = sideDodgeRate(target.sideName, round);
        boolean dodged = rnd.nextDouble() * 100 < dodgeRate * 100;
        a.put("dist", round2(dist));
        a.put("calc", new LinkedHashMap<>(Map.of(
                "base", Math.round(baseDmg),           // 兵数 × 加成后伤害
                "decay", round2(decay),
                "typeBonus", round2(typeBonus),
                "formationCounter", round2(counterM))));
        if (skillMult > 1.0) {
            ((Map<String, Object>) a.get("calc")).put("skillBonus", Math.round(skillPart));
        }
        if (dodged) {
            a.put("dodged", true);
            a.put("result", "目标闪避成功，本次攻击完全无效");
            return;
        }
        // 暴击（阵法暴击率 + C 组一击致命）
        double critRate = sideCritRate(atkUnit.sideName, round);
        boolean crit = rnd.nextDouble() * 100 < critRate * 100;
        double critMult = crit ? (cSkillActive(atkUnit.sideName, round) ? 2.5 : 1.5) : 1.0;
        Map<String, Object> calc = (Map<String, Object>) a.get("calc");
        if (crit) calc.put("crit", critMult);

        // 护甲按单兵结算，不乘防守方兵数：
        // 统一口径：单兵真实 = max(0, 攻击 × 距离 × 技能 × 暴击 × 类型加成 − 单兵护甲)，
        // 再 × 攻击方数量 × 阵法克制。类型加成必须先乘，再减护甲；
        // 这样低攻高倍率单位不会被高护甲直接归零。
        boolean structure = target.troopType == -1;
        double effectiveArmor = target.armor * skillDefMult(target.sideName, round)
                * bGroupDefBonus(target.sideName, categoryOf(target.troopType), round);
        double perUnitAtk = atkUnit.atk * decay * skillMult * critMult;
        double attackBeforeArmor = perUnitAtk * typeBonus;
        double perUnitReal = Math.max(0, attackBeforeArmor - effectiveArmor);
        double total = perUnitReal * atkUnit.count * counterM;
        // 种族克制：作用在护甲、类型、阵法之后的最终真实伤害上（仅 PvP）
        double raceM = raceCounterMult(atkUnit.sideName, target.sideName);
        if (raceM != 1.0) {
            total *= raceM;
            calc.put("raceCounter", raceM);
        }
        calc.put("armor", round2(effectiveArmor));
        calc.put("perUnit", round2(perUnitReal));
        calc.put("total", Math.round(total));
        calc.put("armorAbsorbed", Math.round(Math.min(attackBeforeArmor, effectiveArmor) * atkUnit.count));
        calc.put("real", Math.round(total));
        double real = total;
        if (target.troopType == -1 && "城墙".equals(target.name)) {
            target.hp -= real;
            // 只显示本次造成的伤害，不再暴露耐久绝对值（无限血城墙看不出意义）。
            a.put("result", "对" + target.label + "造成伤害 " + fmt(real)
                    + (target.hp <= 0 ? "（已击穿）" : ""));
            target.hp = Math.max(0, target.hp);
            // 城墙耐久归零后彻底退出目标池，避免下一回合继续打 0 血城墙。
            if (target.hp <= 0) target.count = 0;
            onBodyHit(atkUnit, target, real, a);
            return;
        }
        if (real <= 0) {
            a.put("result", "装甲完全吸收，0 损失");
            return;
        }
        long losses = (long) Math.floor(real / target.hp);
        // 军魂不灭：战损减少
        double reduce = skillLossReduce(target.sideName, round);
        if (reduce > 0) losses = Math.round(losses * (1 - reduce));
        long before = target.count;
        target.count = Math.max(0, target.count - losses);
        calc.put("losses", losses);
        calc.put("targetLeft", target.count);
        a.put("result", losses <= 0 ? "伤害不足，未掉兵" : target.count == 0
                ? target.label + " 全灭" : target.label + " 损失 " + losses + "（剩余 " + target.count + "）");
        // 反击（还击：全程被动，受击方军官持有才生效；攻击方在受击方射程内才反击；城墙/无射程单位不反击）
        if (target.count > 0 && !target.defenseWeapon && !"城墙".equals(target.name) && target.range > 0) {
            double coef = counterSkillCoef(target.sideName);
            if (coef > 0) {
                if (dist <= target.range) {
                    Map<String, Object> ca = new LinkedHashMap<>();
                    ca.put("actor", target.sideName + "·" + target.label);
                    ca.put("action", "反击（还击技能 ×" + coef + "）");
                    attack(target, atkUnit, typeBonus(target, atkUnit), ca, round, actions);
                    // 反击作为子动作挂在本动作下
                    a.put("counter", ca);
                } else {
                    // 有还击但目标在射程外：在战报中明确写出未触发原因。
                    Map<String, Object> cb = new LinkedHashMap<>();
                    cb.put("reason", "超出射程");
                    cb.put("dist", round2(dist));
                    cb.put("range", round2(target.range));
                    cb.put("unit", target.label);
                    a.put("counterBlocked", cb);
                }
            }
        }
        // 溅射（歼灭主目标后，溢出 ×50% 打最近敌军；城墙不是溅射目标）
        if (target.count == 0 && before > 0) {
            double remainingHp = before * target.hp;
            double overflow = real - remainingHp;
            if (overflow > 0) {
                BUnit near = nearestEnemy(target, atkUnit);
                if (near != null && !"城墙".equals(near.name)) {
                    double splashDmg = overflow * 0.5;
                    double nearArmor = near.armor * skillDefMult(near.sideName, round)
                            * bGroupDefBonus(near.sideName, categoryOf(near.troopType), round);
                    double sReal = Math.max(0, splashDmg - nearArmor);
                    Map<String, Object> sa = new LinkedHashMap<>();
                    sa.put("actor", atkUnit.sideName + "·" + atkUnit.label);
                    sa.put("action", "溅射（溢出 " + Math.round(overflow) + " ×50%）");
                    sa.put("target", near.sideName + "·" + near.label);
                    if (sReal > 0) {
                        long sLoss = Math.min(near.count, (long) Math.floor(sReal / near.hp));
                        long sBefore = near.count;
                        near.count = Math.max(0, near.count - sLoss);
                        sa.put("result", near.label + " 损失 " + sLoss + "（剩余 " + near.count + "）"
                                + (near.count == 0 ? " 全灭" : ""));
                    } else {
                        sa.put("result", "被 " + near.label + " 装甲吸收，0 损失");
                    }
                    a.put("splash", sa);
                }
            }
        }
    }

    /** 阵法克制系数（攻击方阵法 → 目标方阵法，单向） */
    private double counterMult(BUnit atk, BUnit target) {
        GameConfigHolder.FormationDef fa = formation(sideFormation(atk.sideName));
        GameConfigHolder.FormationDef fd = formation(sideFormation(target.sideName));
        if (fa == null || fd == null) return 1.0;
        if (fa.bigCounter != null && fa.bigCounter.contains(fd.id)) return 1.10;
        if (fa.smallCounter != null && fa.smallCounter.contains(fd.id)) return 1.05;
        return 1.0;
    }

    private int sideFormation(String sideName) {
        return sideName.equals("进攻方") ? snap.attacker.formationId : snap.defender.formationId;
    }

    /** 阵营对应的种族定义；无种族（寇/野地/幻影）返回 null。 */
    private GameConfigHolder.RaceDef raceOf(String sideName) {
        BattleSnapshot.Side s = "进攻方".equals(sideName) ? snap.attacker : snap.defender;
        return s == null || s.raceId == null ? null : GameConfigHolder.race(s.raceId);
    }

    /** 克制环：仅玩家对玩家，最终伤害 +8%。 */
    private double raceCounterMult(String attackerSide, String defenderSide) {
        GameConfigHolder.RaceDef a = raceOf(attackerSide), d = raceOf(defenderSide);
        return a != null && d != null && a.counters == d.id ? 1 + a.finalDamageBonus : 1.0;
    }

    private double raceCritAdd(String sideName) {
        GameConfigHolder.RaceDef r = raceOf(sideName);
        return r == null ? 0 : r.critRateAdd;
    }

    private double raceDodgeAdd(String sideName) {
        GameConfigHolder.RaceDef r = raceOf(sideName);
        return r == null ? 0 : r.dodgeRateAdd;
    }

    protected double sideDodgeRate(String sideName, int round) {
        GameConfigHolder.FormationDef f = formation(sideFormation(sideName));
        double rate = 0;
        if (f != null && f.levels != null && !f.levels.isEmpty() && sideFormationLevel(sideName) >= 1) {
            Object d = f.levels.get(Math.min(4, sideFormationLevel(sideName) - 1)).get("dodge");
            if (d != null) rate = asD(d);
        }
        for (Map<String, Integer> sk : skillsFlat(sideName)) {
            if (sk.get("id") == 10 && round <= sk.get("level")
                    && rnd.nextDouble() * 100 < triggerPct(10, sk.get("level"))) {
                rate += skillPct(10, sk.get("level")) / 100.0;
            }
        }
        return rate + raceDodgeAdd(sideName);
    }

    private double sideCritRate(String sideName, int round) {
        GameConfigHolder.FormationDef f = formation(sideFormation(sideName));
        double rate = 0;
        if (f != null && f.levels != null && !f.levels.isEmpty()) {
            Object c = f.levels.get(Math.min(4, sideFormationLevel(sideName) - 1)).get("crit");
            if (c != null) rate = asD(c);
        }
        for (Map<String, Integer> sk : skillsFlat(sideName)) {
            if (sk.get("id") == 8 && round <= sk.get("level")
                    && rnd.nextDouble() * 100 < triggerPct(8, sk.get("level"))) {
                rate += skillPct(8, sk.get("level")) / 100.0;
            }
        }
        return rate + raceCritAdd(sideName);
    }

    private boolean cSkillActive(String sideName, int round) {
        // 一击致命触发中的回合 → 暴击倍率 2.5
        for (Map<String, Integer> sk : skillsFlat(sideName)) {
            if (sk.get("id") == 8 && round <= sk.get("level")) return true;
        }
        return false;
    }

    private double counterSkillCoef(String sideName) {
        for (Map<String, Integer> sk : skillsFlat(sideName)) {
            if (sk.get("id") == 11) return counterCoef(sk.get("level"));
        }
        return 0;
    }

    private int sideFormationLevel(String sideName) {
        return sideName.equals("进攻方") ? snap.attacker.formationLevel : snap.defender.formationLevel;
    }

    private double typeBonus(BUnit atk, BUnit target) {
        if ("城墙".equals(target.name) || target.defenseWeapon) return atk.vsFort;
        String cat = categoryOf(target.troopType);
        return switch (cat) {
            case "air" -> atk.vsAir;
            case "sea" -> atk.vsSea;
            default -> atk.vsGround;
        };
    }

    private String categoryOf(int troopType) {
        if (troopType <= 0) return "fort"; // 城防武器/城墙
        GameConfigHolder.TroopDef t = GameConfigHolder.troop(troopType);
        return t != null ? t.category : "land";
    }

    private double nearestEnemyPos(BUnit u) {
        double best = -1, bestDist = Double.MAX_VALUE;
        for (BUnit e : units) {
            if (e.count <= 0 || e.sideName.equals(u.sideName)) continue;
            double d = Math.abs(u.pos - e.pos);
            if (d < bestDist) { bestDist = d; best = e.pos; }
        }
        return best;
    }

    private BUnit nearestEnemy(BUnit target, BUnit attacker) {
        BUnit best = null;
        double bestDist = Double.MAX_VALUE, bestHp = -1;
        for (BUnit e : units) {
            if (e.count <= 0 || e.sideName.equals(attacker.sideName) || e == target || "城墙".equals(e.name)) continue;
            double d = Math.abs(target.pos - e.pos);
            if (d < bestDist || (d == bestDist && e.totalHp() > bestHp)) {
                bestDist = d;
                bestHp = e.totalHp();
                best = e;
            }
        }
        return best;
    }

    private Map<String, Object> endState() {
        Map<String, Object> m = new LinkedHashMap<>();
        for (String sideName : List.of("进攻方", "防守方")) {
            Map<String, Object> sm = new LinkedHashMap<>();
            for (BUnit u : units) {
                if (!u.sideName.equals(sideName)) continue;
                if (u.troopType < 0) {
                    if ("城墙".equals(u.name)) {
                        sm.put(u.startHp >= INFINITE_HP ? u.label : u.label + "耐久",
                                u.startHp >= INFINITE_HP ? "∞" : Math.round(Math.max(0, u.hp)));
                    } else if (u.count > 0) {
                        sm.put(u.label, u.count + " 座");
                    }
                } else {
                    sm.put(u.label, u.count);
                }
            }
            m.put(sideName, sm);
        }
        return m;
    }

    // ---------------------------------------------------------------- 工具

    private GameConfigHolder.FormationDef formation(int id) {
        return GameConfigHolder.formations().stream().filter(f -> f.id == id).findFirst().orElse(null);
    }

    protected int tech(BattleSnapshot.Side s, String key) {
        return s.techs != null && s.techs.get(key) != null ? s.techs.get(key) : 0;
    }

    private Map<String, Object> formationBonus(GameConfigHolder.FormationDef f, int level) {
        Map<String, Object> out = new HashMap<>();
        out.put("atk", 1.0);
        out.put("def", 1.0);
        out.put("speed", 1.0);
        out.put("hp", 1.0);
        out.put("range", 0.0);
        out.put("initiative", 0.0);
        if (f == null || f.levels == null || f.levels.isEmpty() || level < 1) return out;
        Map<String, Object> lv = f.levels.get(Math.min(4, level - 1));
        for (Map.Entry<String, Object> en : lv.entrySet()) {
            if (en.getKey().equals("range")) out.put("range", asD(en.getValue()));
            else if (en.getKey().equals("initiative")) out.put("initiative", asD(en.getValue()));
            else out.put(en.getKey(), 1 + asD(en.getValue()));
        }
        return out;
    }

    private double asD(Object o) {
        return o instanceof Number n ? n.doubleValue() : o instanceof Boolean b && b ? 1 : 0;
    }

    private double round2(double v) {
        return Math.round(v * 100) / 100.0;
    }

    private String fmt(double v) {
        return v == Math.floor(v) ? String.valueOf((long) v) : String.valueOf(round2(v));
    }

    private int currentRound = 1;

    /** 供外层把回合号传入行动结算 */
    public void setCurrentRound(int r) { this.currentRound = r; }
}
