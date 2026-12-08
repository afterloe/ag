-- 资源交易中心：资源买入/卖出 + 珠宝卖出；挂单槽与配送线均由建筑等级决定。
CREATE TABLE trade_order (
    id BIGSERIAL PRIMARY KEY,
    city_id BIGINT NOT NULL REFERENCES city(id),
    order_type VARCHAR(20) NOT NULL,
    resource_type INT,
    jewel_type INT,
    quantity BIGINT NOT NULL,
    gold_amount BIGINT NOT NULL,
    status VARCHAR(20) NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    deliver_at TIMESTAMPTZ,
    finished_at TIMESTAMPTZ
);

CREATE INDEX idx_trade_order_city_status ON trade_order(city_id, status);
CREATE INDEX idx_trade_order_due ON trade_order(status, deliver_at) WHERE status = 'DELIVERING';
CREATE INDEX idx_trade_order_queue ON trade_order(city_id, created_at) WHERE status = 'QUEUED';
