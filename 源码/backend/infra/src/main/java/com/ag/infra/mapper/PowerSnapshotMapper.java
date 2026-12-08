package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;
import java.time.OffsetDateTime;
import java.util.List;

/**
 * 全区排行榜（新增）：战力快照表读写 + 各维度聚合查询。
 * 全量聚合供定时任务 15 分钟快照；按玩家聚合供个人实时战力现算。
 */
@Mapper
public interface PowerSnapshotMapper {

    // ---- 聚合行 ----

    class PlayerUnitRow {
        public long playerId;
        public int unitType;
        public long cnt;
    }

    class PlayerTechRow {
        public long playerId;
        public int techId;
        public int level;
    }

    class PlayerDefenseRow {
        public long playerId;
        public int weapon;
        public long cnt;
    }

    class PlayerWallRow {
        public long playerId;
        public long wallLv;
    }

    class PlayerOfficerRow {
        public long playerId;
        public int star;
        public int level;
        public int logi;
        public int mil;
        public int scholar;
    }

    class PlayerFormationRow {
        public long playerId;
        public int formationId;
        public int level;
    }

    class Snapshot {
        public long playerId;
        public long power;
        public long powerArmy;
        public long powerTech;
        public long powerDefense;
        public long powerOfficer;
        public long powerFormation;
    }

    // ---- 全量聚合（定时任务） ----

    /** 城内存量兵力：按玩家、兵种汇总 */
    @Select("SELECT c.player_id AS playerId, u.unit_type AS unitType, SUM(u.unit_count) AS cnt " +
            "FROM city_unit u JOIN city c ON c.id = u.city_id " +
            "GROUP BY c.player_id, u.unit_type")
    List<PlayerUnitRow> cityUnitsAll();

    /** 出征/驻地兵力：所有未 DONE 的远征快照（行军/战斗/驻扎/采集中的部队全计入） */
    @Select("SELECT c.player_id AS playerId, (u->>'troopType')::int AS unitType, " +
            "SUM((u->>'count')::bigint) AS cnt " +
            "FROM expedition e JOIN city c ON c.id = e.city_id " +
            "CROSS JOIN LATERAL jsonb_array_elements(e.composition_snapshot -> 'attacker' -> 'units') AS u " +
            "WHERE e.status <> 'DONE' " +
            "GROUP BY c.player_id, (u->>'troopType')::int")
    List<PlayerUnitRow> expeditionUnitsAll();

    /** 域外黑洞中尚未返程结算的部队（含战斗/返程），按玩家和兵种聚合。 */
    @Select("SELECT b.player_id AS playerId, (u->>'type')::int AS unitType, " +
            "SUM((u->>'count')::bigint) AS cnt " +
            "FROM phantom_battle b JOIN battle_report r ON r.id = b.report_id " +
            "CROSS JOIN LATERAL jsonb_array_elements(r.payload -> 'attacker') AS u " +
            "WHERE b.participation_granted = FALSE GROUP BY b.player_id, (u->>'type')::int")
    List<PlayerUnitRow> phantomUnitsAll();

    @Select("SELECT #{playerId} AS playerId, (u->>'type')::int AS unitType, " +
            "SUM((u->>'count')::bigint) AS cnt " +
            "FROM phantom_battle b JOIN battle_report r ON r.id = b.report_id " +
            "CROSS JOIN LATERAL jsonb_array_elements(r.payload -> 'attacker') AS u " +
            "WHERE b.player_id = #{playerId} AND b.participation_granted = FALSE " +
            "GROUP BY (u->>'type')::int")
    List<PlayerUnitRow> phantomUnitsOfPlayer(@Param("playerId") long playerId);

    @Select("SELECT player_id AS playerId, tech_id AS techId, level " +
            "FROM player_tech WHERE level > 0")
    List<PlayerTechRow> techAll();

    @Select("SELECT c.player_id AS playerId, d.weapon, d.count AS cnt " +
            "FROM city_defense d JOIN city c ON c.id = d.city_id WHERE d.count > 0")
    List<PlayerDefenseRow> defenseAll();

