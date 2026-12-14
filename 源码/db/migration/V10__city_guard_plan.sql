-- 城市中心「防御部署」：按战斗类型（1 侦查 / 2 掠夺 / 3 征服）配置防御阵法与参战部队。
-- 未配置（无行或 units 为空）时按旧逻辑：全部驻军 + 普通阵。
CREATE TABLE IF NOT EXISTS city_guard_plan (
    city_id      BIGINT   NOT NULL REFERENCES city(id) ON DELETE CASCADE,
    battle_type  SMALLINT NOT NULL,
    formation_id SMALLINT NOT NULL DEFAULT 0,
    units        JSONB    NOT NULL DEFAULT '{}'::jsonb,
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (city_id, battle_type)
);
