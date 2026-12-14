// api.js — Gọi server: token API (RVM_API_TOKEN), fetch tự gắn header, đổi lỗi chuẩn hoá, tải file qua blob.

import { $, toast } from "./ui.js";
  // ======================================================= F2: token API
  // Chỉ có tác dụng khi server khởi động với RVM_API_TOKEN. Token nằm trong
  // sessionStorage (mất khi đóng thẻ): nhận 401 → hỏi MỘT lần → nhớ → thử lại.
  // Mọi fetch tới /api/ tự gắn header Authorization; body lỗi
  // {error:{code,message}} được đổi về `data.error` (chuỗi) + `data.error_code`
  // nên phần UI bên dưới không phải đổi.
  const TOKEN_KEY = "rvm_api_token";
  // Lời hỏi token đang mở. Trang tải lên gửi song song nhiều request tới
  // /api/ và cùng nhận 401: tất cả chờ chung MỘT lời hỏi rồi thử lại.
  let tokenPrompt = null;
  let badTokenNotified = false;
  function apiToken() {
    try {
      return sessionStorage.getItem(TOKEN_KEY) || "";
    } catch {
      return "";
    }
  }
  function setApiToken(t) {
    try {
      if (t) sessionStorage.setItem(TOKEN_KEY, t);
      else sessionStorage.removeItem(TOKEN_KEY);
    } catch {
      /* sessionStorage bị chặn (chế độ riêng tư) → không nhớ được */
    }
  }
  function askApiToken() {
    if (!tokenPrompt) {
      tokenPrompt = new Promise((resolve) => {
        const t = window.prompt("Server này yêu cầu token API (biến RVM_API_TOKEN). Nhập token:", "") || "";
        resolve(t.trim());
      });
    }
    return tokenPrompt;
  }
  function notifyBadToken() {
    if (badTokenNotified) return;
    badTokenNotified = true;
    // Trả về sau khi lời hỏi đã đóng để toast hiện trên cùng.
    setTimeout(() => toast("Token API không đúng. Tải lại trang để nhập lại.", "err"), 0);
  }
  function isApiUrl(url) {
    const u = String(url || "");
    return u.startsWith("/api/") || u === "/api" || u.startsWith(location.origin + "/api/");
  }
  const nativeFetch = window.fetch.bind(window);
  window.fetch = async function (input, init) {
    const url = input instanceof Request ? input.url : String(input);
    const isApi = isApiUrl(url);
    const opts = Object.assign({}, init || {});
    const headers = new Headers(opts.headers || {});
    let token = apiToken();
    if (isApi && token) headers.set("Authorization", "Bearer " + token);
    opts.headers = headers;
    let res = await nativeFetch(url, opts);
    if (isApi && res.status === 401) {
      // Token đang nhớ bị từ chối → xoá; hỏi lại (chỉ 1 lần mỗi lần tải trang).
      if (token) setApiToken("");
      const asked = await askApiToken();
      if (asked) {
        headers.set("Authorization", "Bearer " + asked);
        res = await nativeFetch(url, opts);
        if (res.status === 401) notifyBadToken();
        else setApiToken(asked);
      }
    }
    if (isApi && !res.ok) res = await normalizeApiError(res);
    return res;
  };
  async function normalizeApiError(res) {
    let data = null;
    try {
      if ((res.headers.get("content-type") || "").includes("application/json")) data = await res.json();
    } catch {
      data = null;
    }
    if (data && data.error && typeof data.error === "object") {
      data.error_code = data.error.code || "";
      data.error = data.error.message || "Lỗi không rõ";
    } else if (!data) {
      const text = (await res.text()).trim();
      data = { error: text || `Lỗi HTTP ${res.status}`, error_code: "http_" + res.status };
    }
    return new Response(JSON.stringify(data), {
      status: res.status,
      statusText: res.statusText,
      headers: { "Content-Type": "application/json" },
    });
  }
  // Chế độ token: thẻ <video>/<a> không gắn được header → tải bằng fetch rồi
  // dùng blob URL. Không có token thì giữ URL gốc (video vẫn phát theo Range).
  const blobUrls = new Map();
  /** URL media khi có token (fetch + blob URL), giữ URL gốc khi không. */
  export function mediaUrl(url) {
    if (!apiToken()) return Promise.resolve(url);
    if (!blobUrls.has(url)) {
      blobUrls.set(
        url,
        fetch(url)
          .then((r) => {
            if (!r.ok) throw new Error(`HTTP ${r.status}`);
            return r.blob();
          })
          .then((b) => URL.createObjectURL(b))
          .catch((e) => {
            blobUrls.delete(url);
            throw e;
          }),
      );
    }
    return blobUrls.get(url);
  }
  /** Thu hồi mọi blob URL đang giữ (gọi khi đóng hộp xem / định kỳ) — mỗi URL
   * là một video đã tải nguyên con vào RAM; không thu hồi thì mở 10 video là
   * tích 10 bản. Lần phát sau sẽ fetch lại bình thường. */
  export function revokeMediaUrls() {
    for (const p of blobUrls.values()) {
      Promise.resolve(p).then((u) => URL.revokeObjectURL(u)).catch(() => {});
    }
    blobUrls.clear();
  }
  // ui.js phát khi đóng hộp xem (không import ngược — tránh chu trình TDZ).
  window.addEventListener("rvm:media-close", () => revokeMediaUrls());
  export function triggerDownload(url) {
    if (!apiToken()) {
      const a = document.createElement("a");
      a.href = url;
      a.download = "";
      document.body.appendChild(a);
      a.click();
      a.remove();
      return Promise.resolve();
    }
    return fetch(url)
      .then(async (r) => {
        if (!r.ok) throw new Error(`HTTP ${r.status}`);
        const blob = await r.blob();
        const cd = r.headers.get("Content-Disposition") || "";
        const star = /filename\*=UTF-8''([^;]+)/i.exec(cd);
        const plain = /filename="?([^";]+)"?/i.exec(cd);
        const name = star ? decodeURIComponent(star[1]) : plain ? plain[1] : "";
        const a = document.createElement("a");
        a.href = URL.createObjectURL(blob);
        if (name) a.download = name;
        document.body.appendChild(a);
        a.click();
        a.remove();
        setTimeout(() => URL.revokeObjectURL(a.href), 60000);
      })
      .catch((e) => toast(`Tải file lỗi: ${e.message}`, "err"));
  }
  /** Gắn tải file có token cho phần tử <a>. */
  export function bindAuthDownload(el, url) {
    el.href = url;
    if (!el.dataset.authDl) {
      el.dataset.authDl = "1";
      el.addEventListener("click", (ev) => {
        if (!apiToken()) return;
        ev.preventDefault();
        // Đọc href hiện tại: phần tử được gán lại URL cho video/job khác
        // (nút Tải trong hộp xem, nút zip) — closure giữ URL đầu sẽ tải nhầm.
        triggerDownload(el.href);
      });
    }
  }
