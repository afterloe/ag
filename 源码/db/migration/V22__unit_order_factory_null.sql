-- 允许拆除已完成训练的兵工厂：保留历史订单，但解除对建筑行的外键引用。
ALTER TABLE unit_order ALTER COLUMN factory_id DROP NOT NULL;
ALTER TABLE unit_order DROP CONSTRAINT IF EXISTS unit_order_factory_id_fkey;
ALTER TABLE unit_order ADD CONSTRAINT unit_order_factory_id_fkey
    FOREIGN KEY (factory_id) REFERENCES building(id) ON DELETE SET NULL;
