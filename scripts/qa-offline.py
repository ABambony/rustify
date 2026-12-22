#!/usr/bin/env python3
"""Ordinary files, DSP, queue, preferences and UI-state QA; no account/provider calls."""
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import wave
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CARGO = ["cargo", "+" + os.environ.get("RUST_QA_TOOLCHAIN", "1.100.1")]
CASES = [
    ("DSP", "rustify-audio", ["--lib"], "eq::tests::", 11, False),
    ("Spectrum", "rustify-audio", ["--lib"], "spectrum::tests::locates_antiphase_tone_and_sleeps_when_hidden", 1, False),
    ("Vorbis container pages", "rustify-audio", ["--lib"], "ogg::tests::bounds_include_full_last_page", 1, False),
    ("Vorbis identifier", "rustify-audio", ["--lib"], "ogg::tests::reads_vorbis_ident_info", 1, False),
    ("WAV packet seeking", "rustify-audio", ["--lib"], "local::tests::packet_seek_and_rewind_after_eof", 1, False),
    ("WAV sample order", "rustify-audio", ["--lib"], "local::tests::full_decode_preserves_packet_boundaries", 1, False),
    ("Six ordinary file formats", "rustify-audio", ["--lib"], "local::tests::local_streams", 1, True),
    ("Local registry", "rustify-core", ["--lib"], "local_files::tests::", 2, False),
    *[(f"Queue: {name}", "rustify-player", ["--lib"], f"tests::{name}", 1, False) for name in [
        "blocked_artists_are_skipped_everywhere", "dj_auto_skip_applies_to_start_paging_and_rewind",
        "dj_pages_keep_order_and_restore_playback_options", "context_next_previous_and_repeat",
        "user_queue_wins_over_context", "shuffle_visits_every_track_once", "select_upcoming_user_and_context",
        "autoplay_continues_after_context_end", "shuffle_then_autoplay_keeps_context_order_intact",
        "select_upcoming_autoplay_track",
    ]],
    ("Settings and route model", "rustify", ["--bin", "Rustify"], "model::tests::", 6, False),
    ("Equalizer settings", "rustify", ["--bin", "Rustify"], "equalizer::tests::", 4, False),
    ("CSS parsing and hot reload", "rustify", ["--bin", "Rustify"], "css::tests::", 4, False),
    ("Local UI presentation model", "rustify", ["--bin", "Rustify"], "ui_kit::tests::", 3, False),
    ("Playback display state", "rustify", ["--bin", "Rustify"], "playback::tests::", 4, False),
    ("Duplicate row order", "rustify", ["--bin", "Rustify"], "changes::tests::moving_duplicates_uses_row_ids", 1, False),
]
if sys.platform == "win32":
    CASES.append(("Native video layout arithmetic", "rustify", ["--bin", "Rustify"], "native::padded_frames", 1, False))


def run(args, env, *, expected=0, seconds=120, echo=True):
    result = subprocess.run(
        args, cwd=ROOT, env=env, text=True, encoding="utf-8", errors="replace",
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=seconds, check=False,
    )
    if echo or result.returncode != expected:
        print(result.stdout, end="")
    if result.returncode != expected:
        raise RuntimeError(f"exit {result.returncode}, expected {expected}: {args[0]} {args[1]}")
    return result.stdout


def fixtures(tmp, env):
    src = tmp / "local.wav"
    ffmpeg = shutil.which("ffmpeg")
    if not ffmpeg:
        raise RuntimeError("FFmpeg required to generate ordinary audio fixtures")
    common = [ffmpeg, "-hide_banner", "-loglevel", "error", "-nostdin", "-y"]
    run(common + ["-f", "lavfi", "-i", "sine=frequency=997:sample_rate=44100:duration=5",
                  "-ac", "2", "-c:a", "pcm_s16le", str(src)], env)
    formats = {"flac": "flac", "ogg": "libvorbis", "mp3": "libmp3lame", "m4a": "aac", "aac": "aac"}
    for ext, codec in formats.items():
        run(common + ["-i", str(src), "-map_metadata", "-1", "-c:a", codec, str(tmp / f"local.{ext}")], env)
    return len(formats) + 1


def assert_test_case(case, env, target):
    label, package, component, name, wanted, ignored = case
    print(f"\n--- {label} ---", flush=True)
    args = CARGO + ["test", "--locked", "--offline", "--target-dir", str(target), "-p", package, *component, name, "--"]
    if wanted == 1:
        args += ["--exact"]
    if ignored:
        args += ["--ignored"]
    out = run(args, env, seconds=1600)
    found = re.findall(r"^test result: ok\. (\d+) passed; 0 failed", out, re.M)
    if found != [str(wanted)]:
        raise RuntimeError(f"expected exactly {wanted} passed tests, got {found}")
    return wanted


def sample_file(path):
    with wave.open(str(path), "wb") as f:
        f.setnchannels(1)
        f.setsampwidth(2)
        f.setframerate(8000)
        f.writeframes(b"".join(struct.pack("<h", i * 97 - 7700) for i in range(160)))


