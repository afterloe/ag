package com.ag.domain.battle;

import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 战斗引擎单测（23-技术选型）：分支极多，必须固定基线。
 * 新引擎（09 一维战场）：确定性 = 同种子逐字节一致；克制系数与阵法等级无关（09 阵法系统）。
 */
class BattleEngineTest {

    private BattleSnapshot.Unit unit(int type, long count) {
        BattleSnapshot.Unit u = new BattleSnapshot.Unit();
        u.troopType = type;
        u.count = count;
        return u;
    }

    private BattleSnapshot snap(BattleSnapshot.Unit[] aUnits, int aFormation,
                                BattleSnapshot.Unit[] dUnits, int dFormation) {
        BattleSnapshot s = new BattleSnapshot();
        s.attacker = BattleSnapshot.side("进攻方", List.of(aUnits), aFormation, 1);
        s.defender = BattleSnapshot.side("防守方", List.of(dUnits), dFormation, 1);
        return s;
    }

    @Test
    void 确定性_同种子同战报() {
        BattleSnapshot s = snap(
                new BattleSnapshot.Unit[]{unit(19, 1000), unit(4, 500)}, 1,
                new BattleSnapshot.Unit[]{unit(3, 800)}, 2);
        BattleEngine engine = new BattleEngine();

        BattleEngine.Result r1 = engine.fight(s, 42L);
        BattleEngine.Result r2 = engine.fight(s, 42L);

        assertEquals(r1.winner, r2.winner);
        assertEquals(r1.totalRounds, r2.totalRounds);
        assertEquals(r1.rounds, r2.rounds); // 逐回合演练事件逐字节一致
    }

    @Test
    void 克制系数_大克_1_10_不随等级变化() {
        // 天覆阵(1) 大克 地载阵(2)：×1.10；克制系数是配置常量，与双方阵法等级无关
        assertEquals(1.10, com.ag.config.GameConfigHolder.counterFactor(1, 2), 1e-9);
        assertEquals(1.05, com.ag.config.GameConfigHolder.counterFactor(1, 0), 1e-9); // 天覆小克普通
        assertEquals(1.10, com.ag.config.GameConfigHolder.counterFactor(5, 4), 1e-9); // 龙飞大克云垂
        assertEquals(1.0, com.ag.config.GameConfigHolder.counterFactor(0, 1), 1e-9);  // 普通无克制天覆
    }

    @Test
    void 车队碾压守军_进攻方胜() {
        BattleSnapshot s = snap(
                new BattleSnapshot.Unit[]{unit(4, 5000)}, 9,
                new BattleSnapshot.Unit[]{unit(1, 100)}, 9);
        BattleEngine.Result r = new BattleEngine().fight(s, 1L);
        assertEquals("ATTACKER", r.winner);
        assertNotNull(r.attackerLossByType);
        assertTrue(r.defenderLossByType.getOrDefault(1, 0L) >= 100);
    }

    @Test
    void 战损报告_零战损也输出行() {
        BattleSnapshot s = snap(
                new BattleSnapshot.Unit[]{unit(13, 100)}, 0,
                new BattleSnapshot.Unit[]{unit(1, 1000)}, 0);
        BattleEngine.Result r = new BattleEngine().fight(s, 8L);
        Map<String, Object> attacker = r.lossReport.stream()
                .filter(x -> "进攻方".equals(x.get("side")))
                .findFirst().orElseThrow();
        @SuppressWarnings("unchecked")
        List<Map<String, Object>> lines = (List<Map<String, Object>>) attacker.get("lines");
        assertTrue(lines.stream().anyMatch(x -> ((Number) x.get("start")).longValue() == 100
                && ((Number) x.get("end")).longValue() == 100));
    }

