package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;

import java.util.List;

/** T05 tile（40-数据库设计）：默认 100×100，GM 可扩容（扩容=新增初始化，不改已有地块）。 */
@Mapper
public interface TileMapper {

    /** 出生/建城找一块无主平原（status=1 无主, terrain=平原） */
    @Select("SELECT id, x, y, terrain, level, status FROM tile " +
            "WHERE terrain = 1 AND status = 1 ORDER BY random() LIMIT 1")
    Tile findRandomPlain();

    @Insert("INSERT INTO tile(x, y, terrain, level, status) " +
            "VALUES(#{x}, #{y}, #{terrain}, #{level}, #{status})")
    void insert(@Param("x") int x, @Param("y") int y,
                @Param("terrain") int terrain, @Param("level") int level, @Param("status") int status);

    @Update("UPDATE tile SET status = #{status}, owner_city_id = #{ownerCityId}, " +
            "captured_at = #{capturedAt}, " +
            "next_decay_at = CASE WHEN #{status} = 3 " +
            "THEN COALESCE(#{capturedAt}, now()) + (CASE " +
            "WHEN level >= 8 THEN INTERVAL '36 hours' " +
            "WHEN level >= 5 THEN INTERVAL '48 hours' " +
            "ELSE INTERVAL '72 hours' END) ELSE NULL END " +
            "WHERE id = #{id}")
    void updateStatus(@Param("id") long id, @Param("status") int status,
                      @Param("ownerCityId") Long ownerCityId, @Param("capturedAt") java.time.OffsetDateTime capturedAt);

    @Select("SELECT id, x, y, terrain, level, status, owner_city_id AS ownerCityId, next_decay_at AS nextDecayAt FROM tile WHERE id = #{id}")
    Tile findById(@Param("id") long id);

    /** 城市周边 range 格（切比雪夫距离，含斜向）内是否有海洋类地块：海洋/海底森林/海底油田。 */
    @Select("SELECT EXISTS(SELECT 1 FROM tile WHERE terrain IN (3, 7, 8) " +
            "AND abs(x - #{x}) <= #{range} AND abs(y - #{y}) <= #{range})")
    boolean existsSeaNear(@Param("x") int x, @Param("y") int y, @Param("range") int range);

    /** 随机迁城：无主平原，且周边 4 格内没有海洋类地块（离海 ≥ 5）。 */
    @Select("SELECT t.id, t.x, t.y, t.terrain, t.level, t.status FROM tile t " +
            "WHERE t.status = 1 AND t.terrain = 1 AND NOT EXISTS (" +
            "  SELECT 1 FROM tile s WHERE s.terrain IN (3, 7, 8) " +
            "  AND abs(s.x - t.x) <= 4 AND abs(s.y - t.y) <= 4" +
            ") ORDER BY random() LIMIT 1")
    Tile findRandomRelocationTarget();

    /** 高级迁城：离输入坐标最近的无主平原，不限制海。 */
    @Select("SELECT t.id, t.x, t.y, t.terrain, t.level, t.status FROM tile t " +
            "WHERE t.status = 1 AND t.terrain = 1 " +
            "ORDER BY (t.x - #{x}) * (t.x - #{x}) + (t.y - #{y}) * (t.y - #{y}), t.id LIMIT 1")
    Tile findNearestRelocationTarget(@Param("x") int x, @Param("y") int y);

    /** 周三寇刷新：所有无主平原作为据点候选。 */
    @Select("SELECT id, x, y, terrain, level, status FROM tile WHERE status = 1 AND terrain = 1 ORDER BY id")
    List<Tile> findUnownedPlains();

    @Update("UPDATE tile SET status = 4 WHERE id = #{id} AND status = 1")
    int markKou(@Param("id") long id);

    @Update("UPDATE tile SET status = 1 WHERE status = 4")
    int clearKouTiles();

