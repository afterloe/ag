-- =====================================================================
-- V32 种族（账号级）
-- 玩家首次选择：任意城市发起市政中心 3→4 升级时必须先选族；
-- 存量已过 4 级的账号在上线后首次登录弹窗补选。
-- 改族只能消耗「换族令」道具，不提供免费改族入口。
-- =====================================================================

CREATE TABLE player_race (
    player_id   BIGINT PRIMARY KEY REFERENCES player(id),
    race_id     INT NOT NULL,
    chosen_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    changed_at  TIMESTAMPTZ
);

COMMENT ON TABLE player_race IS '账号级种族选择：race_id 对应 config/races.json';
COMMENT ON COLUMN player_race.changed_at IS '使用换族令后的最近一次改族时间，首次选择为 NULL';
