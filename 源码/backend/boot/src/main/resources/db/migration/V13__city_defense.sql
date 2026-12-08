-- 城防系统（第四章「城防系统」）：
-- ① city_defense：城市城防武器存量（1 碉堡 2 反坦克炮 3 防空炮 4 榴弹炮阵地 5 岸防导弹），
--    占用城防空间（基础 10,000 × 城墙等级，10.6.4 城防空间科技每级 +15%）；
-- ② defense_order：城防建设串行队列（单城 1 条线，建设时间 120~900 秒/座 × 座数），
--    惰性完工入 city_defense，取消全额返还（矿/油/稀，不含粮/黄金/人口）。
CREATE TABLE city_defense (
    city_id   BIGINT NOT NULL REFERENCES city(id),
    weapon    SMALLINT NOT NULL CHECK (weapon BETWEEN 1 AND 5),
    count     BIGINT NOT NULL DEFAULT 0 CHECK (count >= 0),
    PRIMARY KEY (city_id, weapon)
);

CREATE TABLE defense_order (
    id          BIGSERIAL PRIMARY KEY,
    city_id     BIGINT NOT NULL REFERENCES city(id),
    weapon      SMALLINT NOT NULL CHECK (weapon BETWEEN 1 AND 5),
    count       INT NOT NULL CHECK (count > 0),
    finish_at   TIMESTAMPTZ NOT NULL,
    status      SMALLINT NOT NULL DEFAULT 1  -- 1 建设中 2 完成 3 取消
);
CREATE INDEX idx_defense_order_finish ON defense_order(finish_at) WHERE status = 1;
