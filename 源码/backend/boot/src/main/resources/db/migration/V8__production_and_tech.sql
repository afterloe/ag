-- V8：征兵（兵工厂队列）与科技研究（科研中心 2 槽）
-- 兵工厂订单：每厂 1 条串行线，队列容量 = 兵工厂等级 + 1（04 §兵工厂与部队生产系统）
CREATE TABLE unit_order (
    id            BIGSERIAL PRIMARY KEY,
    city_id       BIGINT NOT NULL REFERENCES city(id),
    factory_id    BIGINT NOT NULL REFERENCES building(id),
    unit_type     SMALLINT NOT NULL,
    unit_count    INT NOT NULL CHECK (unit_count > 0),
    cost_snapshot TEXT NOT NULL,                       -- 取消全额返还用（JSON）
    finish_at     TIMESTAMPTZ NOT NULL,
    status        SMALLINT NOT NULL DEFAULT 1,         -- 1 排队/生产中 2 已发放
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_unit_order_city ON unit_order(city_id, status);
CREATE INDEX idx_unit_order_factory ON unit_order(factory_id, status);
CREATE INDEX idx_unit_order_finish ON unit_order(finish_at) WHERE status = 1;

-- 城市单位存量（08 §单位归属与粮食：生产完成归入城市存量，从完成起耗粮）
CREATE TABLE city_unit (
    city_id   BIGINT NOT NULL REFERENCES city(id),
    unit_type SMALLINT NOT NULL,
    unit_count BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (city_id, unit_type)
);

-- 科技研究项目：账号级、全账号共用 2 个研究槽（10.4.1）
CREATE TABLE tech_project (
    id            BIGSERIAL PRIMARY KEY,
    player_id     BIGINT NOT NULL REFERENCES player(id),
    tech_id       SMALLINT NOT NULL,
    target_level  SMALLINT NOT NULL,
    cost_snapshot TEXT NOT NULL,                       -- 取消返还 80% 用（JSON）
    finish_at     TIMESTAMPTZ NOT NULL,
    status        SMALLINT NOT NULL DEFAULT 1,         -- 1 研究中 2 已完成
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_tech_project_player ON tech_project(player_id, status);
CREATE INDEX idx_tech_project_finish ON tech_project(finish_at) WHERE status = 1;

-- 已完成科技等级（账号共享，10.4.1）
CREATE TABLE player_tech (
    player_id BIGINT NOT NULL REFERENCES player(id),
    tech_id   SMALLINT NOT NULL,
    level     SMALLINT NOT NULL DEFAULT 0,
    PRIMARY KEY (player_id, tech_id)
);
