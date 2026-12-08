package com.ag.api;

/** 请求级当前玩家上下文（ThreadLocal）。 */
public final class CurrentUser {

    private static final ThreadLocal<Long> HOLDER = new ThreadLocal<>();

    private CurrentUser() {}

    public static void set(long playerId) { HOLDER.set(playerId); }

    public static long get() {
        Long v = HOLDER.get();
        if (v == null) {
            throw new com.ag.common.BizException(com.ag.common.ErrorCode.UNAUTHORIZED);
        }
        return v;
    }

    public static void clear() { HOLDER.remove(); }
}
