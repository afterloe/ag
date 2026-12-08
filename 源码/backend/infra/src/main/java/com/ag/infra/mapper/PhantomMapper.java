package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;

import java.time.LocalDate;
import java.time.OffsetDateTime;
import java.util.List;
import java.util.Map;

/** 域外黑洞活动（V30）：出征流水、每日次数、积分伤害榜。 */
@Mapper
public interface PhantomMapper {

    @Insert("INSERT INTO phantom_attempt(player_id, game_day, used) VALUES(#{playerId}, #{gameDay}, 1) " +
            "ON CONFLICT (player_id, game_day) DO UPDATE SET used = phantom_attempt.used + 1")
    int incAttempt(@Param("playerId") long playerId, @Param("gameDay") LocalDate gameDay);

    /** 无记录时可能返回 null，故用包装类型由调用方兜底。 */
    @Select("SELECT used FROM phantom_attempt WHERE player_id=#{playerId} AND game_day=#{gameDay}")
    Integer attemptsOf(@Param("playerId") long playerId, @Param("gameDay") LocalDate gameDay);

    /** RETURNING id 写法与 ReportMapper.insertReturning 一致，必须用 @Select。 */
    @Select("INSERT INTO phantom_battle(player_id, city_id, report_id, game_day, attempts_seq, " +
            "total_units, limb_total, attacks, damage, result, battle_end_at, return_at) " +
            "VALUES(#{playerId}, #{cityId}, #{reportId}, #{gameDay}, #{seq}, #{totalUnits}, #{limbTotal}, " +
            "0, 0, 'PENDING', #{now}, #{returnAt}) RETURNING id")
    long insertBattle(@Param("playerId") long playerId, @Param("cityId") long cityId,
                      @Param("reportId") long reportId, @Param("gameDay") LocalDate gameDay,
                      @Param("seq") int seq, @Param("totalUnits") long totalUnits,
                      @Param("limbTotal") long limbTotal,
                      @Param("now") OffsetDateTime now, @Param("returnAt") OffsetDateTime returnAt);

    /** 战斗快照/种子/指挥/已推进回合数：用于进程重启后原样重放。 */
    @Update("UPDATE phantom_battle SET snapshot_json=#{snapshotJson}::jsonb, seed=#{seed}, " +
            "commands_json=#{commandsJson}::jsonb, rounds_done=#{roundsDone} WHERE id=#{id}")
    int saveCheckpoint(@Param("id") long id, @Param("snapshotJson") String snapshotJson,
                       @Param("seed") long seed, @Param("commandsJson") String commandsJson,
                       @Param("roundsDone") int roundsDone);

    /** 可恢复的战斗：PENDING 且已落快照。启动时按 commands_json 重放。 */
    @Select("SELECT id, player_id AS playerId, city_id AS cityId, report_id AS reportId, " +
            "game_day AS gameDay, attempts_seq AS seq, total_units AS totalUnits, limb_total AS limbTotal, " +
            "snapshot_json::text AS snapshotJson, seed, commands_json::text AS commandsJson, " +
            "rounds_done AS roundsDone FROM phantom_battle " +
            "WHERE result='PENDING' AND snapshot_json IS NOT NULL ORDER BY id")
    List<ResumeRow> findResumable();

    /** 旧数据/无快照的 PENDING 场：标记 VOID，走返程还兵但不计分（避免永久卡在 PENDING）。 */
    @Update("UPDATE phantom_battle SET result='VOID', battle_end_at=now(), return_at=now(), " +
            "participation_granted=FALSE WHERE result='PENDING' AND snapshot_json IS NULL")
    int recoverUnresumable();

    /** 结算：同时重算返程时刻（返程从战斗结束起算，避免出征时预设值早于实际结束）。 */
    @Update("UPDATE phantom_battle SET attacks=#{attacks}, damage=#{damage}, result=#{result}, " +
            "battle_end_at=#{battleEndAt}, game_day=#{gameDay}, return_at=#{returnAt} WHERE id=#{id}")
    int finishBattle(@Param("id") long id, @Param("attacks") int attacks, @Param("damage") long damage,
                     @Param("result") String result, @Param("battleEndAt") OffsetDateTime battleEndAt,
                     @Param("gameDay") LocalDate gameDay, @Param("returnAt") OffsetDateTime returnAt);

    /** 指挥部/战力用：尚未返程结算的域外队伍（含战斗中与返程中）。 */
    @Select("SELECT b.id, b.city_id AS cityId, b.result, b.return_at AS returnAt, " +
            "b.report_id AS reportId, r.payload AS payload FROM phantom_battle b " +
            "LEFT JOIN battle_report r ON r.id = b.report_id " +
            "WHERE b.city_id=#{cityId} AND b.participation_granted=FALSE ORDER BY b.id")
    List<ActiveRow> activeByCity(@Param("cityId") long cityId);

    @Select("SELECT id, player_id AS playerId, city_id AS cityId, report_id AS reportId, " +
            "game_day AS gameDay, attempts_seq AS seq, total_units AS totalUnits, limb_total AS limbTotal, " +
            "attacks, damage, result, battle_end_at AS battleEndAt, return_at AS returnAt " +
            "FROM phantom_battle WHERE id=#{id}")
    BattleRow findBattle(@Param("id") long id);

    /** 恢复：战报已 FINISHED 但 phantom_battle 仍是 PENDING（finishHook 中断/旧版本遗留）。 */
    @Update("UPDATE phantom_battle b SET result = CASE WHEN r.payload->>'winner' = 'ATTACKER' THEN 'SUCCESS' ELSE 'FAIL' END, " +
            "battle_end_at = now(), return_at = now(), participation_granted = FALSE " +
            "FROM battle_report r WHERE b.report_id = r.id AND b.result = 'PENDING' " +
            "AND b.participation_granted = FALSE AND r.payload->'live'->>'status' = 'FINISHED' " +
            "AND COALESCE(r.payload->>'phantom','false') <> 'true'")
    int recoverFinishedPending();

