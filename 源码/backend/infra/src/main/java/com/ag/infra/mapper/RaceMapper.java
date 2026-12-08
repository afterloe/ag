package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;

import java.time.OffsetDateTime;

/** 账号级种族选择（V32）。 */
@Mapper
public interface RaceMapper {

    class RaceRow {
        public long playerId;
        public int raceId;
        public OffsetDateTime chosenAt;
        public OffsetDateTime changedAt;
    }

    @Select("SELECT player_id AS playerId, race_id AS raceId, chosen_at AS chosenAt, " +
            "changed_at AS changedAt FROM player_race WHERE player_id = #{playerId}")
    RaceRow findByPlayer(@Param("playerId") long playerId);

    @Insert("INSERT INTO player_race(player_id, race_id, chosen_at, changed_at) " +
            "VALUES(#{playerId}, #{raceId}, now(), NULL)")
    int insert(@Param("playerId") long playerId, @Param("raceId") int raceId);

    @Update("UPDATE player_race SET race_id = #{raceId}, chosen_at = now(), changed_at = now() " +
            "WHERE player_id = #{playerId}")
    int update(@Param("playerId") long playerId, @Param("raceId") int raceId);
}
