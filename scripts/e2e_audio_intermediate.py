#!/usr/bin/env python3
"""Thử nghiệm codec TRUNG GIAN của bước ghép/trim (K4): aac (cách cũ) so với
flac / wav. Đo thật bằng FFmpeg + CLI của app, không cần server.

Chuỗi của app khi có nhiều audio (hoặc trim): nguồn → [0] ghép/trim ra file
trung gian → pass cuối nén AAC/MP3. Cách cũ ghi bước [0] bằng AAC 192k nên
lần nén cuối là thế hệ lossy thứ hai (nguồn MP3 đã là thế hệ thứ nhất).

Thước đo (đề bài audit mục 5): sai lệch thời gian, loudness (I), true peak,
"chất lượng nghe" (SNR của bản cuối so với tín hiệu GỐC không nén — cao hơn là
gần nguồn hơn), tốc độ và dung lượng file trung gian.

Dùng: python3 scripts/e2e_audio_intermediate.py [--bin <đường dẫn exe>] [--json out.json]
"""

import argparse
import json
import math
import os
import re
import subprocess
import sys
import tempfile
import time
import wave
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parent.parent
DEFAULT = ROOT / "target" / "release" / ("radio-video-merger.exe" if os.name == "nt" else "radio-video-merger")
SR = 44100
SECONDS = 120  # độ dài chương trình thử nghiệm
VARIANTS = ["aac", "flac", "wav"]


def run(*args, timeout=300):
    return subprocess.run(args, check=True, capture_output=True, timeout=timeout)


def ffmpeg(*args):
    return run("ffmpeg", "-nostdin", "-hide_banner", *args)


def decode(path):
    """Decode một file audio về float stereo 44,1 kHz (mảng [N, 2])."""
    raw = ffmpeg("-i", str(path), "-f", "f32le", "-ac", "2", "-ar", str(SR), "-").stdout
    return np.frombuffer(raw, dtype=np.float32).reshape(-1, 2)


def duration(path):
    data = subprocess.check_output(["ffprobe", "-v", "error", "-of", "json", "-show_entries", "format=duration", str(path)])
    return float(json.loads(data)["format"]["duration"])


def loudness(path):
    """(I LUFS, true peak dBTP) qua ebur128 — tóm tắt ffmpeg in ra stderr."""
    proc = subprocess.run(["ffmpeg", "-nostdin", "-hide_banner", "-i", str(path), "-af", "ebur128=peak=true", "-f", "null", "-"],
                          capture_output=True, text=True, timeout=300)
    tail = proc.stderr[proc.stderr.rfind("Summary:"):]
    integrated = re.search(r"I:\s+(-?[\d.]+) LUFS", tail)
    peak = re.search(r"Peak:\s+(-?[\d.]+) dBFS", tail)
    return float(integrated.group(1)), float(peak.group(1))


def snr_db(reference, signal, search=3000):
    """SNR (dB) của `signal` so với `reference` sau khi dịch integer-sample cho
    trùng mốc decode (encoder delay). Cao hơn = giống tín hiệu gốc hơn."""
    n = min(len(reference), len(signal))
    ref, sig = reference[:n], signal[:n]
    window = slice(int(0.5 * SR), int(2.5 * SR))  # 2 giây để tìm mốc
    b = sig[window]
    norm_b = np.linalg.norm(b)

    def score_at(lag):
        a = ref[window.start + lag:window.stop + lag]
        if len(a) != len(b):
            return -1.0
        return float(np.dot(a.ravel(), b.ravel()) / (np.linalg.norm(a) * norm_b + 1e-12))

    # Tìm mốc thô (bước 8 mẫu) rồi tinh trong ±8 — nhanh hơn quét từng mẫu.
    coarse = max(range(-search, search + 1, 8), key=score_at)
    lag = max(range(coarse - 8, coarse + 9), key=score_at)
    n = min(len(ref), len(sig) - lag)
    ref, sig = ref[:n], sig[lag:lag + n] if lag >= 0 else sig[:n]
    if lag < 0:
        ref, sig = ref[-lag:], sig[:n + lag]
    noise = sig - ref
    return 10 * math.log10(float(np.sum(ref * ref)) / (float(np.sum(noise * noise)) + 1e-20))


