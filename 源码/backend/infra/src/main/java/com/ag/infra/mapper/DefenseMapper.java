package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;
import java.time.OffsetDateTime;
import java.util.List;
import java.util.Map;

/** 城防系统（第四章「城防系统」）：存量 + 串行建设队列。 */
@Mapper
public interface DefenseMapper {

    class DefenseRow {
        public int weapon;
        public long count;
    }

    class DefenseOrder {
        public long id;
        public long cityId;
        public int weapon;
        public int count;
        public OffsetDateTime finishAt;
        public int status;
    }

    @Select("SELECT weapon AS weapon, count AS count FROM city_defense WHERE city_id = #{cityId}")
    List<DefenseRow> listDefense(@Param("cityId") long cityId);

    @Select("SELECT id, weapon AS weapon, count, finish_at AS finishAt, status FROM defense_order " +
            "WHERE city_id = #{cityId} AND status = 1 ORDER BY finish_at")
    List<DefenseOrder> listOrders(@Param("cityId") long cityId);

    @Select("SELECT id, weapon AS weapon, count, finish_at AS finishAt, status FROM defense_order WHERE id = #{id}")
    DefenseOrder findOrder(@Param("id") long id);

    @Insert("INSERT INTO city_defense(city_id, weapon, count) VALUES(#{cityId}, #{weapon}, #{count}) " +
            "ON CONFLICT (city_id, weapon) DO UPDATE SET count = city_defense.count + #{count}")
    void addDefense(@Param("cityId") long cityId, @Param("weapon") int weapon, @Param("count") long count);

    /** 城防武器被打没即清空（第九章：损失持久） */
    @Update("UPDATE city_defense SET count = count - #{count} WHERE city_id = #{cityId} AND weapon = #{weapon}")
    void removeDefense(@Param("cityId") long cityId, @Param("weapon") int weapon, @Param("count") long count);

    @Insert("INSERT INTO defense_order(city_id, weapon, count, finish_at, status) " +
            "VALUES(#{cityId}, #{weapon}, #{count}, #{finishAt}, 1)")
    @Options(useGeneratedKeys = true, keyProperty = "id")
    void insertOrder(DefenseOrder o);

    /** 加速券：只改一个进行中的城防订单。 */
    @Update("UPDATE defense_order SET finish_at = #{finishAt} WHERE id = #{id} AND status = 1")
    int accelerateOrder(@Param("id") long id, @Param("finishAt") OffsetDateTime finishAt);

    @Update("UPDATE defense_order SET status = 2 WHERE id = #{id}")
    void completeOrder(@Param("id") long id);

    @Update("UPDATE defense_order SET status = 3 WHERE id = #{id}")
    void cancelOrder(@Param("id") long id);
}
