-- V29：修复新注册玩家首次签到被误判为"今日已签到"的问题。
-- player_sign_in.last_sign_date 允许为空：初始化行为 NULL，表示从未签到。
ALTER TABLE player_sign_in ALTER COLUMN last_sign_date DROP NOT NULL;
