package com.ag.common;

/**
 * 统一响应体（25-API设计规范）：
 * { code, message, data, serverTime, configVersion }
 * 倒计时用 serverTime，前端数值缓存用 configVersion 失效。
 */
public class ApiResponse<T> {

    private int code;          // 0=成功；1xxx 参数 / 2xxx 资源不足 / 3xxx 状态冲突 / 4xxx 权限 / 5xxx 系统
    private String message;
    private T data;
    private long serverTime;
    private String configVersion;

    public ApiResponse() {
    }

    public ApiResponse(int code, String message, T data, String configVersion) {
        this.code = code;
        this.message = message;
        this.data = data;
        this.serverTime = System.currentTimeMillis();
        this.configVersion = configVersion;
    }

    public static <T> ApiResponse<T> ok(T data, String configVersion) {
        return new ApiResponse<>(0, "ok", data, configVersion);
    }

    public static <T> ApiResponse<T> fail(ErrorCode ec, String configVersion) {
        return new ApiResponse<>(ec.getCode(), ec.getMessage(), null, configVersion);
    }

    public static <T> ApiResponse<T> fail(int code, String message, String configVersion) {
        return new ApiResponse<>(code, message, null, configVersion);
    }

    public int getCode() { return code; }
    public void setCode(int code) { this.code = code; }
    public String getMessage() { return message; }
    public void setMessage(String message) { this.message = message; }
    public T getData() { return data; }
    public void setData(T data) { this.data = data; }
    public long getServerTime() { return serverTime; }
    public void setServerTime(long serverTime) { this.serverTime = serverTime; }
    public String getConfigVersion() { return configVersion; }
    public void setConfigVersion(String configVersion) { this.configVersion = configVersion; }
}
