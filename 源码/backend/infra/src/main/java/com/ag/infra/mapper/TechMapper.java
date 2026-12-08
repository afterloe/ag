package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;

import java.time.OffsetDateTime;
import java.util.List;
import java.util.Map;

/** 科技研究：每城 2 个研究槽 + 全账号共享科技等级（10.1 / 10.4.1）。 */
@Mapper
public interface TechMapper {

    class TechProject {
        public Long id;
        public long playerId;
        public long cityId;
        public int techId;
        public int targetLevel;
        public String costSnapshot;
        public OffsetDateTime finishAt;
        public int status;
    }

    @Select("SELECT id, player_id AS playerId, city_id AS cityId, tech_id AS techId, target_level AS targetLevel, " +
            "cost_snapshot AS costSnapshot, finish_at AS finishAt, status " +
            "FROM tech_project WHERE player_id = #{playerId} AND status = 1 ORDER BY finish_at")
    List<TechProject> findActiveByPlayer(@Param("playerId") long playerId);

    @Select("SELECT id, player_id AS playerId, city_id AS cityId, tech_id AS techId, target_level AS targetLevel, " +
            "cost_snapshot AS costSnapshot, finish_at AS finishAt, status " +
            "FROM tech_project WHERE city_id = #{cityId} AND status = 1 ORDER BY finish_at")
    List<TechProject> findActiveByCity(@Param("cityId") long cityId);

    /** 加速券：只改一个进行中的科技项目。 */
    @Update("UPDATE tech_project SET finish_at = #{finishAt} WHERE id = #{id} AND status = 1")
    int accelerateProject(@Param("id") long id, @Param("finishAt") OffsetDateTime finishAt);

    @Select("SELECT COUNT(*) FROM tech_project WHERE player_id = #{playerId} AND status = 1")
    int countActive(@Param("playerId") long playerId);

    @Select("SELECT COUNT(*) FROM tech_project WHERE city_id = #{cityId} AND status = 1")
    int countActiveByCity(@Param("cityId") long cityId);

    /** 同一科技不能重复排队（10.4）；账号级限制，跨城市也不能同时研究同一科技。 */
    @Select("SELECT COUNT(*) FROM tech_project WHERE player_id = #{playerId} AND tech_id = #{techId} AND status = 1")
    int countActiveOfTech(@Param("playerId") long playerId, @Param("techId") int techId);

    @Insert("INSERT INTO tech_project(player_id, city_id, tech_id, target_level, cost_snapshot, finish_at) " +
            "VALUES(#{playerId}, #{cityId}, #{techId}, #{targetLevel}, #{costSnapshot}, #{finishAt})")
    void insert(TechProject p);

    @Select("SELECT id, player_id AS playerId, city_id AS cityId, tech_id AS techId, target_level AS targetLevel, " +
            "cost_snapshot AS costSnapshot, finish_at AS finishAt, status " +
            "FROM tech_project WHERE id = #{id}")
    TechProject findById(@Param("id") long id);

    @Delete("DELETE FROM tech_project WHERE id = #{id} AND status = 1")
    int cancel(@Param("id") long id);

    @Select("SELECT id, player_id AS playerId, tech_id AS techId, target_level AS targetLevel " +
            "FROM tech_project WHERE player_id = #{playerId} AND status = 1 AND finish_at <= #{now} FOR UPDATE")
    List<Map<String, Object>> lockFinished(@Param("playerId") long playerId, @Param("now") OffsetDateTime now);

    @Update("UPDATE tech_project SET status = 2 WHERE id = #{id}")
    void complete(@Param("id") long id);

    // ---- 已完成科技等级 ----

    @Select("SELECT tech_id AS techId, level FROM player_tech WHERE player_id = #{playerId}")
    List<Map<String, Object>> levelsOfPlayer(@Param("playerId") long playerId);

    @Select("SELECT level FROM player_tech WHERE player_id = #{playerId} AND tech_id = #{techId}")
    Integer levelOf(@Param("playerId") long playerId, @Param("techId") int techId);

    @Insert("INSERT INTO player_tech(player_id, tech_id, level) VALUES(#{playerId}, #{techId}, #{level}) " +
            "ON CONFLICT (player_id, tech_id) DO UPDATE SET level = #{level}")
    void setLevel(@Param("playerId") long playerId, @Param("techId") int techId, @Param("level") int level);
}
