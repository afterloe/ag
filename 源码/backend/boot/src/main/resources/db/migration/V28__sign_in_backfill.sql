-- V28：老用户补发——①注册礼包一次性补发；②补记 2026-12-01 签到并发放当日奖励。
-- 注册礼包为固定奖励，直接按 config/signin.json 的注册清单写死；
-- 12-01 每日奖励为小资源箱 1~5 等概率随机，逐人生成并保证发放与日志数量一致。

DO $$
DECLARE
    rec RECORD;
    boxes INT;
BEGIN
    FOR rec IN SELECT id, created_at::date AS reg_date FROM player ORDER BY id LOOP

        -- ① 补发注册礼包（已有道具则累加）
        INSERT INTO player_item(player_id, item_type, count)
        SELECT rec.id, r.item_type, r.count
        FROM (VALUES (8, 5), (10, 3), (26, 1), (23, 1), (28, 5), (30, 3), (32, 1))
             AS r(item_type, count)
        ON CONFLICT (player_id, item_type)
        DO UPDATE SET count = player_item.count + EXCLUDED.count;

        INSERT INTO player_sign_in_log(player_id, sign_date, cycle_days, reward_type, milestone_day, reward_items)
        VALUES (rec.id, rec.reg_date, 0, 'REGISTER', NULL,
                jsonb_build_array(
                    jsonb_build_object('itemType', 8,  'count', 5, 'label', '资源箱·小 ×5'),
                    jsonb_build_object('itemType', 10, 'count', 3, 'label', '资源箱·大 ×3'),
                    jsonb_build_object('itemType', 26, 'count', 1, 'label', '施工队扩编令 ×1'),
                    jsonb_build_object('itemType', 23, 'count', 1, 'label', '人口令 ×1'),
                    jsonb_build_object('itemType', 28, 'count', 5, 'label', '加速券·10分钟 ×5'),
                    jsonb_build_object('itemType', 30, 'count', 3, 'label', '加速券·1小时 ×3'),
                    jsonb_build_object('itemType', 32, 'count', 1, 'label', '加速券·5小时 ×1')));

        -- ② 补记 2026-12-01 签到：随机 1~5 个小资源箱，发放与日志同源
        boxes := 1 + floor(random() * 5)::int;

        INSERT INTO player_item(player_id, item_type, count)
        VALUES (rec.id, 8, boxes)
        ON CONFLICT (player_id, item_type)
        DO UPDATE SET count = player_item.count + EXCLUDED.count;

        INSERT INTO player_sign_in_log(player_id, sign_date, cycle_days, reward_type, milestone_day, reward_items)
        VALUES (rec.id, DATE '2026-12-01', 1, 'DAILY', NULL,
                jsonb_build_array(jsonb_build_object('itemType', 8, 'count', boxes,
                                                     'label', '资源箱·小 ×' || boxes)));

        -- 签到进度：12-01 记为本轮第 1 天（累计天数从功能上线起算），今天仍可正常签到
        INSERT INTO player_sign_in(player_id, cycle, total_days, cycle_days, last_sign_date, claimed_milestones)
        VALUES (rec.id, 1, 1, 1, DATE '2026-12-01', '')
        ON CONFLICT (player_id) DO UPDATE SET
            cycle              = player_sign_in.cycle,
            total_days         = player_sign_in.total_days + 1,
            cycle_days         = LEAST(player_sign_in.cycle_days + 1, 28),
            last_sign_date     = GREATEST(player_sign_in.last_sign_date, DATE '2026-12-01');

    END LOOP;
END $$;