    /** 城墙等级（building_type = 8）：按玩家汇总各城城墙等级之和 */
    @Select("SELECT c.player_id AS playerId, SUM(b.level) AS wallLv " +
            "FROM building b JOIN city c ON c.id = b.city_id " +
            "WHERE b.building_type = 8 GROUP BY c.player_id")
    List<PlayerWallRow> wallAll();

    /** 参谋部在编军官（status = 2；军校推荐位不属于玩家） */
    @Select("SELECT c.player_id AS playerId, o.star, o.level, o.logi, o.mil, o.scholar " +
            "FROM officer o JOIN city c ON c.id = o.city_id WHERE o.status = 2")
    List<PlayerOfficerRow> officerAll();

    @Select("SELECT player_id AS playerId, formation_id AS formationId, level " +
            "FROM player_formation")
    List<PlayerFormationRow> formationAll();

    @Select("SELECT id FROM player")
    List<Long> allPlayerIds();

    // ---- 按玩家聚合（个人实时战力） ----

    @Select("SELECT #{playerId} AS playerId, u.unit_type AS unitType, SUM(u.unit_count) AS cnt " +
            "FROM city_unit u JOIN city c ON c.id = u.city_id " +
            "WHERE c.player_id = #{playerId} GROUP BY u.unit_type")
    List<PlayerUnitRow> cityUnitsOfPlayer(@Param("playerId") long playerId);

    @Select("SELECT #{playerId} AS playerId, (u->>'troopType')::int AS unitType, SUM((u->>'count')::bigint) AS cnt " +
            "FROM expedition e JOIN city c ON c.id = e.city_id " +
            "CROSS JOIN LATERAL jsonb_array_elements(e.composition_snapshot -> 'attacker' -> 'units') AS u " +
            "WHERE c.player_id = #{playerId} AND e.status <> 'DONE' " +
            "GROUP BY (u->>'troopType')::int")
    List<PlayerUnitRow> expeditionUnitsOfPlayer(@Param("playerId") long playerId);

    @Select("SELECT #{playerId} AS playerId, tech_id AS techId, level " +
            "FROM player_tech WHERE player_id = #{playerId} AND level > 0")
    List<PlayerTechRow> techOfPlayer(@Param("playerId") long playerId);

    @Select("SELECT #{playerId} AS playerId, d.weapon, d.count AS cnt " +
            "FROM city_defense d JOIN city c ON c.id = d.city_id " +
            "WHERE c.player_id = #{playerId} AND d.count > 0")
    List<PlayerDefenseRow> defenseOfPlayer(@Param("playerId") long playerId);

    @Select("SELECT #{playerId} AS playerId, COALESCE(SUM(b.level), 0) AS wallLv " +
            "FROM building b JOIN city c ON c.id = b.city_id " +
            "WHERE c.player_id = #{playerId} AND b.building_type = 8")
    List<PlayerWallRow> wallOfPlayer(@Param("playerId") long playerId);

    @Select("SELECT #{playerId} AS playerId, o.star, o.level, o.logi, o.mil, o.scholar " +
            "FROM officer o JOIN city c ON c.id = o.city_id " +
            "WHERE c.player_id = #{playerId} AND o.status = 2")
    List<PlayerOfficerRow> officersOfPlayer(@Param("playerId") long playerId);

    @Select("SELECT #{playerId} AS playerId, formation_id AS formationId, level " +
            "FROM player_formation WHERE player_id = #{playerId}")
    List<PlayerFormationRow> formationsOfPlayer(@Param("playerId") long playerId);

    // ---- 快照写入 ----

    @Insert("<script>INSERT INTO player_power_snapshot(player_id, power, power_army, power_tech, " +
            "power_defense, power_officer, power_formation, computed_at) VALUES " +
            "<foreach collection='list' item='s' separator=','>" +
            "(#{s.playerId}, #{s.power}, #{s.powerArmy}, #{s.powerTech}, #{s.powerDefense}, " +
            "#{s.powerOfficer}, #{s.powerFormation}, now())" +
            "</foreach> " +
            "ON CONFLICT (player_id) DO UPDATE SET power = EXCLUDED.power, " +
            "power_army = EXCLUDED.power_army, power_tech = EXCLUDED.power_tech, " +
            "power_defense = EXCLUDED.power_defense, power_officer = EXCLUDED.power_officer, " +
            "power_formation = EXCLUDED.power_formation, computed_at = now()</script>")
    void upsertAll(@Param("list") List<Snapshot> list);