def make_program(path):
    """Chương trình thử nghiệm: nhạc (hợp âm rung + trống), tiếng nói giả
    (ồn theo formant, bao âm tiết) và sàn ồn — stereo 44,1 kHz, 120 giây."""
    t = np.arange(SECONDS * SR) / SR
    rng = np.random.default_rng(7)
    music = np.zeros_like(t)
    for freq in (110.0, 164.81, 220.0, 329.63):  # A2 E3 A3 E4
        vibrato = 0.3 * np.sin(2 * np.pi * 0.5 * t)  # rung 0,5 Hz
        music += 0.16 * np.sin(2 * np.pi * freq * t + vibrato)
    beat = np.zeros_like(t)
    for start in np.arange(0, SECONDS, 0.5):  # trống mỗi 0,5 s
        i = int(start * SR)
        n = int(0.08 * SR)
        env = np.exp(-np.linspace(0, 8, n))
        beat[i:i + n] += 0.5 * env * np.sin(2 * np.pi * 70 * np.arange(n) / SR)
    speech = np.zeros_like(t)
    for start in np.arange(0.2, SECONDS, 0.32):  # âm tiết ~3 / s
        i = int(start * SR)
        n = min(int(rng.uniform(0.12, 0.26) * SR), len(t) - i)
        env = np.sin(np.linspace(0, np.pi, n)) ** 1.5
        formant = rng.choice([180.0, 620.0, 1150.0, 2400.0])  # ~ô / a / i
        base = rng.uniform(105, 150)  # cao độ người nói
        voice = np.sin(2 * np.pi * base * np.arange(n) / SR)
        voice += 0.5 * np.sin(2 * np.pi * base * 2 * np.arange(n) / SR)
        speech[i:i + n] += 0.42 * env * voice * (0.6 + 0.4 * np.sin(2 * np.pi * formant * np.arange(n) / SR))
    speech += 0.012 * rng.standard_normal(len(t))  # hơi thở / sàn ồn
    mono = 0.75 * speech + 0.30 * music + 0.18 * beat + 0.001 * rng.standard_normal(len(t))
    stereo = np.stack([mono, 0.96 * mono + 0.04 * np.roll(mono, 37)], axis=1)  # hơi lệch kênh
    peak = np.abs(stereo).max()
    stereo = (stereo / peak * 0.85).astype(np.float32)
    with wave.open(str(path), "wb") as w:
        w.setnchannels(2)
        w.setsampwidth(2)
        w.setframerate(SR)
        w.writeframes((stereo * 32767).astype(np.int16).tobytes())


def merge_command(parts, out, kind):
    """Đúng lệnh của app (ffmpeg::build_audio_merge_args_with) — chỉ để đo
    dung lượng + thời gian của bước [0] với từng codec."""
    args = ["ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error"]
    for p in parts:
        args += ["-i", str(p)]
    flt = "".join(f"[{i}:a]aresample=44100,aformat=channel_layouts=stereo[a{i}];" for i in range(len(parts)))
    labels = "".join(f"[a{i}]" for i in range(len(parts)))
    flt += f"{labels}concat=n={len(parts)}:v=0:a=1[aout]"
    args += ["-filter_complex", flt, "-map", "[aout]"]
    args += {"flac": ["-c:a", "flac"], "wav": ["-c:a", "pcm_s16le"], "aac": ["-c:a", "aac", "-b:a", "192k"]}[kind]
    args += ["-y", str(out)]
    return args


def project(tmp, name, parts, intermediate=None):
    options = {"presets": [{"id": "audio_only"}], "fade_out": 0, "output_name": "xuat"}
    if intermediate:
        options["audio_intermediate"] = intermediate
    doc = {"version": 1, "inputs": {"audios": [{"path": p} for p in parts]}, "options": options}
    path = tmp / name
    path.write_text(json.dumps(doc, ensure_ascii=False), encoding="utf-8")
    return path


