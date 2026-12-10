-- 道具效果：施工队临时扩编 + 有主野地分级掉级时刻
ALTER TABLE city ADD COLUMN IF NOT EXISTS builder_boost_until TIMESTAMPTZ;

-- 按当前等级重算下一掉级时刻：L8~L10 36h、L5~L7 48h、L2~L4 72h
UPDATE tile
SET next_decay_at = COALESCE(captured_at, now()) +
    CASE
        WHEN level >= 8 THEN INTERVAL '36 hours'
        WHEN level >= 5 THEN INTERVAL '48 hours'
        ELSE INTERVAL '72 hours'
    END
WHERE status = 3;
