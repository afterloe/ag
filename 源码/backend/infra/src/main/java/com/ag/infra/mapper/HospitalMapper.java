package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;

import java.time.OffsetDateTime;
import java.util.List;

/** 医院战损池：只保存近 24 小时可治疗的损失，超时由查询过滤/定时清理。 */
@Mapper
public interface HospitalMapper {

    class HospitalLoss {
        public long id;
        public long cityId;
        public long playerId;
        public int troopType;
        public long count;
        public OffsetDateTime lostAt;
    }

    @Insert("INSERT INTO hospital_loss(city_id, player_id, troop_type, count, lost_at) " +
            "VALUES(#{cityId}, #{playerId}, #{troopType}, #{count}, #{lostAt})")
    void insert(@Param("cityId") long cityId, @Param("playerId") long playerId,
                @Param("troopType") int troopType, @Param("count") long count,
                @Param("lostAt") OffsetDateTime lostAt);

    @Select("SELECT id, city_id AS cityId, player_id AS playerId, troop_type AS troopType, " +
            "count, lost_at AS lostAt FROM hospital_loss " +
            "WHERE city_id = #{cityId} AND lost_at >= #{since} ORDER BY lost_at, id")
    List<HospitalLoss> findRecent(@Param("cityId") long cityId, @Param("since") OffsetDateTime since);

    @Delete("DELETE FROM hospital_loss WHERE id = #{id}")
    void delete(@Param("id") long id);

    @Delete("DELETE FROM hospital_loss WHERE lost_at < #{before}")
    int purgeBefore(@Param("before") OffsetDateTime before);
}
