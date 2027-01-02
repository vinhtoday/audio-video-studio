// main.js — điểm vào: nạp đúng thứ tự section gốc, rồi chạy init
// (kể cả lệnh dời từ module để tránh TDZ vòng import).
import { updateStats } from "./ui.js";
import { restoreSettings, snapshotDefaults } from "./state.js";
import { loadPresets, scheduleNamePreview, syncPresetUI } from "./presets.js";
import { syncSplitControls } from "./split.js";
import { initPartTitle } from "./part_title.js";
import { renderNameTokens, syncMergeControls, syncMixControls } from "./mix.js";
import { loadChannelTemplates } from "./templates.js";
import { loadEncoders } from "./export.js";
import { pollQueue } from "./queue.js";
import { initBatch } from "./batch.js";
import { loadAsrCapabilities, loadFonts, paintSlider, syncVizControls } from "./overlay.js";
import { loadCaptionPlatforms } from "./post.js";
import { renderTplGallery, updateOverlayPreview } from "./fonts.js";
import { loadLibrary } from "./library.js";
import "./projects_ui.js";
import { pokeAuto } from "./ui.js";
import { initAuto } from "./auto_rules.js";
import { initAutoUi } from "./auto_ui.js";
import { initAutoControls } from "./auto_controls.js";

  // --- init dời từ module, giữ thứ tự gốc ---
  scheduleNamePreview(); // hiện gợi ý mặc định ngay lúc mở trang
  loadChannelTemplates();
  renderNameTokens();
  syncMixControls();
  syncVizControls();
  loadAsrCapabilities();
  loadCaptionPlatforms();

  // --- init gốc (cuối script cũ) ---
  // ======================================================= init
  renderTplGallery();
  // M3: chụp mặc định TRƯỚC khi khôi phục cấu hình đã lưu, rồi áp cấu hình cũ.
  snapshotDefaults();
  const savedSettings = restoreSettings(); // null hoặc bản lưu v1/v2 → auto_rules tự nâng cấp
  syncMixControls(); // C2: hiện/ẩn phần Nâng cao theo giá trị đã khôi phục
  syncSplitControls();
initPartTitle(); // B2: đồng bộ seg-row cắt/chia + ô nhãn theo cấu hình
  loadPresets();
  loadFonts();
  loadEncoders(); // C3: đổ select Bộ mã hoá theo GPU server dò được
  syncMergeControls(); // C4: nhãn chế độ ghép khi mới mở trang
  pollQueue(); // C4: hàng đợi — nạp ngay khi mở trang
  initBatch(); // K5: lô dự án — nạp lại lô dở dang (app tắt giữa chừng) để bấm Tiếp tục
  loadLibrary();
  initAuto(savedSettings);
  initAutoUi();
  initAutoControls();
  setTimeout(() => pokeAuto("init"), 1500); // sau khi danh sách bộ mã hoá / kho video tải xong
  // Áp xong cấu hình → làm mới các nhãn slider / visualizer theo giá trị thật.
  syncVizControls();
  document.querySelectorAll('input[type="range"]').forEach((el) => {
    paintSlider(el);
    el.dispatchEvent(new Event("input", { bubbles: false }));
  });
  syncPresetUI();
  updateOverlayPreview();
  updateStats();
