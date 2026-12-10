-- 施工队扩编改为账号级全局效果：所有城市共享同一到期时间。
ALTER TABLE player ADD COLUMN IF NOT EXISTS builder_boost_until TIMESTAMPTZ;
UPDATE player p
SET builder_boost_until = (
    SELECT MAX(c.builder_boost_until) FROM city c WHERE c.player_id = p.id
)
WHERE p.builder_boost_until IS NULL;
