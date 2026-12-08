-- V34：域外黑洞战斗跨重启恢复。
-- 快照 + 随机种子 + 每回合指挥 + 已推进回合数，启动时按原命令重放，避免重启把进行中的场次判负。

ALTER TABLE phantom_battle
    ADD COLUMN snapshot_json JSONB,
    ADD COLUMN seed BIGINT,
    ADD COLUMN commands_json JSONB NOT NULL DEFAULT '[]'::jsonb,
    ADD COLUMN rounds_done INT NOT NULL DEFAULT 0;
