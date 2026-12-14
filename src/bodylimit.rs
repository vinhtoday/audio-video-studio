//! Trần cho những phần body được đọc trọn vào RAM (F2 — siết chắc chắn).
//!
//! File upload luôn stream xuống đĩa, nhưng ba chỗ được giữ trong bộ nhớ:
//! body JSON (`Json`), mỗi trường text của multipart (`options`, `name`…), và
//! phần đầu body multipart trước delimiter `--<boundary>` đầu tiên (bộ phân
//! tích phải giữ lại để tìm delimiter). Mỗi chỗ có trần riêng; vượt trần →
//! `413 payload_too_large` thay vì server bị cạn RAM.

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};

use axum::body::{Body, Bytes};
use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use futures_util::Stream;

use crate::error::{AppError, AppResult};

/// Trần body JSON: body dạng JSON của engine chỉ vài KB.
pub(crate) const MAX_JSON_BODY_BYTES: usize = 1024 * 1024;
/// Trần mỗi trường text của multipart.
pub(crate) const MAX_TEXT_FIELD_BYTES: usize = 1024 * 1024;
/// Trần phần đầu multipart trước delimiter đầu tiên.
pub(crate) const MAX_MULTIPART_PREAMBLE_BYTES: usize = 64 * 1024;

/// Đọc một trường text của multipart có trần; vượt trần → 413.
pub(crate) async fn read_text_field(
    field: &mut axum::extract::multipart::Field<'_>,
    name: &str,
) -> AppResult<String> {
    let mut buf = Vec::new();
    while let Some(chunk) = field
        .chunk()
        .await
        .map_err(|e| AppError::bad_request(format!("Không đọc được trường \"{name}\": {e}")))?
    {
        if buf.len() + chunk.len() > MAX_TEXT_FIELD_BYTES {
            return Err(AppError::payload_too_large(format!(
                "Trường \"{name}\" quá lớn: tối đa {} KiB.",
                MAX_TEXT_FIELD_BYTES / 1024
            )));
        }
        buf.extend_from_slice(&chunk);
    }
    String::from_utf8(buf)
        .map_err(|_| AppError::bad_request(format!("Trường \"{name}\" không phải UTF-8 hợp lệ.")))
}

/// Lỗi bộ phân tích multipart → lỗi API: body vượt trần tổng → 413, còn lại 400.
pub(crate) fn multipart_error(e: axum::extract::multipart::MultipartError) -> AppError {
    if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
        AppError::payload_too_large(format!(
            "Upload vượt giới hạn tổng {} GiB.",
            crate::routes::max_upload_bytes() / (1024 * 1024 * 1024)
        ))
    } else {
        AppError::bad_request(format!("Multipart không hợp lệ: {e}"))
    }
}

/// `--<boundary>` của header `Content-Type: multipart/form-data`.
fn first_boundary(headers: &HeaderMap) -> Option<Vec<u8>> {
    let ct = headers.get(header::CONTENT_TYPE)?.to_str().ok()?;
    let (mime, params) = ct.split_once(';')?;
    if !mime.trim().eq_ignore_ascii_case("multipart/form-data") {
        return None;
    }
    for param in params.split(';') {
        let Some((key, value)) = param.trim().split_once('=') else {
            continue;
        };
        if key.trim().eq_ignore_ascii_case("boundary") {
            let value = value.trim().trim_matches('"');
            return (!value.is_empty()).then(|| format!("--{value}").into_bytes());
        }
    }
    None
}

/// Stream bọc body multipart: đếm số byte đã qua mà chưa thấy delimiter đầu
/// tiên; vượt trần thì dừng đọc và bật cờ (body còn lại không chảy vào RAM).
struct PreambleLimited<S> {
    inner: S,
    needle: Vec<u8>,
    scanned: usize,
    found: bool,
    /// Cuối chunk trước, để nhận ra delimiter vắt qua ranh giới hai chunk.
    tail: Vec<u8>,
    too_large: Arc<AtomicBool>,
}

