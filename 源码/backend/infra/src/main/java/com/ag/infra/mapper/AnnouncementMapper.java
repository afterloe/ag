package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;

import java.time.OffsetDateTime;
import java.util.List;

/** 公告 / 系统邮件（V35）：全服公告 + 每个玩家独立的领取状态与附件。 */
@Mapper
public interface AnnouncementMapper {

    String COLS = "pa.id, pa.announcement_id AS announcementId, a.title, a.body, pa.attachments, " +
            "a.publish_at AS publishAt, a.expire_at AS expireAt, pa.read_at AS readAt, pa.claimed_at AS claimedAt ";

    /** 新玩家/新公告补齐：只补当前有效且未过期的公告，已过期公告不再补发。 */
    @Insert("INSERT INTO player_announcement(announcement_id, player_id, attachments) " +
            "SELECT a.id, #{playerId}, a.default_attachments FROM announcement a " +
            "WHERE a.status = 1 AND a.publish_at <= now() AND a.expire_at > now() " +
            "ON CONFLICT (announcement_id, player_id) DO NOTHING")
    int ensureForPlayer(@Param("playerId") long playerId);

    @Select("SELECT " + COLS + " FROM player_announcement pa " +
            "JOIN announcement a ON a.id = pa.announcement_id " +
            "WHERE pa.player_id = #{playerId} AND a.status = 1 ORDER BY a.publish_at DESC, pa.id DESC")
    List<PlayerAnnouncementRow> findByPlayer(@Param("playerId") long playerId);

    @Select("SELECT " + COLS + " FROM player_announcement pa " +
            "JOIN announcement a ON a.id = pa.announcement_id " +
            "WHERE pa.player_id = #{playerId} AND pa.id = #{id} AND a.status = 1 FOR UPDATE OF pa")
    PlayerAnnouncementRow lockOne(@Param("playerId") long playerId, @Param("id") long id);

    @Update("UPDATE player_announcement SET read_at = now() " +
            "WHERE player_id = #{playerId} AND id = #{id} AND read_at IS NULL")
    int markRead(@Param("playerId") long playerId, @Param("id") long id);

    @Update("UPDATE player_announcement SET claimed_at = now() " +
            "WHERE player_id = #{playerId} AND id = #{id} AND claimed_at IS NULL")
    int markClaimed(@Param("playerId") long playerId, @Param("id") long id);

    @Select("SELECT COUNT(*) FROM player_announcement pa JOIN announcement a ON a.id = pa.announcement_id " +
            "WHERE pa.player_id = #{playerId} AND pa.read_at IS NULL AND a.status = 1")
    int unreadCount(@Param("playerId") long playerId);

    class PlayerAnnouncementRow {
        public long id;
        public long announcementId;
        public String title;
        public String body;
        public String attachments;
        public OffsetDateTime publishAt;
        public OffsetDateTime expireAt;
        public OffsetDateTime readAt;
        public OffsetDateTime claimedAt;
    }
}
