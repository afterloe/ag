-- 域外幻影每日种族：同一游戏日内所有玩家共用同一个随机种族，10:00 后换日重摇
CREATE TABLE IF NOT EXISTS phantom_daily_race (
    game_day DATE PRIMARY KEY,
    race_id INT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
