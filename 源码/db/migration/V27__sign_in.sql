-- V27：每日签到（累计天数 / 28 天一轮 / 里程碑一次性）与奖励发放日志。
-- 奖励数值全部来自 config/signin.json，本表只记录玩家签到状态。

CREATE TABLE player_sign_in (
    player_id           BIGINT PRIMARY KEY REFERENCES player(id),
    cycle               BIGINT      NOT NULL DEFAULT 1,   -- 当前第几轮，从 1 开始
    total_days          INT         NOT NULL DEFAULT 0,   -- 跨轮累计签到天数，只增不减
    cycle_days          INT         NOT NULL DEFAULT 0,   -- 本轮已签到天数，1~28
    last_sign_date      DATE        NOT NULL,             -- 服务器时区（Asia/Shanghai）自然日
    claimed_milestones  TEXT        NOT NULL DEFAULT '',  -- 本轮已领里程碑，逗号分隔的天数，如 "7,15"
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE player_sign_in_log (
    id            BIGSERIAL PRIMARY KEY,
    player_id     BIGINT      NOT NULL REFERENCES player(id),
    sign_date     DATE        NOT NULL,
    cycle_days    INT         NOT NULL,
    reward_type   VARCHAR(16) NOT NULL,   -- REGISTER / DAILY / MILESTONE
    milestone_day INT,                    -- 里程碑天数，其余为空
    reward_items  JSONB       NOT NULL,   -- [{itemType,count,label}]
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_sign_in_log_player ON player_sign_in_log(player_id, sign_date DESC);
