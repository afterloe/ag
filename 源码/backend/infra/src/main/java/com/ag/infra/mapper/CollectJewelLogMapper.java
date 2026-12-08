package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;

import java.time.OffsetDateTime;
import java.util.List;

/** 采集珠宝摇奖记录（12.2）：一次采集结算一行，可回溯逐次判定明细。 */
@Mapper
public interface CollectJewelLogMapper {

    @Insert("INSERT INTO collect_jewel_log(player_id, tile_id, terrain, start_at, end_at, " +
            "elapsed_hours, roll_count, hit_count, guaranteed, detail) " +
            "VALUES(#{playerId}, #{tileId}, #{terrain}, #{startAt}, #{endAt}, " +
            "#{elapsedHours}, #{rollCount}, #{hitCount}, #{guaranteed}, CAST(#{detail} AS jsonb))")
    void insert(Log row);

    @Select("SELECT id, tile_id AS tileId, terrain, start_at AS startAt, end_at AS endAt, " +
            "elapsed_hours AS elapsedHours, roll_count AS rollCount, hit_count AS hitCount, " +
            "guaranteed, detail FROM collect_jewel_log " +
            "WHERE player_id = #{playerId} ORDER BY id DESC LIMIT #{limit}")
    List<Log> findByPlayer(@Param("playerId") long playerId, @Param("limit") int limit);

    class Log {
        public long id;
        public long playerId;
        public long tileId;
        public int terrain;
        public OffsetDateTime startAt;
        public OffsetDateTime endAt;
        public long elapsedHours;
        public int rollCount;
        public int hitCount;
        public boolean guaranteed;
        public String detail;   // JSONB 原文，下发前端解析
    }
}
