-- V4：地形配比校正（01-世界系统 §3）。
-- CASE 多个 WHEN 每次都会重新调用 random()，阈值需按条件链换算：
--   海洋区（半径 22 ≈ 15%）：海洋 0.658 → 海底森林 0.197/0.342=0.576 → 其余油田
--   陆地区：平原 0.2476 → 草原 0.1887/0.7524=0.2509 → 森林 0.1887/0.5637=0.3348
--           → 山脉 0.1887/0.375=0.5032 → 其余沼泽
UPDATE tile SET terrain = CASE
    WHEN random() < 0.658 THEN 3   -- 海洋
    WHEN random() < 0.576 THEN 7   -- 海底森林
    ELSE 8 END                     -- 海底油田
WHERE status = 1 AND ((x - 49.5)^2 + (y - 49.5)^2) < 484;

UPDATE tile SET terrain = CASE
    WHEN random() < 0.2476 THEN 1  -- 平原
    WHEN random() < 0.2509 THEN 4  -- 草原
    WHEN random() < 0.3348 THEN 5  -- 森林
    WHEN random() < 0.5032 THEN 2  -- 山脉
    ELSE 6 END                     -- 沼泽
WHERE status = 1 AND ((x - 49.5)^2 + (y - 49.5)^2) >= 484;
