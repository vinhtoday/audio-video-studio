// auto_test.mjs — test hàm thuần trong static/js/auto.js. Chạy: node scripts/auto_test.mjs
// (không cần npm, không cần gói nào, không cần trình duyệt).
import assert from "node:assert/strict";
import * as A from "../static/js/auto.js";

let n = 0;
function t(name, fn) {
  try {
    fn();
    n += 1;
  } catch (e) {
    process.stderr.write(`FAIL: ${name}\n${e.stack || e}\n`);
    process.exitCode = 1;
  }
}

// ---- Khung: lệch > 10% → nền mờ ----
t("decideFit: video ngang 16:9 → TikTok 9:16 = nền mờ", () => assert.equal(A.decideFit(640, 360, 1080, 1920), "blur"));
t("decideFit: cùng tỷ lệ = che lấp", () => assert.equal(A.decideFit(1080, 1920, 1080, 1920), "cover"));
t("decideFit: 16:9 → 4:5 = nền mờ", () => assert.equal(A.decideFit(1920, 1080, 1080, 1350), "blur"));
t("decideFit: lệch 10% trở xuống = che lấp (ngưỡng FIT_DIFF)", () => {
  const w = 1600, h = 1000; // 1.6 so với 16:9 → lệch ~9,99%
  assert.ok(A.aspectDiff(1.6, 16 / 9) <= A.FIT_DIFF);
  assert.equal(A.decideFit(w, h, 1920, 1080), "cover");
  assert.equal(A.decideFit(1590, 1000, 1920, 1080), "blur");
});
t("decideFit: thiếu kích thước → che lấp", () => {
  assert.equal(A.decideFit(0, 0, 1080, 1920), "cover");
  assert.equal(A.decideFit(640, 360, 0, 0), "cover");
});
t("aspectDiff / aspect", () => {
  assert.equal(A.aspectDiff(16 / 9, 16 / 9), 0);
  assert.ok(Math.abs(A.aspectDiff(16 / 9, 9 / 16) - (1 - (9 / 16) / (16 / 9))) < 1e-12);
  assert.equal(A.aspect(0, 10), 0);
});
t("ratioLabel: gọi tên tỷ lệ quen thuộc", () => {
  assert.equal(A.ratioLabel(640, 360), "16:9");
  assert.equal(A.ratioLabel(1080, 1920), "9:16");
  assert.equal(A.ratioLabel(1080, 1350), "4:5");
  assert.equal(A.ratioLabel(1920, 1000), "1920×1000"); // không gần tỷ lệ quen thuộc nào
});
t("fitTarget: bỏ qua preset không đổi khung", () => {
  assert.equal(A.fitTarget([{ id: "original", w: 0, h: 0 }, { id: "tiktok_9x16", w: 1080, h: 1920 }]).id, "tiktok_9x16");
  assert.equal(A.fitTarget([{ id: "original", w: 0, h: 0 }]), null);
});