    /** 返程到点且未发参与奖的记录 */
    @Select("SELECT id, player_id AS playerId, city_id AS cityId, total_units AS totalUnits, " +
            "report_id AS reportId FROM phantom_battle " +
            "WHERE result IN ('SUCCESS','FAIL','VOID') AND return_at <= now() AND participation_granted = FALSE " +
            "ORDER BY return_at LIMIT #{limit}")
    List<ReturnRow> dueReturns(@Param("limit") int limit);

    @Update("UPDATE phantom_battle SET participation_granted = TRUE WHERE id=#{id} AND participation_granted = FALSE")
    int markGranted(@Param("id") long id);

    /** 当日幻影种族（全服共用）。 */
    @Select("SELECT race_id FROM phantom_daily_race WHERE game_day=#{gameDay}")
    Integer findDailyRace(@Param("gameDay") LocalDate gameDay);

    @Insert("INSERT INTO phantom_daily_race(game_day, race_id) VALUES(#{gameDay}, #{raceId}) " +
            "ON CONFLICT (game_day) DO NOTHING")
    int insertDailyRace(@Param("gameDay") LocalDate gameDay, @Param("raceId") int raceId);

    /** 某游戏日全部已结算战斗（用于排名聚合） */
    @Select("SELECT player_id AS playerId, attacks, damage, result FROM phantom_battle " +
            "WHERE game_day=#{gameDay} AND result IN ('SUCCESS','FAIL')")
    List<ScoreRow> scoresOfDay(@Param("gameDay") LocalDate gameDay);

    @Insert("INSERT INTO phantom_rank(game_day, player_id, rank_no, attacks, damage, battles, reward_items) " +
            "VALUES(#{gameDay}, #{playerId}, #{rankNo}, #{attacks}, #{damage}, #{battles}, #{rewardItems}::jsonb) " +
            "ON CONFLICT (game_day, player_id) DO UPDATE SET rank_no=EXCLUDED.rank_no, attacks=EXCLUDED.attacks, " +
            "damage=EXCLUDED.damage, battles=EXCLUDED.battles, reward_items=EXCLUDED.reward_items, settled_at=now()")
    int upsertRank(@Param("gameDay") LocalDate gameDay, @Param("playerId") long playerId,
                   @Param("rankNo") int rankNo, @Param("attacks") int attacks, @Param("damage") long damage,
                   @Param("battles") int battles, @Param("rewardItems") String rewardItems);

    @Select("SELECT rank_no AS rankNo, player_id AS playerId, attacks, damage, battles " +
            "FROM phantom_rank WHERE game_day=#{gameDay} ORDER BY rank_no LIMIT #{limit} OFFSET #{offset}")
    List<RankRow> rankPage(@Param("gameDay") LocalDate gameDay, @Param("limit") int limit, @Param("offset") int offset);

    @Select("SELECT COUNT(*) FROM phantom_rank WHERE game_day=#{gameDay}")
    int rankCount(@Param("gameDay") LocalDate gameDay);

    @Select("SELECT rank_no AS rankNo, attacks, damage, battles FROM phantom_rank " +
            "WHERE game_day=#{gameDay} AND player_id=#{playerId}")
    RankRow myRank(@Param("gameDay") LocalDate gameDay, @Param("playerId") long playerId);

    /** 抢占发奖权：只有第一次结算能把 FALSE 改成 TRUE 并返回 1，重复结算返回 0（防重复发奖）。 */
    @Update("UPDATE phantom_rank SET reward_granted = TRUE " +
            "WHERE game_day=#{gameDay} AND player_id=#{playerId} AND reward_granted = FALSE")
    int claimReward(@Param("gameDay") LocalDate gameDay, @Param("playerId") long playerId);

    @Select("SELECT COALESCE(SUM(attacks),0) FROM phantom_battle WHERE game_day=#{gameDay} AND player_id=#{playerId} AND result IN ('SUCCESS','FAIL')")
    int liveAttacks(@Param("gameDay") LocalDate gameDay, @Param("playerId") long playerId);

    @Select("SELECT COALESCE(SUM(damage),0) FROM phantom_battle WHERE game_day=#{gameDay} AND player_id=#{playerId} AND result IN ('SUCCESS','FAIL')")
    long liveDamage(@Param("gameDay") LocalDate gameDay, @Param("playerId") long playerId);

    class BattleRow {
        public long id; public long playerId; public long cityId; public Long reportId;
        public LocalDate gameDay; public int seq; public long totalUnits; public long limbTotal;
        public int attacks; public long damage; public String result;
        public OffsetDateTime battleEndAt; public OffsetDateTime returnAt;
    }
    class ResumeRow {
        public long id; public long playerId; public long cityId; public Long reportId;
        public LocalDate gameDay; public int seq; public long totalUnits; public long limbTotal;
        public String snapshotJson; public long seed; public String commandsJson; public int roundsDone;
    }
    class ActiveRow {
        public long id; public long cityId; public String result;
        public OffsetDateTime returnAt; public Long reportId; public String payload;
    }
    class ReturnRow {
        public long id; public long playerId; public long cityId; public long totalUnits; public Long reportId;
    }
    class ScoreRow {
        public long playerId; public int attacks; public long damage; public String result;
    }
    class RankRow {
        public int rankNo; public long playerId; public int attacks; public long damage; public int battles;
    }
}
