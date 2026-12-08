-- =====================================================================
-- V1 基线（40-数据库设计）：M1 可玩闭环核心表。
-- 完整 28 张表按里程碑以 V2+ 增量脚本演进（只增不改，破变更拆两次发布）。
-- =====================================================================

-- ShedLock（21-工程分包图）
CREATE TABLE IF NOT EXISTS shedlock (
    name       VARCHAR(64)  PRIMARY KEY,
    lock_until TIMESTAMPTZ  NOT NULL,
    locked_at  TIMESTAMPTZ  NOT NULL,
    locked_by  VARCHAR(64)  NOT NULL
);

-- T01 player
CREATE TABLE player (
    id            BIGSERIAL PRIMARY KEY,
    username      VARCHAR(32)  UNIQUE NOT NULL,
    password_hash VARCHAR(100) NOT NULL,
    rank_code     SMALLINT     NOT NULL DEFAULT 1,
    report_share  BOOLEAN      NOT NULL DEFAULT FALSE,
    created_at    TIMESTAMPTZ  NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ  NOT NULL DEFAULT now()
);

-- T05 tile（默认 100×100 在初始化脚本生成；此处仅建结构）
CREATE TABLE tile (
    id            BIGSERIAL PRIMARY KEY,
    x             INT NOT NULL,
    y             INT NOT NULL,
    terrain       SMALLINT NOT NULL,
    level         SMALLINT NOT NULL DEFAULT 1 CHECK (level BETWEEN 1 AND 10),
    status        SMALLINT NOT NULL DEFAULT 1,          -- 1 无主 2 玩家城市 3 已占领野地 4 寇
    owner_city_id BIGINT,
    captured_at   TIMESTAMPTZ,
    UNIQUE (x, y)
);
CREATE INDEX idx_tile_status ON tile(status);

