-- 仓库四资源存储比例（城市级，总和 100）
ALTER TABLE city ADD COLUMN IF NOT EXISTS store_food_pct INT NOT NULL DEFAULT 25;
ALTER TABLE city ADD COLUMN IF NOT EXISTS store_stone_pct INT NOT NULL DEFAULT 25;
ALTER TABLE city ADD COLUMN IF NOT EXISTS store_oil_pct INT NOT NULL DEFAULT 25;
ALTER TABLE city ADD COLUMN IF NOT EXISTS store_rare_pct INT NOT NULL DEFAULT 25;
ALTER TABLE city ADD CONSTRAINT chk_city_store_pct CHECK (
    store_food_pct >= 0 AND store_stone_pct >= 0 AND store_oil_pct >= 0 AND store_rare_pct >= 0
    AND store_food_pct + store_stone_pct + store_oil_pct + store_rare_pct = 100
);
