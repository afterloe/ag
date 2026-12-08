package com.ag.domain.battle;

import com.fasterxml.jackson.annotation.JsonIgnoreProperties;

import java.util.List;
import java.util.Map;

/**
 * 战斗快照（24-核心流程 / 九章战前准备）：出发/结算时刻冻结。
 * 军官三维、科技等级、阵法与等级、城防/城墙在快照阶段一次性折算，战斗计算只读本对象。
 */
public class BattleSnapshot {

    /** 一支部队单元 */
    public static class Unit {
        public int troopType;
        public long count;
        /** 展示名（活动专用：域外幻影的四肢名）。null 时显示兵种名，现有战斗不受影响。 */
        public String label;
        /** 活动专用：属性覆盖（域外幻影按玩家原始兵种属性平均）。null 时走兵种配置默认，现有战斗不受影响。 */
        public Double atkOverride, armorOverride, speedOverride, hpOverride, rangeOverride;
        public Double vsGroundOverride, vsAirOverride, vsSeaOverride, vsFortOverride;
    }

    /** 军官（随快照冻结：三维 + 技能） */
    public static class Officer {
        public String name;
        public int mil;                 // 军事 → 攻击 ×(1+mil×0.4%)
        public int scholar;             // 学识 → 装甲 ×(1+sch×0.4%)
        public int logi;                // 后勤 → 速度 ×(1+logi×0.3%)
        public List<Map<String, Integer>> skills; // [{id, level}]（07 §5.3，战斗中判定，不进快照公式）
    }

    /** 城防武器编队（同类合并，1 座 = 1 兵数） */
    public static class DefenseWeapon {
        public String name;             // 碉堡/反坦克炮/防空炮/榴弹炮阵地/岸防导弹
        public long count;              // 座数
        public double hp, armor, atk;   // 单座基础值（第四章表）
        public int range;               // 固定射程 R
        public double vsAir, vsGround, vsSea;
    }

    @JsonIgnoreProperties(ignoreUnknown = true)
    public static class Side {
        public String name;
        /** 账号级种族 id（随快照冻结）。null 表示无种族（寇/野地/域外幻影）。 */
        public Integer raceId;
        public List<Unit> units;        // 兵种编队（兵种+兵数）
        public int formationId;         // 阵法 id（0 普通）
        public int formationLevel;      // 阵法等级 1~5
        public Officer officer;         // 出战军官（可空）
        public Map<String, Integer> techs; // 科技等级 {武器/装甲/火控/推进/生命}（寇 = 寇等级）
        public long wallHp;             // 城墙血量（野地战=0；征服战 >0）
        public long wallArmor;          // 城墙装甲（不乘兵数）
        /** 城墙展示名（活动专用：域外幻影的躯体）。null 时显示「城墙」。 */
        public String wallLabel;
        public List<DefenseWeapon> defense; // 城防武器编队（野地战=空）
    }

    public Side attacker;
    public Side defender;
    public Long attackerOfficerId;      // 带队军官 id（随快照冻结）
    public boolean conquest;            // 征服战（胜利需 守军清空+城防清空+城墙归零）
    public int maxRounds = 30;          // 30 回合平局撤退（侦查 5）

    public static Side side(String name, List<Unit> units, int formationId, int formationLevel) {
        Side s = new Side();
        s.name = name;
        s.units = units;
        s.formationId = formationId;
        s.formationLevel = formationLevel;
        return s;
    }
}
