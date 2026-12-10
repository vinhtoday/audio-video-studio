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
t("decideSplit: audio vượt giới hạn mới chia", () => {
  assert.equal(A.decideSplit(1800, 600), "split");
  assert.equal(A.decideSplit(600, 600), "cut");
  assert.equal(A.decideSplit(1800, 0), "cut");
  assert.equal(A.decideSplit(0, 600), "cut");
});
t("cắt cụt: mất bao nhiêu, bao giờ phải hỏi lại (> 20%)", () => {
  assert.ok(Math.abs(A.cutLostRatio(1800, 600) - 2 / 3) < 1e-12);
  assert.equal(A.needsCutConfirm(1800, 600), true);
  assert.equal(A.needsCutConfirm(601, 600), false);
  assert.equal(A.needsCutConfirm(700, 600), false); // mất 14,3%
  assert.equal(A.needsCutConfirm(751, 600), true); // mất 20,1%
  assert.equal(A.needsCutConfirm(1800, 0), false);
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
  assert.equal(A.needsLoop(1800, 1800.02), false);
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
t("summaryLines: nhiều giới hạn khác nhau ghi rõ giới hạn chặt nhất", () => {
  const L = A.summaryLines({ ...base, targets: [TIKTOK, { id: "x_16x9", label: "X (Twitter)", max: 140, w: 1280, h: 720 }] });
  const by = Object.fromEntries(L.map((l) => [l.id, l]));
  assert.equal(by.split.text, "Chia 13 phần (audio 30:00 > 2:20)");
  assert.match(by.split.note, /X \(Twitter\)/);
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

const ok = process.exitCode ? "MỘT SỐ TEST FAIL" : "PASS";
process.stdout.write(`${ok}: ${n} test auto.js\n`);
