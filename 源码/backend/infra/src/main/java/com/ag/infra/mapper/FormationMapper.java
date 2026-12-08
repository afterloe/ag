package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;

import java.util.List;

/** 玩家阵法等级（09-阵法系统）：习得后 1 级，阵法秘典升级，上限 5 级。 */
@Mapper
public interface FormationMapper {

    @Select("SELECT level FROM player_formation WHERE player_id = #{playerId} AND formation_id = #{formationId}")
    Integer levelOf(@Param("playerId") long playerId, @Param("formationId") int formationId);

    @Select("SELECT formation_id AS formationId, level FROM player_formation " +
            "WHERE player_id = #{playerId} ORDER BY formation_id")
    List<PlayerFormation> findByPlayer(@Param("playerId") long playerId);

    @Insert("INSERT INTO player_formation(player_id, formation_id, level) VALUES(#{playerId}, #{formationId}, #{level}) " +
            "ON CONFLICT (player_id, formation_id) DO UPDATE SET level = #{level}")
    void grant(@Param("playerId") long playerId, @Param("formationId") int formationId, @Param("level") int level);

    @Delete("DELETE FROM player_formation WHERE player_id = #{playerId} AND formation_id = #{formationId}")
    int remove(@Param("playerId") long playerId, @Param("formationId") int formationId);

    class PlayerFormation {
        public int formationId;
        public int level;
    }
}