impl<S, E> Stream for PreambleLimited<S>
where
    S: Stream<Item = Result<Bytes, E>> + Unpin,
{
    type Item = Result<Bytes, E>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = &mut *self;
        match Pin::new(&mut this.inner).poll_next(cx) {
            Poll::Ready(Some(Ok(chunk))) => {
                if !this.found {
                    let mut hay = std::mem::take(&mut this.tail);
                    hay.extend_from_slice(&chunk);
                    if hay.windows(this.needle.len()).any(|w| w == this.needle) {
                        this.found = true;
                    } else {
                        this.scanned += chunk.len();
                        if this.scanned > MAX_MULTIPART_PREAMBLE_BYTES {
                            this.too_large.store(true, Ordering::SeqCst);
                            return Poll::Ready(None);
                        }
                        let keep = this.needle.len().saturating_sub(1);
                        let start = hay.len().saturating_sub(keep);
                        this.tail = hay[start..].to_vec();
                    }
                }
                Poll::Ready(Some(Ok(chunk)))
            }
            other => other,
        }
    }
}

/// Middleware: bọc body multipart bằng [`PreambleLimited`]; phần đầu quá dài
/// thì thay response lỗi chung của bộ phân tích bằng 413 nói rõ nguyên nhân.
pub(crate) async fn preamble_limit(req: Request, next: Next) -> Response {
    let Some(needle) = first_boundary(req.headers()) else {
        return next.run(req).await;
    };
    let too_large = Arc::new(AtomicBool::new(false));
    let (parts, body) = req.into_parts();
    let stream = PreambleLimited {
        inner: body.into_data_stream(),
        needle,
        scanned: 0,
        found: false,
        tail: Vec::new(),
        too_large: Arc::clone(&too_large),
    };
    let mut resp = next.run(Request::from_parts(parts, Body::from_stream(stream))).await;
    if too_large.load(Ordering::SeqCst) {
        resp = AppError::payload_too_large(format!(
            "Phần đầu multipart quá dài (trên {} KiB) mà chưa có delimiter boundary.",
            MAX_MULTIPART_PREAMBLE_BYTES / 1024
        ))
        .into_response();
    }
    resp
}