// ---- Chia phần ----
t("splitParts: khớp công thức splitCount của split.js", () => {
  assert.equal(A.splitParts(1800, 600), 3);
  assert.equal(A.splitParts(1800, 180), 10);
  assert.equal(A.splitParts(601, 600), 2);
  assert.equal(A.splitParts(600, 600), 1);
  assert.equal(A.splitParts(0, 600), 1);
  assert.equal(A.splitParts(1800, 0), 1);
});
// Dung sai 0.5s — cùng biên với test Rust (dung_sai_khong_sinh_them_phan).
t("splitParts: dung sai 0.5s — vượt dưới 0.5s không thêm phần", () => {
  assert.equal(A.SPLIT_TOLERANCE_SEC, 0.5);
  assert.equal(A.splitParts(1800.0, 180), 10, "30:00 đúng giới hạn → 10 phần");
  assert.equal(A.splitParts(1800.046, 180), 10, "30:00.046 vẫn 10 phần, không phải 11");
  assert.equal(A.splitParts(1800.6, 180), 11, "vượt 0.6s → thêm 1 phần");
  assert.equal(A.splitParts(180.4, 180), 1, "3:00.4 vừa giới hạn → 1 phần");
  assert.equal(A.splitParts(180.6, 180), 2, "3:00.6 → 2 phần");
  assert.equal(A.splitParts(360.4, 180), 2);
  assert.equal(A.splitParts(360.6, 180), 3);
  assert.equal(A.splitParts(95, 30), 4);
  assert.equal(A.splitParts(95, 60), 2);
});
t("overLimit: cùng ngưỡng dung sai với splitParts", () => {
  assert.equal(A.overLimit(1800.046, 180), true);
  assert.equal(A.overLimit(180.4, 180), false);
  assert.equal(A.overLimit(180.6, 180), true);
  assert.equal(A.overLimit(9999, 0), false, "0 = không giới hạn");
});
t("decideSplit: audio vượt giới hạn mới chia", () => {
  assert.equal(A.decideSplit(1800, 600), "split");
  assert.equal(A.decideSplit(600, 600), "cut");
  assert.equal(A.decideSplit(1800, 0), "cut");
  assert.equal(A.decideSplit(0, 600), "cut");
  assert.equal(A.decideSplit(180.4, 180), "cut", "vượt 0.4s trong dung sai → không chia");
  assert.equal(A.decideSplit(180.6, 180), "split");
});
t("cắt cụt: mất bao nhiêu, bao giờ phải hỏi lại (> 20%)", () => {
  assert.ok(Math.abs(A.cutLostRatio(1800, 600) - 2 / 3) < 1e-12);
  assert.equal(A.needsCutConfirm(1800, 600), true);
  assert.equal(A.needsCutConfirm(601, 600), false);
  assert.equal(A.needsCutConfirm(700, 600), false); // mất 14,3%
  assert.equal(A.needsCutConfirm(751, 600), true); // mất 20,1%
  assert.equal(A.needsCutConfirm(1800, 0), false);
  assert.equal(A.cutLostRatio(600.4, 600), 0, "trong dung sai → không mất gì");
});
t("strictestMax: lấy giới hạn chặt nhất", () => {
  assert.equal(A.strictestMax([{ max: 600 }, { max: 0 }, { max: 140 }]), 140);
  assert.equal(A.strictestMax([{ max: 0 }, { max: undefined }]), 0);
  assert.equal(A.strictestMax([]), 0);
});

// ---- Âm lượng / chế độ nhanh / lặp ----
t("decideDucking: tự bật khi có nhạc nền", () => {
  assert.equal(A.decideDucking(true), true);
  assert.equal(A.decideDucking(false), false);
});
t("decideFast: có lớp phủ thì tắt", () => {
  assert.equal(A.decideFast(true, { text: true }), false);
  assert.equal(A.decideFast(true, { sub: true }), false);
  assert.equal(A.decideFast(true, { wm: true }), false);
  assert.equal(A.decideFast(true, { text: false, sub: false, wm: false }), true);
  assert.equal(A.decideFast(true, null), true);
  assert.equal(A.decideFast(false, null), false);
});
t("needsLoop: chuỗi video ngắn hơn audio mới phải lặp", () => {
  assert.equal(A.needsLoop(3, 1800), true);
  assert.equal(A.needsLoop(1800, 1800), false);
  assert.equal(A.needsLoop(1800, 1800.02), true, "lệch 20ms → server lặp (ngưỡng 1ms)");
  // Ngưỡng 1ms khớp server (ffmpeg::needs_loop dùng 1e-3): lệch 2ms là đã
  // lặp thật; trước đây UI dùng 50ms nên tóm tắt bỏ sót các bản lặp ngắn.
  assert.equal(A.needsLoop(1800, 1800.002), true, "lệch 2ms → server lặp");
  assert.equal(A.needsLoop(1800, 1800.0005), false, "lệch 0.5ms → chưa lặp");
  assert.equal(A.needsLoop(0, 100), false);
});

