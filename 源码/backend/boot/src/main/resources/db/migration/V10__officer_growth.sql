-- 军官养成闭环（07 §5.1/§5.2）：市长在任时间（经验 10 点/小时）、破格令额外上限（每属性）
ALTER TABLE officer ADD COLUMN IF NOT EXISTS mayor_since   TIMESTAMPTZ;
ALTER TABLE officer ADD COLUMN IF NOT EXISTS extra_logi    SMALLINT NOT NULL DEFAULT 0;
ALTER TABLE officer ADD COLUMN IF NOT EXISTS extra_mil     SMALLINT NOT NULL DEFAULT 0;
ALTER TABLE officer ADD COLUMN IF NOT EXISTS extra_scholar SMALLINT NOT NULL DEFAULT 0;

-- 存量市长补齐在任起点
UPDATE officer SET mayor_since = now() WHERE is_mayor = TRUE AND mayor_since IS NULL;
