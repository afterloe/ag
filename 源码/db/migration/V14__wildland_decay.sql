-- 野地 28 小时掉级（01-世界系统 §10.2）：仅已占领野地生效，最低 Lv1。
-- next_decay_at 为下一次掉级时刻；被占领/易主时由应用层重置，放弃/建城/寇时清空。
ALTER TABLE tile ADD COLUMN next_decay_at TIMESTAMPTZ;

UPDATE tile
SET next_decay_at = COALESCE(captured_at, now()) + INTERVAL '28 hours'
WHERE status = 3;

CREATE INDEX idx_tile_decay ON tile(next_decay_at) WHERE status = 3;
