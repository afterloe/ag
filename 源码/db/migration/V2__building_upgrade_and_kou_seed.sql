-- V2：建筑建造/升级（04-建筑体系）+ 寇种子数据（13-寇系统，供地图演示）
-- 1) building：升级进行中状态 + 常驻工作人口
ALTER TABLE building
    ADD COLUMN work_pop     INT NOT NULL DEFAULT 0,
    ADD COLUMN upgrading_to SMALLINT,
    ADD COLUMN finish_at    TIMESTAMPTZ;

-- 2) city：市政中心升级进行中状态（升级不落 building 行，城市等级=市政中心等级）
ALTER TABLE city
    ADD COLUMN townhall_upgrading_to SMALLINT,
    ADD COLUMN townhall_finish_at    TIMESTAMPTZ;

-- 3) 寇种子：随机 40 块无主陆地设为寇据点（status=4），守军按地块等级生成（快照留给 2h 重刷覆盖）
INSERT INTO kou (tile_id, level, next_respawn_at, troops_snapshot, officer_snapshot, formation_id, defense_snapshot)
SELECT id, level, now() + interval '2 hours',
       ('{"1": ' || (level * 100)::text || '}')::jsonb,
       '{"name": "寇将", "star": 1}'::jsonb,
       9,
       '{"wallLevel": 0}'::jsonb
FROM tile
WHERE terrain IN (1, 2) AND status = 1
ORDER BY random()
LIMIT 40;

UPDATE tile SET status = 4 WHERE id IN (SELECT tile_id FROM kou);
