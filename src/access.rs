//! F2: cho một ứng dụng khác (vd. trình dựng đang chạy ở `localhost:5173`)
//! điều khiển engine qua HTTP — CORS + token API. Mặc định cả hai TẮT: không
//! đặt biến môi trường nào thì server hành động đúng như trước.
//!
//! - `RVM_CORS_ORIGINS`: danh sách origin cách nhau bởi dấu phẩy (vd.
//!   `http://localhost:5173`). Chỉ đúng origin trong danh sách mới nhận
//!   `Access-Control-Allow-Origin` (không bao giờ `*`); preflight (OPTIONS)
//!   cho `Authorization` + `Content-Type`; phơi bày `Content-Disposition`
//!   để bên gọi tải file với đúng tên.
//! - `RVM_API_TOKEN`: khi đặt, mọi `/api/*` (trừ `/api/health`) yêu cầu
//!   `Authorization: Bearer <token>`; thiếu/sai → 401 JSON. Token so sánh
//!   hằng thời gian ([`token_matches`]) và không bao giờ được ghi ra log.
//!
//! Lỗi do framework sinh ra (không phải `AppError`: body quá lớn, method không
//! đúng…) ở dưới `/api/` cũng được đổi về cùng một dạng JSON
//! `{ "error": { "code", "message" } }`.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use subtle::ConstantTimeEq;

use crate::error::{AppError, json_error_response};

pub const ENV_CORS_ORIGINS: &str = "RVM_CORS_ORIGINS";
pub const ENV_API_TOKEN: &str = "RVM_API_TOKEN";

/// Method cho phép qua preflight.
const PREFLIGHT_METHODS: &str = "GET, POST, PUT, DELETE, OPTIONS";
/// Header mà preflight chấp nhận (ngoài `authorization` + `content-type` luôn có).
const PREFLIGHT_HEADERS: [&str; 5] = ["range", "accept", "last-event-id", "x-requested-with", "cache-control"];
/// Preflight được cache bớt 10 phút để trình duyệt đỡ hỏi lại.
const PREFLIGHT_MAX_AGE: &str = "600";
/// Giới hạn đọc body lỗi dạng chữ của framework khi đổi sang JSON.
const MAX_PLAIN_ERROR_BODY: usize = 64 * 1024;

#[derive(Clone)]
pub struct AccessConfig {
    origins: Vec<String>,
    api_token: Option<String>,
}

impl std::fmt::Debug for AccessConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Không bao giờ in token (kể cả khi ai đó `{:?}` cả cấu hình vào log).
        f.debug_struct("AccessConfig")
            .field("origins", &self.origins)
            .field("api_token", &self.api_token.as_ref().map(|_| "<đã đặt — ẩn>"))
            .finish()
    }
}

impl AccessConfig {
    /// Đọc cấu hình từ biến môi trường. Giá trị rỗng / toàn khoảng trắng = tắt.
    pub fn from_env() -> Self {
        Self::new(
            &std::env::var(ENV_CORS_ORIGINS).unwrap_or_default(),
            &std::env::var(ENV_API_TOKEN).unwrap_or_default(),
        )
    }

    pub fn new(raw_origins: &str, raw_token: &str) -> Self {
        let token = raw_token.trim();
        Self {
            origins: parse_origins(raw_origins),
            api_token: (!token.is_empty()).then(|| token.to_string()),
        }
    }

    /// Đã bật CORS chưa (có ít nhất một origin hợp lệ).
    pub fn cors_enabled(&self) -> bool {
        !self.origins.is_empty()
    }

    /// Đã bật token chưa.
    pub fn token_required(&self) -> bool {
        self.api_token.is_some()
    }

    pub fn origins(&self) -> &[String] {
        &self.origins
    }

    /// Origin vừa gửi khớp ĐÚNG một origin trong danh sách (không phân biệt
    /// hoa/thường vì scheme + host không phân biệt) → trả lại để ghi vào
    /// `Access-Control-Allow-Origin`. Origin khác → None (không có header).
    pub fn allowed_origin<'a>(&'a self, sent: Option<&str>) -> Option<&'a str> {
        let sent = sent?;
        self.origins.iter().map(String::as_str).find(|o| o.eq_ignore_ascii_case(sent))
    }

    /// Route nào phải mang token: mọi `/api/*` trừ `/api/health`.
    pub fn token_required_for(path: &str) -> bool {
        path == "/api" || (path.starts_with("/api/") && path != "/api/health")
    }

    /// Token trong request có hợp lệ không (không bật token → luôn hợp lệ).
    pub fn authorize(&self, headers: &HeaderMap) -> Result<(), AppError> {
        let Some(expected) = self.api_token.as_deref() else {
            return Ok(());
        };
        match bearer_token(headers) {
            Some(provided) if token_matches(expected.as_bytes(), provided) => Ok(()),
            Some(_) => Err(AppError::unauthorized("Token API không đúng.")),
            None => Err(AppError::unauthorized(
                "Cần token API: đặt header Authorization: Bearer <token> (token lấy từ RVM_API_TOKEN).",
            )),
        }
    }
}

