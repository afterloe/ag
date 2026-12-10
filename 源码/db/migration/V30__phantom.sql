-- V30：域外黑洞活动。独立战场（继承 BattleEngine）+ 每日 3 次 + 积分伤害榜 + 10:00 结算。
-- 游戏日 game_day 按战斗结束时刻归属：Asia/Shanghai 10:00 之前算前一天，之后算当天。

CREATE TABLE phantom_battle (
    id              BIGSERIAL PRIMARY KEY,
    player_id       BIGINT      NOT NULL REFERENCES player(id),
    city_id         BIGINT      NOT NULL REFERENCES city(id),
    report_id       BIGINT,                       -- battle_report.id（征服战报）
    game_day        DATE        NOT NULL,         -- 归属游戏日（10:00 分界）
    attempts_seq    INT         NOT NULL,         -- 当日第几次（1~3）
    total_units     BIGINT      NOT NULL,         -- 出征总兵力（去多少）
    limb_total      BIGINT      NOT NULL,         -- 四肢总兵力（40%）
    attacks         INT         NOT NULL DEFAULT 0, -- 身体被命中次数（积分）
    damage          BIGINT      NOT NULL DEFAULT 0, -- 身体造成的真实伤害之和
    result          VARCHAR(8)  NOT NULL,         -- SUCCESS / FAIL
    battle_end_at   TIMESTAMPTZ NOT NULL,         -- 战斗结束时刻（归属榜单依据）
    return_at       TIMESTAMPTZ NOT NULL,         -- 返程到城时刻（随机 10~30 分钟）
    participation_granted BOOLEAN NOT NULL DEFAULT FALSE,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_phantom_battle_player_day ON phantom_battle(player_id, game_day);
CREATE INDEX idx_phantom_battle_day ON phantom_battle(game_day, attacks DESC, damage DESC);
CREATE INDEX idx_phantom_battle_return ON phantom_battle(return_at) WHERE participation_granted = FALSE;

CREATE TABLE phantom_rank (
    game_day        DATE        NOT NULL,
    player_id       BIGINT      NOT NULL REFERENCES player(id),
    rank_no         INT         NOT NULL,
    attacks         INT         NOT NULL DEFAULT 0,
    damage          BIGINT      NOT NULL DEFAULT 0,
    battles         INT         NOT NULL DEFAULT 0,
    reward_items    JSONB       NOT NULL DEFAULT '[]'::jsonb,
    settled_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (game_day, player_id)
);
CREATE INDEX idx_phantom_rank_day ON phantom_rank(game_day, rank_no);

CREATE TABLE phantom_attempt (
    player_id       BIGINT      NOT NULL REFERENCES player(id),
    game_day        DATE        NOT NULL,
    used            INT         NOT NULL DEFAULT 0,
    PRIMARY KEY (player_id, game_day)
);
