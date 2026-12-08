package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;

/** T01 player（40-数据库设计） */
@Mapper
public interface PlayerMapper {

    /** 数据修改 CTE：@Select 声明使 MyBatis 将 INSERT..RETURNING 的 id 作为查询结果映射 */
    @Select("WITH ins AS (INSERT INTO player(username, password_hash, rank_code, report_share) " +
            "VALUES(#{username}, #{passwordHash}, 1, false) RETURNING id) SELECT id FROM ins")
    long insert(@Param("username") String username, @Param("passwordHash") String passwordHash);

    @Select("SELECT id, username, password_hash AS passwordHash, rank_code AS rankCode, report_share AS reportShare " +
            "FROM player WHERE username = #{username}")
    Player findByUsername(@Param("username") String username);

    @Select("SELECT id, username, password_hash AS passwordHash, rank_code AS rankCode, report_share AS reportShare " +
            "FROM player WHERE id = #{id}")
    Player findById(@Param("id") long id);

    /** 官职晋升需要行锁，避免并发重复扣珠宝。 */
    @Select("SELECT id, username, password_hash AS passwordHash, rank_code AS rankCode, report_share AS reportShare " +
            "FROM player WHERE id = #{id} FOR UPDATE")
    Player lockById(@Param("id") long id);

    @Update("UPDATE player SET rank_code=#{rankCode}, updated_at=now() WHERE id=#{id}")
    int updateRank(@Param("id") long id, @Param("rankCode") int rankCode);

    /** 施工队扩编为账号级全局效果：所有城市共用同一到期时间。 */
    @Select("SELECT builder_boost_until FROM player WHERE id=#{id}")
    java.time.OffsetDateTime builderBoostUntil(@Param("id") long id);

    @Update("UPDATE player SET builder_boost_until=#{until} WHERE id=#{id}")
    int setBuilderBoost(@Param("id") long id, @Param("until") java.time.OffsetDateTime until);

    class Player {
        public long id;
        public String username;
        public String passwordHash;
        public int rankCode;
        public boolean reportShare;
    }
}
