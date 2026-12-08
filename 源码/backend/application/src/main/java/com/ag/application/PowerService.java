package com.ag.application;

import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.PowerSnapshotMapper;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * 全区排行榜（新增）：战斗力计算与快照。
 *
 * 口径（与设计确认一致）：
 * - 兵力分 = Σ 兵数 × 兵种战力系数；系数 = 兵种生产总成本（矿+油+稀，人口不计）÷ 108 归一化
 *   （步兵非人口成本 108 → 系数恰为 1）；卡车为运输单位不计入；
 *   兵力含城内存量 + 所有未 DONE 的出征/驻地/采集快照（expedition.composition_snapshot）。
 * - 科技分 = Σ 等级² × 100（23 项科技全部计入，等级平方放大高级差距）。
 * - 城防分 = Σ 城防武器座数 × 成本系数 + Σ 各城城墙等级 × 1000。
 * - 军官分 = Σ (星级×2000 + 等级×100 + 三维合计×50)，只算参谋部在编。
 * - 阵法分 = Σ 阵法等级 × 300。
 *
 * 系数为初版定标，调整只改本类常量；快照表由定时任务 15 分钟刷新。
 */
@Service
public class PowerService {

    private static final double WEIGHT_BASE = 108.0;      // 兵种成本归一化基数（步兵非人口成本）
    private static final long TECH_PER_LEVEL2 = 100;      // 科技：每 1 级² 计 100 分
    private static final long OFFICER_PER_STAR = 2000;    // 军官：每星 2000
    private static final long OFFICER_PER_LEVEL = 100;    // 军官：每级 100
    private static final long OFFICER_PER_ATTR = 50;      // 军官：三维每点 50
    private static final long FORMATION_PER_LEVEL = 300;  // 阵法：每级 300
    private static final long WALL_PER_LEVEL = 1000;      // 城墙：每城每级 1000
    private static final int TRANSPORT_UNIT_TYPE = 3;     // 卡车：运输单位，不计入战力
    private static final int UPSERT_BATCH = 500;          // 批量 UPSERT 切片大小

    /** 兵种战力系数缓存（id → 成本系数），启动时按 config 一次性加载。 */
    private static final Map<Integer, Double> UNIT_WEIGHTS = new HashMap<>();

    static {
        for (GameConfigHolder.TroopDef t : GameConfigHolder.troops()) {
            UNIT_WEIGHTS.put(t.id, (t.cost.stone + t.cost.oil + t.cost.rare) / WEIGHT_BASE);
        }
    }

    private final PowerSnapshotMapper powerMapper;

    public PowerService(PowerSnapshotMapper powerMapper) {
        this.powerMapper = powerMapper;
    }

    /** 全量重算并 UPSERT 快照表（定时任务 15 分钟 / 启动补算）。 */
    @Transactional
    public Map<String, Object> snapshotAll() {
        Map<Long, long[]> acc = new HashMap<>();
        collectArmy(acc, powerMapper.cityUnitsAll());
        collectArmy(acc, powerMapper.expeditionUnitsAll());
        collectArmy(acc, powerMapper.phantomUnitsAll());
        for (PowerSnapshotMapper.PlayerTechRow r : powerMapper.techAll()) {
            accOf(acc, r.playerId)[1] += TECH_PER_LEVEL2 * (long) r.level * r.level;
        }
        for (PowerSnapshotMapper.PlayerDefenseRow r : powerMapper.defenseAll()) {
            accOf(acc, r.playerId)[2] += Math.round(r.cnt * defenseWeight(r.weapon));
        }
        for (PowerSnapshotMapper.PlayerWallRow r : powerMapper.wallAll()) {
            accOf(acc, r.playerId)[2] += r.wallLv * WALL_PER_LEVEL;
        }
        for (PowerSnapshotMapper.PlayerOfficerRow r : powerMapper.officerAll()) {
            accOf(acc, r.playerId)[3] += officerScore(r.star, r.level, r.logi, r.mil, r.scholar);
        }
        for (PowerSnapshotMapper.PlayerFormationRow r : powerMapper.formationAll()) {
            accOf(acc, r.playerId)[4] += FORMATION_PER_LEVEL * r.level;
        }

        List<PowerSnapshotMapper.Snapshot> list = new ArrayList<>();
        for (long pid : powerMapper.allPlayerIds()) {
            long[] a = acc.getOrDefault(pid, new long[5]);
            PowerSnapshotMapper.Snapshot s = new PowerSnapshotMapper.Snapshot();
            s.playerId = pid;
            s.powerArmy = a[0];
            s.powerTech = a[1];
            s.powerDefense = a[2];
            s.powerOfficer = a[3];
            s.powerFormation = a[4];
            s.power = s.powerArmy + s.powerTech + s.powerDefense + s.powerOfficer + s.powerFormation;
            list.add(s);
        }
        for (int i = 0; i < list.size(); i += UPSERT_BATCH) {
            powerMapper.upsertAll(list.subList(i, Math.min(list.size(), i + UPSERT_BATCH)));
        }
        Map<String, Object> stat = new LinkedHashMap<>();
        stat.put("players", list.size());
        stat.put("computedAt", System.currentTimeMillis());
        return stat;
    }