/// Tách danh sách origin: trimming, bỏ ô rỗng, bỏ mục không hợp lệ (kèm cảnh
/// báo), bỏ trùng. `*` luôn bị bỏ — chỉ cho phép origin nêu đích danh.
pub fn parse_origins(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in raw.split(',') {
        let o = item.trim();
        if o.is_empty() || o == "*" {
            if o == "*" {
                tracing::warn!("{ENV_CORS_ORIGINS}: bỏ qua `*` — chỉ cho phép origin nêu đích danh.");
            }
            continue;
        }
        if let Err(why) = check_origin(o) {
            tracing::warn!("{ENV_CORS_ORIGINS}: bỏ qua `{o}` — {why}");
            continue;
        }
        if !out.iter().any(|x| x.eq_ignore_ascii_case(o)) {
            out.push(o.to_string());
        }
    }
    out
}

/// Origin hợp lệ: `scheme://host[:port]`, không path/query/fragment, không
/// thông tin đăng nhập. Thiếu scheme (`localhost:5173`) là lỗi hay gặp nhất.
fn check_origin(o: &str) -> Result<(), &'static str> {
    let (scheme, rest) = o.split_once("://").ok_or("thiếu scheme, viết đầy đủ kiểu http://localhost:5173")?;
    if scheme.is_empty() || !scheme.chars().all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.') {
        return Err("scheme không hợp lệ");
    }
    if rest.is_empty() {
        return Err("thiếu host");
    }
    if rest.contains('/') || rest.contains('?') || rest.contains('#') {
        return Err("origin không được có path, query hoặc fragment");
    }
    if rest.contains('@') {
        return Err("origin không được chứa thông tin đăng nhập");
    }
    if rest.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("có ký tự trắng hoặc ký tự điều khiển");
    }
    Ok(())
}

/// So sánh hằng thời gian: thời gian không phụ thuộc vào số byte đầu tiên
/// khớp nhau (độ dài của hai chuỗi vẫn lộ — điều này không tránh được).
pub fn token_matches(expected: &[u8], provided: &[u8]) -> bool {
    bool::from(expected.ct_eq(provided))
}

/// Lấy token từ `Authorization: Bearer <token>` (tên scheme không phân biệt
/// hoa/thường), theo byte để token chứa ký tự ngoài ASCII vẫn dùng được.
/// Thiếu header / sai scheme / token rỗng → None.
pub fn bearer_token(headers: &HeaderMap) -> Option<&[u8]> {
    let value = headers.get(header::AUTHORIZATION)?.as_bytes();
    let text = std::str::from_utf8(value).ok()?;
    let (scheme, token) = text.trim().split_once(char::is_whitespace)?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = token.trim();
    (!token.is_empty()).then_some(token.as_bytes())
}

pub fn is_api_path(path: &str) -> bool {
    path == "/api" || path.starts_with("/api/")
}

/// Gắn header CORS lên response cho một origin được phép.
pub fn apply_cors(resp: &mut Response, origin: &str) {
    let h = resp.headers_mut();
    if let Ok(v) = HeaderValue::from_str(origin) {
        h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, v);
    }
    h.insert(
        header::ACCESS_CONTROL_EXPOSE_HEADERS,
        HeaderValue::from_static("Content-Disposition"),
    );
    h.append(header::VARY, HeaderValue::from_static("Origin"));
}

