package com.ag.infra.mapper;

import org.apache.ibatis.annotations.*;

import java.time.LocalDate;

/** 签到状态与发放日志（V27）。签到计数在事务内 SELECT FOR UPDATE，保证一天只发一次。 */
@Mapper
public interface SignInMapper {

    class SignIn {
        public long playerId;
        public long cycle;
        public int totalDays;
        public int cycleDays;
        public LocalDate lastSignDate;
        public String claimedMilestones;
    }

    @Select("SELECT player_id AS playerId, cycle, total_days AS totalDays, cycle_days AS cycleDays, " +
            "last_sign_date AS lastSignDate, claimed_milestones AS claimedMilestones " +
            "FROM player_sign_in WHERE player_id = #{playerId} FOR UPDATE")
    SignIn findForUpdate(@Param("playerId") long playerId);

    @Select("SELECT player_id AS playerId, cycle, total_days AS totalDays, cycle_days AS cycleDays, " +
            "last_sign_date AS lastSignDate, claimed_milestones AS claimedMilestones " +
            "FROM player_sign_in WHERE player_id = #{playerId}")
    SignIn findByPlayer(@Param("playerId") long playerId);

    @Insert("INSERT INTO player_sign_in(player_id, cycle, total_days, cycle_days, last_sign_date, claimed_milestones) " +
            "VALUES(#{playerId}, 1, 0, 0, NULL, '') ON CONFLICT (player_id) DO NOTHING")
    int init(@Param("playerId") long playerId);

    @Update("UPDATE player_sign_in SET cycle = #{cycle}, total_days = #{totalDays}, cycle_days = #{cycleDays}, " +
            "last_sign_date = #{lastSignDate}, claimed_milestones = #{claimed}, updated_at = now() " +
            "WHERE player_id = #{playerId}")
    int update(@Param("playerId") long playerId, @Param("cycle") long cycle,
               @Param("totalDays") int totalDays, @Param("cycleDays") int cycleDays,
               @Param("lastSignDate") LocalDate lastSignDate, @Param("claimed") String claimed);

    @Insert("INSERT INTO player_sign_in_log(player_id, sign_date, cycle_days, reward_type, milestone_day, reward_items) " +
            "VALUES(#{playerId}, #{signDate}, #{cycleDays}, #{rewardType}, #{milestoneDay}, CAST(#{itemsJson} AS jsonb))")
    int log(@Param("playerId") long playerId, @Param("signDate") LocalDate signDate,
            @Param("cycleDays") int cycleDays, @Param("rewardType") String rewardType,
            @Param("milestoneDay") Integer milestoneDay, @Param("itemsJson") String itemsJson);
}
