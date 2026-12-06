//! Lỗi thống nhất của ứng dụng: tự chuyển thành JSON response
//! `{ "error": { "code": "<mã ổn định>", "message": "<chữ hiển thị>" } }`.
//!
//! F2: `code` để ứng dụng gọi API phân nhánh mà không phải đoán từ chữ
//! (`bad_request`, `unauthorized`, `not_found`, `conflict`, `disk_full`,
//! `payload_too_large`, `method_not_allowed`, `internal`…); `message` là chữ
//! dành cho người dùng. Job render chạy nền thất bại thì mã nằm ở `error_code`
//! của trạng thái job: [`CODE_FFMPEG_FAILED`] hoặc [`CODE_INVALID_INPUT`].

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

/// Job thất bại vì ffmpeg / encoder / đĩa (không do file đầu vào).
pub const CODE_FFMPEG_FAILED: &str = "ffmpeg_failed";
/// Job thất bại vì file đầu vào hỏng, sai loại hoặc preset không giải được.
pub const CODE_INVALID_INPUT: &str = "invalid_input";

#[derive(Debug)]
pub struct AppError {
    status: StatusCode,
    code: &'static str,
    message: String,
}

impl AppError {
    fn new(status: StatusCode, code: &'static str, msg: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: msg.into(),
        }
    }

    pub fn bad_request(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "bad_request", msg)
    }

    /// 401: thiếu hoặc sai token API.
    pub fn unauthorized(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "unauthorized", msg)
    }

    pub fn not_found(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", msg)
    }

    /// 409: request xung đột với trạng thái đang có (vd. kho dự án đã đủ
    /// số lượng tối đa) — sửa input rồi gửi lại cũng không được.
    pub fn conflict(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, "conflict", msg)
    }

    /// 507: không còn đủ chỗ lưu (đĩa đầy hoặc vượt hạn mức dung lượng).
    pub fn disk_full(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::INSUFFICIENT_STORAGE, "disk_full", msg)
    }

    /// 413: body (hoặc một phần body) vượt trần cho phép.
    pub fn payload_too_large(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large", msg)
    }

    pub fn internal(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", msg)
    }

    /// Mã lỗi mặc định của một HTTP status — dùng cho lỗi do framework sinh
    /// ra (body quá lớn, JSON sai, method không đúng…) mà server không tự dựng
    /// `AppError`.
    pub fn code_for_status(status: StatusCode) -> &'static str {
        match status.as_u16() {
            400 => "bad_request",
            401 => "unauthorized",
            403 => "forbidden",
            404 => "not_found",
            405 => "method_not_allowed",
            406 => "not_acceptable",
            409 => "conflict",
            413 => "payload_too_large",
            415 => "unsupported_media_type",
            422 => "unprocessable_entity",
            429 => "too_many_requests",
            500 => "internal",
            501 => "not_implemented",
            502 => "bad_gateway",
            503 => "service_unavailable",
            504 => "gateway_timeout",
            507 => "disk_full",
            _ => "http_error",
        }
    }
}

/// Dựng JSON lỗi theo đúng một dạng cho mọi nơi phát sinh (AppError, middleware
/// token/CORS, fallback 404) — ứng dụng gọi API chỉ cần đọc một cấu trúc.
pub fn json_error_response(status: StatusCode, code: &str, message: impl AsRef<str>) -> Response {
    let body = axum::Json(json!({
        "error": { "code": code, "message": message.as_ref() },
    }));
    (status, body).into_response()
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for AppError {}

impl From<anyhow::Error> for AppError {
    fn from(err: anyhow::Error) -> Self {
        tracing::error!("Lỗi nội bộ: {err:#}");
        Self::internal(format!("Lỗi máy chủ: {err}"))
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        json_error_response(self.status, self.code, self.message)
    }
}

pub type AppResult<T> = Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;

    async fn body_json(resp: Response) -> serde_json::Value {
        let bytes = to_bytes(resp.into_body(), 1 << 20).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn loi_la_json_co_code_va_message() {
        let resp = AppError::disk_full("Hết chỗ").into_response();
        assert_eq!(resp.status(), StatusCode::INSUFFICIENT_STORAGE);
        assert!(resp.headers().get("content-type").unwrap().to_str().unwrap().starts_with("application/json"));
        let v = body_json(resp).await;
        assert_eq!(v["error"]["code"], "disk_full");
        assert_eq!(v["error"]["message"], "Hết chỗ");
        assert!(v.get("message").is_none(), "message nằm trong error, không ở gốc");
    }

    #[test]
    fn moi_constructor_dung_status_va_code() {
        let cases = [
            (AppError::bad_request("a"), StatusCode::BAD_REQUEST, "bad_request"),
            (AppError::unauthorized("a"), StatusCode::UNAUTHORIZED, "unauthorized"),
            (AppError::not_found("a"), StatusCode::NOT_FOUND, "not_found"),
            (AppError::conflict("a"), StatusCode::CONFLICT, "conflict"),
            (AppError::disk_full("a"), StatusCode::INSUFFICIENT_STORAGE, "disk_full"),
            (AppError::internal("a"), StatusCode::INTERNAL_SERVER_ERROR, "internal"),
            (AppError::payload_too_large("a"), StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large"),
        ];
        for (e, status, code) in cases {
            let resp = e.into_response();
            assert_eq!(resp.status(), status, "{code}");
            assert_eq!(AppError::code_for_status(status), code, "code_for_status phải khớp constructor");
        }
    }

    #[test]
    fn code_cho_loi_do_framework_sinh_ra() {
        assert_eq!(AppError::code_for_status(StatusCode::PAYLOAD_TOO_LARGE), "payload_too_large");
        assert_eq!(AppError::code_for_status(StatusCode::METHOD_NOT_ALLOWED), "method_not_allowed");
        assert_eq!(AppError::code_for_status(StatusCode::UNSUPPORTED_MEDIA_TYPE), "unsupported_media_type");
        assert_eq!(AppError::code_for_status(StatusCode::IM_A_TEAPOT), "http_error");
    }

    #[test]
    fn display_chi_in_message() {
        assert_eq!(AppError::not_found("Không tìm thấy job.").to_string(), "Không tìm thấy job.");
    }
}