/// Response preflight: 204, kèm header cho phép iff `allowed` là origin được
/// phép (None → 204 trần, trình duyệt tự chặn request thật). Header cho phép
/// chỉ echo lại những tên trong danh sách đã biết, không nhận tuỳ ý.
pub fn preflight_response(allowed: Option<&str>, req_headers: &HeaderMap) -> Response {
    let mut resp = StatusCode::NO_CONTENT.into_response();
    if let Some(origin) = allowed {
        let h = resp.headers_mut();
        if let Ok(v) = HeaderValue::from_str(origin) {
            h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, v);
        }
        h.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static(PREFLIGHT_METHODS),
        );
        h.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_str(&allowed_request_headers(req_headers)).unwrap_or_else(|_| {
                HeaderValue::from_static("authorization, content-type")
            }),
        );
        h.insert(header::ACCESS_CONTROL_MAX_AGE, HeaderValue::from_static(PREFLIGHT_MAX_AGE));
    }
    resp.headers_mut().append(header::VARY, HeaderValue::from_static("Origin"));
    resp
}

/// `Access-Control-Allow-Headers` = `authorization, content-type` + những
/// header trong request mà server biết cách xử lý.
fn allowed_request_headers(req_headers: &HeaderMap) -> String {
    let mut names: Vec<String> = vec!["authorization".into(), "content-type".into()];
    if let Some(req) = req_headers.get(header::ACCESS_CONTROL_REQUEST_HEADERS).and_then(|v| v.to_str().ok()) {
        for name in req.split(',').map(str::trim).map(str::to_ascii_lowercase) {
            if PREFLIGHT_HEADERS.contains(&name.as_str()) && !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names.join(", ")
}

/// Lỗi dưới `/api/` mà framework trả dạng chữ (405, 413, JSON sai…) → đổi
/// sang `{error:{code,message}}` để ứng dụng gọi API chỉ đọc một cấu trúc.
pub async fn normalize_api_error(resp: &mut Response) {
    let status = resp.status();
    if !(status.is_client_error() || status.is_server_error()) {
        return;
    }
    let is_json = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|c| c.starts_with("application/json"));
    if is_json {
        return;
    }
    let (parts, body) = std::mem::replace(resp, StatusCode::OK.into_response()).into_parts();
    let text = match axum::body::to_bytes(body, MAX_PLAIN_ERROR_BODY).await {
        Ok(bytes) => String::from_utf8_lossy(&bytes).trim().to_string(),
        Err(_) => String::new(),
    };
    let message = if text.is_empty() {
        status.canonical_reason().unwrap_or("Lỗi HTTP").to_string()
    } else {
        text
    };
    let mut new = json_error_response(status, AppError::code_for_status(status), message);
    for name in [&header::ALLOW, &header::RETRY_AFTER] {
        if let Some(v) = parts.headers.get(name) {
            new.headers_mut().insert(name.clone(), v.clone());
        }
    }
    *resp = new;
}

/// Middleware duy nhất của F2: preflight → kiểm token → thêm CORS → chuẩn hoá
/// lỗi API. Mọi nhánh đều đi qua [`apply_cors`] khi origin được phép.
pub async fn guard(State(cfg): State<AccessConfig>, req: Request, next: Next) -> Response {
    let path = req.uri().path();
    // `req` bị `next.run` tiêu thụ nên tính trước những gì cần sau response.
    let api_path = is_api_path(path);
    let origin = req
        .headers()
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let allowed = cfg.allowed_origin(origin.as_deref()).map(str::to_string);

    if req.method() == Method::OPTIONS && origin.is_some() && cfg.cors_enabled() {
        return preflight_response(allowed.as_deref(), req.headers());
    }

    if AccessConfig::token_required_for(path) {
        if let Err(e) = cfg.authorize(req.headers()) {
            let mut resp = e.into_response();
            resp.headers_mut()
                .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
            if let Some(o) = &allowed {
                apply_cors(&mut resp, o);
            }
            return resp;
        }
    }

    let mut resp = next.run(req).await;
    if api_path {
        normalize_api_error(&mut resp).await;
    }
    if let Some(o) = &allowed {
        apply_cors(&mut resp, o);
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(
                axum::http::HeaderName::from_lowercase(k.as_bytes()).unwrap(),
                HeaderValue::from_str(v).unwrap(),
            );
        }
        h
    }

    #[test]
    fn cors_mac_dinh_tac() {
        let cfg = AccessConfig::new("", "");
        assert!(!cfg.cors_enabled());
        assert!(!cfg.token_required());
        assert!(cfg.allowed_origin(Some("http://localhost:5173")).is_none());
        assert!(cfg.authorize(&HeaderMap::new()).is_ok(), "không đặt token thì không chặn");
    }

    #[test]
    fn origin_danh_sach_duoc_phep() {
        let cfg = AccessConfig::new(" http://localhost:5173 , http://127.0.0.1:3000,, http://LOCALHOST:5173 ", "");
        assert_eq!(cfg.origins(), ["http://localhost:5173", "http://127.0.0.1:3000"], "trim, bỏ rỗng, bỏ trùng");
        assert_eq!(cfg.allowed_origin(Some("http://localhost:5173")), Some("http://localhost:5173"));
        assert_eq!(cfg.allowed_origin(Some("http://LOCALHOST:5173")), Some("http://localhost:5173"));
        assert_eq!(cfg.allowed_origin(Some("http://127.0.0.1:3000")), Some("http://127.0.0.1:3000"));
        // Origin khác (khác cổng, khác host, có path, là null) đều không được.
        assert!(cfg.allowed_origin(Some("http://localhost:5174")).is_none());
        assert!(cfg.allowed_origin(Some("http://evil.example")).is_none());
        assert!(cfg.allowed_origin(Some("http://localhost:5173/")).is_none());
        assert!(cfg.allowed_origin(Some("null")).is_none());
        assert!(cfg.allowed_origin(None).is_none(), "request cùng nguồn không gửi Origin");
    }

    #[test]
    fn origin_sai_dang_va_sao_deu_bi_bo() {
        let cfg = AccessConfig::new("*, localhost:5173, http://a b, https://user:pw@host, http://x/y, http://", "");
        assert!(cfg.origins().is_empty(), "_origins = {:?}", cfg.origins());
        assert!(!cfg.cors_enabled());
    }

    #[test]
    fn token_chi_nhan_dung() {
        let cfg = AccessConfig::new("", "  bí-mật  ");
        assert!(cfg.token_required());
        assert!(cfg.authorize(&headers(&[("authorization", "Bearer bí-mật")])).is_ok());
        assert!(cfg.authorize(&headers(&[("authorization", "bearer bí-mật")])).is_ok(), "scheme không phân biệt hoa/thường");
        assert!(cfg.authorize(&headers(&[("authorization", "Bearer bí-mật")])).is_ok());
        assert!(cfg.authorize(&headers(&[("authorization", "Bearer sai")])).is_err());
        assert!(cfg.authorize(&headers(&[("authorization", "Basic bí-mật")])).is_err());
        assert!(cfg.authorize(&headers(&[("authorization", "Bearer")])).is_err());
        assert!(cfg.authorize(&headers(&[("authorization", "Bearer  ")])).is_err());
        assert!(cfg.authorize(&HeaderMap::new()).is_err());
        let err = cfg.authorize(&HeaderMap::new()).unwrap_err();
        assert_eq!(err.into_response().status(), StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn token_mac_dinh_khong_can() {
        let cfg = AccessConfig::new("", "");
        assert!(cfg.authorize(&headers(&[("authorization", "Bearer gì-đó")])).is_ok());
        let cfg = AccessConfig::new("", "   ");
        assert!(!cfg.token_required());
        let cfg = AccessConfig::new("http://localhost:5173", "");
        assert!(cfg.cors_enabled());
    }

    #[test]
    fn bao_nhieu_route_can_token() {
        assert!(AccessConfig::token_required_for("/api/jobs"));
        assert!(AccessConfig::token_required_for("/api"));
        assert!(AccessConfig::token_required_for("/api/queue"));
        assert!(!AccessConfig::token_required_for("/api/health"));
        assert!(!AccessConfig::token_required_for("/"));
        assert!(!AccessConfig::token_required_for("/index.html"));
        assert!(!AccessConfig::token_required_for("/apix"));
    }

    #[test]
    fn bearer_token_doc_dung_dang() {
        assert_eq!(bearer_token(&headers(&[("authorization", "Bearer abc")])), Some(&b"abc"[..]));
        assert_eq!(bearer_token(&headers(&[("authorization", "BEARER abc")])), Some(&b"abc"[..]));
        assert_eq!(bearer_token(&headers(&[("authorization", "Bearer   abc  ")])), Some(&b"abc"[..]));
        assert_eq!(bearer_token(&headers(&[("authorization", "Bearer  ")])), None);
        assert_eq!(bearer_token(&headers(&[("authorization", "abc")])), None);
        assert_eq!(bearer_token(&headers(&[("authorization", "Token abc")])), None);
    }

    #[test]
    fn so_sanh_token_hang_thoi_gian() {
        assert!(token_matches(b"abc", b"abc"));
        assert!(!token_matches(b"abc", b"abd"));
        assert!(!token_matches(b"abc", b"ab"));
        assert!(!token_matches(b"abc", b"abcd"));
        assert!(!token_matches(b"", b"x"));
        // Phải dùng toán tử so sánh hằng thời gian của crate `subtle`, không
        // phải `==`/`!=` trên chuỗi — kiểm tra trên thân hàm, không phải cả
        // file (chính dòng kiểm tra này cũng chứa chuỗi cần tìm).
        let src = include_str!("access.rs");
        let body = src.split("pub fn token_matches").nth(1).unwrap().split('}').next().unwrap();
        assert!(body.contains("ct_eq("), "thiếu so sánh hằng thời gian: {body}");
        assert!(!body.contains("==") && !body.contains("!="), "so sánh thường sẽ rò thời gian: {body}");
    }

    #[test]
    fn preflight_tra_204_voi_dung_origin() {
        let h = headers(&[
            ("origin", "http://localhost:5173"),
            ("access-control-request-method", "POST"),
            ("access-control-request-headers", "authorization, content-type, x-unknown"),
        ]);
        let resp = preflight_response(Some("http://localhost:5173"), &h);
        assert_eq!(resp.status(), StatusCode::NO_CONTENT);
        let rh = resp.headers();
        assert_eq!(rh.get("access-control-allow-origin").unwrap(), "http://localhost:5173");
        assert_eq!(
            rh.get("access-control-allow-headers").unwrap(),
            "authorization, content-type"
        , "header lạ không được echo lại"
        );
        assert_eq!(rh.get("access-control-allow-methods").unwrap(), "GET, POST, PUT, DELETE, OPTIONS");
        assert_eq!(rh.get("access-control-max-age").unwrap(), "600");
        assert_eq!(rh.get("vary").unwrap(), "Origin");
    }

    #[test]
    fn preflight_origin_khong_phep_khong_co_header_cho_phep() {
        let h = headers(&[("origin", "http://evil.example"), ("access-control-request-method", "POST")]);
        let resp = preflight_response(None, &h);
        assert_eq!(resp.status(), StatusCode::NO_CONTENT);
        assert!(resp.headers().get("access-control-allow-origin").is_none());
        assert!(resp.headers().get("access-control-allow-headers").is_none());
    }

    #[test]
    fn preflight_echo_header_da_biet() {
        let h = headers(&[("access-control-request-headers", "range, X-Requested-With")]);
        let resp = preflight_response(Some("http://localhost:5173"), &h);
        assert_eq!(
            resp.headers().get("access-control-allow-headers").unwrap(),
            "authorization, content-type, range, x-requested-with"
        );
    }

    #[test]
    fn cors_expose_content_disposition() {
        let mut resp = StatusCode::OK.into_response();
        apply_cors(&mut resp, "http://localhost:5173");
        let h = resp.headers();
        assert_eq!(h.get("access-control-allow-origin").unwrap(), "http://localhost:5173");
        assert_eq!(h.get("access-control-expose-headers").unwrap(), "Content-Disposition");
        assert_eq!(h.get("vary").unwrap(), "Origin");
    }

    #[tokio::test]
    async fn loi_framework_duoi_api_doi_sang_json() {
        let mut resp = (StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed").into_response();
        resp.headers_mut().insert(header::ALLOW, HeaderValue::from_static("GET"));
        normalize_api_error(&mut resp).await;
        assert_eq!(resp.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(resp.headers().get(header::ALLOW).unwrap(), "GET");
        assert!(resp.headers().get(header::CONTENT_TYPE).unwrap().to_str().unwrap().starts_with("application/json"));
        let v: serde_json::Value =
            serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), 1 << 16).await.unwrap()).unwrap();
        assert_eq!(v["error"]["code"], "method_not_allowed");
        assert_eq!(v["error"]["message"], "Method Not Allowed");
    }

    #[tokio::test]
    async fn loi_json_san_co_khong_bi_sua_lan_hai() {
        let mut resp = AppError::not_found("Không tìm thấy job.").into_response();
        normalize_api_error(&mut resp).await;
        let v: serde_json::Value =
            serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), 1 << 16).await.unwrap()).unwrap();
        assert_eq!(v["error"]["code"], "not_found");
        assert_eq!(v["error"]["message"], "Không tìm thấy job.");
    }

    #[tokio::test]
    async fn response_thanh_cong_khong_bi_doi() {
        let mut resp = axum::Json(serde_json::json!({ "ok": true })).into_response();
        normalize_api_error(&mut resp).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let v: serde_json::Value =
            serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), 1 << 16).await.unwrap()).unwrap();
        assert_eq!(v["ok"], true);
    }
}
