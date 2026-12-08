package com.ag.domain.battle;

import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

/** 种族加成战斗基线：兵种分支属性、相克最终伤害、暴击/闪避加成随快照冻结。 */
class RaceBattleTest {

    private BattleSnapshot.Unit unit(int type, long count) {
        BattleSnapshot.Unit u = new BattleSnapshot.Unit();
        u.troopType = type;
        u.count = count;
        return u;
    }

    private BattleSnapshot snap(Integer attackerRace, Integer defenderRace) {
        BattleSnapshot s = new BattleSnapshot();
        s.attacker = BattleSnapshot.side("进攻方", List.of(unit(1, 5000), unit(5, 500)), 0, 1);
        s.defender = BattleSnapshot.side("防守方", List.of(unit(7, 3000)), 0, 1);
        s.attacker.raceId = attackerRace;
        s.defender.raceId = defenderRace;
        return s;
    }

    @SuppressWarnings("unchecked")
    private double atkOf(BattleEngine.Result r, int sideIndex) {
        Map<String, Object> side = r.panels.get(sideIndex);
        List<Map<String, Object>> units = (List<Map<String, Object>>) side.get("units");
        return ((Number) units.get(0).get("atk")).doubleValue();
    }

    @Test
    void 兵种分支属性_朝蟒陆军乘1_05() {
        double plain = atkOf(new BattleEngine().fight(snap(null, null), 7L), 0);
        double race = atkOf(new BattleEngine().fight(snap(1, null), 7L), 0);
        assertEquals(1.05, race / plain, 1e-6);
    }

    @Test
    void 相克最终伤害_朝蟒对夜兔1_08() {
        BattleEngine.Result r = new BattleEngine().fight(snap(1, 3), 7L);
        boolean found = r.rounds.stream().flatMap(round -> ((List<Map<String, Object>>) round.get("actions")).stream())
                .map(action -> (Map<String, Object>) action.get("calc"))
                .filter(java.util.Objects::nonNull)
                .anyMatch(calc -> Math.abs(((Number) calc.getOrDefault("raceCounter", 0.0)).doubleValue() - 1.08) < 1e-9);
        assertTrue(found, "相克应在最终伤害分解中出现 raceCounter=1.08");
    }

    @Test
    void 无种族时战报不带种族加成() {
        BattleEngine.Result r = new BattleEngine().fight(snap(null, null), 7L);
        assertTrue(r.panels.stream().allMatch(p -> p.get("raceName") == null));
        boolean anyRaceCounter = r.rounds.stream()
                .flatMap(round -> ((List<Map<String, Object>>) round.get("actions")).stream())
                .map(action -> (Map<String, Object>) action.get("calc"))
                .filter(java.util.Objects::nonNull)
                .anyMatch(calc -> calc.containsKey("raceCounter"));
        assertFalse(anyRaceCounter);
    }
}
