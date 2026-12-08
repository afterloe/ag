package com.ag.api.controller;

import com.ag.common.ApiResponse;
import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import com.ag.config.GameConfigHolder;
import org.springframework.http.HttpStatus;
import org.springframework.web.bind.MethodArgumentNotValidException;
import org.springframework.web.bind.annotation.ExceptionHandler;
import org.springframework.web.bind.annotation.ResponseStatus;
import org.springframework.web.bind.annotation.RestControllerAdvice;

/** 统一异常 → ApiResponse.fail（错误码分段 1xxx~5xxx，25-API设计规范）。 */
@RestControllerAdvice
public class GlobalExceptionHandler {

    @ExceptionHandler(BizException.class)
    @ResponseStatus(HttpStatus.OK) // 业务错误仍走 200 + 业务码（前端按 code 分流）
    public ApiResponse<Void> biz(BizException e) {
        return ApiResponse.fail(e.getErrorCode().getCode(), e.getMessage(), GameConfigHolder.version());
    }

    @ExceptionHandler(MethodArgumentNotValidException.class)
    @ResponseStatus(HttpStatus.OK)
    public ApiResponse<Void> invalid(MethodArgumentNotValidException e) {
        return ApiResponse.fail(ErrorCode.PARAM_INVALID, GameConfigHolder.version());
    }

    /** Spring 6 静态资源回退：路径没匹配到任何 Controller 时抛 NoResourceFoundException，
     *  不能当成系统错误 500（多数是后端版本旧、接口未部署）。给明确 404 便于定位。 */
    @ExceptionHandler(org.springframework.web.servlet.resource.NoResourceFoundException.class)
    @ResponseStatus(HttpStatus.NOT_FOUND)
    public ApiResponse<Void> noResource(org.springframework.web.servlet.resource.NoResourceFoundException e) {
        org.slf4j.LoggerFactory.getLogger(GlobalExceptionHandler.class)
                .warn("接口不存在: {}", e.getResourcePath());
        return ApiResponse.fail(1004, "接口不存在：" + e.getResourcePath()
                + "（请确认后端已部署最新版本）", GameConfigHolder.version());
    }

    @ExceptionHandler(Exception.class)
    @ResponseStatus(HttpStatus.INTERNAL_SERVER_ERROR)
    public ApiResponse<Void> unknown(Exception e) {
        org.slf4j.LoggerFactory.getLogger(GlobalExceptionHandler.class)
                .error("未处理系统异常", e);
        return ApiResponse.fail(ErrorCode.SYSTEM_ERROR, GameConfigHolder.version());
    }
}