def cli_median(binary, project_path, out, runs=3):
    """Thời gian chạy (s) của `render` — trung vị của `runs` lần."""
    times = []
    for k in range(runs):
        dest = out / f"run{k}"
        dest.mkdir(parents=True)
        t0 = time.perf_counter()
        run(binary, "render", str(project_path), "--out", str(dest), "--quiet", timeout=600)
        times.append(time.perf_counter() - t0)
    return sorted(times)[len(times) // 2], dest


def exercise(binary, tmp):
    original = tmp / "original.wav"
    make_program(original)
    # Nguồn thật của người dùng thường đã nén: MP3 128k rồi cắt 3 đoạn.
    source = tmp / "source.mp3"
    ffmpeg("-i", str(original), "-c:a", "libmp3lame", "-b:a", "128k", "-y", str(source))
    # Ba "băng ghi" riêng: cắt WAV gốc thành 3 đoạn liền kề (0–40, 40–80,
    # 80–120 s), mỗi đoạn nén MP3 128k MỘT lần (cùng thế hệ nén với nguồn).
    parts = []
    for i, start in enumerate([0, 40, 80]):
        part = tmp / f"phan{i + 1}.mp3"
        ffmpeg("-ss", str(start), "-t", "40", "-i", str(original), "-c:a", "libmp3lame", "-b:a", "128k", "-y", str(part))
        parts.append(part)
    total = sum(duration(p) for p in parts)
    print(f"Nguồn: MP3 128k {SECONDS}s, 3 đoạn ghép lại = {total:.2f}s")

    truth = decode(original)
    results = {}

    def measure(tag, final):
        sig = decode(final)
        integrated, peak = loudness(final)
        results[tag] = {
            "duration": duration(final),
            "lufs_i": integrated,
            "true_peak_dbtp": peak,
            "snr_vs_original_db": snr_db(truth, sig),
        }

    measure("nguồn MP3 128k", source)

    # Bước [0] thuần: dung lượng + thời gian ghép theo từng codec.
    merges = {}
    for kind in VARIANTS:
        out = tmp / f"merged.{kind}"
        times = []
        for _ in range(3):  # trung vị 3 lần — lần đầu gồm cả khởi động ffmpeg
            t0 = time.perf_counter()
            run(*merge_command(parts, out, kind), timeout=600)
            times.append(time.perf_counter() - t0)
        merges[kind] = {"bytes": out.stat().st_size, "seconds": sorted(times)[1], "duration": duration(out)}
    print("Bước ghép [0]: " + " · ".join(f"{k} {v['bytes'] / 1e6:.1f} MB / {v['seconds']:.2f}s" for k, v in merges.items()))

    # Đường không ghép (1 file) = mốc so sánh: chỉ 2 thế hệ nén (nguồn → cuối).
    ref_json = project(tmp, "ref.json", [source.name])
    out = tmp / "out-ref"
    ref_time, dest = cli_median(binary, ref_json, out)
    measure("1 file, không ghép (mốc)", dest / "xuat.mp3")
    results["1 file, không ghép (mốc)"]["cli_seconds"] = ref_time

    for kind in VARIANTS:
        json_path = project(tmp, f"ghep-{kind}.json", [p.name for p in parts], kind)
        cli_time, dest = cli_median(binary, json_path, tmp / f"out-{kind}")
        final = dest / "xuat.mp3"
        measure(f"ghép {kind}", final)
        results[f"ghép {kind}"]["cli_seconds"] = cli_time
        results[f"ghép {kind}"]["intermediate"] = merges[kind]

    # Cô lập tác động của codec trung gian: so bản cuối với bản GHÉP LÝ TƯỞNG
    # (cùng 3 đoạn, ghép bằng WAV không nén) — khác biệt chỉ còn do bước [0]
    # (và lần nén cuối, như nhau ở mọi biến thể).
    ideal = decode(tmp / "merged.wav")
    for kind in VARIANTS:
        dest = tmp / f"out-{kind}" / "run0"
        results[f"ghép {kind}"]["snr_vs_ideal_merge_db"] = snr_db(ideal, decode(dest / "xuat.mp3"))
    print("\nSNR so với bản ghép lý tưởng (chỉ tác động của codec trung gian): " + " · ".join(
        f"{kind} {results[f'ghép {kind}']['snr_vs_ideal_merge_db']:.2f} dB" for kind in VARIANTS))
    ref = results["1 file, không ghép (mốc)"]
    header = f"{'đường':30} {'thời lượng':>10} {'I (LUFS)':>9} {'TP (dBTP)':>10} {'SNR/số gốc':>11} {'SNR/lý tưởng':>13} {'CLI (s)':>8} {'file tạm MB':>12}"
    print("\n" + header)
    print("-" * len(header))
    for tag, r in results.items():
        tmp_mb = r.get("intermediate", {}).get("bytes", 0) / 1e6
        ideal_snr = r.get("snr_vs_ideal_merge_db")
        print(f"{tag:30} {r['duration']:9.2f}s {r['lufs_i']:8.1f} {r['true_peak_dbtp']:9.1f} {r['snr_vs_original_db']:9.2f} dB "
              f"{(f'{ideal_snr:11.2f} dB' if ideal_snr is not None else '            -')} {r.get('cli_seconds', float('nan')):8.2f} {tmp_mb:12.1f}")
    print("\nΔ so với mốc (1 file): " + " · ".join(
        f"{k}: I {results[f'ghép {k}']['lufs_i'] - ref['lufs_i']:+.2f} LU, TP {results[f'ghép {k}']['true_peak_dbtp'] - ref['true_peak_dbtp']:+.2f} dB, "
        f"SNR {results[f'ghép {k}']['snr_vs_original_db'] - ref['snr_vs_original_db']:+.2f} dB"
        for k in VARIANTS))
    return results


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--bin", default=DEFAULT, type=Path)
    parser.add_argument("--json", type=Path, help="ghi kết quả đo sang file JSON")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="rvm-audio-int-") as work:
        res = exercise(args.bin.resolve(), Path(work))
    if args.json:
        args.json.write_text(json.dumps(res, ensure_ascii=False, indent=2), encoding="utf-8")
        print(f"Đã ghi {args.json}")
    print("PASS đo codec trung gian")