-- T02 city（资源内嵌 + last_calc_time 惰性结算）
CREATE TABLE city (
    id              BIGSERIAL PRIMARY KEY,
    player_id       BIGINT NOT NULL REFERENCES player(id),
    name            VARCHAR(32) NOT NULL,
    troop_abbr      VARCHAR(8)  NOT NULL,
    tile_id         BIGINT NOT NULL UNIQUE REFERENCES tile(id),
    townhall_level  SMALLINT NOT NULL DEFAULT 1 CHECK (townhall_level BETWEEN 1 AND 10),
    tax_rate        SMALLINT NOT NULL DEFAULT 5 CHECK (tax_rate IN (0,5,10,15,20,25)),
    mayor_officer_id BIGINT,
    defense_formation_id SMALLINT,
    wall_broken     BOOLEAN NOT NULL DEFAULT FALSE,
    all_join_defense BOOLEAN NOT NULL DEFAULT TRUE,
    food            NUMERIC(18) NOT NULL DEFAULT 0,
    stone           NUMERIC(18) NOT NULL DEFAULT 0,
    oil             NUMERIC(18) NOT NULL DEFAULT 0,
    rare            NUMERIC(18) NOT NULL DEFAULT 0,
    gold            NUMERIC(18) NOT NULL DEFAULT 0,
    population      NUMERIC(12) NOT NULL DEFAULT 100,
    working_pop     NUMERIC(12) NOT NULL DEFAULT 0,
    idle_pop        NUMERIC(12) NOT NULL DEFAULT 0,
    last_calc_time  TIMESTAMPTZ NOT NULL DEFAULT now(),
    current_flag    BOOLEAN NOT NULL DEFAULT TRUE,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_city_player ON city(player_id);
-- 每玩家至多一个"当前城市上下文"（12.5）
CREATE UNIQUE INDEX uq_city_current ON city(player_id) WHERE current_flag;

-- T03 building
CREATE TABLE building (
    id            BIGSERIAL PRIMARY KEY,
    city_id       BIGINT NOT NULL REFERENCES city(id),
    slot_no       SMALLINT NOT NULL,
    slot_kind     SMALLINT NOT NULL,                     -- 1 城内 2 资源 3 城防
    building_type SMALLINT NOT NULL,
    level         SMALLINT NOT NULL DEFAULT 0 CHECK (level BETWEEN 0 AND 10),
    UNIQUE (city_id, slot_kind, slot_no)
);

-- T18 expedition（快照 JSONB 冻结 + 幂等键唯一）
CREATE TABLE expedition (
    id                   BIGSERIAL PRIMARY KEY,
    idempotent_key       VARCHAR(64) UNIQUE NOT NULL,
    city_id              BIGINT NOT NULL REFERENCES city(id),
    type                 SMALLINT NOT NULL,              -- 1 侦查 2 掠夺 3 征服 4 派遣 5 运输 6 召回 7 转场
    from_tile_id         BIGINT NOT NULL,
    to_tile_id           BIGINT NOT NULL,
    composition_snapshot JSONB NOT NULL,
    carrying             JSONB,
    seed                 BIGINT NOT NULL DEFAULT 0,
    status               VARCHAR(16) NOT NULL DEFAULT 'MOVING', -- MOVING/ARRIVED/FIGHTING/RETREATING/RETURNING/DONE
    depart_at            TIMESTAMPTZ NOT NULL,
    arrive_at            TIMESTAMPTZ,
    return_at            TIMESTAMPTZ,
    retreat_at           TIMESTAMPTZ
);
CREATE INDEX idx_exp_city ON expedition(city_id, status);
CREATE INDEX idx_exp_arrive ON expedition(arrive_at) WHERE status = 'MOVING';

-- T20 kou（四重随机快照 JSONB + 2h 重刷）
CREATE TABLE kou (
    tile_id           BIGINT PRIMARY KEY REFERENCES tile(id),
    level             SMALLINT NOT NULL CHECK (level BETWEEN 1 AND 10),
    wall_state        NUMERIC(5,2) NOT NULL DEFAULT 1.00,
    broken            BOOLEAN NOT NULL DEFAULT FALSE,
    broken_since      TIMESTAMPTZ,
    troops_snapshot   JSONB NOT NULL DEFAULT '{}'::jsonb,
    officer_snapshot  JSONB NOT NULL DEFAULT '{}'::jsonb,
    formation_id      SMALLINT NOT NULL DEFAULT 9,
    defense_snapshot  JSONB NOT NULL DEFAULT '{}'::jsonb,
    next_respawn_at   TIMESTAMPTZ NOT NULL,
    source            SMALLINT NOT NULL DEFAULT 1            -- 1 系统 2 玩家废弃城
);

-- T26 battle_report（整体 JSONB + GIN）
CREATE TABLE battle_report (
    id             BIGSERIAL PRIMARY KEY,
    schema_version SMALLINT NOT NULL DEFAULT 1,
    type           SMALLINT NOT NULL,                      -- recon/raid/conquer/pvp/siege/scouted
    city_id        BIGINT NOT NULL,
    seed           BIGINT NOT NULL,
    payload        JSONB NOT NULL,
    shared_full    BOOLEAN NOT NULL DEFAULT FALSE,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_report_city ON battle_report(city_id, created_at DESC);
CREATE INDEX idx_report_payload ON battle_report USING GIN(payload);

-- T28 gm_audit_log（追加不可改）
CREATE TABLE gm_audit_log (
    id            BIGSERIAL PRIMARY KEY,
    operator      VARCHAR(32) NOT NULL,
    operator_role SMALLINT   NOT NULL DEFAULT 1,           -- 1 只读 2 操作
    action        VARCHAR(64) NOT NULL,
    target_type   VARCHAR(32),
    target_id     VARCHAR(64),
    before_value  JSONB,
    after_value   JSONB,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- =====================================================================
-- 世界初始化：100×100 瓦片（28-决议1：地形比例 海洋15%/平原21%/其余由策划表定）
-- M1 简化：terrain 1 平原 / 2 山地 / 3 海洋，按比例随机；无主野地 level=1~10
-- =====================================================================
-- random() 为 volatile 函数，直接内联才按行求值（LATERAL 无关联子查询会被整语句物化一次）
INSERT INTO tile(x, y, terrain, level, status)
SELECT gx, gy,
       CASE WHEN random() < 0.15 THEN 3
            WHEN random() < 0.247 THEN 1   -- 平原净概率 0.85×0.247≈21%
            ELSE 2 END,
       1 + floor(random() * 10)::int,
       1
FROM generate_series(0, 99) gx,
     generate_series(0, 99) gy;
