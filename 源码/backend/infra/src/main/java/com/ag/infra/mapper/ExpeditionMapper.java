package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;

import java.time.OffsetDateTime;
import java.util.List;

/** T18 expedition（40-数据库设计）：编成快照 JSONB 冻结 + 幂等键唯一。 */
@Mapper
public interface ExpeditionMapper {

    /** 幂等插入：@Select 映射 CTE 结果；冲突时无行返回 → null（TC-API-002 重复提交拦截） */
    @Select("WITH ins AS (INSERT INTO expedition(idempotent_key, city_id, type, from_tile_id, to_tile_id, " +
            "composition_snapshot, carrying, seed, status, depart_at, arrive_at) " +
            "VALUES(#{idemKey}::varchar, #{cityId}, #{type}, #{fromTileId}, #{toTileId}, " +
            "#{composition}::jsonb, #{carrying}::jsonb, #{seed}, #{status}, #{departAt}, #{arriveAt}) " +
            "ON CONFLICT (idempotent_key) DO NOTHING RETURNING id) SELECT id FROM ins")
    Long insert(@Param("idemKey") String idemKey, @Param("cityId") long cityId, @Param("type") int type,
                @Param("fromTileId") long fromTileId, @Param("toTileId") long toTileId,
                @Param("composition") String composition, @Param("carrying") String carrying,
                @Param("seed") long seed, @Param("status") String status,
                @Param("departAt") OffsetDateTime departAt, @Param("arriveAt") OffsetDateTime arriveAt);

    @Select("SELECT id, idempotent_key AS idemKey, city_id AS cityId, type, from_tile_id AS fromTileId, " +
            "to_tile_id AS toTileId, composition_snapshot AS composition, seed, status, " +
            "depart_at AS departAt, arrive_at AS arriveAt " +
            "FROM expedition WHERE city_id = #{cityId} ORDER BY id DESC LIMIT 50")
    List<Expedition> findByCityId(@Param("cityId") long cityId);

    @Select("SELECT id, idempotent_key AS idemKey, city_id AS cityId, type, from_tile_id AS fromTileId, " +
            "to_tile_id AS toTileId, composition_snapshot AS composition, carrying::text AS carrying, seed, status, " +
            "depart_at AS departAt, arrive_at AS arriveAt FROM expedition WHERE id = #{id}")
    Expedition findById(@Param("id") long id);

    @Update("UPDATE expedition SET status = #{status}, retreat_at = #{retreatAt} WHERE id = #{id}")
    void updateStatus(@Param("id") long id, @Param("status") String status,
                      @Param("retreatAt") OffsetDateTime retreatAt);

    @Select("SELECT id, idempotent_key AS idemKey FROM expedition WHERE idempotent_key = #{key}")
    Expedition findByIdemKey(@Param("key") String key);

    // ---- 指挥部：卡槽与在途部队（卡槽总口径：仅移动期间占用） ----

    @Select("SELECT COUNT(*) FROM expedition WHERE city_id = #{cityId} " +
            "AND status IN ('MOVING', 'FIGHTING', 'RETURNING', 'RETREATING')")
    int countMoving(@Param("cityId") long cityId);

    @Select("SELECT id, idempotent_key AS idemKey, city_id AS cityId, type, from_tile_id AS fromTileId, " +
            "to_tile_id AS toTileId, composition_snapshot AS composition, carrying::text AS carrying, seed, status, " +
            "depart_at AS departAt, arrive_at AS arriveAt, return_at AS returnAt " +
            "FROM expedition WHERE city_id = #{cityId} " +
            "AND status IN ('MOVING', 'FIGHTING', 'RETURNING', 'RETREATING', 'ARRIVED') ORDER BY id DESC LIMIT 50")
    List<Expedition> findActiveByCity(@Param("cityId") long cityId);

    /** 目的地驻军：同一城市在该地块的 ARRIVED 编队（运输/采集读取携带池） */
    @Select("SELECT id, idempotent_key AS idemKey, city_id AS cityId, type, from_tile_id AS fromTileId, " +
            "to_tile_id AS toTileId, composition_snapshot AS composition, carrying::text AS carrying, seed, status, " +
            "depart_at AS departAt, arrive_at AS arriveAt, return_at AS returnAt FROM expedition " +
            "WHERE city_id = #{cityId} AND to_tile_id = #{tileId} AND status = 'ARRIVED' ORDER BY id")
    List<Expedition> findArrivedAt(@Param("cityId") long cityId, @Param("tileId") long tileId);

