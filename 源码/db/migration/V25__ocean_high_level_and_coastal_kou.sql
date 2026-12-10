-- 海洋无主野地核心化：8~10 级为主，低级（1~7）< 10%，并给沿海寇打标。
ALTER TABLE kou ADD COLUMN coastal boolean NOT NULL DEFAULT false;

-- 9% 左右保留低等级作为入口；其余按 40% L10 / 30% L9 / 23% L8 分布。
WITH r AS (
    SELECT id, random() AS v
    FROM tile
    WHERE status = 1 AND terrain IN (3, 7, 8)
)
UPDATE tile t
SET level = CASE
    WHEN r.v < 0.40 THEN 10
    WHEN r.v < 0.70 THEN 9
    WHEN r.v < 0.93 THEN 8
    WHEN r.v < 0.97 THEN 5 + floor(random() * 3)::int
    ELSE 1 + floor(random() * 4)::int
END
FROM r
WHERE t.id = r.id;

-- 已有寇：切比雪夫距离 2 格内存在海洋类地块即视为沿海寇。
UPDATE kou k
SET coastal = EXISTS (
    SELECT 1
    FROM tile kt, tile s
    WHERE kt.id = k.tile_id
      AND s.terrain IN (3, 7, 8)
      AND abs(s.x - kt.x) <= 2
      AND abs(s.y - kt.y) <= 2
);

-- 已有沿海寇立即进入重刷队列，由 2h 重刷任务补齐海军并使快照生效。
UPDATE kou SET next_respawn_at = now() WHERE coastal;
