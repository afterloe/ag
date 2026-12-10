-- 公告 / 系统邮件：全服公告 + 玩家领取记录。
-- 附件统一用 JSON 数组描述，支持资源、道具、珠宝三类，后续发放复用同一套领取逻辑。
CREATE TABLE announcement (
    id                  BIGSERIAL PRIMARY KEY,
    title               VARCHAR(128) NOT NULL,
    body                TEXT NOT NULL,
    default_attachments JSONB NOT NULL DEFAULT '[]'::jsonb,
    publish_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    expire_at           TIMESTAMPTZ NOT NULL,
    status              SMALLINT NOT NULL DEFAULT 1,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE player_announcement (
    id              BIGSERIAL PRIMARY KEY,
    announcement_id BIGINT NOT NULL REFERENCES announcement(id),
    player_id       BIGINT NOT NULL REFERENCES player(id),
    attachments     JSONB NOT NULL DEFAULT '[]'::jsonb,
    read_at         TIMESTAMPTZ,
    claimed_at      TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (announcement_id, player_id)
);

CREATE INDEX idx_player_announcement_player
    ON player_announcement(player_id, announcement_id);

CREATE INDEX idx_announcement_active
    ON announcement(status, publish_at, expire_at);