    @Test
    void 普通守军优先于城防武器_城墙最后() {
        BattleSnapshot.DefenseWeapon dw = new BattleSnapshot.DefenseWeapon();
        dw.name = "碉堡";
        dw.count = 10;
        dw.hp = 100_000;
        dw.armor = 1;
        dw.atk = 0;
        dw.range = 1;
        dw.vsAir = 0; dw.vsGround = 1; dw.vsSea = 0;
        BattleSnapshot s = snap(
                new BattleSnapshot.Unit[]{unit(13, 100)}, 0,
                new BattleSnapshot.Unit[]{unit(1, 1000)}, 0);
        s.conquest = true;
        s.defender.defense = List.of(dw);
        s.defender.wallHp = 1;
        s.defender.wallArmor = 0;

        BattleEngine.Result r = new BattleEngine().fight(s, 7L);
        Map<String, Object> firstAttacker = r.rounds.stream()
                .flatMap(rd -> {
                    @SuppressWarnings("unchecked")
                    List<Map<String, Object>> acts = (List<Map<String, Object>>) rd.get("actions");
                    return acts.stream();
                })
                .filter(a -> String.valueOf(a.get("actor")).startsWith("进攻方") && a.get("target") != null)
                .findFirst().orElseThrow();
        assertEquals("防守方·步兵", firstAttacker.get("target"));
        assertTrue(r.totalRounds > 0);
    }

    @Test
    void 均势_30回合平局() {
        BattleSnapshot s = snap(
                new BattleSnapshot.Unit[]{unit(3, 10000)}, 9,
                new BattleSnapshot.Unit[]{unit(3, 10000)}, 9);
        BattleEngine.Result r = new BattleEngine().fight(s, 12345L);
        assertTrue(r.totalRounds <= 30);
        assertEquals("DRAW", r.winner);
    }
    @Test
    void 首回合进攻方只移动不攻击() {
        BattleSnapshot s = snap(
                new BattleSnapshot.Unit[]{unit(13, 3000)}, 0,
                new BattleSnapshot.Unit[]{unit(1, 3000)}, 0);
        BattleEngine.Result r = new BattleEngine().fight(s, 99L);
        List<Map<String, Object>> first = (List<Map<String, Object>>) r.rounds.get(0).get("actions");
        assertTrue(first.stream()
                .filter(a -> String.valueOf(a.get("actor")).startsWith("进攻方"))
                .allMatch(a -> a.get("target") == null));
    }

    @Test
    void 第28回合起白热化加成() {
        BattleSnapshot s = snap(
                new BattleSnapshot.Unit[]{unit(3, 10000)}, 9,
                new BattleSnapshot.Unit[]{unit(3, 10000)}, 9);
        BattleEngine.Result r = new BattleEngine().fight(s, 12345L);
        Map<String, Object> heat = null;
        for (Map<String, Object> rd : r.rounds) {
            if (((Number) rd.get("round")).intValue() == 28) heat = (Map<String, Object>) rd.get("heat");
        }
        assertNotNull(heat);
        assertEquals(1, ((Number) heat.get("stacks")).intValue());
        assertEquals(1.1, ((Number) heat.get("atkMult")).doubleValue(), 1e-9);
        assertEquals(0.9, ((Number) heat.get("armorMult")).doubleValue(), 1e-9);
    }

    @Test
    void 属性分解可验算() {
        BattleSnapshot s = snap(
                new BattleSnapshot.Unit[]{unit(13, 1000)}, 0,
                new BattleSnapshot.Unit[]{unit(1, 1000)}, 0);
        BattleEngine.Result r = new BattleEngine().fight(s, 4L);
        Map<String, Object> unit0 = (Map<String, Object>) ((List<Map<String, Object>>) r.panels.get(0).get("units")).get(0);
        Map<String, Object> parts = (Map<String, Object>) unit0.get("atkParts");
        double sum = ((Number) parts.get("base")).doubleValue()
                + ((Number) parts.get("officer")).doubleValue()
                + ((Number) parts.get("tech")).doubleValue()
                + ((Number) parts.get("formation")).doubleValue();
        assertEquals(((Number) parts.get("final")).doubleValue(), sum, 0.15);
        assertNotNull(unit0.get("atkFormula"));
    }

    @Test
    void 远程单位射程保持不贴脸() {
        BattleSnapshot s = snap(
                new BattleSnapshot.Unit[]{unit(16, 1)}, 0,
                new BattleSnapshot.Unit[]{unit(7, 10000)}, 0);
        BattleEngine.Result r = new BattleEngine().fight(s, 3L);
        boolean held = r.rounds.stream()
                .flatMap(rd -> ((List<Map<String, Object>>) rd.get("actions")).stream())
                .anyMatch(a -> String.valueOf(a.get("actor")).equals("进攻方·战列舰")
                        && a.get("hold") != null && a.get("move") == null);
        assertTrue(held, "战列舰应在射程衰减>=0.9 时保持距离");
    }

}
