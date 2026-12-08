package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;

import java.time.OffsetDateTime;
import java.util.List;
import java.util.Map;

/** 征兵：兵工厂订单队列 + 城市单位存量（04 §兵工厂与部队生产系统、08 §单位归属）。 */
@Mapper
public interface ProductionMapper {

    class UnitOrder {
        public Long id;
        public long cityId;
        public long factoryId;
        public int unitType;
        public int unitCount;
        public String costSnapshot;
        public OffsetDateTime finishAt;
        public int status;
    }

    @Select("SELECT id, city_id AS cityId, factory_id AS factoryId, unit_type AS unitType, " +
            "unit_count AS unitCount, cost_snapshot AS costSnapshot, finish_at AS finishAt, status " +
            "FROM unit_order WHERE city_id = #{cityId} AND status = 1 ORDER BY finish_at")
    List<UnitOrder> findActiveByCity(@Param("cityId") long cityId);

    @Select("SELECT COALESCE(MAX(finish_at), #{now}) FROM unit_order " +
            "WHERE factory_id = #{factoryId} AND status = 1")
    OffsetDateTime queueEnd(@Param("factoryId") long factoryId, @Param("now") OffsetDateTime now);

    /** 队列占用 = 兵工厂等级 + 1（含生产中订单） */
    @Select("SELECT COUNT(*) FROM unit_order WHERE factory_id = #{factoryId} AND status = 1")
    int countActiveByFactory(@Param("factoryId") long factoryId);

    @Insert("INSERT INTO unit_order(city_id, factory_id, unit_type, unit_count, cost_snapshot, finish_at) " +
            "VALUES(#{cityId}, #{factoryId}, #{unitType}, #{unitCount}, #{costSnapshot}, #{finishAt})")
    @Options(useGeneratedKeys = true, keyProperty = "id")
    void insert(UnitOrder o);

    @Select("SELECT id, city_id AS cityId, factory_id AS factoryId, unit_type AS unitType, " +
            "unit_count AS unitCount, cost_snapshot AS costSnapshot, finish_at AS finishAt, status " +
            "FROM unit_order WHERE id = #{id}")
    UnitOrder findById(@Param("id") long id);

    /** 重新调配：把订单移动到另一座达标兵工厂并重算完成时间（不返还/不重复扣资源）。 */
    @Update("UPDATE unit_order SET factory_id = #{factoryId}, finish_at = #{finishAt} WHERE id = #{id} AND status = 1")
    int reschedule(@Param("id") long id, @Param("factoryId") long factoryId, @Param("finishAt") OffsetDateTime finishAt);

    /** 加速券：只改一个进行中的征兵订单。 */
    @Update("UPDATE unit_order SET finish_at = #{finishAt} WHERE id = #{id} AND status = 1")
    int accelerateOrder(@Param("id") long id, @Param("finishAt") OffsetDateTime finishAt);

    @Delete("DELETE FROM unit_order WHERE id = #{id} AND status = 1")
    int cancel(@Param("id") long id);

    /** 惰性完工：到点订单行锁取出 */
    @Select("SELECT id, city_id AS cityId, factory_id AS factoryId, unit_type AS unitType, unit_count AS unitCount " +
            "FROM unit_order WHERE city_id = #{cityId} AND status = 1 AND finish_at <= #{now} FOR UPDATE")
    List<Map<String, Object>> lockFinished(@Param("cityId") long cityId, @Param("now") OffsetDateTime now);

    @Update("UPDATE unit_order SET status = 2 WHERE id = #{id}")
    void complete(@Param("id") long id);

    /** 到点训练订单所在城市（供后台结算任务扫描，避免只能靠打开页面惰性完工）。 */
    @Select("SELECT DISTINCT city_id FROM unit_order WHERE status = 1 AND finish_at <= #{now}")
    List<Long> citiesWithDueOrders(@Param("now") OffsetDateTime now);

    // ---- 城市单位存量 ----

    class UnitRow {
        public Long cityId;
        public int unitType;
        public long unitCount;
    }

    @Select("SELECT unit_type AS unitType, unit_count AS unitCount FROM city_unit WHERE city_id = #{cityId}")
    List<UnitRow> unitsOfCity(@Param("cityId") long cityId);

    /** 停用兵种回收：按兵种查所有城市存量。 */
    @Select("SELECT city_id AS cityId, unit_type AS unitType, unit_count AS unitCount " +
            "FROM city_unit WHERE unit_type = #{unitType} AND unit_count > 0")
    List<UnitRow> unitsByType(@Param("unitType") int unitType);

    /** 停用兵种回收：有该兵种在产订单的城市。 */
    @Select("SELECT DISTINCT city_id FROM unit_order WHERE unit_type = #{unitType} AND status = 1")
    List<Long> citiesWithActiveOrders(@Param("unitType") int unitType);

    /** 野外驻军：已到达/战斗中的远征编队快照（行军途中不耗粮，08 §部队粮食消耗规则）。
     * 已到达的驻军由野地归属城承担（无主野地由出发城承担）；战斗中的部队仍由出发城承担，
     * 避免把正在进攻的敌军算成目标城驻军。 */
    @Select("SELECT e.composition_snapshot AS snap FROM expedition e " +
            "JOIN tile t ON t.id = e.to_tile_id " +
            "WHERE (e.status = 'ARRIVED' AND COALESCE(t.owner_city_id, e.city_id) = #{cityId}) " +
            "   OR (e.status = 'FIGHTING' AND e.city_id = #{cityId})")
    List<Map<String, Object>> fieldUnitSnapshots(@Param("cityId") long cityId);

    /** 域外黑洞：尚未返程结算的队伍也算野外驻军，按 2 倍耗粮。 */
    @Select("SELECT r.payload AS snap FROM phantom_battle b " +
            "JOIN battle_report r ON r.id = b.report_id " +
            "WHERE b.city_id=#{cityId} AND b.participation_granted=FALSE")
    List<Map<String, Object>> phantomSnapshots(@Param("cityId") long cityId);

    @Insert("INSERT INTO city_unit(city_id, unit_type, unit_count) VALUES(#{cityId}, #{unitType}, #{count}) " +
            "ON CONFLICT (city_id, unit_type) DO UPDATE SET unit_count = city_unit.unit_count + #{count}")
    void addUnits(@Param("cityId") long cityId, @Param("unitType") int unitType, @Param("count") long count);

    /** 出征扣兵（原子）：存量足够才扣减，返回受影响行数（0 = 兵量不足） */
    @Update("UPDATE city_unit SET unit_count = unit_count - #{count} " +
            "WHERE city_id = #{cityId} AND unit_type = #{unitType} AND unit_count >= #{count}")
    int deductUnits(@Param("cityId") long cityId, @Param("unitType") int unitType, @Param("count") long count);

    /** 清理扣减后归零的行（保持存量视图干净） */
    @Update("UPDATE city_unit SET unit_count = GREATEST(0, unit_count - #{count}) " +
            "WHERE city_id = #{cityId} AND unit_type = #{unitType}")
    int damageUnits(@Param("cityId") long cityId, @Param("unitType") int unitType, @Param("count") long count);

    @Delete("DELETE FROM city_unit WHERE city_id = #{cityId} AND unit_count <= 0")
    void purgeZero(@Param("cityId") long cityId);
}