def local_cli(tmp, env, target):
    print("\n--- Actual local-only CLI entry points ---", flush=True)
    run(CARGO + ["build", "--locked", "--offline", "--target-dir", str(target),
                 "-p", "rustify-cli", "--bin", "rustify-cli"], env, seconds=1600)
    cli = target / "debug" / ("rustify-cli.exe" if sys.platform == "win32" else "rustify-cli")
    profile = tmp / "local-profile"
    profile.mkdir()
    child_env = dict(env, HOME=str(profile), USERPROFILE=str(profile), APPDATA=str(profile), LOCALAPPDATA=str(profile),
                     XDG_DATA_HOME=str(profile), XDG_CONFIG_HOME=str(profile), XDG_CACHE_HOME=str(profile),
                     TEMP=str(profile), TMP=str(profile), TMPDIR=str(profile))
    for key in list(child_env):
        if key.upper().startswith(("SPOTIFY", "RUSTIFY_TOKEN", "RUSTIFY_SESSION")):
            del child_env[key]
    if sys.platform == "darwin":
        path = profile / "Library" / "Application Support" / "rustify"
    else:
        path = profile / "rustify"
    registry = path / "local_files.json"
    music = tmp / "library"
    limit = 1024
    for i in range(limit):
        directory = music / f"album-{i // 64}"
        directory.mkdir(parents=True, exist_ok=True)
        sample_file(directory / f"QA Ärtist - Tone {i:04d}.WAV")
    (music / "not-music.txt").write_text("ignore", encoding="utf-8")
    before = run([str(cli), "local-list"], child_env)
    if "local files: 0" not in before:
        raise RuntimeError("fresh isolated library was not empty")
    run([str(cli), "local-scan", str(music), str(music / "album-0")], child_env, seconds=90)
    scanned = json.loads(registry.read_text(encoding="utf-8"))
    if len(scanned) != limit or len({f["uri"] for f in scanned}) != limit or any(
        f["artist"] != "QA Ärtist" or f["duration_ms"] != 20 or not f["title"].startswith("Tone ") for f in scanned
    ):
        raise RuntimeError("local scan lost/doubled files, duration, or Unicode metadata")
    before = registry.read_bytes()
    run([str(cli), "local-scan", str(music)], child_env, seconds=90)
    if registry.read_bytes() != before:
        raise RuntimeError("repeat scan changed a stable registry")
    run([str(cli), "local-scan", str(music / "missing")], child_env, expected=1)
    if registry.read_bytes() != before:
        raise RuntimeError("failed scan modified the preexisting library")
    facts = {
        "wav": (44100, 2), "flac": (44100, 2), "ogg": (44100, 2),
        "mp3": (44100, 2), "m4a": (44100, 2), "aac": (44100, 2),
    }
    for ext, (rate, channels) in facts.items():
        line = run([str(cli), "decode-any", str(tmp / f"local.{ext}")], child_env)
        match = re.search(r"decoded sample_rate=(\d+) channels=(\d+) frames=(\d+) duration_ms=(\d+)", line)
        if not match or tuple(map(int, match.groups()[:2])) != (rate, channels):
            raise RuntimeError(f"{ext} decoded with unexpected format")
        if not 218000 <= int(match.group(3)) <= 224000 or not 4900 <= int(match.group(4)) <= 5100:
            raise RuntimeError(f"{ext} decoded with implausible sample count/duration")
    corrupt = tmp / "garbage.wav"
    corrupt.write_bytes(b"not audio\x00" * 3)
    run([str(cli), "decode-any", str(corrupt)], child_env, expected=1)
    run([str(cli), "decode-any", str(tmp / "absent.wav")], child_env, expected=1)
    print(f"PASS: actual local CLI: {limit} ordinary files, overlapping folders, Unicode, rescan, missing folder; 6 decoded formats and 2 rejected inputs.")


def main():
    os.chdir(ROOT)
    env = dict(os.environ, CARGO_NET_OFFLINE="true", CARGO_TERM_COLOR="never")
    target = Path(os.environ.get("CARGO_TARGET_DIR", str(ROOT / "target"))).resolve()
    failures, count = [], 0
    with tempfile.TemporaryDirectory(prefix="rustify-offline-qa-") as name:
        tmp = Path(name)
        env.update(RUSTIFY_RAM_DIR=name, TMPDIR=name, TEMP=name, TMP=name)
        try:
            print(f"Synthetic formats generated: {fixtures(tmp, env)}", flush=True)
        except (RuntimeError, subprocess.TimeoutExpired, OSError) as error:
            failures.append(f"fixture encoder: {error}")
        for case in CASES:
            if case[-1] and any(x.startswith("fixture encoder:") for x in failures):
                continue
            try:
                count += assert_test_case(case, env, target)
            except (RuntimeError, subprocess.TimeoutExpired, OSError) as error:
                failures.append(f"{case[0]}: {error}")
        if not any(x.startswith("fixture encoder:") for x in failures):
            try:
                local_cli(tmp, env, target)
            except (RuntimeError, subprocess.TimeoutExpired, OSError, ValueError) as error:
                failures.append(f"local CLI: {error}")
        print("\n--- Audio lint ---", flush=True)
        try:
            run(CARGO + ["clippy", "--locked", "--offline", "--target-dir", str(target),
                         "-p", "rustify-audio", "--lib", "--", "-D", "warnings"], env, seconds=600)
        except (RuntimeError, subprocess.TimeoutExpired, OSError) as error:
            failures.append(f"audio clippy (-D warnings): {error}")
    print(f"\nRust tests in successful suites: {count}. Failed phases: {len(failures)}.")
    for failure in failures:
        print(f"FAIL: {failure}")
    return int(bool(failures))


if __name__ == "__main__":
    raise SystemExit(main())
