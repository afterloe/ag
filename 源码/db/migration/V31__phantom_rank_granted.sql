-- V31：域外黑洞排名奖发放幂等标记。
-- 结算任务可能因重启补算/重复触发而多次执行；榜单 UPSERT 本身幂等，但道具发放必须只做一次。
ALTER TABLE phantom_rank ADD COLUMN reward_granted BOOLEAN NOT NULL DEFAULT FALSE;
