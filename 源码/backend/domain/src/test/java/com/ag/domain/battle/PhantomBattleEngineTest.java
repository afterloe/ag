package com.ag.domain.battle;

import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 域外黑洞活动引擎单测：验证活动叠加规则不破坏基础引擎，且复活/反震/展示名生效。
 * 同步跑完 30 回合（不经过实时观战节拍），保证可回归。
 */
class PhantomBattleEngineTest {

    private BattleSnapshot.Unit unit(int type, long count, String label) {
        BattleSnapshot.Unit u = new BattleSnapshot.Unit();
        u.troopType = type;
        u.count = count;
        u.label = label;
        return u;
    }

    /** 四肢很弱（很快被打空）+ 无限血 0 护甲躯体，进攻方兵多到不会被反震打光。 */
    private BattleSnapshot phantomSnap(long attackerCount) {
        BattleSnapshot s = new BattleSnapshot();
        s.conquest = true;
        s.maxRounds = 30;
        s.attacker = BattleSnapshot.side("进攻方", List.of(unit(1, attackerCount, null)), 1, 1);
        List<BattleSnapshot.Unit> limbs = List.of(
                unit(1, 50, "幻影左臂【陆军】"),
                unit(1, 50, "幻影右臂【陆军】"),
                unit(1, 50, "幻影左腿【陆军】"),
                unit(1, 50, "幻影右腿【陆军】"));
        BattleSnapshot.Side def = BattleSnapshot.side("域外幻影", new ArrayList<>(limbs), 3, 3);
        BattleSnapshot.Officer of = new BattleSnapshot.Officer();
        of.name = "域外幻影";
        of.mil = 100;
        of.scholar = 100;
        of.logi = 100;
        of.skills = new ArrayList<>();
        def.officer = of;
        def.techs = Map.of("武器", 3, "装甲", 3, "火控", 3, "推进", 3, "生命", 3);
        def.wallHp = 1_000_000_000_000L;
        def.wallArmor = 0;
        def.wallLabel = "幻影躯体";
        s.defender = def;
        return s;
    }

    private PhantomBattleEngine engine(int reviveAfter, int reviveChance, int reflectStart, int reflectChance) {
        PhantomBattleEngine e = new PhantomBattleEngine();
        e.configureSkills(List.of(1, 2, 4, 8, 9, 10, 11), List.of(1, 2, 3));
        e.configureRevive(reviveAfter, reviveChance, 20);
        e.configureReflect(reflectStart, reflectChance, 30);
        return e;
    }

    @Test
    void 四肢全灭后按概率复活并写进战报() {
        BattleSnapshot s = phantomSnap(50_000);
        PhantomBattleEngine e = engine(3, 100, 99, 30);
        BattleEngine.Result r = e.fight(s, 7L);

        assertEquals(30, r.totalRounds, "躯体无限血，必须打满 30 回合");
        assertEquals("DRAW", r.winner);
        List<String> decls = allDeclarations(r);
        assertTrue(decls.stream().anyMatch(d -> d.contains("重塑肢体成功")), "应出现复活声明：" + decls);
        assertTrue(decls.stream().anyMatch(d -> d.contains("100% 触发军官技能")), "复活回合必须触发技能");
    }

    @Test
    void 躯体受击概率反震且可被闪避判定() {
        BattleSnapshot s = phantomSnap(300_000);
        PhantomBattleEngine e = engine(99, 100, 10, 100);
        BattleEngine.Result r = e.fight(s, 11L);

        List<Map<String, Object>> bodyHits = new ArrayList<>();
        for (Map<String, Object> rd : r.rounds) {
            Object acts = rd.get("actions");
            if (!(acts instanceof List<?> list)) continue;
            for (Object o : list) {
                if (o instanceof Map<?, ?> a && a.get("reflect") instanceof Map<?, ?> rf) {
                    bodyHits.add(Map.of("round", rd.get("round"), "reflect", rf));
                }
            }
        }
        assertFalse(bodyHits.isEmpty(), "第 10 回合后命中躯体应触发反震");
        Map<?, ?> first = (Map<?, ?>) bodyHits.get(0).get("reflect");
        assertTrue(String.valueOf(first.get("actor")).contains("幻影躯体"), "反震来源应为幻影躯体：" + first);
    }

    @Test
    void 躯体与四肢使用活动展示名而非兵种名() {
        BattleSnapshot s = phantomSnap(10_000);
        PhantomBattleEngine e = engine(99, 100, 99, 30);
        BattleEngine.Result r = e.fight(s, 5L);

        List<String> targets = new ArrayList<>();
        for (Map<String, Object> rd : r.rounds) {
            Object acts = rd.get("actions");
            if (!(acts instanceof List<?> list)) continue;
            for (Object o : list) {
                if (o instanceof Map<?, ?> a && a.get("target") != null) {
                    targets.add(String.valueOf(a.get("target")));
                }
            }
        }
        assertTrue(targets.stream().anyMatch(t -> t.equals("防守方·幻影躯体")), "应出现「防守方·幻影躯体」：" + targets);
        assertTrue(targets.stream().noneMatch(t -> t.contains("·城墙")), "不应再出现「城墙」");

        Map<String, Object> defPanel = r.panels.stream()
                .filter(p -> "防守方".equals(p.get("side"))).findFirst().orElseThrow();
        @SuppressWarnings("unchecked")
        List<Map<String, Object>> units = (List<Map<String, Object>>) defPanel.get("units");
        assertTrue(units.stream().allMatch(u -> String.valueOf(u.get("name")).startsWith("幻影")));
        assertTrue(units.stream().allMatch(u -> Boolean.TRUE.equals(u.get("phantom"))));
        @SuppressWarnings("unchecked")
        Map<String, Object> wall = (Map<String, Object>) defPanel.get("wall");
        assertEquals(true, wall.get("infinite"));
        assertEquals("幻影躯体", wall.get("label"));
    }

    private List<String> allDeclarations(BattleEngine.Result r) {
        List<String> out = new ArrayList<>();
        for (Map<String, Object> rd : r.rounds) {
            Object dec = rd.get("declarations");
            if (dec instanceof List<?> list) for (Object o : list) out.add(String.valueOf(o));
        }
        return out;
    }
}