// ---- Hiệu ứng âm thanh ----
t("soundFx: 4 lựa chọn ứng đúng visualizer + thanh tiến độ", () => {
  assert.equal(A.soundFxId("none", false), "off");
  assert.equal(A.soundFxId("wave", false), "wave");
  assert.equal(A.soundFxId("bars", false), "bars");
  assert.equal(A.soundFxId("none", true), "progress");
  assert.equal(A.soundFxId("spectrum", false), A.SOUND_FX_CUSTOM);
  assert.equal(A.soundFxId("wave", true), A.SOUND_FX_CUSTOM);
  for (const s of A.SOUND_FX) {
    const a = A.soundFxApply(s.id);
    assert.deepEqual(a, { visualizer: s.visualizer, progress: s.progress });
    assert.equal(A.soundFxId(a.visualizer, a.progress), s.id);
  }
  assert.equal(A.soundFxApply("custom"), null);
  assert.deepEqual(A.SOUND_FX.map((s) => s.label), ["Tắt", "Sóng", "Thanh", "Thanh tiến độ"]);
});

// ---- Template kênh ----
t("hashTagFrom: bỏ dấu, ghép chữ", () => {
  assert.equal(A.hashTagFrom("Kênh Nhạc Việt"), "#KenhNhacViet");
  assert.equal(A.hashTagFrom("Đà Nẵng 99 FM"), "#DaNang99FM");
  assert.equal(A.hashTagFrom(""), "");
});
t("captionFromTemplate", () => {
  assert.deepEqual(A.captionFromTemplate("Radio 99"), { title: "{ten} — Radio 99", tags: "#Radio99" });
  assert.equal(A.captionFromTemplate("  "), null);
  assert.equal(A.captionFromTemplate(null), null);
});

// ---- Định dạng ----
t("clock", () => {
  assert.equal(A.clock(1800), "30:00");
  assert.equal(A.clock(3723), "1:02:03");
  assert.equal(A.clock(450.0125), "7:30");
  assert.equal(A.clock(59.6), "1:00");
  assert.equal(A.clock(0), "0:00");
});
// Làm tròn TỔNG giây TRƯỚC khi tách phút/giờ — 4 ca của yêu cầu + biên.
t("clock: làm tròn giây trước khi tách phút, không bao giờ ra x:60", () => {
  assert.equal(A.clock(59.5), "1:00");
  assert.equal(A.clock(179.99), "3:00");
  assert.equal(A.clock(3599.6), "1:00:00");
  assert.equal(A.clock(0), "0:00");
  assert.equal(A.clock(59.4), "0:59", "dưới 0,5s không nhảy phút");
  assert.equal(A.clock(59.49), "0:59");
  assert.equal(A.clock(119.5), "2:00");
  assert.equal(A.clock(3599.4), "59:59", "chưa đủ 1 giờ → mm:ss");
  assert.equal(A.clock(3599.5), "1:00:00");
  assert.equal(A.clock(3600), "1:00:00");
  assert.equal(A.clock(3723.9), "1:02:04");
  // Đầu vào lạ / âm → "0:00".
  for (const v of [-5, NaN, Infinity, -Infinity, "abc", null, undefined]) {
    assert.equal(A.clock(v), "0:00", `clock(${String(v)})`);
  }
  assert.equal(A.clock("7200"), "2:00:00", "chuỗi số cũng nhận");
  // Quét 0 → 2 giờ, bước 0,01s: không có ":60", phút/giờ ≤ 59, và sai số
  // so với đầu vào không quá nửa giây (làm tròn đúng).
  let n = 0;
  for (let i = 0; i <= 720000; i += 1) {
    const sec = i / 100;
    const out = A.clock(sec);
    assert.ok(!/:60/.test(out) && !/:\d{3}/.test(out), `${sec}s → ${out}`);
    const parts = out.split(":").map(Number);
    const total = parts.reduce((s, p) => s * 60 + p, 0);
    const m = parts.length === 3 ? parts[1] : parts[0];
    assert.ok(parts[parts.length - 1] <= 59 && m <= 59, `${sec}s → ${out}`);
    assert.ok(Math.abs(total - sec) <= 0.5 + 1e-9, `${sec}s → ${out}`);
    n += 1;
  }
  assert.equal(n, 720001);
  // Các mốc chính xác .5 ở mọi phút đầu tiên 10 phút.
  for (let s = 0; s < 600; s += 30) {
    assert.equal(A.clock(s + 59.5), A.clock(s + 60), `mốc ${s + 59.5}s`);
  }
});
// Đồng hồ 1 chữ số thập phân cho ô trim / bảng cue: cùng quy tắc làm tròn trước.
t("clockTenths: làm tròn về 0,1s TRƯỚC khi tách, không ra 00:60.0", () => {
  assert.equal(A.clockTenths(59.96), "01:00.0", "cue 59,96s → 01:00.0, không phải 00:60.0");
  assert.equal(A.clockTenths(3599.96), "1:00:00.0");
  assert.equal(A.clockTenths(0), "00:00.0");
  assert.equal(A.clockTenths(59.94), "00:59.9");
  assert.equal(A.clockTenths(125.47), "02:05.5");
  assert.equal(A.clockTenths(59.949), "00:59.9");
  assert.equal(A.clockTenths(3599.95), "1:00:00.0");
  assert.equal(A.clockTenths(3600.04), "1:00:00.0");
  assert.equal(A.clockTenths(3661.5), "1:01:01.5");
  for (const v of [-5, NaN, Infinity, "abc", undefined]) {
    assert.equal(A.clockTenths(v), "00:00.0", `clockTenths(${String(v)})`);
  }
  // Quét 0 → 2 giờ, bước 0,01s: giây < 60, phút < 60, sai số ≤ nửa 0,1s.
  for (let i = 0; i <= 720000; i += 1) {
    const out = A.clockTenths(i / 100);
    assert.ok(!/60\.0$/.test(out) && !/:60:/.test(out), `${i / 100}s → ${out}`);
    const parts = out.split(":");
    const s = Number(parts[parts.length - 1]);
    const m = Number(parts.length === 3 ? parts[1] : parts[0]);
    const h = parts.length === 3 ? Number(parts[0]) : 0;
    assert.ok(s < 60 && m < 60, `${i / 100}s → ${out}`);
    const tenth = (h * 3600 + m * 60 + s) * 10; // đơn vị 0,1s
    assert.ok(Math.abs(tenth - i / 10) <= 0.5 + 1e-9, `${i / 100}s → ${out}`); // sai số ≤ nửa 0,1s
  }
});
t("num: dấu phẩy và dấu trừ đúng", () => {
  assert.equal(A.num(0.5), "0,5");
  assert.equal(A.num(1), "1");
  assert.equal(A.num(-14), "−14");
  assert.equal(A.num(-14.5), "−14,5");
  assert.equal(A.num(1.25), "1,25");
});
t("pct", () => assert.equal(A.pct(2 / 3), "67%"));
t("sanitizeLocks: bỏ tên lạ, bỏ trùng", () => {
  assert.deepEqual(A.sanitizeLocks(["fit", "fit", "nope", "split", 3]), ["fit", "split"]);
  assert.deepEqual(A.sanitizeLocks(null), []);
});

