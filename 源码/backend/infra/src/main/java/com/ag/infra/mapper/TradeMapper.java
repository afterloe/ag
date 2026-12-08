package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;

import java.time.OffsetDateTime;
import java.util.List;

/** 资源交易中心（设计文档第四章 1）：挂单 + 配送队列。 */
@Mapper
public interface TradeMapper {

    String COLS = "id, city_id AS cityId, order_type AS orderType, resource_type AS resourceType, " +
            "jewel_type AS jewelType, quantity, gold_amount AS goldAmount, status, " +
            "created_at AS createdAt, deliver_at AS deliverAt, finished_at AS finishedAt ";

    @Select("SELECT " + COLS + " FROM trade_order WHERE city_id=#{cityId} " +
            "AND status IN ('QUEUED','DELIVERING') ORDER BY created_at, id")
    List<TradeOrder> findActiveByCity(@Param("cityId") long cityId);

    @Select("SELECT COUNT(*) FROM trade_order WHERE city_id=#{cityId} AND status IN ('QUEUED','DELIVERING')")
    int countActive(@Param("cityId") long cityId);

    @Select("SELECT COUNT(*) FROM trade_order WHERE city_id=#{cityId} AND status='DELIVERING'")
    int countDelivering(@Param("cityId") long cityId);

    @Select("SELECT " + COLS + " FROM trade_order WHERE city_id=#{cityId} AND status='QUEUED' " +
            "ORDER BY created_at, id LIMIT 1")
    TradeOrder findNextQueued(@Param("cityId") long cityId);

    @Select("SELECT " + COLS + " FROM trade_order WHERE city_id=#{cityId} AND status='DELIVERING' " +
            "AND deliver_at <= #{now} ORDER BY deliver_at, id LIMIT #{limit}")
    List<TradeOrder> findDue(@Param("cityId") long cityId, @Param("now") OffsetDateTime now,
                             @Param("limit") int limit);

    @Select("SELECT " + COLS + " FROM trade_order WHERE city_id=#{cityId} AND status='QUEUED' " +
            "AND created_at <= #{cutoff} ORDER BY created_at, id LIMIT #{limit}")
    List<TradeOrder> findExpiredQueued(@Param("cityId") long cityId, @Param("cutoff") OffsetDateTime cutoff,
                                       @Param("limit") int limit);

    @Select("SELECT " + COLS + " FROM trade_order WHERE id=#{id} FOR UPDATE")
    TradeOrder lockById(@Param("id") long id);

    @Select("SELECT " + COLS + " FROM trade_order WHERE id=#{id}")
    TradeOrder findById(@Param("id") long id);

    @Select("SELECT DISTINCT city_id FROM trade_order WHERE status IN ('QUEUED','DELIVERING')")
    List<Long> findActiveCityIds();

    @Insert("INSERT INTO trade_order(city_id, order_type, resource_type, jewel_type, quantity, gold_amount, " +
            "status, deliver_at) VALUES(#{cityId}, #{orderType}, #{resourceType}, #{jewelType}, #{quantity}, " +
            "#{goldAmount}, #{status}, #{deliverAt})")
    @Options(useGeneratedKeys = true, keyProperty = "id")
    void insert(TradeOrder o);

    @Update("UPDATE trade_order SET status='DELIVERING', deliver_at=#{deliverAt} " +
            "WHERE id=#{id} AND status='QUEUED'")
    int startDelivery(@Param("id") long id, @Param("deliverAt") OffsetDateTime deliverAt);

    @Update("UPDATE trade_order SET status='DONE', finished_at=#{now} WHERE id=#{id} AND status='DELIVERING'")
    int finish(@Param("id") long id, @Param("now") OffsetDateTime now);

    @Update("UPDATE trade_order SET status='CANCELLED', finished_at=#{now} WHERE id=#{id} AND status='QUEUED'")
    int cancel(@Param("id") long id, @Param("now") OffsetDateTime now);

    class TradeOrder {
        public long id;
        public long cityId;
        public String orderType;       // RESOURCE_BUY / RESOURCE_SELL / JEWEL_SELL
        public Integer resourceType;   // 1 粮食 2 矿产 3 石油 4 稀土
        public Integer jewelType;
        public long quantity;
        public long goldAmount;
        public String status;          // QUEUED / DELIVERING / DONE / CANCELLED
        public OffsetDateTime createdAt;
        public OffsetDateTime deliverAt;
        public OffsetDateTime finishedAt;
    }
}
