-- 军校每日 03:00（Asia/Shanghai）强制刷新推荐位，不占手动次数；免费刷新提升到 5 次。
ALTER TABLE city ALTER COLUMN academy_free_refresh SET DEFAULT 5;
UPDATE city SET academy_free_refresh = 5;

COMMENT ON COLUMN city.academy_free_refresh IS '今日剩余军校免费刷新次数（每日 03:00 重置为 5）';
COMMENT ON COLUMN city.academy_refresh_date IS '已执行军校每日刷新的“03:00 军校日”';