// ---- Thẻ Tóm tắt tự động ----
const TIKTOK = { id: "tiktok_9x16", label: "TikTok / Reels / Shorts", max: 600, w: 1080, h: 1920 };
const base = {
  audio: 1800, video: { w: 640, h: 360, sec: 3 }, clips: 1, targets: [TIKTOK],
  fitMode: "blur", splitMode: "split", loudnormOn: true, loudnormI: -14, ducking: true, bgm: true,
  fade: 1, xfade: 0.5, transition: "fade", loopX: 0.5, fastWanted: true, quality: "balanced", encoder: "auto",
  overlays: { text: false, sub: false, wm: false }, sub: { on: true, source: "auto", engine: "local" },
  tpl: { name: null, wm: null, caption: null }, locks: [],
};
t("summaryLines: kịch bản audio 30:00 + nền tảng giới hạn 3:00", () => {
  const L = A.summaryLines({ ...base, targets: [{ ...TIKTOK, max: 180 }] });
  const by = Object.fromEntries(L.map((l) => [l.id, l]));
  assert.equal(by.split.text, "Chia 10 phần (audio 30:00 > 3:00)");
  assert.equal(by.fit.text, "Khung: nền mờ (video 16:9 → 9:16)");
  assert.equal(by.loudnorm.text, "Chuẩn hoá âm lượng −14 LUFS");
  assert.equal(by.ducking.text, "Hạ nhạc nền khi có tiếng");
  assert.equal(by.sub.text, "Phụ đề: tự tạo (chạy trên máy bạn)");
  assert.equal(by.loop.text, "Video lặp lại cho đủ audio — crossfade 0,5 giây");
  assert.equal(by.fit.control, "#fit-row");
  assert.equal(by.split.control, "#split-mode");
  assert.equal(by.loudnorm.tab, "mix");
});
t("summaryLines: TikTok 10:00 → 3 phần; không nhạc nền → không dòng ducking", () => {
  const L = A.summaryLines({ ...base, bgm: false, sub: { on: false } });
  const by = Object.fromEntries(L.map((l) => [l.id, l]));
  assert.equal(by.split.text, "Chia 3 phần (audio 30:00 > 10:00)");
  assert.equal(by.ducking, undefined);
  assert.equal(by.sub, undefined);
});
t("summaryLines: nhiều nền tảng → liệt kê số phần của từng nền tảng", () => {
  const X = { id: "x_16x9", label: "X (miễn phí)", max: 140, w: 1280, h: 720, parts: 13 };
  const L = A.summaryLines({ ...base, targets: [{ ...TIKTOK, parts: 3 }, { ...X, label: "X (Twitter)" }] });
  const by = Object.fromEntries(L.map((l) => [l.id, l]));
  assert.equal(by.split.text, "Chia theo nền tảng — TikTok / Reels / Shorts 3 phần · X (Twitter) 13 phần");
  assert.equal(by.split.note, "tự chọn");
  assert.equal(by.split.control, "#split-mode");
  // K2: nhãn đã kèm tên tier (ví dụ trong yêu cầu).
  const L2 = A.summaryLines({ ...base, targets: [
    { id: "tiktok_9x16", label: "TikTok", max: 180, w: 1080, h: 1920, parts: 10 },
    { id: "threads_4x5", label: "Threads", max: 300, w: 1080, h: 1350, parts: 6 },
    X,
  ] });
  assert.equal(L2.find((l) => l.id === "split").text, "Chia theo nền tảng — TikTok 10 phần · Threads 6 phần · X (miễn phí) 13 phần");
  // Nền tảng không vượt giới hạn ghi "1 video".
  const L3 = A.summaryLines({ ...base, audio: 400, targets: [{ ...X, parts: 3 }, { id: "fb_yt_16x9", label: "Facebook / YouTube", max: 0, w: 1920, h: 1080 }] });
  assert.equal(L3.find((l) => l.id === "split").text, "Chia theo nền tảng — X (miễn phí) 3 phần · Facebook / YouTube 1 video");
  // Chưa có kế hoạch của server → ghi ước lượng.
  assert.equal(A.summaryLines({ ...base, targets: [TIKTOK, X] }).find((l) => l.id === "split").note, "tự chọn · ước lượng");
});
// K3: tóm tắt phải dùng giới hạn THEO CHIẾN LƯỢC (planMax), không phải giới
// hạn nền tảng — nếu không sẽ nói "một video" trong khi server chia phần.
t("summaryLines: dùng giới hạn chiến lược target_minutes, không dùng max nền tảng", () => {
  const t = { ...TIKTOK, max: 600, planMax: 300 };
  const split = A.summaryLines({ ...base, audio: 1200, splitStrategy: "target_minutes", targets: [t] })
    .find((l) => l.id === "split");
  assert.equal(split.text, "Chia 4 phần (audio 20:00 > 5:00)");
  const one = A.summaryLines({ ...base, audio: 240, splitStrategy: "target_minutes", targets: [t] })
    .find((l) => l.id === "split");
  assert.equal(one.text, "Một video trọn vẹn (audio 4:00 ≤ giới hạn 5:00)");
  // Nền tảng không giới hạn nhưng chiến lược có mục tiêu → vẫn phải chia.
  const noMax = A.summaryLines({ ...base, audio: 1200, splitStrategy: "target_minutes", targets: [{ ...t, max: 0 }] })
    .find((l) => l.id === "split");
  assert.equal(noMax.text, "Chia 4 phần (audio 20:00 > 5:00)");
});
// Số phần lấy theo kế hoạch của server (/api/split-preview) khi đã có, không theo công thức.
t("summaryLines: dùng số phần của server, ghi ước lượng khi chưa có", () => {
  const server = { ...base, targets: [{ ...TIKTOK, max: 180, parts: 9 }] };
  assert.equal(A.summaryLines(server).find((l) => l.id === "split").text, "Chia 9 phần (audio 30:00 > 3:00)");
  const estCtx = { ...base, targets: [{ ...TIKTOK, max: 180, parts: 10, partsEstimated: true }] };
  const l = A.summaryLines(estCtx).find((x) => x.id === "split");
  assert.equal(l.text, "Chia 10 phần (audio 30:00 > 3:00)");
  assert.equal(l.note, "tự chọn · ước lượng");
  // Đã khoá: không ghi "tự chọn" / "ước lượng".
  const locked = A.summaryLines({ ...estCtx, locks: ["split"] }).find((x) => x.id === "split");
  assert.equal(locked.note, "bạn đã chỉnh — không tự đổi");
  // Trong dung sai (180.4s / 3:00) → trọn vẹn dù đang ở chế độ chia.
  const tol = A.summaryLines({ ...base, audio: 180.4, targets: [{ ...TIKTOK, max: 180, parts: 1 }] });
  assert.equal(tol.find((x) => x.id === "split").text, "Một video trọn vẹn (audio 3:00 ≤ giới hạn 3:00)");
});
t("summaryLines: cắt cụt + khoá", () => {
  const L = A.summaryLines({ ...base, splitMode: "cut", locks: ["split", "loudnorm"], loudnormOn: false });
  const by = Object.fromEntries(L.map((l) => [l.id, l]));
  assert.equal(by.split.text, "Cắt cụt ở 10:00 — mất 67% audio");
  assert.equal(by.split.note, "bạn đã chỉnh — không tự đổi");
  assert.equal(by.loudnorm.text, "Chuẩn hoá âm lượng: tắt");
  assert.equal(by.loudnorm.note, "bạn đã chỉnh — không tự đổi");
});
t("summaryLines: không giới hạn / không video → không dòng tương ứng; phụ đề online; 2 clip", () => {
  const L = A.summaryLines({ ...base, fitMode: "cover", targets: [{ id: "fb_yt_16x9", label: "Facebook / YouTube", max: 0, w: 1920, h: 1080 }],
    sub: { on: true, source: "auto", engine: "online" }, clips: 2, video: { w: 1920, h: 1080, sec: 3600 } });
  const by = Object.fromEntries(L.map((l) => [l.id, l]));
  assert.equal(by.split, undefined);
  assert.equal(by.loop, undefined);
  assert.equal(by.fit.text, "Khung: che lấp (video 16:9 → 16:9)");
  assert.equal(by.sub.text, "Phụ đề: tự tạo (trực tuyến — gửi audio ra ngoài)");
  assert.equal(by.xfade.text, "Chuyển cảnh giữa 2 clip: mờ dần (fade) 0,5 giây");
});
t("summaryLines: phụ đề từ file, chế độ nhanh tự tắt, dòng template", () => {
  const L = A.summaryLines({ ...base, sub: { on: true, source: "file", engine: "local" }, overlays: { wm: true },
    tpl: { name: "Radio 99", wm: "Radio 99", caption: "Radio 99" }, fastWanted: true });
  const by = Object.fromEntries(L.map((l) => [l.id, l]));
  assert.equal(by.sub.text, "Phụ đề: dùng file .srt của bạn");
  assert.equal(by.fast.text, "Chế độ nhanh: tự tắt vì có chữ / phụ đề / watermark");
  assert.equal(by.tplwm.text, "Watermark “Radio 99” lấy từ Template kênh");
  assert.equal(by.tplcap.control, "#cap-title");
});

