package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;

import java.time.OffsetDateTime;
import java.util.List;

/** T02 city（40-数据库设计）：资源内嵌 + last_calc_time 惰性结算基准。 */
@Mapper
public interface CityMapper {

    @Insert("INSERT INTO city(player_id, name, troop_abbr, tile_id, townhall_level, tax_rate, " +
            "food, stone, oil, rare, gold, population, working_pop, idle_pop, last_calc_time, current_flag) " +
            "VALUES(#{playerId}, #{name}, #{troopAbbr}, #{tileId}, 1, 5, " +
            "50000, 50000, 50000, 50000, 50000, 300, 0, 300, #{now}, true)")
    void insert(@Param("playerId") long playerId, @Param("name") String name,
                @Param("troopAbbr") String troopAbbr, @Param("tileId") long tileId,
                @Param("now") OffsetDateTime now);

    /** 12.5 建城：新城 1 级市政中心、人口 100；资源为驻军缴纳 5,000/项后的剩余全部带入。 */
    @Insert("INSERT INTO city(player_id, name, troop_abbr, tile_id, townhall_level, tax_rate, " +
            "food, stone, oil, rare, gold, population, working_pop, idle_pop, last_calc_time, current_flag) " +
            "VALUES(#{playerId}, #{name}, #{troopAbbr}, #{tileId}, 1, 5, " +
            "#{food}, #{stone}, #{oil}, #{rare}, #{gold}, 100, 0, 100, #{now}, false)")
    void insertFounded(@Param("playerId") long playerId, @Param("name") String name,
                       @Param("troopAbbr") String troopAbbr, @Param("tileId") long tileId,
                       @Param("food") long food, @Param("stone") long stone,
                       @Param("oil") long oil, @Param("rare") long rare,
                       @Param("gold") long gold, @Param("now") OffsetDateTime now);

    String CITY_COLS =
            "c.id, c.player_id AS playerId, c.name, c.tile_id AS tileId, c.townhall_level AS townhallLevel, " +
            "c.tax_rate AS taxRate, c.food, c.stone, c.oil, c.rare, c.gold, c.population, " +
            "c.working_pop AS workingPop, c.idle_pop AS idlePop, c.last_calc_time AS lastCalcTime, " +
            "c.wall_broken AS wallBroken, c.townhall_upgrading_to AS townhallUpgradingTo, " +
            "c.townhall_finish_at AS townhallFinishAt, c.mayor_officer_id AS mayorOfficerId, " +
            "c.academy_free_refresh AS academyFreeRefresh, c.academy_refresh_date AS academyRefreshDate, " +
            "c.builder_boost_until AS builderBoostUntil, c.store_food_pct AS storeFoodPct, c.store_stone_pct AS storeStonePct, c.store_oil_pct AS storeOilPct, c.store_rare_pct AS storeRarePct, t.x AS tileX, t.y AS tileY ";

    /** 事务内行锁：惰性结算必须串行化（40-数据库设计 §8） */
    @Select("SELECT " + CITY_COLS + " FROM city c LEFT JOIN tile t ON t.id = c.tile_id " +
            "WHERE c.id = #{id} FOR UPDATE OF c")
    City lockById(@Param("id") long id);

    @Select("SELECT " + CITY_COLS + " FROM city c LEFT JOIN tile t ON t.id = c.tile_id " +
            "WHERE c.id = #{id}")
    City findById(@Param("id") long id);

    @Select("SELECT " + CITY_COLS + " FROM city c LEFT JOIN tile t ON t.id = c.tile_id " +
            "WHERE c.player_id = #{playerId} ORDER BY c.id")
    List<City> findByPlayerId(@Param("playerId") long playerId);

    /** 当前主城：公告资源奖励统一进入当前主城；无 current_flag 时回退到最早城市。 */
    @Select("SELECT " + CITY_COLS + " FROM city c LEFT JOIN tile t ON t.id = c.tile_id " +
            "WHERE c.player_id = #{playerId} ORDER BY c.current_flag DESC, c.id LIMIT 1")
    City findRewardCity(@Param("playerId") long playerId);

    @Select("SELECT COUNT(*) FROM city WHERE player_id = #{playerId}")
    int countByPlayer(@Param("playerId") long playerId);

    /** 周三寇刷新：所有玩家城市坐标，用于 5 格近邻概率。 */
    @Select("SELECT c.id, c.tile_id AS tileId, t.x AS tileX, t.y AS tileY FROM city c JOIN tile t ON t.id = c.tile_id")
    List<City> findAllWithCoords();

    /** 世界地图全服城市概览：城市/玩家/坐标/战力快照。 */
    @Select("SELECT c.id AS cityId, c.name AS cityName, c.player_id AS playerId, p.username AS playerName, " +
            "c.tile_id AS tileId, t.x, t.y, c.townhall_level AS townhallLevel, COALESCE(s.power, 0) AS power " +
            "FROM city c JOIN tile t ON t.id = c.tile_id JOIN player p ON p.id = c.player_id " +
            "LEFT JOIN player_power_snapshot s ON s.player_id = c.player_id " +
            "ORDER BY COALESCE(s.power, 0) DESC, c.id")
    List<MapCity> findMapCities();

    /** 按地块找城市（PVP：出征目标为玩家城市时取守军/市长/阵法） */
    @Select("SELECT " + CITY_COLS + " FROM city c LEFT JOIN tile t ON t.id = c.tile_id " +
            "WHERE c.tile_id = #{tileId}")
    City findByTileId(@Param("tileId") long tileId);

