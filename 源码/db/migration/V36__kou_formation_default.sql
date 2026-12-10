-- 2026-12-10 修复：寇（KOU）阵法 id 默认值越界
-- 背景：
--   V1__baseline.sql 把 kou.formation_id 默认值写成 9，V2 种子也显式写入 9；
--   但阵法配置有效 id 只有 1~8（0=普通阵，供无阵法方使用）。
--   KouRespawnService 曾用 nextInt(9)+1 随机，会生成 9；
--   结算时 GameConfigHolder.formation() 严格校验，抛「未知阵: 9」，
--   导致该寇相关出征每 5 秒重试、永久卡在 MOVING（已由 nextInt(8) 修复生成端）。
-- 处理：
--   1) 越界存量归一为普通阵 1；
--   2) 默认值改为 1，杜绝任何省略 formation_id 的插入再生成 9。
UPDATE kou SET formation_id = 1 WHERE formation_id NOT BETWEEN 1 AND 8;

ALTER TABLE kou ALTER COLUMN formation_id SET DEFAULT 1;
