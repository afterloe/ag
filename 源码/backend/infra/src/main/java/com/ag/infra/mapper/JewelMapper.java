package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;

import java.util.List;

/** 珠宝栏（12-珠宝与官职系统）：每种珠宝一行，不占城市仓库。 */
@Mapper
public interface JewelMapper {

    @Select("SELECT jewel_type AS jewelType, count FROM player_jewel " +
            "WHERE player_id = #{playerId} AND count > 0 ORDER BY jewel_type")
    List<PlayerJewel> findByPlayer(@Param("playerId") long playerId);

    @Insert("INSERT INTO player_jewel(player_id, jewel_type, count) VALUES(#{playerId}, #{jewelType}, #{count}) " +
            "ON CONFLICT (player_id, jewel_type) DO UPDATE SET count = player_jewel.count + EXCLUDED.count")
    void grant(@Param("playerId") long playerId, @Param("jewelType") int jewelType, @Param("count") int count);

    /** 升品扣珠宝：count 必须足够，返回受影响行数（0 表示不足）。 */
    @Update("UPDATE player_jewel SET count = count - #{count} " +
            "WHERE player_id = #{playerId} AND jewel_type = #{jewelType} AND count >= #{count}")
    int consume(@Param("playerId") long playerId, @Param("jewelType") int jewelType,
                @Param("count") int count);

    class PlayerJewel {
        public int jewelType;
        public int count;
    }
}
