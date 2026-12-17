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
  // Dung sai của giới hạn: audio chỉ vượt dưới 0.5s thì vẫn coi là vừa (cùng
  // số với SPLIT_TOLERANCE_SEC phía server) — 1800.046s với giới hạn 180s là 10
  // phần, không phải 11 phần chỉ để chứa 0.046s cuối.
  export const SPLIT_TOLERANCE_SEC = 0.5;
  export function overLimit(duration, max) {
    return max > 0 && duration > max + SPLIT_TOLERANCE_SEC;
  }
  // Số phần khi chưa có kế hoạch của server: tổng độ dài ≤ max × n + 0.5s thì
  // đúng n phần (cùng công thức với plan_splits phía server). Không giới hạn → 1.
  export function splitParts(duration, max) {
    if (!(max > 0)) return 1;
    return Math.max(1, Math.ceil((duration - SPLIT_TOLERANCE_SEC) / max - 1e-9));
  }
  export function decideSplit(duration, max) {
    return overLimit(duration, max) ? "split" : "cut";
  }
  export function cutLostRatio(duration, max) {
    return overLimit(duration, max) ? (duration - max) / duration : 0;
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
  // Chuỗi video ngắn hơn audio → phải lặp chuỗi. Ngưỡng 1ms KHỚP server
  // (ffmpeg::needs_loop dùng 1e-3) — trước đây UI dùng 50ms nên audio dài
  // hơn chuỗi 1–50ms thì server lặp mà tóm tắt không báo.
  export function needsLoop(videoSec, audioSec) {
    return videoSec > 0 && audioSec > videoSec + 1e-3;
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
  // MỌT quy tắc cho mọi đồng hồ mm:ss / h:mm:ss của giao diện (ui.js
  // formatDuration, presets.js limitClock đều gọi hàm này): LÀM TRÒN TỔNG
  // GIÂY TRƯỚC, rồi mới tách giờ / phút / giây → không bao giờ ra "0:60" hay
  // "60:00": 59.5 → "1:00", 179.99 → "3:00", 3599.6 → "1:00:00".
  // 1800 → "30:00", 3723 → "1:02:03", 450.0125 → "7:30".
  export function clock(sec) {
    const n = Number(sec);
    const t = Math.max(0, Math.round(Number.isFinite(n) ? n : 0));
    const h = Math.floor(t / 3600), m = Math.floor((t % 3600) / 60), s = t % 60;
    const mm = String(m).padStart(h ? 2 : 1, "0"), ss = String(s).padStart(2, "0");
    return h ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
  }
  // Đồng hồ 1 chữ số thập phân cho ô nhập / xuất thời gian chi tiết (trim audio,
  // bảng cue phụ đề): "mm:ss.s", từ 1 giờ "h:mm:ss.s". Cùng quy tắc làm tròn
  // TRƯỚC khi tách — làm tròn về 0,1s rồi mới tách phút: 59.96 → "01:00.0"
  // (không phải "00:60.0"), 3599.96 → "1:00:00.0", 0 → "00:00.0".
  export function clockTenths(sec) {
    const n = Number(sec);
    const t = Math.max(0, Math.round((Number.isFinite(n) ? n : 0) * 10));
    const h = Math.floor(t / 36000), m = Math.floor((t % 36000) / 600), s = (t % 600) / 10;
    const mm = String(m).padStart(2, "0"), ss = s.toFixed(1).padStart(4, "0");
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
  // { audio, video, clips, targets[{id,label,max,w,h,parts?}], fitMode, splitMode, loudnormOn,
  //   loudnormI, ducking, bgm, fade, xfade, transition, loopX, fastWanted, quality, encoder,
  //   overlays{text,sub,wm}, sub{on,source,engine}, tpl{name,wm,caption}, locks[] }
  // `parts` của mỗi nền tảng là số phần đã hỏi server (/api/split-preview) và
  // `partsEstimated` báo chưa có kế hoạch của server (ghi "ước lượng"); thiếu
  // `parts` thì tính theo công thức. Thẻ tóm tắt và options gửi khi xuất dựng từ
  // CÙNG ngữ cảnh này (autoPlan ở auto_rules.js) nên luôn khớp nhau.
  export function summaryLines(c) {
    const L = [];
    const locked = (id) => (c.locks || []).includes(id);
    // Chỉ khoá khi người dùng thực sự chỉnh ô; mọi giá trị khác đều do quy tắc tự chọn.
    const noteLock = (id) => (locked(id) ? "bạn đã chỉnh — không tự đổi" : "");
    const max = strictestMax(c.targets);
    const one = (id, text, note, where) => L.push({ id, text, note: note || "", ...where });
    const mix = (group, control) => ({ tab: "mix", group, control });
    const targets = c.targets || [];
    // Giới hạn để quyết định chia: theo chiến lược (recommended / target_minutes)
    // khi đang chia, còn "cắt cụt" / "không chia" thì theo giới hạn nền tảng.
    const planLimitOf = (t) => (c.splitMode === "split" && c.splitStrategy !== "none"
      ? (Number(t.planMax) || t.max) : t.max);
    // Nền tảng vượt giới hạn (kể dung sai) và số phần của từng nền tảng.
    const partsOf = (t) => (t.parts > 0 ? t.parts : splitParts(c.audio, planLimitOf(t)));
    const over = targets.filter((t) => overLimit(c.audio, planLimitOf(t)));
    const estimated = over.some((t) => (t.partsEstimated === undefined ? !(t.parts > 0) : !!t.partsEstimated));
    const limits = targets.map(planLimitOf).filter(Boolean);
    const shownLimit = limits.length ? Math.min(...limits) : max;

    if (max > 0 || limits.length > 0) {
      if (c.splitMode === "split" && c.splitStrategy === "none" && over.length) {
        // K3: người dùng chọn "không chia" dù có nền tảng vượt giới hạn.
        const list = over.map((t) => t.label).join(" · ");
        one("split", `Không chia phần — ${list} sẽ bị cắt cụt ở giới hạn`,
          noteLock("split") || "chiến lược của bạn — có thể mất audio", { group: "pg-split", control: "#split-strategy" });
      } else if (c.splitMode === "split" && over.length) {
        // Một nền tảng vượt giới hạn: nói thẳng số phần. Nhiều nền tảng: liệt kê
        // từng nền tảng vì mỗi nền tảng có giới hạn riêng (số phần khác nhau).
        const list = targets.map((t) => (over.includes(t) ? `${t.label} ${partsOf(t)} phần` : `${t.label} 1 video`)).join(" · ");
        const text = targets.length > 1
          ? `Chia theo nền tảng — ${list}`
          : `Chia ${partsOf(over[0])} phần (audio ${clock(c.audio)} > ${clock(planLimitOf(over[0]))})`;
        one("split", text, noteLock("split") || "tự chọn" + (estimated ? " · ước lượng" : ""),
          { group: "pg-split", control: "#split-mode" });
      } else if (c.splitMode === "cut" && over.length) {
        one("split", `Cắt cụt ở ${clock(max)} — mất ${pct(cutLostRatio(c.audio, max))} audio`,
          noteLock("split") || "nên đổi sang chia phần", { group: "pg-split", control: "#split-mode" });
      } else {
        one("split", `Một video trọn vẹn (audio ${clock(c.audio)} ≤ giới hạn ${clock(shownLimit)})`,
          noteLock("split"), { group: "pg-split", control: "#split-mode" });
      }
    }
    // M2: nền nối tiếp giữa các phần — chỉ nói khi thật sự có phần để tránh nhiễu.
    if (c.splitMode === "split" && over.some((t) => partsOf(t) > 1)) {
      one("bg-cont", c.continuousBg ? "Video nền nối tiếp giữa các phần" : "Video nền lặp lại từ đầu mỗi phần",
        c.continuousBg ? "phần sau nối đúng chỗ phần trước — như một video lặp liên tục bị cắt ra" : "hành vi cũ — bật lại ở Nâng cao",
        { group: "pg-split", control: "#opt-continuous-bg" });
    }
    // M3: thẻ tiêu đề từng phần — chỉ nói khi thật có phần và đang bật.
    if (c.splitMode === "split" && c.ptEnabled && over.some((t) => partsOf(t) > 1)) {
      one("pt", `Thẻ tiêu đề: ${c.ptSeconds} giây đầu mỗi phần`,
        "nền + chữ theo kiểu chữ overlay — phần cuối không có thẻ kết",
        { group: "pt-advanced", control: "#opt-pt-enable" });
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


  // ===================== K2: giới hạn nền tảng theo cấu hình =====================
  // Giới hạn có hiệu lực = MỘT hàm cho cảnh báo, tóm tắt, thanh điểm cắt và
  // request. Thứ tự ưu tiên: (1) giá trị đã chốt trong dự án/template đang mở,
  // (2) số phút tuỳ chỉnh của người dùng, (3) tier người dùng chọn,
  // (4) giới hạn mặc định của preset. Trả giây; 0 = không giới hạn.
  export const MAX_LIMIT_SEC = 86400;
  export function effectiveLimitSec(preset, choice, override) {
    const clamp = (v) => {
      const n = Number(v);
      if (!Number.isFinite(n) || n <= 0) return 0;
      return Math.min(MAX_LIMIT_SEC, Math.round(n));
    };
    if (override != null && Number.isFinite(Number(override))) return clamp(override);
    const c = choice || {};
    if (c.custom_sec != null) return clamp(c.custom_sec);
    const p = preset || {};
    if (c.tier && Array.isArray(p.tiers)) {
      const t = p.tiers.find((x) => x && x.id === c.tier);
      if (t) return clamp(t.max_sec);
    }
    return clamp(p.max_duration_sec);
  }

  // Nhãn tier có hiệu lực: "tuỳ chọn" khi có số phút riêng; tên ngắn của tier
  // khi người dùng chọn tier KHÁC mặc định; "" khi đang dùng mặc định.
  export function activeTierLabel(preset, choice, override) {
    if (override != null || (choice && choice.custom_sec != null)) return "tuỳ chọn";
    const p = preset || {};
    if (choice && choice.tier && Array.isArray(p.tiers)) {
      const t = p.tiers.find((x) => x && x.id === choice.tier);
      if (t && t.id !== p.default_tier) return tierShortLabel(t.label);
    }
    return "";
  }

  // "YouTube chưa xác minh 15 phút" → "YouTube chưa xác minh"; "Miễn phí 2:20" → "Miễn phí".
  export function tierShortLabel(label) {
    const s = String(label || "").replace(/\s+\d+([:.,]\d+)?\s*(giờ|phút|giây)?\s*$/i, "").trim();
    return s || String(label || "").trim();
  }

  // verified_at quá 180 ngày (hoặc chưa có / sai định dạng) → nên kiểm tra lại
  // giới hạn — chỉ là nhãn nhắc, không chặn xuất.
  export function limitStale(verifiedAt, today) {
    const d = today || new Date();
    const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(String(verifiedAt || ""));
    if (!m) return true;
    const t = Date.UTC(d.getFullYear(), d.getMonth(), d.getDate());
    const v = Date.UTC(Number(m[1]), Number(m[2]) - 1, Number(m[3]));
    return !Number.isFinite(v) || t - v > 180 * 86400000;
  }


  // ===================== K3: chiến lược chia + ước tính =====================
  // Giới hạn lập kế hoạch chia phần theo chiến lược — cùng công thức với
  // SplitOptions::plan_limit_sec phía server. Trả giây; 0 = không giới hạn.
  export function splitStrategyLimit(strategy, minutes, recommended, max) {
    const num = (v) => (Number(v) > 0 ? Number(v) : 0);
    if (strategy === "recommended") {
      const r = num(recommended);
      return r > 0 ? r : num(max);
    }
    if (strategy === "target_minutes") {
      const n = num(minutes) * 60;
      if (n <= 0) return 0;
      const m = num(max);
      return m > 0 ? Math.min(n, m) : n;
    }
    return num(max);
  }

  // ETA từ thời gian đã chạy + tiến độ (0–1): trả giây; null khi chưa đủ dữ
  // liệu (mới bắt đầu, tiến độ < 3%) hay gần xong.
  export function etaSeconds(elapsedSec, progressFrac) {
    const p = Number(progressFrac) || 0;
    if (p < 0.03 || p >= 0.995) return null;
    const e = Number(elapsedSec) || 0;
    return Math.max(0, Math.round((e * (1 - p)) / p));
  }

  // Định dạng ETA: 90 → "1 giờ 30 phút"; 45 → "45 phút"; 20 → "< 1 phút".
  export function etaClock(sec) {
    const m = Math.round((Number(sec) || 0) / 60);
    if (m < 1) return "< 1 phút";
    if (m < 60) return `${m} phút`;
    return `${Math.floor(m / 60)} giờ ${m % 60} phút`;
  }