// ----- K2: giới hạn nền tảng (auto.js) -----
t("K2 effectiveLimitSec: dự án > custom > tier > mặc định", () => {
  const P = {
    max_duration_sec: 600,
    default_tier: "60m",
    recommended_sec: 90,
    tiers: [
      { id: "3m", label: "3 phút", max_sec: 180 },
      { id: "60m", label: "60 phút", max_sec: 3600 },
    ],
  };
  assert.equal(A.effectiveLimitSec(P, {}), 600);
  assert.equal(A.effectiveLimitSec(P, { tier: "3m" }), 180);
  assert.equal(A.effectiveLimitSec(P, { tier: "60m", custom_sec: 30 }), 30);
  assert.equal(A.effectiveLimitSec(P, { custom_sec: 0 }), 0);
  assert.equal(A.effectiveLimitSec(P, { tier: "la" }), 600, "tier lạ → mặc định preset");
  assert.equal(A.effectiveLimitSec(P, { tier: "3m" }, 999), 999, "giới hạn dự án/template thắng");
  assert.equal(A.effectiveLimitSec({}, {}), 0);
  assert.equal(A.effectiveLimitSec({ max_duration_sec: 99999 }, {}), A.MAX_LIMIT_SEC, "chặn trần 86400");
});
t("K2 activeTierLabel + tierShortLabel", () => {
  const P = {
    max_duration_sec: 140,
    default_tier: "free",
    tiers: [
      { id: "free", label: "Miễn phí 2:20", max_sec: 140 },
      { id: "premium_web", label: "Premium web/iOS 4 giờ", max_sec: 14400 },
    ],
  };
  assert.equal(A.activeTierLabel(P, {}), "", "tier mặc định → không nhãn");
  assert.equal(A.activeTierLabel(P, { tier: "free" }), "");
  assert.equal(A.activeTierLabel(P, { tier: "premium_web" }), "Premium web/iOS");
  assert.equal(A.activeTierLabel(P, { custom_sec: 30 }), "tuỳ chọn");
  assert.equal(A.activeTierLabel(P, {}, 12), "tuỳ chọn");
  assert.equal(A.tierShortLabel("Miễn phí 2:20"), "Miễn phí");
  assert.equal(A.tierShortLabel("YouTube chưa xác minh 15 phút"), "YouTube chưa xác minh");
  assert.equal(A.tierShortLabel("3 phút"), "3 phút");
  assert.equal(A.tierShortLabel(""), "");
});
t("K2 limitStale: quá 180 ngày hoặc chưa có", () => {
  const today = new Date(2026, 11, 11); // 11/12/2026 (tháng 0-based)
  assert.equal(A.limitStale(undefined, today), true);
  assert.equal(A.limitStale("2026-12-11", today), false);
  assert.equal(A.limitStale("2026-06-14", today), false, "đúng 180 ngày");
  assert.equal(A.limitStale("2026-06-13", today), true, "181 ngày");
  assert.equal(A.limitStale("11/12/2026", today), true, "sai định dạng");
});