    /** 结算前锁定单条远征，防止 scheduler 与页面轮询并发重复结算。 */
    @Select("SELECT id, idempotent_key AS idemKey, city_id AS cityId, type, from_tile_id AS fromTileId, " +
            "to_tile_id AS toTileId, composition_snapshot AS composition, carrying::text AS carrying, seed, status, " +
            "depart_at AS departAt, arrive_at AS arriveAt, return_at AS returnAt FROM expedition " +
            "WHERE id = #{id} FOR UPDATE")
    Expedition lockById(@Param("id") long id);

    /** 去程到点（MOVING 且 arrive_at 已过） */
    @Select("SELECT id, idempotent_key AS idemKey, city_id AS cityId, type, from_tile_id AS fromTileId, " +
            "to_tile_id AS toTileId, composition_snapshot AS composition, carrying::text AS carrying, seed, status, " +
            "depart_at AS departAt, arrive_at AS arriveAt FROM expedition " +
            "WHERE status = 'MOVING' AND arrive_at <= #{now} ORDER BY id LIMIT #{limit}")
    List<Expedition> findDueArrivals(@Param("now") OffsetDateTime now, @Param("limit") int limit);

    /** 返程到点（RETURNING/RETREATING 且 return_at 已过；历史数据 return_at 为空按立即到点处理） */
    @Select("SELECT id, idempotent_key AS idemKey, city_id AS cityId, type, from_tile_id AS fromTileId, " +
            "to_tile_id AS toTileId, composition_snapshot AS composition, carrying::text AS carrying, seed, status, " +
            "depart_at AS departAt, arrive_at AS arriveAt, return_at AS returnAt FROM expedition " +
            "WHERE status IN ('RETURNING', 'RETREATING') " +
            "AND (return_at <= #{now} OR return_at IS NULL) ORDER BY id LIMIT #{limit}")
    List<Expedition> findDueReturns(@Param("now") OffsetDateTime now, @Param("limit") int limit);

    /** 加速券：缩短去程；只改 MOVING。 */
    @Update("UPDATE expedition SET arrive_at = #{finishAt} WHERE id = #{id} AND status = 'MOVING'")
    int accelerateArrival(@Param("id") long id, @Param("finishAt") OffsetDateTime finishAt);

    /** 加速券：缩短返程；只改 RETURNING/RETREATING。 */
    @Update("UPDATE expedition SET return_at = #{finishAt} WHERE id = #{id} AND status IN ('RETURNING','RETREATING')")
    int accelerateReturn(@Param("id") long id, @Param("finishAt") OffsetDateTime finishAt);

    /** 抵达战斗结束 → 转返程（return_at = 预计回城时刻） */
    @Update("UPDATE expedition SET status = #{status}, return_at = #{returnAt} WHERE id = #{id}")
    void setReturnLeg(@Param("id") long id, @Param("status") String status,
                      @Param("returnAt") OffsetDateTime returnAt);

    @Update("UPDATE expedition SET status = 'DONE' WHERE id = #{id}")
    void finish(@Param("id") long id);

    /** 征服成功：部队留驻目的地（ARRIVED，不占卡槽） */
    @Update("UPDATE expedition SET status = 'ARRIVED' WHERE id = #{id}")
    void markArrived(@Param("id") long id);

    @Update("UPDATE expedition SET status = 'FIGHTING' WHERE id = #{id}")
    void markFighting(@Param("id") long id);

    /** 进程重启恢复：FIGHTING 重新到点，交给调度器重开实时战斗。 */
    @Update("UPDATE expedition SET status = 'MOVING', arrive_at = now() WHERE status = 'FIGHTING'")
    int resetFighting();

    @Select("SELECT id, city_id AS cityId, from_tile_id AS fromTileId, " +
            "to_tile_id AS toTileId, type, composition_snapshot AS composition, " +
            "carrying::text AS carrying, seed, status, depart_at AS departAt, arrive_at AS arriveAt " +
            "FROM expedition WHERE status = 'FIGHTING' ORDER BY id")
    List<Expedition> findFighting();

    /** 携带物（幸存部队 + 战利品）整体替换 */
    @Update("UPDATE expedition SET carrying = #{carrying}::jsonb WHERE id = #{id}")
    void updateCarrying(@Param("id") long id, @Param("carrying") String carrying);

    class Expedition {
        public long id;
        public String idemKey;
        public long cityId;
        public int type;
        public long fromTileId;
        public long toTileId;
        public String composition;
        public String carrying;
        public long seed;
        public String status;
        public OffsetDateTime departAt;
        public OffsetDateTime arriveAt;
        public OffsetDateTime returnAt;
    }
}
