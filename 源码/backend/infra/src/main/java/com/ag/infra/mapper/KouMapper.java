package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;

import java.time.OffsetDateTime;
import java.util.List;

/** T20 kou（40-数据库设计）：四重随机快照 JSONB + 2h 重刷到期。 */
@Mapper
public interface KouMapper {

    @Select("SELECT tile_id AS tileId, level, wall_state AS wallState, broken, broken_since AS brokenSince, " +
            "troops_snapshot AS troops, officer_snapshot AS officer, formation_id AS formationId, " +
            "defense_snapshot AS defense, next_respawn_at AS nextRespawnAt, source, coastal " +
            "FROM kou WHERE next_respawn_at <= #{now} ORDER BY next_respawn_at LIMIT #{limit}")
    List<Kou> findDue(@Param("now") OffsetDateTime now, @Param("limit") int limit);

    /** 重刷落地：整体快照替换 + 城墙复位满血（击破后满 2h 满血复活，13） */
    @Update("UPDATE kou SET wall_state = 1.00, broken = false, broken_since = NULL, " +
            "troops_snapshot = #{troops}::jsonb, officer_snapshot = #{officer}::jsonb, " +
            "formation_id = #{formationId}, defense_snapshot = #{defense}::jsonb, coastal = #{coastal}, " +
            "next_respawn_at = #{nextRespawnAt} WHERE tile_id = #{tileId}")
    void respawn(@Param("tileId") long tileId, @Param("troops") String troops,
                 @Param("officer") String officer, @Param("formationId") int formationId,
                 @Param("defense") String defense, @Param("nextRespawnAt") OffsetDateTime nextRespawnAt,
                 @Param("coastal") boolean coastal);

    /** 击破寇：清空守军/军官/城防，城墙进入破损状态，并在 2 小时后重刷。 */
    @Update("UPDATE kou SET broken = true, broken_since = #{now}, wall_state = #{wallState}, " +
            "troops_snapshot = '{}'::jsonb, officer_snapshot = '{}'::jsonb, defense_snapshot = '{}'::jsonb, " +
            "next_respawn_at = #{now} + interval '2 hours' WHERE tile_id = #{tileId}")
    void markBroken(@Param("tileId") long tileId, @Param("wallState") double wallState,
                    @Param("now") OffsetDateTime now);

    @Select("SELECT tile_id AS tileId, level, wall_state AS wallState, broken, broken_since AS brokenSince, " +
            "troops_snapshot AS troops, officer_snapshot AS officer, formation_id AS formationId, " +
            "defense_snapshot AS defense, next_respawn_at AS nextRespawnAt, source, coastal FROM kou WHERE tile_id = #{tileId}")
    Kou findByTile(@Param("tileId") long tileId);

    /** 征服寇后清除据点记录，避免该地块被后续侦查/征服误判为寇。 */
    @Delete("DELETE FROM kou WHERE tile_id = #{tileId}")
    void deleteByTile(@Param("tileId") long tileId);

    /** 周三据点刷新：先清空全部现存寇，再按平原判定重建。 */
    @Delete("DELETE FROM kou")
    void deleteAll();

    @Insert("INSERT INTO kou(tile_id, level, next_respawn_at, troops_snapshot, officer_snapshot, " +
            "formation_id, defense_snapshot, source, coastal) VALUES(#{tileId}, #{level}, #{nextRespawnAt}, " +
            "#{troops}::jsonb, #{officer}::jsonb, #{formationId}, #{defense}::jsonb, 1, #{coastal})")
    void insert(@Param("tileId") long tileId, @Param("level") int level,
                @Param("nextRespawnAt") OffsetDateTime nextRespawnAt,
                @Param("troops") String troops, @Param("officer") String officer,
                @Param("formationId") int formationId, @Param("defense") String defense,
                @Param("coastal") boolean coastal);

    class Kou {
        public long tileId;
        public int level;
        public double wallState;
        public boolean broken;
        public OffsetDateTime brokenSince;
        public String troops;
        public String officer;
        public int formationId;
        public String defense;
        public OffsetDateTime nextRespawnAt;
        public int source;
        public boolean coastal;
    }
}
