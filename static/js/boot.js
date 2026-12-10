// boot.js — script thường (không phải module) đặt trong <head>: đọc chế độ giao
// diện đã lưu rồi đặt data-mode cho <html> TRƯỚC khi trang vẽ → không nháy.
// Phiên bản 1 (chưa có __uiMode) → coi là Cơ bản; mọi cài đặt cũ vẫn được giữ.
(function () {
  var mode = "basic";
  try {
    var s = JSON.parse(localStorage.getItem("rvm-settings") || "null");
    if (s && s.__uiMode === "advanced") mode = "advanced";
  } catch (e) { /* localStorage bị chặn → mặc định Cơ bản */ }
  document.documentElement.setAttribute("data-mode", mode);
})();
