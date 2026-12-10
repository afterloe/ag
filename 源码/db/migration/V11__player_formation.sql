-- 阵法玩家等级（第九章阵法系统：道具习得后 1 级，秘典升 5 级；演示/GM 直接授级）
CREATE TABLE IF NOT EXISTS player_formation (
    player_id    BIGINT   NOT NULL,
    formation_id SMALLINT NOT NULL,
    level        SMALLINT NOT NULL DEFAULT 1,
    UNIQUE (player_id, formation_id)
);
