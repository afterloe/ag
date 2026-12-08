package com.ag.infra.redis;

/**
 * Redis 键设计（40-数据库设计 §5）：
 * ZSet 到期队列 / 分布式锁 / 幂等兜底 / 限频 / JWT 黑名单。
 */
public final class RedisKeys {

    private RedisKeys() {}

    /** 通用到点结算队列（出征/运输/采集/交易配送/建筑/科技/训练） */
    public static final String SETTLE_EXPEDITION = "settle:expedition";
    /** 寇 2h 重刷队列 */
    public static final String SETTLE_KOU = "settle:kou:respawn";

    public static String lockTask(String name) { return "lock:task:" + name; }

    /** 多实例寇重刷互斥（SETNX+EX 120s） */
    public static String lockKouRespawn(long tileId) { return "lock:kou:respawn:" + tileId; }

    public static String idem(String scope, String key) { return "idem:" + scope + ":" + key; }

    public static String ratelimit(long playerId, String api) { return "ratelimit:" + playerId + ":" + api; }

    public static String jwtDeny(String jti) { return "session:jwt:deny:" + jti; }
}
