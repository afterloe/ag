-- 医院战损池：近 24 小时战斗损失中进入医院的可治疗部队。
CREATE TABLE IF NOT EXISTS hospital_loss (
    id          BIGSERIAL PRIMARY KEY,
    city_id     BIGINT NOT NULL REFERENCES city(id),
    player_id   BIGINT NOT NULL REFERENCES player(id),
    troop_type  INTEGER NOT NULL,
    count       BIGINT NOT NULL,
    lost_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_hospital_loss_city_time ON hospital_loss(city_id, lost_at DESC);
CREATE INDEX IF NOT EXISTS idx_hospital_loss_player ON hospital_loss(player_id);