// ----- K3: chiến lược chia + ETA -----
t("K3 splitStrategyLimit: recommended / target_minutes / platform_max", () => {
  const f = A.splitStrategyLimit;
  assert.equal(f("platform_max", null, null, 600), 600);
  assert.equal(f("platform_max", null, 180, 600), 600, "mặc định bỏ qua khuyến nghị");
  assert.equal(f("recommended", null, 180, 1200), 180);
  assert.equal(f("recommended", null, null, 1200), 1200, "không có khuyến nghị → giới hạn nền tảng");
  assert.equal(f("recommended", null, 0, 1200), 1200);
  assert.equal(f("target_minutes", 5, null, 600), 300);
  assert.equal(f("target_minutes", 5, null, 200), 200, "min(N, giới hạn)");
  assert.equal(f("target_minutes", 5, null, 0), 300, "không giới hạn → N");
  assert.equal(f("target_minutes", 5, null, null), 300);
  assert.equal(f("target_minutes", null, null, 600), 0, "chưa nhập N → không chia");
});

t("K3 etaSeconds/etaClock: null khi chưa đủ dữ liệu", () => {
  assert.equal(A.etaSeconds(0, 0), null, "0%");
  assert.equal(A.etaSeconds(10, 0.02), null, "< 3%");
  assert.equal(A.etaSeconds(10, 0.999), null, "gần xong");
  assert.equal(A.etaSeconds(60, 0.5), 60, "50% sau 60s → còn 60s");
  assert.equal(A.etaSeconds(90, 0.75), 30);
  assert.equal(A.etaClock(20), "< 1 phút");
  assert.equal(A.etaClock(45 * 60), "45 phút");
  assert.equal(A.etaClock(90 * 60), "1 giờ 30 phút");
});

const ok = process.exitCode ? "MỘT SỐ TEST FAIL" : "PASS";
process.stdout.write(`${ok}: ${n} test auto.js\n`);
