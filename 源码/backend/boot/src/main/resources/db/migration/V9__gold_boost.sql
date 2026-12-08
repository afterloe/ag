-- V9：黄金与四种资源口径统一 —— 初始/存量城市黄金补到 50,000（V6 只补了粮/矿/油/稀）
UPDATE city SET gold = GREATEST(gold, 50000);
