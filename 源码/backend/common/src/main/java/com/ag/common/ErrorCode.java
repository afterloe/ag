package com.ag.common;

/**
 * 错误码分段（25-API设计规范）：
 * 1xxx 参数 / 2xxx 资源不足 / 3xxx 状态冲突 / 4xxx 权限 / 5xxx 系统
 */
public enum ErrorCode {

    // 1xxx 参数
    PARAM_INVALID(1001, "参数错误"),
    PARAM_AMOUNT_INVALID(1002, "数量不符合规则"),

    // 2xxx 资源不足
    RESOURCE_SHORTAGE(2001, "资源不足"),
    POPULATION_SHORTAGE(2002, "人口不足"),
    LOAD_EXCEEDED(2003, "装载量不足（负重-石油<0）"),
    QUEUE_FULL(2004, "产能已满，不能招兵"),

    // 3xxx 状态冲突
    STATE_CONFLICT(3001, "状态冲突"),
    SLOT_OCCUPIED(3002, "卡槽/槽位已占用"),
    DUPLICATE_OPERATION(3003, "重复操作（幂等冲突）"),
    TILE_OCCUPIED(3004, "目标地块状态不满足"),

    // 4xxx 权限
    UNAUTHORIZED(4001, "未登录"),
    FORBIDDEN(4002, "无权限"),
    RATE_LIMITED(4003, "操作过于频繁"),

    // 5xxx 系统
    SYSTEM_ERROR(5001, "系统错误"),
    SETTLE_ERROR(5002, "结算失败");

    private final int code;
    private final String message;

    ErrorCode(int code, String message) {
        this.code = code;
        this.message = message;
    }

    public int getCode() { return code; }
    public String getMessage() { return message; }
}