    /** 某城已占领野地（野地加成只看归属，01 §10.3） */
    @Select("SELECT id, x, y, terrain, level, status, owner_city_id AS ownerCityId, next_decay_at AS nextDecayAt FROM tile " +
            "WHERE status = 3 AND owner_city_id = #{cityId} ORDER BY level DESC, id")
    List<Tile> findOwnedByCity(@Param("cityId") long cityId);

    /** 当前玩家所有城市的已占领野地（我的野地列表） */
    @Select("SELECT t.id, t.x, t.y, t.terrain, t.level, t.status, t.owner_city_id AS ownerCityId, " +
            "t.next_decay_at AS nextDecayAt, c.name AS cityName FROM tile t JOIN city c ON c.id = t.owner_city_id " +
            "WHERE t.status = 3 AND c.player_id = #{playerId} ORDER BY t.owner_city_id, t.level DESC, t.id")
    List<Tile> findOwnedByPlayer(@Param("playerId") long playerId);

    @Select("SELECT COUNT(*) FROM tile WHERE status = 3 AND owner_city_id = #{cityId}")
    int countOwnedByCity(@Param("cityId") long cityId);

    /** 地图窗口查询（26-前端设计：视口分块渲染）；同时带出归属城市/玩家/战力快照，供地图悬停展示。 */
    @Select("SELECT t.id, t.x, t.y, t.terrain, t.level, t.status, COALESCE(t.owner_city_id, c.id) AS ownerCityId, " +
            "t.next_decay_at AS nextDecayAt, c.name AS cityName, c.player_id AS playerId, " +
            "c.townhall_level AS townhallLevel, p.username AS playerName, COALESCE(s.power, 0) AS power " +
            "FROM tile t LEFT JOIN city c ON c.tile_id = t.id OR c.id = t.owner_city_id " +
            "LEFT JOIN player p ON p.id = c.player_id " +
            "LEFT JOIN player_power_snapshot s ON s.player_id = c.player_id " +
            "WHERE t.x BETWEEN #{minX} AND #{maxX} AND t.y BETWEEN #{minY} AND #{maxY} ORDER BY t.y, t.x")
    List<Tile> findWindow(@Param("minX") int minX, @Param("minY") int minY,
                          @Param("maxX") int maxX, @Param("maxY") int maxY);

    /** 有主野地掉级到期扫描：只处理已占领且有下一掉级时刻的地块。 */
    @Select("SELECT id, x, y, terrain, level, status, owner_city_id AS ownerCityId, next_decay_at AS nextDecayAt " +
            "FROM tile WHERE status = 3 AND level > 1 AND next_decay_at IS NOT NULL " +
            "AND next_decay_at <= #{now} ORDER BY next_decay_at LIMIT #{limit}")
    List<Tile> findDueDecay(@Param("now") java.time.OffsetDateTime now, @Param("limit") int limit);

    @Update("UPDATE tile SET level = #{level}, next_decay_at = #{nextDecayAt} " +
            "WHERE id = #{id} AND status = 3 AND level > 1")
    int decayLevel(@Param("id") long id, @Param("level") int level,
                   @Param("nextDecayAt") java.time.OffsetDateTime nextDecayAt);

    @Update("UPDATE tile SET level = 1, next_decay_at = NULL WHERE id = #{id} AND status = 3")
    int setLevelOne(@Param("id") long id);

    class Tile {
        public long id;
        public int x;
        public int y;
        public int terrain;
        public int level;
        public int status;
        public Long ownerCityId;
        public String cityName;
        public Long playerId;
        public String playerName;
        public Integer townhallLevel;
        public Long power;
        public java.time.OffsetDateTime nextDecayAt;
        /** 地图弹窗预览：按地形/等级计算的产出加成（百分比整数）及该地形可能产出的珠宝。 */
        public java.util.Map<String, Object> bonus;
        public java.util.List<java.util.Map<String, Object>> jewelCandidates;
        /** 无主野地守军预览：科技等级、最多兵种数、总兵力区间；城市/已占领地块为空。 */
        public Integer defenderTech;
        public Integer defenderMaxTypes;
        public Long defenderMinCount;
        public Long defenderMaxCount;
    }
}
