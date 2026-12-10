package com.ag.domain.battle;

import com.fasterxml.jackson.databind.ObjectMapper;
import org.junit.jupiter.api.Test;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * 生成 Rust 移植版的黄金样例（golden fixtures）。
 *
 * <p>每个样例固定 seed=1，输出 {"input": snapshot, "output": result}，供
 * rust-backend/crates/ag-domain/tests/golden.rs 做结构化对比。</p>
 */
class GoldenExportTest {

    private static final ObjectMapper MAPPER = new ObjectMapper();
    private static final long SEED = 1L;
    /** 默认写到同仓库的 源码/rust-backend/fixtures（本模块目录向上两级），可用 AG_GOLDEN_FIXTURES 覆盖。 */
    private static final Path FIXTURES = Path.of(System.getenv().getOrDefault(
            "AG_GOLDEN_FIXTURES",
            Path.of(System.getProperty("user.dir"), "..", "..", "rust-backend", "fixtures")
                    .normalize().toString()));

    @Test
    void exportGoldenFixtures() throws Exception {
        Files.createDirectories(FIXTURES);
        write(FIXTURES.resolve("case1.json"), case1PlainWildland());
        write(FIXTURES.resolve("case2.json"), case2WalledCity());
        write(FIXTURES.resolve("case3.json"), case3KouConquest());
        write(FIXTURES.resolve("case4.json"), case4NavySea());
        write(FIXTURES.resolve("case5.json"), case5AirVsLand());
    }

    private static void write(Path path, BattleSnapshot snapshot) throws Exception {
        BattleEngine.Result result = new BattleEngine().fight(snapshot, SEED);
        Map<String, Object> root = new LinkedHashMap<>();
        root.put("input", snapshot);
        root.put("output", result);
        MAPPER.writerWithDefaultPrettyPrinter().writeValue(path.toFile(), root);
        System.out.println("[golden] " + path.getFileName()
                + " winner=" + result.winner
                + " rounds=" + result.totalRounds
                + " lossReport=" + result.lossReport.size());
    }

    // ------------------------------------------------------------------ helpers

    private static BattleSnapshot.Unit unit(int type, long count) {
        BattleSnapshot.Unit u = new BattleSnapshot.Unit();
        u.troopType = type;
        u.count = count;
        return u;
    }

    private static BattleSnapshot.Officer officer(
            String name, int mil, int scholar, int logi, int[]... skills) {
        BattleSnapshot.Officer o = new BattleSnapshot.Officer();
        o.name = name;
        o.mil = mil;
        o.scholar = scholar;
        o.logi = logi;
        List<Map<String, Integer>> list = new ArrayList<>();
        for (int[] s : skills) {
            Map<String, Integer> m = new LinkedHashMap<>();
            m.put("id", s[0]);
            m.put("level", s[1]);
            list.add(m);
        }
        o.skills = list;
        return o;
    }

    private static Map<String, Integer> techs(int weapon, int armor, int fire, int prop, int life) {
        Map<String, Integer> m = new LinkedHashMap<>();
        m.put("武器", weapon);
        m.put("装甲", armor);
        m.put("火控", fire);
        m.put("推进", prop);
        m.put("生命", life);
        return m;
    }

    private static BattleSnapshot.Side side(
            String name,
            Integer raceId,
            List<BattleSnapshot.Unit> units,
            int formationId,
            int formationLevel,
            BattleSnapshot.Officer officer,
            Map<String, Integer> techs) {
        BattleSnapshot.Side s =
                BattleSnapshot.side(name, units, formationId, formationLevel);
        s.raceId = raceId;
        s.officer = officer;
        s.techs = techs;
        return s;
    }

    private static BattleSnapshot.DefenseWeapon defense(
            String name, long count, double hp, double armor, double atk, int range,
            double vsAir, double vsGround, double vsSea) {
        BattleSnapshot.DefenseWeapon d = new BattleSnapshot.DefenseWeapon();
        d.name = name;
        d.count = count;
        d.hp = hp;
        d.armor = armor;
        d.atk = atk;
        d.range = range;
        d.vsAir = vsAir;
        d.vsGround = vsGround;
        d.vsSea = vsSea;
        return d;
    }

    private static BattleSnapshot snapshot(
            BattleSnapshot.Side attacker, BattleSnapshot.Side defender, boolean conquest) {
        BattleSnapshot s = new BattleSnapshot();
        s.attacker = attacker;
        s.defender = defender;
        s.attackerOfficerId = 1001L;
        s.conquest = conquest;
        s.maxRounds = 30;
        return s;
    }

    // -------------------------------------------------------------------- cases