    // ---- 榜单查询 ----

    class PowerRow {
        public long rankNo;
        public long playerId;
        public String username;
        public long raceId;
        public long cityCount;
        public long power;
        public long powerArmy;
        public long powerTech;
        public long powerDefense;
        public long powerOfficer;
        public long powerFormation;
    }

    @Select("SELECT ROW_NUMBER() OVER (ORDER BY s.power DESC, s.player_id) AS rankNo, " +
            "s.player_id AS playerId, p.username, COALESCE(pr.race_id, 0) AS raceId, " +
            "(SELECT COUNT(*) FROM city c WHERE c.player_id = s.player_id) AS cityCount, s.power, " +
            "s.power_army AS powerArmy, s.power_tech AS powerTech, s.power_defense AS powerDefense, " +
            "s.power_officer AS powerOfficer, s.power_formation AS powerFormation " +
            "FROM player_power_snapshot s JOIN player p ON p.id = s.player_id " +
            "LEFT JOIN player_race pr ON pr.player_id = s.player_id " +
            "ORDER BY s.power DESC, s.player_id LIMIT #{limit} OFFSET #{offset}")
    List<PowerRow> powerPage(@Param("limit") int limit, @Param("offset") int offset);

    class RankOfRow {
        public long rankNo;
        public long power;
    }

    @Select("SELECT t.rankNo, t.power FROM (" +
            "SELECT ROW_NUMBER() OVER (ORDER BY power DESC, player_id) AS rankNo, player_id, power " +
            "FROM player_power_snapshot) t WHERE t.player_id = #{playerId}")
    RankOfRow rankOfPlayer(@Param("playerId") long playerId);

    class OfficialRow {
        public long rankNo;
        public long playerId;
        public String username;
        public long raceId;
        public long cityCount;
        public int rankCode;
        public long power;
    }

    /** 官职榜：品级降序，同品级按战力快照降序（战力并列按注册先后）。 */
    @Select("SELECT ROW_NUMBER() OVER (ORDER BY p.rank_code DESC, COALESCE(s.power, 0) DESC, p.id) AS rankNo, " +
            "p.id AS playerId, p.username, COALESCE(pr.race_id, 0) AS raceId, " +
            "(SELECT COUNT(*) FROM city c WHERE c.player_id = p.id) AS cityCount, p.rank_code AS rankCode, " +
            "COALESCE(s.power, 0) AS power " +
            "FROM player p LEFT JOIN player_power_snapshot s ON s.player_id = p.id " +
            "LEFT JOIN player_race pr ON pr.player_id = p.id " +
            "ORDER BY p.rank_code DESC, COALESCE(s.power, 0) DESC, p.id LIMIT #{limit} OFFSET #{offset}")
    List<OfficialRow> officialPage(@Param("limit") int limit, @Param("offset") int offset);

    @Select("SELECT COUNT(*) FROM player")
    long countPlayers();

    @Select("SELECT t.rankNo FROM (" +
            "SELECT ROW_NUMBER() OVER (ORDER BY p.rank_code DESC, COALESCE(s.power, 0) DESC, p.id) AS rankNo, " +
            "p.id AS pid FROM player p LEFT JOIN player_power_snapshot s ON s.player_id = p.id) t " +
            "WHERE t.pid = #{playerId}")
    Long officialRankOf(@Param("playerId") long playerId);

    @Select("SELECT COALESCE(s.power, 0) FROM player p " +
            "LEFT JOIN player_power_snapshot s ON s.player_id = p.id WHERE p.id = #{playerId}")
    long powerOfPlayer(@Param("playerId") long playerId);
}