/// Middleware: từ chối SỚM — trước khi đọc một byte nào của body — khi
/// `Content-Length` vượt trần upload (`RVM_MAX_UPLOAD_GB`) hoặc vượt dung
/// lượng đĩa trống. Không có guard này, request lớn vẫn được stream hết
/// xuống đĩa (khi trần được nâng lên 512 GB) rồi mới nhận 413/507 → đầy
/// đĩa là hỏng cả job khác đang chạy.
pub(crate) async fn upload_guard(req: Request, next: Next) -> Response {
    if req.method() == axum::http::Method::POST {
        let len = req
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<usize>().ok());
        if let Some(len) = len {
            let max = crate::routes::max_upload_bytes();
            if len > max {
                return AppError::payload_too_large(format!(
                    "Upload vượt giới hạn tổng {} GB.",
                    max / (1024 * 1024 * 1024)
                ))
                .into_response();
            }
            if let Ok(free) = crate::storage::disk_free_bytes(std::path::Path::new(".")) {
                // Chừa 512 MB đệm cho file trung gian của hệ thống.
                if len as u64 + 512 * 1024 * 1024 > free {
                    return AppError::disk_full(format!(
                        "Ổ đĩa chỉ còn khoảng {:.1} GB trống — không đủ cho lần upload {:.1} GB này.",
                        free as f64 / 1e9,
                        len as f64 / 1e9
                    ))
                    .into_response();
                }
            }
        }
    }
    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::{DefaultBodyLimit, FromRequest, Multipart};
    use axum::http::HeaderMap;
    use futures_util::StreamExt;

    fn multipart_request(fields: &[(&str, usize)], limit: usize, wrap: bool) -> Request {
        let mut body = Vec::new();
        for (name, size) in fields {
            body.extend_from_slice(format!("--rvmtest\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes());
            body.extend(std::iter::repeat(b'x').take(*size));
            body.extend_from_slice(b"\r\n");
        }
        body.extend_from_slice(b"--rvmtest--\r\n");
        let mut req = Request::builder()
            .method("POST")
            .uri("/")
            .header(header::CONTENT_TYPE, "multipart/form-data; boundary=rvmtest")
            .header(header::CONTENT_LENGTH, body.len())
            .body(Body::from(body))
            .unwrap();
        DefaultBodyLimit::max(limit).apply(&mut req);
        if wrap {
            let too_large = Arc::new(AtomicBool::new(false));
            let (parts, body) = req.into_parts();
            req = Request::from_parts(
                parts,
                Body::from_stream(PreambleLimited {
                    inner: body.into_data_stream(),
                    needle: b"--rvmtest".to_vec(),
                    scanned: 0,
                    found: false,
                    tail: Vec::new(),
                    too_large,
                }),
            );
        }
        req
    }

    async fn drain(mut mp: Multipart) -> AppResult<usize> {
        let mut total = 0;
        while let Some(mut field) = mp.next_field().await.map_err(multipart_error)? {
            while let Some(chunk) = field.chunk().await.map_err(multipart_error)? {
                total += chunk.len();
            }
        }
        Ok(total)
    }

    /// Trường text nhỏ đọc bình thường; vượt 1 MiB → 413 nói rõ trần.
    #[tokio::test]
    async fn truong_text_co_tran() {
        for (size, ok) in [(1024, true), (MAX_TEXT_FIELD_BYTES + 1, false)] {
            let req = multipart_request(&[("options", size)], crate::routes::max_upload_bytes(), false);
            let mut mp = Multipart::from_request(req, &()).await.unwrap();
            let mut field = mp.next_field().await.unwrap().unwrap();
            let res = read_text_field(&mut field, "options").await;
            assert_eq!(res.is_ok(), ok, "{size} byte");
            if !ok {
                let err = res.unwrap_err();
                assert_eq!(err.into_response().status(), StatusCode::PAYLOAD_TOO_LARGE);
            }
        }
    }

    /// Vượt trần tổng của body (do `DefaultBodyLimit` báo) → 413, kể cả khi
    /// body đã được bọc bởi [`PreambleLimited`]; lỗi khác vẫn là 400.
    #[tokio::test]
    async fn vuot_tran_body_tra_413() {
        let mut headers = HeaderMap::new();
        headers.insert(header::CONTENT_TYPE, "multipart/form-data".parse().unwrap());
        assert!(first_boundary(&headers).is_none());
        headers.insert(header::CONTENT_TYPE, "multipart/form-data; boundary=\"a b\"".parse().unwrap());
        assert_eq!(first_boundary(&headers).unwrap(), b"--a b");

        for wrap in [false, true] {
            let req = multipart_request(&[("video", 4096)], 1024, wrap);
            let err = drain(Multipart::from_request(req, &()).await.unwrap()).await.unwrap_err();
            assert_eq!(err.into_response().status(), StatusCode::PAYLOAD_TOO_LARGE, "wrap={wrap}");
            // Trong trần: đọc đủ dữ liệu qua lớp bọc.
            let req = multipart_request(&[("video", 300_000)], crate::routes::max_upload_bytes(), wrap);
            assert_eq!(drain(Multipart::from_request(req, &()).await.unwrap()).await.unwrap(), 300_000);
        }
    }

    /// Phần đầu quá dài mà không có delimiter → cờ bật và stream dừng; có
    /// delimiter thì mọi byte vẫn đi qua nguyên vẹn.
    #[tokio::test]
    async fn phan_dau_mul_part_co_tran() {
        let chunks = || futures_util::stream::iter((0..8).map(|_| Ok::<_, std::io::Error>(Bytes::from(vec![b'z'; 20_000]))));
        let mut s = PreambleLimited {
            inner: chunks(),
            needle: b"--rvmtest".to_vec(),
            scanned: 0,
            found: false,
            tail: Vec::new(),
            too_large: Arc::new(AtomicBool::new(false)),
        };
        let mut seen = 0;
        while let Some(chunk) = Pin::new(&mut s).next().await.transpose().unwrap() {
            seen += chunk.len();
        }
        assert!(seen <= MAX_MULTIPART_PREAMBLE_BYTES + 20_000, "dừng đọc ngay khi vượt trần: {seen}");
        assert!(s.too_large.load(Ordering::SeqCst));

        let body = b"--rvmtest\r\n\r\npayload--rvmtest--".to_vec();
        let mut s = PreambleLimited {
            inner: futures_util::stream::iter(
                body.chunks(7).map(|c| Ok::<_, std::io::Error>(Bytes::copy_from_slice(c))),
            ),
            needle: b"--rvmtest".to_vec(),
            scanned: 0,
            found: false,
            tail: Vec::new(),
            too_large: Arc::new(AtomicBool::new(false)),
        };
        let mut out = Vec::new();
        while let Some(chunk) = Pin::new(&mut s).next().await.transpose().unwrap() {
            out.extend_from_slice(&chunk);
        }
        assert_eq!(out, body);
        assert!(!s.too_large.load(Ordering::SeqCst));
    }
}