    /** (a) 野地守军：平地推进、普通攻防、阵法克制与军官技能。 */
    private static BattleSnapshot case1PlainWildland() {
        BattleSnapshot.Side a = side(
                "进攻方", 1,
                List.of(unit(1, 2000), unit(6, 300), unit(4, 200)),
                1, 3,
                officer("李明", 60, 40, 30, new int[]{1, 2}, new int[]{11, 1}),
                techs(3, 2, 1, 2, 2));
        BattleSnapshot.Side d = side(
                "野地守军", null,
                List.of(unit(1, 1500), unit(7, 120)),
                2, 2,
                officer("野地队长", 30, 20, 10, new int[]{2, 1}),
                techs(1, 1, 1, 1, 1));
        return snapshot(a, d, false);
    }

    /** (b) 8 级城墙、0 装甲城市：城墙吸收、溅射、城防武器与征服判定。 */
    private static BattleSnapshot case2WalledCity() {
        BattleSnapshot.Side a = side(
                "进攻方", 2,
                List.of(unit(10, 800), unit(11, 200)),
                0, 1,
                officer("空军指挥官", 80, 50, 40,
                        new int[]{5, 1}, new int[]{8, 2}),
                techs(5, 4, 5, 5, 4));
        BattleSnapshot.Side d = side(
                "城市守军", 3,
                List.of(unit(1, 3000), unit(7, 500)),
                4, 3,
                officer("城防司令", 50, 60, 20,
                        new int[]{2, 2}, new int[]{3, 1}),
                techs(3, 3, 3, 3, 3));
        d.wallHp = 130000L * 8 * 8; // 8 级城墙、0 城墙科技
        d.wallArmor = 0;
        d.defense = List.of(
                defense("碉堡", 20, 1200, 30, 90, 3, 0.5, 1.0, 0.3),
                defense("防空炮", 10, 900, 20, 120, 5, 1.5, 0.2, 0.1));
        return snapshot(a, d, true);
    }

    /** (c) 5 级寇征服战：寇等级=全科技 5、城墙与城防武器、征服胜利条件。 */
    private static BattleSnapshot case3KouConquest() {
        BattleSnapshot.Side a = side(
                "进攻方", 1,
                List.of(unit(7, 400), unit(6, 200), unit(19, 500)),
                6, 3,
                officer("破阵将军", 70, 40, 35,
                        new int[]{6, 2}, new int[]{9, 2}),
                techs(5, 5, 5, 5, 5));
        BattleSnapshot.Side d = side(
                "寇·Lv5", null,
                List.of(unit(1, 5000), unit(4, 300), unit(7, 300), unit(19, 400)),
                7, 3,
                officer("寇帅", 55, 45, 25,
                        new int[]{1, 2}, new int[]{10, 3}),
                techs(5, 5, 5, 5, 5));
        d.wallHp = (long) (130000L * 25 * 2.75); // 130000 * lv^2 * (1 + 0.35*tech)
        d.wallArmor = 0;
        d.defense = List.of(
                defense("碉堡", 30, 1200, 30, 90, 3, 0.5, 1.0, 0.3),
                defense("榴弹炮阵地", 20, 1500, 30, 180, 8, 0.2, 1.2, 0.4),
                defense("岸防导弹", 10, 1200, 20, 220, 10, 0.1, 0.9, 1.6));
        return snapshot(a, d, true);
    }

    /** (d) 海军对海军：sea 兵种、sea 加成、舰阵技能与海战射程。 */
    private static BattleSnapshot case4NavySea() {
        BattleSnapshot.Side a = side(
                "进攻方", 3,
                List.of(unit(13, 100), unit(15, 60), unit(16, 20), unit(17, 10)),
                3, 4,
                officer("舰队司令", 65, 55, 45,
                        new int[]{7, 2}, new int[]{9, 1}),
                techs(6, 6, 6, 5, 5));
        BattleSnapshot.Side d = side(
                "海域守军", 2,
                List.of(unit(14, 80), unit(13, 120), unit(15, 40)),
                4, 2,
                officer("海防都督", 40, 50, 20,
                        new int[]{7, 1}, new int[]{2, 1}),
                techs(4, 4, 4, 4, 4));
        return snapshot(a, d, false);
    }

    /** (e) 空军对陆军：air 对 land 的克制、制空技能与跨地形目标选择。 */
    private static BattleSnapshot case5AirVsLand() {
        BattleSnapshot.Side a = side(
                "进攻方", 2,
                List.of(unit(10, 500), unit(11, 300), unit(18, 800), unit(20, 50)),
                7, 3,
                officer("空军元帅", 75, 45, 50,
                        new int[]{5, 3}, new int[]{8, 1}),
                techs(5, 5, 5, 5, 5));
        BattleSnapshot.Side d = side(
                "地面守军", 1,
                List.of(unit(1, 4000), unit(7, 600), unit(6, 400), unit(19, 800)),
                2, 4,
                officer("陆军上将", 60, 70, 30,
                        new int[]{2, 3}, new int[]{6, 2}),
                techs(4, 4, 4, 4, 4));
        return snapshot(a, d, false);
    }
}
