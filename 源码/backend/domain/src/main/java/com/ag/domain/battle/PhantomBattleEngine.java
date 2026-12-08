package com.ag.domain.battle;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Random;

/**
 * 域外黑洞专用战斗引擎：继承 BattleEngine，基础引擎战斗逻辑一行不改，只叠加活动规则：
 * 1) 防守方「域外幻影」四肢使用快照里的属性覆盖（玩家原始兵种属性平均）与自定义展示名；
 * 2) 防守方军官三维与进攻方一致（由 PhantomService 写入快照），每回合随机触发一个军官技能；
 * 3) 四肢全灭满 N 回合后，每回合按概率复活一支肢体，未触发则下回合概率提升；
 * 4) 复活回合 100% 触发一次军官技能（本回合幻影全军获得该技能对应的攻击/防御加成）；
 * 5) 第 N 回合起，幻影躯体受击有概率反震，按比例反弹给随机进攻方单位（不暴击，可被阵法闪避）。
 */
public class PhantomBattleEngine extends BattleEngine {

    private final Random rnd = new Random();
    private BattleSnapshot mySnap;
    /** 可选的技能池；为空时每回合不注入技能。 */
    private List<Integer> allowedSkillIds = List.of();
    private List<Integer> skillLevels = List.of(1, 2, 3);

    // ---- 四肢复活 ----
    private int reviveAfterRounds = 3;
    private int reviveBaseChance = 20;
    private int reviveChanceStep = 20;
    /** 四肢全灭的起始回合（0 = 未全灭）。 */
    private int deadSinceRound;
    /** 连续未触发复活的次数（每失败一次，下回合概率提升）。 */
    private int reviveAttempts;
    /** 本回合是否因复活而强制触发技能。 */
    private boolean revivedThisRound;

    // ---- 躯体反震 ----
    private int reflectStartRound = 20;
    private int reflectChancePercent = 30;
    private int reflectRatioPercent = 30;

    public void configureSkills(List<Integer> allowedSkillIds, List<Integer> skillLevels) {
        this.allowedSkillIds = allowedSkillIds == null ? List.of() : allowedSkillIds;
        this.skillLevels = (skillLevels == null || skillLevels.isEmpty()) ? List.of(1, 2, 3) : skillLevels;
    }

    public void configureRevive(int afterRounds, int baseChance, int chanceStep) {
        this.reviveAfterRounds = Math.max(1, afterRounds);
        this.reviveBaseChance = Math.max(1, Math.min(100, baseChance));
        this.reviveChanceStep = Math.max(1, chanceStep);
    }

    public void configureReflect(int startRound, int chancePercent, int ratioPercent) {
        this.reflectStartRound = Math.max(1, startRound);
        this.reflectChancePercent = Math.max(1, Math.min(100, chancePercent));
        this.reflectRatioPercent = Math.max(1, Math.min(100, ratioPercent));
    }

    @Override
    public void init(BattleSnapshot snap, long seed) {
        this.mySnap = snap;
        rnd.setSeed(seed == 0 ? System.nanoTime() : (seed * 31 + 7));
        deadSinceRound = 0;
        reviveAttempts = 0;
        revivedThisRound = false;
        super.init(snap, seed);
        rollSkill();
    }

    @Override
    public Map<String, Object> step(Map<String, Command> cmds) {
        int nextRound = currentRoundNo() + 1;
        String reviveNote = tryRevive(nextRound);
        // 每回合开始前重掷一个防守方技能（技能窗口由引擎按 round 判定，失效后下回合自动换）。
        rollSkill();
        List<Object[]> saved = new ArrayList<>();
        if (revivedThisRound) saved = applyReviveSurge();
        Map<String, Object> rd = super.step(cmds);
        if (revivedThisRound) restore(saved);
        revivedThisRound = false;
        if (rd != null && reviveNote != null) {
            Object dec = rd.get("declarations");
            if (dec instanceof List<?> list) {
                @SuppressWarnings("unchecked")
                List<String> decls = (List<String>) list;
                decls.add(reviveNote);
            }
        }
        return rd;
    }

    // ---------------------------------------------------------------- 复活

