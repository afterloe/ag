package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;

import java.time.OffsetDateTime;
import java.util.List;
import java.util.Map;

/** T26 battle_report（40-数据库设计）：整体 JSONB + GIN，城市维度倒序查询。 */
@Mapper
public interface ReportMapper {

    @Insert("INSERT INTO battle_report(city_id, type, seed, payload) " +
            "VALUES(#{cityId}, #{type}, #{seed}, #{payload}::jsonb)")
    void insert(@Param("cityId") long cityId, @Param("type") int type,
                @Param("seed") long seed, @Param("payload") String payload);

    /** 实时战斗开局先建战报并拿到 id（观战/客户端轮询用）。 */
    @Select("INSERT INTO battle_report(city_id, type, seed, payload) " +
            "VALUES(#{cityId}, #{type}, #{seed}, #{payload}::jsonb) RETURNING id")
    long insertReturning(@Param("cityId") long cityId, @Param("type") int type,
                         @Param("seed") long seed, @Param("payload") String payload);

    @Update("UPDATE battle_report SET payload = #{payload}::jsonb WHERE id = #{id}")
    int updatePayload(@Param("id") long id, @Param("payload") String payload);

    /** 进程重启：普通内存战斗标记为结束；域外黑洞由 PhantomService 重放恢复，不能在这里误杀。 */
    @Update("UPDATE battle_report SET payload = jsonb_set(jsonb_set(payload, '{live,status}', to_jsonb('FINISHED'::text), true), '{live,phase}', to_jsonb('FINISHED'::text), true) WHERE payload#>>'{live,status}' IN ('BATTLE', 'QUEUED') AND COALESCE(payload->>'phantom','false') <> 'true'")
    int markLiveInterrupted();

    @Select("SELECT id, city_id AS cityId, type, seed, payload::text AS payload, created_at AS createdAt " +
            "FROM battle_report WHERE id = #{id}")
    ReportRow findById(@Param("id") long id);

    @Select("SELECT id, type, seed, payload::text AS payload, created_at AS createdAt " +
            "FROM battle_report WHERE city_id = #{cityId} ORDER BY id DESC LIMIT #{limit}")
    List<ReportRow> findByCity(@Param("cityId") long cityId, @Param("limit") int limit);

    /** 强类型行（Map 弱类型会丢列别名大小写，T26） */
    class ReportRow {
        public long id;
        public long cityId;
        public int type;
        public long seed;
        public String payload;
        public OffsetDateTime createdAt;
    }
}
