//! 统一响应封装与错误映射：对齐 Java 版 `ApiResponse` / `BizException` 行为——
//! 业务错误一律 HTTP 200 + 业务码，message 为 `枚举文案: detail`。

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};

pub const PARAM_ERROR: i32 = 1001;
pub const PARAM_AMOUNT_INVALID: i32 = 1002;
pub const NOT_FOUND_DATA: i32 = 1004;
pub const RESOURCE_SHORTAGE: i32 = 2001;
pub const POP_SHORTAGE: i32 = 2002;
pub const SLOT_FULL: i32 = 2003;
pub const STATE_ERROR: i32 = 3001;
pub const IDEMPOTENT_CONFLICT: i32 = 3002;
pub const UNAUTHORIZED: i32 = 4001;
pub const FORBIDDEN: i32 = 4002;
pub const SYSTEM_ERROR: i32 = 5001;

/// Java `OffsetDateTime` 直出的 ISO-8601（UTC、微秒 6 位、Z 结尾）。
pub fn iso_offset(t: chrono::DateTime<chrono::Utc>) -> String {
    t.format("%Y-%m-%dT%H:%M:%S%.6fZ").to_string()
}

#[derive(Debug)]
pub struct ApiError {
    pub code: i32,
    pub message: String,
    pub status: StatusCode,
}

impl ApiError {
    /// 5001 系统错误（Java `GlobalExceptionHandler` 兜底），HTTP 仍为 200。
    pub fn internal(e: impl std::fmt::Display) -> Self {
        Self {
            code: SYSTEM_ERROR,
            message: format!("系统错误: {e}"),
            status: StatusCode::OK,
        }
    }
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), status: StatusCode::OK }
    }
    /// Java 未捕获异常（`GlobalExceptionHandler.unknown`）：HTTP 500 + code 5001「系统错误」。
    pub fn system() -> Self {
        Self { code: SYSTEM_ERROR, message: "系统错误".into(), status: StatusCode::INTERNAL_SERVER_ERROR }
    }
    pub fn param(detail: impl Into<String>) -> Self {
        Self::new(PARAM_ERROR, format!("参数错误: {}", detail.into()))
    }
    pub fn state(detail: impl Into<String>) -> Self {
        // Java `ErrorCode.STATE_CONFLICT(3001, "状态冲突")`。
        Self::new(STATE_ERROR, format!("状态冲突: {}", detail.into()))
    }
    pub fn forbidden() -> Self {
        Self::new(FORBIDDEN, "无权限: 无权操作该城市")
    }
    pub fn from_sql(e: sqlx::Error) -> Self {
        tracing::error!("数据库错误: {e:?}");
        Self::new(SYSTEM_ERROR, "系统错误: 数据库异常")
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        tracing::error!("内部错误: {e:?}");
        Self::new(SYSTEM_ERROR, "系统错误: 内部逻辑异常")
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        Self::from_sql(e)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = json!({
            "code": self.code,
            "message": self.message,
            "data": Value::Null,
            "serverTime": chrono::Utc::now().timestamp_millis(),
            "configVersion": crate::CONFIG_VERSION,
        });
        (self.status, Json(body)).into_response()
    }
}

pub fn ok(data: Value) -> Json<Value> {
    Json(json!({
        "code": 0,
        "message": "ok",
        "data": data,
        "serverTime": chrono::Utc::now().timestamp_millis(),
        "configVersion": crate::CONFIG_VERSION,
    }))
}
