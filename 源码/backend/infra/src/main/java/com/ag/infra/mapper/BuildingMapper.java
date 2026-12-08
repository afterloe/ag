package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;

import java.time.OffsetDateTime;
import java.util.List;

/** T03 building（40-数据库设计 + V2）：建造/升级进行中状态 + 常驻工作人口。 */
@Mapper
public interface BuildingMapper {

    @Select("SELECT id, city_id AS cityId, slot_no AS slotNo, slot_kind AS slotKind, " +
            "building_type AS buildingType, level, work_pop AS workPop, " +
            "upgrading_to AS upgradingTo, finish_at AS finishAt " +
            "FROM building WHERE city_id = #{cityId} ORDER BY slot_kind, slot_no")
    List<Building> findByCity(@Param("cityId") long cityId);

    @Select("SELECT id, city_id AS cityId, slot_no AS slotNo, slot_kind AS slotKind, " +
            "building_type AS buildingType, level, work_pop AS workPop, " +
            "upgrading_to AS upgradingTo, finish_at AS finishAt " +
            "FROM building WHERE id = #{id}")
    Building findById(@Param("id") long id);

    @Insert("INSERT INTO building(city_id, slot_no, slot_kind, building_type, level, work_pop, upgrading_to, finish_at) " +
            "VALUES(#{cityId}, #{slotNo}, #{slotKind}, #{buildingType}, 0, #{workPop}, 1, #{finishAt})")
    void insert(@Param("cityId") long cityId, @Param("slotNo") int slotNo, @Param("slotKind") int slotKind,
                @Param("buildingType") int buildingType, @Param("workPop") int workPop,
                @Param("finishAt") OffsetDateTime finishAt);

    /** 惰性完工：到点一次性升到目标等级（04-建筑体系：升级原子完成口径） */
    @Update("UPDATE building SET level = upgrading_to, upgrading_to = NULL, finish_at = NULL " +
            "WHERE city_id = #{cityId} AND upgrading_to IS NOT NULL AND finish_at <= #{now}")
    void completeDue(@Param("cityId") long cityId, @Param("now") OffsetDateTime now);

    @Update("UPDATE building SET work_pop = #{workPop}, upgrading_to = #{target}, finish_at = #{finishAt} " +
            "WHERE id = #{id}")
    void setUpgrading(@Param("id") long id, @Param("workPop") int workPop, @Param("target") int target,
                      @Param("finishAt") OffsetDateTime finishAt);

    /** GM 完工令：把本城所有施工中的建筑完成时间改到现在，由结算链路统一完工。 */
    @Update("UPDATE building SET finish_at = #{now} " +
            "WHERE city_id = #{cityId} AND upgrading_to IS NOT NULL")
    int finishAllUpgradesNow(@Param("cityId") long cityId, @Param("now") OffsetDateTime now);

    /** 调整常驻工作人口（市政中心弹窗：生产建筑工作人口配置） */
    @Update("UPDATE building SET work_pop = #{workPop} WHERE id = #{id}")
    void setWorkPop(@Param("id") long id, @Param("workPop") int workPop);

    /** 加速券：只改一个进行中的建筑升级。 */
    @Update("UPDATE building SET finish_at = #{finishAt} WHERE id = #{id} AND upgrading_to IS NOT NULL")
    int accelerateUpgrade(@Param("id") long id, @Param("finishAt") OffsetDateTime finishAt);

    /** 同分区最小的空闲地块号（拆除后留下的洞也会被复用），0 表示没有空位。 */
    @Select("SELECT COALESCE(MIN(g), 0) FROM generate_series(1, 100) g " +
            "WHERE NOT EXISTS (SELECT 1 FROM building b WHERE b.city_id = #{cityId} " +
            "AND b.slot_kind = #{slotKind} AND b.slot_no = g)")
    int nextFreeSlot(@Param("cityId") long cityId, @Param("slotKind") int slotKind);

    /** 降级：立即降低等级并同步常驻工作人口（不返还已投入资源）。 */
    @Update("UPDATE building SET level = #{level}, work_pop = #{workPop} WHERE id = #{id}")
    int downgrade(@Param("id") long id, @Param("level") int level, @Param("workPop") int workPop);

    /** 1 级拆除：删除建筑行，地块随之释放。 */
    @Delete("DELETE FROM building WHERE id = #{id}")
    int delete(@Param("id") long id);

    @Select("SELECT COUNT(*) FROM building WHERE city_id = #{cityId} AND slot_kind = #{slotKind}")
    int countByKind(@Param("cityId") long cityId, @Param("slotKind") int slotKind);

    /** 施工中的建筑数（建筑卡槽占用：升级中的普通建筑） */
    @Select("SELECT COUNT(*) FROM building WHERE city_id = #{cityId} AND upgrading_to IS NOT NULL")
    int countUpgrading(@Param("cityId") long cityId);

    @Select("SELECT COUNT(*) FROM building WHERE city_id = #{cityId} AND building_type = #{buildingType}")
    int countByType(@Param("cityId") long cityId, @Param("buildingType") int buildingType);

    /** 某类建筑最高等级（军校/参谋部功能等级，0 = 未建造） */
    @Select("SELECT COALESCE(MAX(level), 0) FROM building WHERE city_id = #{cityId} AND building_type = #{buildingType}")
    int maxLevelByType(@Param("cityId") long cityId, @Param("buildingType") int buildingType);

    /** 满足等级要求的某类建筑数量（市政中心升级前置校验） */
    @Select("SELECT COUNT(*) FROM building WHERE city_id = #{cityId} AND building_type = #{buildingType} " +
            "AND level >= #{minLevel}")
    int countByTypeMinLevel(@Param("cityId") long cityId, @Param("buildingType") int buildingType,
                            @Param("minLevel") int minLevel);

    /** 市政中心 6 级起的通用前置：任意非城墙/非市政中心建筑达到指定等级的数量 */
    @Select("SELECT COUNT(*) FROM building WHERE city_id = #{cityId} AND building_type NOT IN (1, 8) " +
            "AND level >= #{minLevel}")
    int countBuildingsMinLevel(@Param("cityId") long cityId, @Param("minLevel") int minLevel);

    class Building {
        public long id;
        public long cityId;
        public int slotNo;
        public int slotKind;      // 1 城内 2 资源 3 城防
        public int buildingType;
        public int level;
        public int workPop;
        public Integer upgradingTo;
        public OffsetDateTime finishAt;
    }
}