    /** 人口三件套落地（02-资源系统：空闲人口=实际人口−工作人口） */
    @Update("UPDATE city SET population=#{population}, working_pop=#{workingPop}, idle_pop=#{idlePop} " +
            "WHERE id=#{id}")
    void updatePops(@Param("id") long id, @Param("population") long population,
                    @Param("workingPop") long workingPop, @Param("idlePop") long idlePop);

    @Update("UPDATE city SET townhall_upgrading_to=#{target}, townhall_finish_at=#{finishAt} WHERE id=#{id}")
    void setTownhallUpgrading(@Param("id") long id, @Param("target") int target,
                              @Param("finishAt") OffsetDateTime finishAt);

    @Update("UPDATE city SET townhall_level=#{level} WHERE id=#{id}")
    void updateTownhallLevel(@Param("id") long id, @Param("level") int level);

    /** 税率档位 0/5/10/15/20/25（05-市政中心 §一） */
    @Update("UPDATE city SET tax_rate=#{taxRate} WHERE id=#{id}")
    void setTaxRate(@Param("id") long id, @Param("taxRate") int taxRate);

    /** 任命/更换市长（07 §6：城市资源生产系数 = 1 + 市长后勤当前值 × 0.5%） */
    @Update("UPDATE city SET mayor_officer_id=#{officerId} WHERE id=#{id}")
    void setMayor(@Param("id") long id, @Param("officerId") Long officerId);

    /** 军校每日免费刷新记录（7.2：每日 03:00 重置 5 次，按城市独立） */
    @Update("UPDATE city SET academy_free_refresh=#{free}, academy_refresh_date=#{date} WHERE id=#{id}")
    void setAcademyRefresh(@Param("id") long id, @Param("free") int free, @Param("date") java.time.LocalDate date);

    /** 市政中心惰性完工 */
    @Update("UPDATE city SET townhall_level = townhall_upgrading_to, " +
            "townhall_upgrading_to = NULL, townhall_finish_at = NULL " +
            "WHERE id=#{id} AND townhall_upgrading_to IS NOT NULL AND townhall_finish_at <= #{now}")
    void completeTownhall(@Param("id") long id, @Param("now") OffsetDateTime now);

    /** 结算落地：资源 + last_calc_time 同事务更新 */
    @Update("UPDATE city SET food=#{food}, stone=#{stone}, oil=#{oil}, rare=#{rare}, gold=#{gold}, " +
            "idle_pop=#{idlePop}, last_calc_time=#{calcTime} WHERE id=#{id}")
    void settle(@Param("id") long id, @Param("food") long food, @Param("stone") long stone,
                @Param("oil") long oil, @Param("rare") long rare, @Param("gold") long gold,
                @Param("idlePop") long idlePop, @Param("calcTime") OffsetDateTime calcTime);

    /** 交易结算：在行锁事务内一次性写入五类资源/黄金绝对值。 */
    @Update("UPDATE city SET food=#{food}, stone=#{stone}, oil=#{oil}, rare=#{rare}, gold=#{gold} WHERE id=#{id}")
    void updateResources(@Param("id") long id, @Param("food") long food, @Param("stone") long stone,
                         @Param("oil") long oil, @Param("rare") long rare, @Param("gold") long gold);

    /** 仓库四资源存储配比（总和 100，城市级）。 */
    @Update("UPDATE city SET store_food_pct=#{food}, store_stone_pct=#{stone}, " +
            "store_oil_pct=#{oil}, store_rare_pct=#{rare} WHERE id=#{id}")
    void updateStorageRatio(@Param("id") long id, @Param("food") int food,
                            @Param("stone") int stone, @Param("oil") int oil, @Param("rare") int rare);

    /** 迁城：换 tile_id；旧地块由调用方释放。 */
    @Update("UPDATE city SET tile_id=#{tileId} WHERE id=#{id}")
    void relocateTile(@Param("id") long id, @Param("tileId") long tileId);

    /** 临时施工队扩编到期时间（道具 26）。 */
    @Update("UPDATE city SET builder_boost_until=#{until} WHERE id=#{id}")
    void setBuilderBoost(@Param("id") long id, @Param("until") OffsetDateTime until);

    /** 加速券：只改当前市政中心升级的完成时间。 */
    @Update("UPDATE city SET townhall_finish_at=#{finishAt} WHERE id=#{id} AND townhall_upgrading_to IS NOT NULL")
    int accelerateTownhall(@Param("id") long id, @Param("finishAt") OffsetDateTime finishAt);

    @Select("SELECT COALESCE(MAX(current_flag::int),0) FROM city WHERE player_id=#{playerId} AND current_flag")
    boolean hasCurrentFlag(@Param("playerId") long playerId);

    class MapCity {
        public long cityId;
        public String cityName;
        public long playerId;
        public String playerName;
        public long tileId;
        public int x;
        public int y;
        public int townhallLevel;
        public long power;
    }

    class City {
        public long id;
        public long playerId;
        public String name;
        public long tileId;
        public int tileX;
        public int tileY;
        public int townhallLevel;
        public Integer townhallUpgradingTo;
        public OffsetDateTime townhallFinishAt;
        public int taxRate;
        public long food;
        public long stone;
        public long oil;
        public long rare;
        public long gold;
        public long population;
        public long workingPop;
        public long idlePop;
        public OffsetDateTime lastCalcTime;
        public boolean wallBroken;
        public Long mayorOfficerId;
        public int academyFreeRefresh;
        public java.time.LocalDate academyRefreshDate;
        public OffsetDateTime builderBoostUntil;
        public int storeFoodPct = 25;
        public int storeStonePct = 25;
        public int storeOilPct = 25;
        public int storeRarePct = 25;
    }
}