    /** 个人实时战力：与快照同一公式现算（兵死即降、兵出即升），不入库。 */
    public Map<String, Object> live(long playerId) {
        Map<Long, long[]> acc = new HashMap<>();
        collectArmy(acc, powerMapper.cityUnitsOfPlayer(playerId));
        collectArmy(acc, powerMapper.expeditionUnitsOfPlayer(playerId));
        collectArmy(acc, powerMapper.phantomUnitsOfPlayer(playerId));
        for (PowerSnapshotMapper.PlayerTechRow r : powerMapper.techOfPlayer(playerId)) {
            accOf(acc, playerId)[1] += TECH_PER_LEVEL2 * (long) r.level * r.level;
        }
        for (PowerSnapshotMapper.PlayerDefenseRow r : powerMapper.defenseOfPlayer(playerId)) {
            accOf(acc, playerId)[2] += Math.round(r.cnt * defenseWeight(r.weapon));
        }
        for (PowerSnapshotMapper.PlayerWallRow r : powerMapper.wallOfPlayer(playerId)) {
            accOf(acc, playerId)[2] += r.wallLv * WALL_PER_LEVEL;
        }
        for (PowerSnapshotMapper.PlayerOfficerRow r : powerMapper.officersOfPlayer(playerId)) {
            accOf(acc, playerId)[3] += officerScore(r.star, r.level, r.logi, r.mil, r.scholar);
        }
        for (PowerSnapshotMapper.PlayerFormationRow r : powerMapper.formationsOfPlayer(playerId)) {
            accOf(acc, playerId)[4] += FORMATION_PER_LEVEL * r.level;
        }
        long[] a = acc.getOrDefault(playerId, new long[5]);
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("power", a[0] + a[1] + a[2] + a[3] + a[4]);
        m.put("army", a[0]);
        m.put("tech", a[1]);
        m.put("defense", a[2]);
        m.put("officer", a[3]);
        m.put("formation", a[4]);
        return m;
    }

    /** 兵力聚合：排除卡车（运输单位），按成本系数折算。 */
    private void collectArmy(Map<Long, long[]> acc, List<PowerSnapshotMapper.PlayerUnitRow> rows) {
        for (PowerSnapshotMapper.PlayerUnitRow r : rows) {
            if (r.unitType == TRANSPORT_UNIT_TYPE) continue;
            Double w = UNIT_WEIGHTS.get(r.unitType);
            if (w == null) continue;
            accOf(acc, r.playerId)[0] += Math.round(r.cnt * w);
        }
    }

    /** 城防武器战力系数：单座建设成本（矿+油+稀）÷ 108，与兵种同一归一化口径。 */
    private double defenseWeight(int weaponId) {
        GameConfigHolder.DefenseDef d = GameConfigHolder.defense(weaponId);
        return (d.cost.stone + d.cost.oil + d.cost.rare) / WEIGHT_BASE;
    }

    private long officerScore(int star, int level, int logi, int mil, int scholar) {
        return OFFICER_PER_STAR * star + OFFICER_PER_LEVEL * level
                + OFFICER_PER_ATTR * (logi + mil + scholar);
    }

    private long[] accOf(Map<Long, long[]> acc, long playerId) {
        return acc.computeIfAbsent(playerId, k -> new long[5]);
    }
}
