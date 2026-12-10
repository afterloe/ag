-- V12：珠宝栏（12-珠宝与官职系统）
-- 珠宝独立于五种资源，不占负重/仓库；只由采集取消时的 12.2 判定和珠宝箱发放。
CREATE TABLE player_jewel (
    id         BIGSERIAL PRIMARY KEY,
    player_id  BIGINT   NOT NULL REFERENCES player(id),
    jewel_type SMALLINT NOT NULL CHECK (jewel_type BETWEEN 1 AND 5),
    count      INT      NOT NULL DEFAULT 0 CHECK (count >= 0),
    UNIQUE (player_id, jewel_type)
);
