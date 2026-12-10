package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;

import java.util.List;

/** T-新增 player_item（V3）：道具背包。 */
@Mapper
public interface ItemMapper {

    @Select("SELECT item_type AS itemType, count FROM player_item " +
            "WHERE player_id = #{playerId} AND count > 0 ORDER BY item_type")
    List<PlayerItem> findByPlayer(@Param("playerId") long playerId);

    /** 注册赠送新手道具（已存在则累加） */
    @Insert("INSERT INTO player_item(player_id, item_type, count) VALUES(#{playerId}, #{itemType}, #{count}) " +
            "ON CONFLICT (player_id, item_type) DO UPDATE SET count = player_item.count + EXCLUDED.count")
    void grant(@Param("playerId") long playerId, @Param("itemType") int itemType, @Param("count") int count);

    /** 道具数量：没有该道具行时返回 0。
     *  原写法 `SELECT COALESCE(count,0) ... WHERE ...` 在无行时返回空结果集，MyBatis 给 null，
     *  int 基本类型抛 BindingException → 阵法接口（FormationService.view 读残卷/秘典）直接 500。 */
    @Select("SELECT COALESCE((SELECT count FROM player_item WHERE player_id = #{playerId} AND item_type = #{itemType}), 0)")
    int countOf(@Param("playerId") long playerId, @Param("itemType") int itemType);

    /** 消耗道具：count>0 才扣 1，返回是否成功（07 §5.2 使用口径） */
    @Update("UPDATE player_item SET count = count - 1 " +
            "WHERE player_id = #{playerId} AND item_type = #{itemType} AND count > 0")
    int consume(@Param("playerId") long playerId, @Param("itemType") int itemType);

    class PlayerItem {
        public int itemType;
        public int count;
    }
}
