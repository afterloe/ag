package com.ag.domain.battle;

import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 城墙护甲回归（2026-12-09 玩家反馈：8 万歼击机打不动城墙；2026-12-10 确认装甲 0 为定稿）。
 * 根因：单兵真实伤害 = max(0, 攻击 × 衰减 × 类型加成 − 装甲)，城墙装甲 100 时
 * 歼击机 145 × 对城 0.34 ≈ 49 < 100，单兵伤害被归零，8 万架也打不掉 1 点耐久。
 * 定稿：城墙装甲固定 0（见 ExpeditionSettleService 城墙快照），强度改由血量承载——
 * 基础血量 130,000 × 等级²（较原 100,000 上调 30%），再乘 1 + 0.35 × 城墙耐久科技。
 */
class WallArmorTest {

    private BattleSnapshot.Unit unit(int type, long count) {
        BattleSnapshot.Unit u = new BattleSnapshot.Unit();
        u.troopType = type;
        u.count = count;
        return u;
    }

    /** 进攻方 8 万歼击机（兵种 10）对纯城墙（守军/城防为空）。 */
    private BattleSnapshot wallSnap(long wallHp, long wallArmor) {
        BattleSnapshot s = new BattleSnapshot();
        s.conquest = true;
        s.maxRounds = 30;
        s.attacker = BattleSnapshot.side("进攻方", List.of(unit(10, 80_000L)), 0, 1);
        BattleSnapshot.Side def = BattleSnapshot.side("防守方", new ArrayList<>(), 0, 1);
        def.wallHp = wallHp;
        def.wallArmor = wallArmor;
        s.defender = def;
        return s;
    }

    @Test
    void 城墙无护甲时歼击机可在30回合内破墙() {
        BattleSnapshot s = wallSnap(45_000_000L, 0L); // 10 级城墙 + 耐久科技 10 的血量量级
        BattleEngine.Result r = new BattleEngine().fight(s, 99L);

        assertEquals("ATTACKER", r.winner, "装甲 0 时 8 万歼击机应能打穿 4500 万血城墙");
        assertTrue(r.rounds.stream().anyMatch(rd -> String.valueOf(rd).contains("城墙")),
                "战报里应出现城墙受击");
    }

    @Test
    void 城墙装甲100时歼击机伤害被完全吸收_事故复现() {
        BattleSnapshot s = wallSnap(45_000_000L, 100L);
        BattleEngine.Result r = new BattleEngine().fight(s, 99L);

        assertNotEquals("ATTACKER", r.winner, "装甲 100 时低攻高倍率单位应打不动城墙（修复前现象）");
        boolean wallDamaged = r.rounds.stream()
                .flatMap(rd -> {
                    Object acts = rd.get("actions");
                    if (!(acts instanceof List<?> list)) return java.util.stream.Stream.empty();
                    return list.stream();
                })
                .filter(o -> o instanceof Map<?, ?> a && String.valueOf(a.get("target")).contains("城墙"))
                .anyMatch(o -> {
                    Map<?, ?> a = (Map<?, ?>) o;
                    Object result = a.get("result");
                    return result != null && String.valueOf(result).contains("造成伤害")
                            && !String.valueOf(result).contains("伤害 0");
                });
        assertTrue(!wallDamaged, "装甲 100 时每次命中都应被完全吸收");
    }
}
