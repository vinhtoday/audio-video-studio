#!/usr/bin/env python3
"""Kiểm tra CLI batch, âm lượng và dữ liệu nguồn bằng FFmpeg thật. Không cần server."""

import argparse
import json
import os
from pathlib import Path
import signal
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent.parent
DEFAULT = ROOT / "target" / "release" / ("radio-video-merger.exe" if os.name == "nt" else "radio-video-merger")


def ffmpeg(*args):
    return subprocess.run(["ffmpeg", "-nostdin", "-hide_banner", *args],
                          check=True, capture_output=True, timeout=45)


def probe(path):
    data = subprocess.check_output(["ffprobe", "-v", "error", "-of", "json",
                                    "-show_entries", "stream=codec_type,channels,sample_rate:format=duration",
                                    path], timeout=15)
    return json.loads(data)


def loudness(path):
    log = ffmpeg("-i", path, "-af", "loudnorm=print_format=json", "-f", "null", "-").stderr
    report, _ = json.JSONDecoder().raw_decode(log[log.rindex(b"{"):].decode())
    return float(report["input_i"])


def exercise(binary, tmp):
    env = dict(os.environ, RVM_DATA_DIR=str(tmp / "real-library"), RVM_MAX_JOBS="2")
    out = tmp / "Đầu ra"

    def cli(*args, code=0):
        result = subprocess.run([binary, *args, "--json", "--quiet"], cwd=tmp,
                                env=env, capture_output=True, timeout=120)
        assert result.returncode == code, (args, result.returncode, result.stdout, result.stderr[-2000:])
        events = [json.loads(line) for line in result.stdout.splitlines()]
        assert not list(out.glob(".rvm-cli-*")), list(out.iterdir())
        assert not (tmp / "real-library").exists()
        if args[0] == "batch":
            assert events[-1]["event"] == "batch_end" and events[-1]["exit_code"] == code, events
            assert all("index" in event for event in events[:-1]), events
        return events

    def project(name, source, video=False, precise=True):
        inputs = {"audios": [{"path": source}]}
        options = {
            "presets": [{"id": "audio_only"}], "output_name": "Tập 1", "fade_out": 0,
            "mix": {"loudnorm": True, "loudnorm_precise": precise, "loudnorm_i": -16},
            "caption": {"enabled": True, "title": "Bản xuất {ten}"},
        }
        if video:
            inputs["videos"] = [{"path": "clip.mp4"}]
            options["presets"].append({"id": "original"})
            options.update(encoder="cpu", quality="fast", loop_crossfade_sec=0)
        doc = {"version": 1, "inputs": inputs, "options": options, "outputs": "ignored"}
        (tmp / name).write_text(json.dumps(doc, ensure_ascii=False), encoding="utf-8")
        return name

    # Trùng tên trung gian. Dùng nguồn 48 kHz mono để kiểm cả chuyển rate và stereo.
    radio = tmp / "audio_mix.wav"
    ffmpeg("-f", "lavfi", "-i", "sine=frequency=997:sample_rate=48000:duration=4", radio)
    ffmpeg("-f", "lavfi", "-i", "anullsrc=r=44100:cl=stereo", "-t", "1.5", tmp / "silent.wav")
    ffmpeg("-f", "lavfi", "-i", "color=c=blue:s=160x120:r=25:d=1",
           "-c:v", "libx264", "-pix_fmt", "yuv420p", tmp / "clip.mp4")
    original = radio.read_bytes()
    (tmp / "bad.wav").write_bytes(b"not media")
    tone = project("Tập=1.json", radio.name)
    silent = project("silent.json", "silent.wav")
    bad = project("bad.json", "bad.wav")
    video = project("video.json", radio.name, True)

    events = cli("batch", tone, bad, video, "--dry-run", "--out", out, code=1)
    assert [e["index"] for e in events if e["event"] == "plan"] == [1, 3], events
    assert events[-1]["dry_run"] and events[-1]["outputs"] == 0 and not out.exists()
    events = cli("batch", "missing.json", tone, "--fail-fast", "--out", out, code=1)
    assert events[-1]["skipped"] == 1 and not out.exists()
    events = cli("batch", tone, "--out", radio, code=2)
    assert events[-1]["failed"] == 1 and events[-1]["outputs"] == 0

    out.mkdir()
    (out / "Tập 1.txt").write_bytes(b"keep")
    events = cli("batch", tone, bad, silent, video, "--out", out, code=1)
    assert [e["exit_code"] for e in events if e["event"] == "project_end"] == [0, 1, 0, 0], events
    assert events[-1] == {"event": "batch_end", "total": 4, "succeeded": 3, "failed": 1,
                          "skipped": 0, "outputs": 4, "exit_code": 1, "dry_run": False}
    paths = [Path(e["file"]) for e in events if e["event"] == "output"]
    assert len(set(paths)) == 4 and all(p.is_file() and p.parent == out for p in paths), paths
    assert all(p.with_suffix(".txt").is_file() for p in paths)
    assert (out / "Tập 1.txt").read_bytes() == b"keep"
    assert paths[:2] == [out / "Tập 1 (2).mp3", out / "Tập 1 (3).mp3"]
    assert radio.read_bytes() == original and not (tmp / "ignored").exists()

    audio = probe(paths[0])
    assert audio["streams"] == [{"codec_type": "audio", "sample_rate": "44100", "channels": 2}], audio
    assert abs(float(audio["format"]["duration"]) - 4) < 0.1
    level = loudness(paths[0])
    assert abs(level + 16) < 0.6, level
    # Một số FFmpeg cho NaN ở đoạn im ngắn, đổi s16 thành -32768 (DC).
    # Đọc mẫu PCM của MP3 thật, không chỉ so mã thoát hoặc metadata.
    simple = project("single-pass.json", "silent.wav", precise=False)
    one_pass = cli("batch", simple, "--out", out)
    second = next(e["file"] for e in one_pass if e["event"] == "output")
    for path in (paths[1], second):
        samples = ffmpeg("-i", path, "-f", "s16le", "-").stdout
        assert samples and not any(samples), path
    movie = probe(next(p for p in paths if p.suffix == ".mp4"))
    assert {s["codec_type"] for s in movie["streams"]} == {"audio", "video"}, movie
    assert abs(float(movie["format"]["duration"]) - 4) < 0.15, movie

    events = cli("batch", video, "--out", out, "--preset=audio_only")
    assert events[-1]["outputs"] == 1 and events[-1]["succeeded"] == 1
    events = cli("render", tone, "--out", out)
    assert all("index" not in e for e in events)
    progress = [e["percent"] for e in events if e["event"] == "progress"]
    assert progress == sorted(set(progress)) and progress[-1] == 100
    assert events[-1] == {"event": "done"}
    print(f"PASS batch, CLI, MP3 {level:.2f} LUFS, silence, MP4, no overwrite")

    if os.name == "posix":
        # Gửi SIGINT khi vừa vào vòng theo dõi. Không bắt đầu dự án thứ hai.
        with subprocess.Popen([binary, "batch", video, tone, "--out", out, "--json", "-q"],
                              cwd=tmp, env=env, stdout=subprocess.PIPE) as proc:
            for line in proc.stdout:
                if json.loads(line)["event"] == "progress":
                    proc.send_signal(signal.SIGINT)
                    break
            rest, _ = proc.communicate(timeout=30)
            assert proc.returncode == 130, (proc.returncode, rest)
            assert json.loads(rest.splitlines()[-1])["skipped"] == 1
        assert not list(out.glob(".rvm-cli-*"))
        print("PASS SIGINT")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", default=DEFAULT, type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="rvm-batch-") as work:
        exercise(args.bin.resolve(), Path(work))
