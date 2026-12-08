package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;
import org.springframework.stereotype.Component;

import java.time.OffsetDateTime;
import java.util.List;

/** T-officer 军官（07-军官系统）：军校推荐位（status=1）与参谋部在编（status=2）。 */
@Mapper
public interface OfficerMapper {

    String COLS = "id, city_id AS cityId, status, name, nickname, star, type, level, exp, " +
            "logi, logi_cap AS logiCap, mil, mil_cap AS milCap, scholar, scholar_cap AS scholarCap, " +
            "extra_logi AS extraLogi, extra_mil AS extraMil, extra_scholar AS extraScholar, " +
            "mayor_since AS mayorSince, skills, is_mayor AS mayor";

    class Officer {
        public Long id;
        public long cityId;
        public int status;
        public String name;
        public String nickname;
        public int star;
        public int type;
        public int level;
        public int exp;
        public int logi;
        public int logiCap;
        public int mil;
        public int milCap;
        public int scholar;
        public int scholarCap;
        public int extraLogi;
        public int extraMil;
        public int extraScholar;
        public OffsetDateTime mayorSince;
        public String skills;
        public boolean mayor;
    }

    @Select("SELECT " + COLS + " FROM officer WHERE city_id = #{cityId} AND status = #{status} ORDER BY id")
    List<Officer> findByCityAndStatus(@Param("cityId") long cityId, @Param("status") int status);

    @Select("SELECT " + COLS + " FROM officer WHERE id = #{id}")
    Officer findById(@Param("id") long id);

    /** 在编军官数（参谋部容量校验，7.8） */
    /** 参谋部在编军官黄金工资：每人每小时 10 × 等级（用户规则） */
    @Select("SELECT COALESCE(SUM(level), 0) FROM officer WHERE city_id = #{cityId} AND status = 2")
    int goldSalary(@Param("cityId") long cityId);

    @Select("SELECT COUNT(*) FROM officer WHERE city_id = #{cityId} AND status = 2")
    int countStaff(@Param("cityId") long cityId);

    /** 有已建成军校（等级≥1）的城市，用于每日 03:00 强制刷新推荐位。 */
    @Select("SELECT c.id FROM city c WHERE EXISTS (" +
            "SELECT 1 FROM building b WHERE b.city_id = c.id AND b.building_type = 17 AND b.level >= 1)")
    List<Long> findAcademyCityIds();

    @Insert("INSERT INTO officer(city_id, status, name, star, type, level, exp, " +
            "logi, logi_cap, mil, mil_cap, scholar, scholar_cap, skills) " +
            "VALUES(#{cityId}, #{status}, #{name}, #{star}, #{type}, #{level}, #{exp}, " +
            "#{logi}, #{logiCap}, #{mil}, #{milCap}, #{scholar}, #{scholarCap}, #{skills})")
    @Options(useGeneratedKeys = true, keyProperty = "id")
    void insert(Officer o);

    /** 招募：推荐位 → 参谋部（7.9） */
    @Update("UPDATE officer SET status = 2 WHERE id = #{id} AND status = 1")
    int recruit(@Param("id") long id);

    /** 刷新：清空推荐位（7.2） */
    @Delete("DELETE FROM officer WHERE city_id = #{cityId} AND status = 1")
    void clearRecommended(@Param("cityId") long cityId);

    @Update("UPDATE officer SET nickname = #{nickname} WHERE id = #{id}")
    void setNickname(@Param("id") long id, @Param("nickname") String nickname);

    @Update("UPDATE officer SET is_mayor = TRUE, mayor_since = now() WHERE id = #{id}")
    void appointMayor(@Param("id") long id);

    @Update("UPDATE officer SET is_mayor = FALSE, mayor_since = NULL WHERE id = #{id}")
    void removeMayor(@Param("id") long id);

    @Update("UPDATE officer SET is_mayor = FALSE, mayor_since = NULL WHERE city_id = #{cityId} AND is_mayor = TRUE")
    void clearMayorOfCity(@Param("cityId") long cityId);
    /** 建城：随驻军军官转入新城参谋部（不自动任市长）。 */
    @Update("UPDATE officer SET city_id = #{cityId}, status = 2, is_mayor = FALSE, mayor_since = NULL " +
            "WHERE id = #{id}")
    int transferToCity(@Param("id") long id, @Param("cityId") long cityId);

    /** 市长在任经验记账：在任起点前移 hours 小时（07 §5.1：满 1 小时 +10，卸任时未满部分不计） */
    @Update("UPDATE officer SET mayor_since = #{since} WHERE id = #{id}")
    void setMayorSince(@Param("id") long id, @Param("since") OffsetDateTime since);

    /** 升级：等级/经验/三维当前值（各 +1 不超上限）一次性落库（07 §5.1） */
    @Update("UPDATE officer SET level = #{level}, exp = #{exp}, " +
            "logi = #{logi}, mil = #{mil}, scholar = #{scholar} WHERE id = #{id}")
    void levelUp(@Param("id") long id, @Param("level") int level, @Param("exp") long exp,
                 @Param("logi") int logi, @Param("mil") int mil, @Param("scholar") int scholar);

    @Update("UPDATE officer SET logi_cap = #{logiCap}, mil_cap = #{milCap}, " +
            "scholar_cap = #{scholarCap} WHERE id = #{id}")
    void setCaps(@Param("id") long id, @Param("logiCap") int logiCap,
                 @Param("milCap") int milCap, @Param("scholarCap") int scholarCap);

    @Update("UPDATE officer SET logi = #{logi}, mil = #{mil}, scholar = #{scholar} WHERE id = #{id}")
    void setAttrs(@Param("id") long id, @Param("logi") int logi,
                  @Param("mil") int mil, @Param("scholar") int scholar);

    @Update("UPDATE officer SET extra_logi = #{logi}, extra_mil = #{mil}, " +
            "extra_scholar = #{scholar}, logi_cap = #{logiCap}, mil_cap = #{milCap}, " +
            "scholar_cap = #{scholarCap} WHERE id = #{id}")
    void setExtraCaps(@Param("id") long id, @Param("logi") int logi, @Param("mil") int mil,
                      @Param("scholar") int scholar, @Param("logiCap") int logiCap,
                      @Param("milCap") int milCap, @Param("scholarCap") int scholarCap);

    /** 将星令升星：星级 + 重生成基础上限（破格令额外上限保留、按新星级额度封顶由服务层折算） */
    @Update("UPDATE officer SET star = #{star} WHERE id = #{id}")
    void setStar(@Param("id") long id, @Param("star") int star);

    @Update("UPDATE officer SET skills = #{skills}::jsonb WHERE id = #{id}")
    void setSkills(@Param("id") long id, @Param("skills") String skills);

    /** 解雇（遣散）闲置军官（7.8） */
    @Delete("DELETE FROM officer WHERE id = #{id} AND status = 2 AND is_mayor = FALSE")
    int dismiss(@Param("id") long id);

    /** 当前城市的市长（6-市长任命效果） */
    @Select("SELECT " + COLS + " FROM officer WHERE city_id = #{cityId} AND is_mayor = TRUE AND status = 2 LIMIT 1")
    Officer findMayor(@Param("cityId") long cityId);
}
