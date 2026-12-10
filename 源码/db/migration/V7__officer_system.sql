-- V7：军官系统（07-军官系统）：军校推荐位 + 参谋部在编 + 市长任命 + 军校每日免费刷新
CREATE TABLE officer (
    id          BIGSERIAL PRIMARY KEY,
    city_id     BIGINT NOT NULL REFERENCES city(id),
    status      SMALLINT NOT NULL DEFAULT 1,          -- 1=军校推荐位 2=参谋部在编
    name        VARCHAR(16) NOT NULL,                 -- 姓池+名池生成，不可改（7.2）
    nickname    VARCHAR(16),                          -- 外号仅玩家可见
    star        SMALLINT NOT NULL CHECK (star BETWEEN 1 AND 5),
    type        SMALLINT NOT NULL CHECK (type BETWEEN 1 AND 3),  -- 1=学识型 2=后勤型 3=军事型
    level       INT NOT NULL DEFAULT 1 CHECK (level BETWEEN 1 AND 30),
    exp         INT NOT NULL DEFAULT 0,
    logi        INT NOT NULL, logi_cap   INT NOT NULL,  -- 后勤 当前/上限
    mil         INT NOT NULL, mil_cap    INT NOT NULL,  -- 军事 当前/上限
    scholar     INT NOT NULL, scholar_cap INT NOT NULL, -- 学识 当前/上限
    skills      TEXT NOT NULL DEFAULT '[]',           -- JSON: [{"id":1,"level":1}]
    is_mayor    BOOLEAN NOT NULL DEFAULT FALSE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_officer_city ON officer(city_id);

-- 军校每日免费刷新 2 次（7.2：按城市独立，00:00 服务器时间重置，不累计）
ALTER TABLE city ADD COLUMN IF NOT EXISTS academy_free_refresh SMALLINT NOT NULL DEFAULT 2;
ALTER TABLE city ADD COLUMN IF NOT EXISTS academy_refresh_date DATE NOT NULL DEFAULT CURRENT_DATE;
