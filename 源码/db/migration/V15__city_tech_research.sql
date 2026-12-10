-- V15：科技研究改为每城独立 2 个研究槽
-- 科技等级仍为账号级（player_tech 不变），但研究项目必须归属一座城市：
-- 扣费、槽位、取消退款和可研究上限都按该项目所在城市结算。
ALTER TABLE tech_project ADD COLUMN city_id BIGINT;

-- 旧项目回填到玩家最早的城市（当前所有历史项目都属于玩家的第一座城）
UPDATE tech_project p
SET city_id = (SELECT MIN(c.id) FROM city c WHERE c.player_id = p.player_id)
WHERE city_id IS NULL;

ALTER TABLE tech_project ALTER COLUMN city_id SET NOT NULL;
ALTER TABLE tech_project
    ADD CONSTRAINT fk_tech_project_city FOREIGN KEY (city_id) REFERENCES city(id);

CREATE INDEX idx_tech_project_city ON tech_project(city_id, status);

-- 同一账号同一科技同时只能有一个研究项目（不同城市也不能并行研究同一项科技）
CREATE UNIQUE INDEX uq_tech_project_active_tech
    ON tech_project(player_id, tech_id)
    WHERE status = 1;
