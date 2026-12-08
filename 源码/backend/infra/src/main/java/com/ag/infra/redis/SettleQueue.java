package com.ag.infra.redis;

import org.springframework.data.redis.core.StringRedisTemplate;
import org.springframework.stereotype.Component;

import java.time.Instant;

/**
 * 到点结算队列（24 §5.1）：ZADD score=到点时间戳，member=业务标识。
 * 事务提交后注册；结算侧 ZREM 成功才执行，天然幂等。
 */
@Component
public class SettleQueue {

    private final StringRedisTemplate redis;

    public SettleQueue(StringRedisTemplate redis) {
        this.redis = redis;
    }

    /** score = 到点时刻 epoch 秒 */
    public void register(String queue, String member, Instant dueAt) {
        redis.opsForZSet().add(queue, member, dueAt.getEpochSecond());
    }

    /** 领取任务：ZREM 成功 = 本实例获得执行权 */
    public boolean claim(String queue, String member) {
        Long removed = redis.opsForZSet().remove(queue, member);
        return removed != null && removed > 0;
    }
}
