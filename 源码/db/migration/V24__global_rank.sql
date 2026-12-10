-- =====================================================================
-- V24 全区排行榜（新增）：官职榜 + 战斗力榜。
-- 战力快照表由定时任务每 15 分钟全量重算（UPSERT），榜单查询走快照；
-- 个人实时战力按同一公式现算，不入库。
-- 战力 = 兵力分 + 科技分 + 城防分(含城墙) + 军官分 + 阵法分
-- =====================================================================

CREATE TABLE player_power_snapshot (
    player_id       BIGINT PRIMARY KEY REFERENCES player(id),
    power           BIGINT NOT NULL DEFAULT 0,
    power_army      BIGINT NOT NULL DEFAULT 0,        -- 兵力分（城内 + 出征/驻地快照，卡车除外）
    power_tech      BIGINT NOT NULL DEFAULT 0,        -- 科技分（全部 22 项，Σ 等级² × 系数）
    power_defense   BIGINT NOT NULL DEFAULT 0,        -- 城防分（城防武器 + 城墙等级）
    power_officer   BIGINT NOT NULL DEFAULT 0,        -- 军官分（参谋部在编）
    power_formation BIGINT NOT NULL DEFAULT 0,        -- 阵法分
    computed_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_power_rank ON player_power_snapshot(power DESC);
