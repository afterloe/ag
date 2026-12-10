-- V3：地形重生成（01-世界系统 §3「中部海洋、外部陆地」）+ 道具系统（07/军官道具）
-- 1) 地形重生成：仅重刷无主地块（status=1），玩家城市/寇/已占领野地不动
--    海洋区域 = 距中心 (49.5,49.5) 半径 22 的圆 ≈ 1,520 块 ≈ 15%（海洋 10% / 海底森林 3% / 海底油田 2%）
--    陆地（外部环绕）：平原 21%，草原/森林/山脉/沼泽各 16%
UPDATE tile SET terrain = CASE
    WHEN random() < 0.658 THEN 3   -- 海洋
    WHEN random() < 0.855 THEN 7   -- 海底森林
    ELSE 8 END                     -- 海底油田
WHERE status = 1 AND ((x - 49.5)^2 + (y - 49.5)^2) < 484;

UPDATE tile SET terrain = CASE
    WHEN random() < 0.2476 THEN 1  -- 平原
    WHEN random() < 0.4363 THEN 4  -- 草原
    WHEN random() < 0.6250 THEN 5  -- 森林
    WHEN random() < 0.8137 THEN 2  -- 山脉
    ELSE 6 END                     -- 沼泽
WHERE status = 1 AND ((x - 49.5)^2 + (y - 49.5)^2) >= 484;

-- 2) 道具背包（T-新增）：item_type 对齐 config/items.json
CREATE TABLE player_item (
    id        BIGSERIAL PRIMARY KEY,
    player_id BIGINT NOT NULL REFERENCES player(id),
    item_type SMALLINT NOT NULL,
    count     INT NOT NULL DEFAULT 0 CHECK (count >= 0),
    UNIQUE (player_id, item_type)
);

-- 3) 存量玩家赠送新手道具（注册流程同步赠送：迁城令 1 / 建筑加速令 5 / 初级资源箱 3）
INSERT INTO player_item (player_id, item_type, count)
SELECT id, 1, 1 FROM player;
INSERT INTO player_item (player_id, item_type, count)
SELECT id, 2, 5 FROM player;
INSERT INTO player_item (player_id, item_type, count)
SELECT id, 3, 3 FROM player;