    /** 四肢全灭满 reviveAfterRounds 回合后，每回合掷一次复活；返回本回合战报声明文案。 */
    private String tryRevive(int nextRound) {
        List<BUnit> limbs = new ArrayList<>();
        List<BUnit> alive = new ArrayList<>();
        for (BUnit u : units) {
            if (!"防守方".equals(u.sideName) || u.troopType <= 0) continue;
            limbs.add(u);
            if (u.count > 0) alive.add(u);
        }
        if (limbs.isEmpty()) return null;
        if (!alive.isEmpty()) {
            deadSinceRound = 0;
            reviveAttempts = 0;
            return null;
        }
        if (deadSinceRound == 0) {
            // 上回合四肢刚被打空，从这回合开始计死亡回合数。
            deadSinceRound = currentRoundNo();
            return null;
        }
        int roundsDead = nextRound - deadSinceRound;
        if (roundsDead <= reviveAfterRounds) return null;

        int chance = Math.min(100, reviveBaseChance + reviveAttempts * reviveChanceStep);
        if (rnd.nextInt(100) >= chance) {
            reviveAttempts++;
            return "第" + nextRound + "回合 域外幻影尝试重塑肢体失败（本次概率 " + chance + "%），下回合概率提升。";
        }
        List<BUnit> dead = new ArrayList<>();
        for (BUnit u : limbs) if (u.count <= 0) dead.add(u);
        if (dead.isEmpty()) return null;
        BUnit revived = dead.get(rnd.nextInt(dead.size()));
        revived.count = revived.startCount;
        // 复活后从防守方左侧重新推进，不能继承阵亡前的位置，否则会留在远处导致攻击方只能打躯体。
        revived.pos = 0;
        reviveAttempts = 0;
        deadSinceRound = 0;
        revivedThisRound = true;
        return "第" + nextRound + "回合 域外幻影重塑肢体成功（概率 " + chance + "%）："
                + revived.label + " 满员复活 ×" + revived.count + "，本回合 100% 触发军官技能。";
    }

    /** 复活回合 100% 触发技能：按技能类型给幻影全军一回合攻击/防御加成（回合结束还原）。 */
    private List<Object[]> applyReviveSurge() {
        Map<String, Integer> sk = currentSkill();
        int id = sk == null ? 0 : sk.get("id");
        int lv = sk == null ? 1 : sk.get("level");
        double pct = switch (id) {
            case 1, 2 -> lv == 1 ? 0.05 : lv == 2 ? 0.10 : 0.30;
            case 4 -> lv == 1 ? 0.05 : lv == 2 ? 0.10 : 0.20;
            default -> 0.10;
        };
        double atkMult = (id == 2) ? 1.0 : 1 + pct;
        double armorMult = (id == 1) ? 1.0 : 1 + pct;
        List<Object[]> saved = new ArrayList<>();
        for (BUnit u : units) {
            if (!"防守方".equals(u.sideName) || u.troopType <= 0 || u.count <= 0) continue;
            saved.add(new Object[]{u, u.atk, u.armor});
            u.atk *= atkMult;
            u.armor *= armorMult;
        }
        return saved;
    }

    private void restore(List<Object[]> saved) {
        for (Object[] row : saved) {
            BUnit u = (BUnit) row[0];
            u.atk = (double) row[1];
            u.armor = (double) row[2];
        }
    }

    // ---------------------------------------------------------------- 反震

    @Override
    protected void onBodyHit(BUnit attacker, BUnit body, double real, Map<String, Object> action) {
        int round = currentRoundNo();
        if (round < reflectStartRound) return;
        if (rnd.nextInt(100) >= reflectChancePercent) return;
        List<BUnit> alive = new ArrayList<>();
        for (BUnit u : units) {
            if ("进攻方".equals(u.sideName) && u.troopType > 0 && u.count > 0) alive.add(u);
        }
        if (alive.isEmpty()) return;
        BUnit victim = alive.get(rnd.nextInt(alive.size()));
        Map<String, Object> rf = new LinkedHashMap<>();
        rf.put("actor", "防守方·" + body.label);
        rf.put("unit", victim.label);
        rf.put("ratio", reflectRatioPercent);
        double dodge = sideDodgeRate("进攻方", round);
        if (dodge > 0 && rnd.nextDouble() * 100 < dodge * 100) {
            rf.put("dodged", true);
            rf.put("result", "反震被 " + victim.label + " 闪避");
            action.put("reflect", rf);
            return;
        }
        double dmg = real * reflectRatioPercent / 100.0;
        long loss = Math.min(victim.count, (long) Math.floor(dmg / Math.max(1, victim.hp)));
        victim.count = Math.max(0, victim.count - loss);
        rf.put("damage", Math.round(dmg));
        rf.put("losses", loss);
        rf.put("left", victim.count);
        rf.put("result", "反震 " + victim.label + " 损失 " + loss + "（剩余 " + victim.count + "）");
        action.put("reflect", rf);
    }

    // ---------------------------------------------------------------- 技能

    private void rollSkill() {
        if (mySnap == null || mySnap.defender == null || mySnap.defender.officer == null
                || allowedSkillIds.isEmpty()) return;
        int id = allowedSkillIds.get(rnd.nextInt(allowedSkillIds.size()));
        int lv = skillLevels.get(rnd.nextInt(skillLevels.size()));
        mySnap.defender.officer.skills = List.of(Map.of("id", id, "level", lv));
    }

    private Map<String, Integer> currentSkill() {
        if (mySnap == null || mySnap.defender == null || mySnap.defender.officer == null
                || mySnap.defender.officer.skills == null || mySnap.defender.officer.skills.isEmpty()) {
            return null;
        }
        return mySnap.defender.officer.skills.get(0);
    }
}
