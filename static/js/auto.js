// auto.js — Quy tắc tự động của chế độ Cơ bản: HÀM THUẦN quyết định giá trị
// (không đụng DOM, không import) để test được bằng node (scripts/auto_test.mjs).
// Hàm ghi giá trị vào các ô điều khiển gốc nằm ở auto_rules.js; cấu trúc thẻ
// "Tóm tắt tự động" do summaryLines ở cuối file.

  // 4 thẻ nền tảng hay dùng hiện sẵn ở Cơ bản; thẻ còn lại nằm sau "Thêm nền tảng".
  export const COMMON_PRESETS = ["tiktok_9x16", "fb_yt_16x9", "fb_feed_4x5", "x_16x9"];
  // Tỷ lệ khung nguồn lệch quá 10% so với đích → "nền mờ", không thì "che lấp".
  export const FIT_DIFF = 0.10;
  export const LOUDNORM_TARGET = -14; // LUFS
  export const FADE_SEC = 1; // fade-out cuối bài (giây)
  export const XFADE_SEC = 0.5; // chuyển cảnh giữa clip
  export const LOOP_XFADE_SEC = 0.5; // crossfade điểm nối khi lặp chuỗi
  export const TRANSITION_DEFAULT = "fade";
  export const QUALITY_DEFAULT = "balanced";
  export const ENCODER_DEFAULT = "auto";
  // Chọn "Cắt cụt" phải hỏi lại khi mất quá 20% audio.
  export const CUT_LOSS_WARN = 0.20;
  export const LIB_PREVIEW_COUNT = 5;
  export const SUB_STYLE_DEFAULT = "classic";

  export const FIT_LABELS = { cover: "che lấp", pad: "khung đen", blur: "nền mờ" };
  export const TRANSITION_LABELS = {
    fade: "mờ dần (fade)", smoothleft: "lướt trái", circleopen: "mở vòng tròn", dissolve: "tan dần",
  };
  export const QUALITY_LABELS = { balanced: "Cân bằng", high: "Cao", fast: "Nhanh" };
  export const SUB_STYLES = [
    { id: "classic", label: "Cổ điển — chữ trắng, viền đen" },
    { id: "box", label: "Nền mờ sau chữ" },
    { id: "neon", label: "Viền màu (neon)" },
    { id: "soft", label: "Nhẹ — bóng mờ, hợp nền sáng" },
  ];
  // 1 ô "Hiệu ứng âm thanh" thay 7 ô chi tiết: mỗi lựa chọn ứng với 1 cặp (visualizer, progress).
  export const SOUND_FX = [
    { id: "off", label: "Tắt", visualizer: "none", progress: false },
    { id: "wave", label: "Sóng", visualizer: "wave", progress: false },
    { id: "bars", label: "Thanh", visualizer: "bars", progress: false },
    { id: "progress", label: "Thanh tiến độ", visualizer: "none", progress: true },
  ];
  export const SOUND_FX_CUSTOM = "custom";
  // Quy tắc nào có thể bị "khoá" (người dùng đã chỉnh tay → không tự ghi đè).
  export const LOCK_IDS = [
    "fit", "split", "loudnorm", "ducking", "fade", "xfade", "transition", "loop", "quality", "encoder",
    "text", "wm", "sub", "vizcolor",
  ];
  export const UI_MODES = ["basic", "advanced"];

  // ---- Khung (fit) ----
  export function aspect(w, h) {
    return w > 0 && h > 0 ? w / h : 0;
  }
  export function aspectDiff(a, b) {
    if (!(a > 0) || !(b > 0)) return 0;
    return Math.abs(a - b) / Math.max(a, b);
  }
  export function decideFit(srcW, srcH, dstW, dstH) {
    if (!(srcW > 0) || !(srcH > 0) || !(dstW > 0) || !(dstH > 0)) return "cover";
    return aspectDiff(aspect(srcW, srcH), aspect(dstW, dstH)) > FIT_DIFF ? "blur" : "cover";
  }
  // Vì sao tự chọn (ghi vào tóm tắt).
  export function fitReason(srcW, srcH, dstW, dstH) {
    const pct = Math.round(aspectDiff(aspect(srcW, srcH), aspect(dstW, dstH)) * 100);
    return pct > FIT_DIFF * 100 ? `tỷ lệ lệch ${pct}%` : `gần cùng tỷ lệ (lệch ${pct}%)`;
  }
  // Đích đầu tiên có khung cố định; "Giữ nguyên gốc" / "Tách âm thanh" không đổi khung.
  export function fitTarget(targets) {
    return targets.find((t) => t && t.w > 0 && t.h > 0) || null;
  }
  // Tên tỷ lệ quen thuộc (16:9, 9:16, 1:1, 4:5…) nếu khớp trong 1,5%, không thì W×H.
  export function ratioLabel(w, h) {
    const a = aspect(w, h);
    for (const [r, name] of [[16 / 9, "16:9"], [9 / 16, "9:16"], [1, "1:1"], [4 / 5, "4:5"], [5 / 4, "5:4"],
      [4 / 3, "4:3"], [3 / 4, "3:4"], [21 / 9, "21:9"], [2.39, "2.39:1"]]) {
      if (aspectDiff(a, r) <= 0.015) return name;
    }
    return `${w}×${h}`;
  }

  // ---- Cắt cụt / chia phần ----
  // Cùng công thức với splitCount của split.js (khớp kế hoạch chia của server).
  export function splitParts(duration, max) {
    if (!(max > 0)) return 1;
    return Math.max(1, Math.ceil((duration - 1e-6) / max));
  }
  export function decideSplit(duration, max) {
    return max > 0 && duration > max ? "split" : "cut";
  }
  export function cutLostRatio(duration, max) {
    return max > 0 && duration > max ? (duration - max) / duration : 0;
  }
  export function needsCutConfirm(duration, max) {
    return cutLostRatio(duration, max) > CUT_LOSS_WARN;
  }
  // Giới hạn chặt nhất trong các preset đang chọn (0 = không preset nào giới hạn).
  export function strictestMax(targets) {
    const ms = (targets || []).map((t) => (t && t.max > 0 ? t.max : 0)).filter(Boolean);
    return ms.length ? Math.min(...ms) : 0;
  }

  // ---- Âm lượng, nhạc nền ----
  export function decideDucking(hasBgm) {
    return !!hasBgm;
  }
  // Có lớp phủ (chữ / phụ đề / watermark) → chế độ nhanh tự tắt (server cũng tắt).
  export function overlayActive(o) {
    return !!(o && (o.text || o.sub || o.wm));
  }
  export function decideFast(wanted, o) {
    return overlayActive(o) ? false : !!wanted;
  }
  // Chuỗi video ngắn hơn audio → phải lặp chuỗi.
  export function needsLoop(videoSec, audioSec) {
    return videoSec > 0 && audioSec > videoSec + 0.05;
  }

  // ---- Hiệu ứng âm thanh ----
  export function soundFxId(visualizer, progress) {
    const f = SOUND_FX.find((s) => s.visualizer === visualizer && s.progress === !!progress);
    return f ? f.id : SOUND_FX_CUSTOM;
  }
  export function soundFxApply(id) {
    const f = SOUND_FX.find((s) => s.id === id);
    return f ? { visualizer: f.visualizer, progress: f.progress } : null;
  }

  // ---- Template kênh → đăng bài ----
  // "Kênh Nhạc Việt" → "#KenhNhacViet" (bỏ dấu, chữ cái + số).
  export function hashTagFrom(name) {
    const s = String(name || "").normalize("NFD").replace(/[\u0300-\u036f]/g, "")
      .replace(/đ/g, "d").replace(/Đ/g, "D");
    const words = s.split(/[^A-Za-z0-9]+/).filter(Boolean)
      .map((w) => w.charAt(0).toUpperCase() + w.slice(1));
    return words.length ? "#" + words.join("") : "";
  }
  // Chỉ điền khi ô còn trống: { title, tags } hoặc null nếu template không có tên.
  export function captionFromTemplate(name) {
    const n = String(name || "").trim();
    if (!n) return null;
    return { title: `{ten} — ${n}`, tags: hashTagFrom(n) };
  }

  // ---- Định dạng ----
  // 1800 → "30:00", 3723 → "1:02:03", 450.0125 → "7:30".
  export function clock(sec) {
    const t = Math.max(0, Math.round(Number(sec) || 0));
    const h = Math.floor(t / 3600), m = Math.floor((t % 3600) / 60), s = t % 60;
    const mm = String(m).padStart(h ? 2 : 1, "0"), ss = String(s).padStart(2, "0");
    return h ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
  }
  // 0.5 → "0,5"; -14 → "−14" (dấu trừ đúng, không phải gạch ngang).
  export function num(v) {
    const n = Math.round(Number(v) * 100) / 100;
    return String(n).replace(".", ",").replace("-", "−");
  }
  export function pct(x) {
    return `${Math.round(x * 100)}%`;
  }

  export function sanitizeLocks(list) {
    return [...new Set((Array.isArray(list) ? list : []).filter((x) => LOCK_IDS.includes(x)))];
  }

  // ---- Thẻ "Tóm tắt tự động" ----
  // Mỗi dòng: { id, text, note?, tab?, group?, control } — tab/group/control là
  // chỗ nút "Đổi" phải mở tới. `c` là giá trị thuần gom từ các ô gốc:
  // { audio, video, clips, targets[{id,label,max,w,h}], fitMode, splitMode, loudnormOn,
  //   loudnormI, ducking, bgm, fade, xfade, transition, loopX, fastWanted, quality, encoder,
  //   overlays{text,sub,wm}, sub{on,source,engine}, tpl{name,wm,caption}, locks[] }
  export function summaryLines(c) {
    const L = [];
    const locked = (id) => (c.locks || []).includes(id);
    const noteLock = (id) => (locked(id) ? "bạn đã chỉnh — không tự đổi" : "");
    const max = strictestMax(c.targets);
    const one = (id, text, note, where) => L.push({ id, text, note: note || "", ...where });
    const mix = (group, control) => ({ tab: "mix", group, control });

    if (max > 0) {
      if (c.splitMode === "split") {
        const strict = c.targets.filter((t) => t.max === max).map((t) => t.label).join(", ");
        const many = c.targets.some((t) => t.max > 0 && t.max !== max);
        one("split", `Chia ${splitParts(c.audio, max)} phần (audio ${clock(c.audio)} > ${clock(max)})`,
          `${noteLock("split") || (many ? `giới hạn chặt nhất: ${strict}` : "")}`, { group: "pg-split", control: "#split-mode" });
      } else if (c.audio > max) {
        one("split", `Cắt cụt ở ${clock(max)} — mất ${pct(cutLostRatio(c.audio, max))} audio`,
          `${noteLock("split") || "nên đổi sang chia phần"}`, { group: "pg-split", control: "#split-mode" });
      } else {
        one("split", `Một video trọn vẹn (audio ${clock(c.audio)} ≤ giới hạn ${clock(max)})`,
          noteLock("split"), { group: "pg-split", control: "#split-mode" });
      }
    }
    const ft = fitTarget(c.targets);
    if (ft && c.video.w > 0 && c.video.h > 0) {
      const auto = decideFit(c.video.w, c.video.h, ft.w, ft.h);
      one("fit", `Khung: ${FIT_LABELS[c.fitMode] || c.fitMode} (video ${ratioLabel(c.video.w, c.video.h)} → ${ratioLabel(ft.w, ft.h)})`,
        noteLock("fit") || `${c.fitMode === auto ? "tự chọn" : "bạn đã chọn"}: ${fitReason(c.video.w, c.video.h, ft.w, ft.h)}`,
        { group: "pv-frame", control: "#fit-row" });
    }
    one("loudnorm", c.loudnormOn ? `Chuẩn hoá âm lượng ${num(c.loudnormI)} LUFS` : "Chuẩn hoá âm lượng: tắt",
      noteLock("loudnorm") || (c.loudnormOn ? "" : "bạn đã tắt"), mix("mg-volume", "#opt-loudnorm"));
    if (c.bgm) {
      one("ducking", c.ducking ? "Hạ nhạc nền khi có tiếng" : "Nhạc nền phát đều, không tự hạ",
        noteLock("ducking") || (c.ducking ? "" : "bạn đã tắt"), mix("mg-volume", "#opt-ducking"));
    }
    if (c.sub && c.sub.on) {
      one("sub", c.sub.source === "file" ? "Phụ đề: dùng file .srt của bạn"
        : `Phụ đề: tự tạo (${c.sub.engine === "local" ? "chạy trên máy bạn" : "trực tuyến — gửi audio ra ngoài"})`,
        "", { tab: "sub", control: "#sub-enable" });
    }
    if (needsLoop(c.video.sec, c.audio)) {
      one("loop", `Video lặp lại cho đủ audio — ${c.loopX > 0 ? `crossfade ${num(c.loopX)} giây` : "nối cứng, không crossfade"}`,
        noteLock("loop") || (c.loopX > 0 ? "" : "bạn đã tắt crossfade"), mix("mg-join", "#opt-loop-crossfade"));
    }
    one("fade", c.fade > 0 ? `Kết bài fade-out ${num(c.fade)} giây` : "Không fade-out cuối bài",
      noteLock("fade") || (c.fade > 0 ? "" : "bạn đã tắt"), mix("mg-join", "#opt-fade"));
    if (c.clips >= 2) {
      one("xfade", c.xfade > 0 ? `Chuyển cảnh giữa ${c.clips} clip: ${TRANSITION_LABELS[c.transition] || c.transition} ${num(c.xfade)} giây`
        : `${c.clips} clip nối cứng, không chuyển cảnh`, noteLock("xfade") || (c.xfade > 0 ? "" : "bạn đã tắt"), mix("mg-join", "#opt-xfade"));
    }
    if (overlayActive(c.overlays)) {
      one("fast", "Chế độ nhanh: tự tắt vì có chữ / phụ đề / watermark", "bật lại được ở Nâng cao", mix("mg-render", "#opt-fast"));
    }
    if (locked("quality") || locked("encoder")) {
      one("quality", `Chất lượng ${QUALITY_LABELS[c.quality] || c.quality} · bộ mã hoá ${c.encoder === "auto" ? "tự động" : c.encoder}`,
        "bạn đã chọn", mix("mg-render", "#opt-quality"));
    }
    if (c.tpl && c.tpl.wm) {
      one("tplwm", `Watermark “${c.tpl.wm}” lấy từ Template kênh`, "", { tab: "wm", control: "#wm-name" });
    }
    if (c.tpl && c.tpl.caption) {
      one("tplcap", `Tiêu đề đăng bài lấy từ Template kênh “${c.tpl.caption}”`, "", { tab: "post", group: "pg-caption", control: "#cap-title" });
    }
    return L;
  }
