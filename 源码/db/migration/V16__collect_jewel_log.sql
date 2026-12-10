-- 采集珠宝摇奖记录（12.2）：60+ 小时只摇一次的争议可回溯。
-- 一次采集结算落一行，detail JSONB 保存逐次判定（第 n 次 / 对应时长 / 是否命中 / 命中珠宝），
-- 以及是否触发「全不中兜底」。结算后 expedition.carrying.collect 会被删除，此表是唯一可查记录。
CREATE TABLE collect_jewel_log (
    id             BIGSERIAL PRIMARY KEY,
    player_id      BIGINT NOT NULL,
    tile_id        BIGINT NOT NULL,
    terrain        SMALLINT NOT NULL,
    start_at       TIMESTAMPTZ,
    end_at         TIMESTAMPTZ NOT NULL DEFAULT now(),
    elapsed_hours  BIGINT NOT NULL,          -- t = floor(T/3600)，整小时、不封顶
    roll_count     SMALLINT NOT NULL,        -- 独立判定次数 = min(floor(t/8), 3)
    hit_count      SMALLINT NOT NULL,        -- 命中的判定次数
    guaranteed     BOOLEAN NOT NULL,         -- 是否因「全不中」触发兜底
    detail         JSONB NOT NULL,           -- {rolls:[...], guaranteedJewel:{...}|null, jewels:[...]}
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_collect_jewel_log_player ON collect_jewel_log(player_id, id DESC);
