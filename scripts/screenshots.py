#!/usr/bin/env python3
"""Build every example app for a platform, run it and screenshot it.

Usage:
    python scripts/screenshots.py android [--build-only] [--abi x86_64]
    python scripts/screenshots.py ios [--build-only]
    python scripts/screenshots.py linux|windows|macos [--build-only]
    python scripts/screenshots.py android --examples counter,scroll

Each example is a `cargo incular` app under examples/<name>/ (package
`incular-<name>-example`, binary `<name>`). Android and iOS go through
`cargo incular` (tools/incular-cli): `cargo-incular build|run <platform> -p
<package>`, with the mobile features from the example's Incular.toml, which
needs a booted emulator or simulator to run. Desktop platforms build the
examples with Cargo in one invocation, run each on
this machine and capture only that example's window: `xdotool` and
ImageMagick's `import` and `identify` on the X display in `$DISPLAY` (Xvfb in CI) for Linux,
`PrintWindow` from PowerShell on Windows, `screencapture -l` on macOS (which
needs `swiftc` and the Screen Recording permission). Browser screenshots come
from scripts/web-smoke.py. By default the apps run one at a time. Use
--displays :99 :100 on Linux with separate X servers, or --jobs 2 on Windows
to capture two windows concurrently.

An example fails when it exits, shows a blank window, panics or logs an error
report of the framework. Without `--release` the framework also checks its
debug assertions and reports layouts that overflow.

Screenshots and logs land in `--out` (default
target/incular/screenshots/<platform>). Every example is attempted; the exit
status is non-zero when any failed, and a Markdown summary is appended to
$GITHUB_STEP_SUMMARY when it is set.
"""

from __future__ import annotations

import argparse
import functools
import json
import os
import subprocess
import sys
import tempfile
import time
import tomllib
import zlib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PLATFORMS = ("android", "ios", "linux", "macos", "windows")
DESKTOP = {"linux", "windows", "macos"}
# Desktop captures cover only the example's own window, never the rest of the
# screen: run locally, a whole-screen grab would record whatever else is open.
#
# PowerShell that saves the main window of process $env:APP_PID to $env:PNG.
# PrintWindow with PW_RENDERFULLCONTENT reads the window's own surface, so
# windows covering it do not leak into the image.
WINDOWS_CAPTURE = r"""
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class IncularCapture {
    public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr window, IntPtr dc, uint flags);
}
'@
[IncularCapture]::SetProcessDPIAware() | Out-Null
$window = (Get-Process -Id $env:APP_PID).MainWindowHandle
if ($window -eq [IntPtr]::Zero) { exit 2 }
$rect = New-Object IncularCapture+Rect
[IncularCapture]::GetWindowRect($window, [ref]$rect) | Out-Null
$image = New-Object System.Drawing.Bitmap ($rect.Right - $rect.Left), ($rect.Bottom - $rect.Top)
$graphics = [System.Drawing.Graphics]::FromImage($image)
$dc = $graphics.GetHdc()
$ok = [IncularCapture]::PrintWindow($window, $dc, 2)
$graphics.ReleaseHdc($dc)
if (-not $ok) { exit 3 }
$image.Save($env:PNG, [System.Drawing.Imaging.ImageFormat]::Png)
"""
# Swift that prints the on-screen window number of process argv[1].
MACOS_WINDOW_ID = r"""
import CoreGraphics
import Foundation
let pid = Int32(CommandLine.arguments[1])!
let windows = (CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as! [[String: Any]])
    .filter { ($0[kCGWindowOwnerPID as String] as? Int32) == pid }
// One line per window on stderr, for reports on blank captures.
for window in windows {
    let bounds = window[kCGWindowBounds as String] as? [String: Any] ?? [:]
    let size = "\(bounds["Width"] ?? "?")x\(bounds["Height"] ?? "?")"
    let alpha = window[kCGWindowAlpha as String] ?? "?"
    let layer = window[kCGWindowLayer as String] ?? "?"
    FileHandle.standardError.write(
        "window \(window[kCGWindowNumber as String]!) layer \(layer) \(size) alpha \(alpha)\n"
            .data(using: .utf8)!)
}
// The session state, which hides every window: a locked screen, a screen
// saver or a sleeping display.
let session = CGSessionCopyCurrentDictionary() as? [String: Any] ?? [:]
let locked = session["CGSSessionScreenIsLocked"] as? Bool ?? false
let console = session[kCGSessionOnConsoleKey as String] as? Bool ?? false
let saver = (CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as! [[String: Any]])
    .contains { ($0[kCGWindowOwnerName as String] as? String) == "ScreenSaverEngine" }
FileHandle.standardError.write(
    "session locked \(locked) console \(console) saver \(saver) asleep \(CGDisplayIsAsleep(CGMainDisplayID()) != 0)\n"
        .data(using: .utf8)!)
guard let window = windows.first(where: { ($0[kCGWindowLayer as String] as? Int) == 0 })
else { exit(1) }
print(window[kCGWindowNumber as String]!)
"""
# Log lines that name a failure. "terminating app" is AppKit's line with an
# uncaught NSException's name and reason.
PROBLEM_WORDS = ("panicked", "fatal", "error", "unsatisfiedlink", "terminating app")
# What a report from the framework starts with. The app survives these, and
# often shows a normal first frame, so the log is the only sign. Most are
# checked only in builds with debug assertions.
REPORTS = ("Exception caught by", "Another exception was thrown", "Incular runtime error")
# Prefixes the lines run_desktop appends to an example's log.
RUNNER_NOTE = "screenshots.py:"
# Prefixes the line describing the captured windows, reported for blank
# captures.
WINDOW_NOTE = "screenshots.py windows:"
PNG_SIGNATURE = bytes([0x89]) + b"PNG" + bytes([13, 10, 26, 10])


def examples(selected: list[str] | None) -> list[tuple[str, str]]:
    """The examples' `(binary, package)` pairs: every workspace package under
    examples/ with an Incular.toml, by its app binary (build.bin, else its
    only binary)."""
    metadata = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--no-deps", "--format-version", "1"], cwd=ROOT
        )
    )
    found = []
    for package in metadata["packages"]:
        directory = Path(package["manifest_path"]).parent
        config = directory / "Incular.toml"
        if directory.parent != ROOT / "examples" or not config.is_file():
            continue
        binary = tomllib.loads(config.read_text(encoding="utf-8")).get("build", {}).get("bin")
        if binary is None:
            (binary,) = [t["name"] for t in package["targets"] if "bin" in t["kind"]]
        if not selected or binary in selected:
            found.append((binary, package["name"]))
    unknown = set(selected or ()) - {binary for binary, _ in found}
    if unknown:
        sys.exit(f"no example named {', '.join(sorted(unknown))}")
    return sorted(found)


def png_content_colors(path: Path, *, window: bool = False) -> int:
    """Distinct colors in a PNG below the status bar, sampled on a grid.

    One color means the app drew nothing but its background."""
    data = path.read_bytes()
    if data[:8] != PNG_SIGNATURE:
        return 0
    position, idat = 8, bytearray()
    width = height = channels = 0
    while position < len(data):
        length = int.from_bytes(data[position : position + 4], "big")
        kind = data[position + 4 : position + 8]
        chunk = data[position + 8 : position + 8 + length]
        if kind == b"IHDR":
            width, height = int.from_bytes(chunk[:4], "big"), int.from_bytes(chunk[4:8], "big")
            if chunk[8] != 8 or chunk[12] != 0:
                return -1  # Only 8-bit, non-interlaced images are analyzed.
            channels = {0: 1, 2: 3, 4: 2, 6: 4}.get(chunk[9], 0)
        elif kind == b"IDAT":
            idat += chunk
        position += 12 + length
    if not channels:
        return -1
    raw = zlib.decompress(bytes(idat))
    stride = width * channels
    previous = bytearray(stride)
    colors: set[bytes] = set()
    # Skip the status and navigation bars, which the system draws.
    top, bottom = height // 20, height * 19 // 20
    # A title bar alone can add multiple colors to an otherwise blank
    # window. On a small window it can be taller than 5% of the image.
    if window:
        top = max(top, min(64, height // 4))
    inset = min(12, width // 8) if window else 0
    step = max(1, width // 256)
    for row in range(bottom):
        start = row * (stride + 1)
        kind, line = raw[start], bytearray(raw[start + 1 : start + 1 + stride])
        for i in range(stride):
            left = line[i - channels] if i >= channels else 0
            up = previous[i]
            if kind == 1:
                line[i] = (line[i] + left) & 0xFF
            elif kind == 2:
                line[i] = (line[i] + up) & 0xFF
            elif kind == 3:
                line[i] = (line[i] + ((left + up) >> 1)) & 0xFF
            elif kind == 4:
                corner = previous[i - channels] if i >= channels else 0
                estimate = left + up - corner
                pa, pb, pc = abs(estimate - left), abs(estimate - up), abs(estimate - corner)
                predictor = left if pa <= pb and pa <= pc else up if pb <= pc else corner
                line[i] = (line[i] + predictor) & 0xFF
        if row >= top and row % step == 0:
            for x in range(inset, width - inset, step):
                colors.add(bytes(line[x * channels : x * channels + min(channels, 3)]))
        previous = line
    return len(colors)


def first_problem(log: Path) -> str | None:
    """The first error-like log line, else the runner's own note (written
    last, when the example exited or showed no window)."""
    if not log.is_file():
        return None
    lines = log.read_text(encoding="utf-8", errors="replace").splitlines()
    for line in lines:
        lowered = line.lower()
        if any(word in lowered for word in PROBLEM_WORDS):
            return line.strip()[:240]
    notes = [line for line in lines if line.startswith(RUNNER_NOTE)]
    return notes[-1][:240] if notes else None


def framework_report(log: Path) -> str | None:
    """What the framework reported in the log, if anything: the line with
    the marker and the ones that say what happened."""
    if not log.is_file():
        return None
    lines = [
        line.strip(" \u2550\u2561\u255e")
        for line in log.read_text(encoding="utf-8", errors="replace").splitlines()
    ]
    for index, line in enumerate(lines):
        if any(report.lower() in line.lower() for report in REPORTS):
            return " ".join(lines[index : index + 3])[:240]
    return None


def escape(message: str) -> str:
    """Escapes a workflow command message."""
    return message.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")


def target_directory() -> str:
    return json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--no-deps", "--format-version", "1"], cwd=ROOT
        )
    )["target_directory"]


def build_cli() -> Path:
    subprocess.check_call(["cargo", "build", "-p", "incular-cli", "--locked"], cwd=ROOT)
    suffix = ".exe" if os.name == "nt" else ""
    return Path(target_directory()) / "debug" / f"cargo-incular{suffix}"


@functools.cache
def macos_window_finder() -> Path:
    """Compiles MACOS_WINDOW_ID once per run."""
    directory = Path(tempfile.mkdtemp(prefix="incular-screenshots-"))
    source = directory / "window_id.swift"
    source.write_text(MACOS_WINDOW_ID, encoding="utf-8")
    subprocess.check_call(["swiftc", "-O", str(source), "-o", str(directory / "window_id")])
    return directory / "window_id"


def capture_window(platform: str, pid: int, png: Path, env=None) -> tuple[bool, str]:
    """Saves the main window of process `pid` to `png`; false when the
    process has no visible window. Also returns a description of the
    process's windows where the platform gives one."""
    if platform == "windows":
        command = ["powershell", "-NoProfile", "-NonInteractive", "-Command", WINDOWS_CAPTURE]
        env = {**os.environ, "APP_PID": str(pid), "PNG": str(png)}
        return subprocess.call(command, env=env) == 0, ""
    if platform == "macos":
        finder = subprocess.run([macos_window_finder(), str(pid)], capture_output=True, text=True)
        window = finder.stdout.strip()
        windows = " / ".join(finder.stderr.strip().splitlines())
        command = ["screencapture", "-x", "-o", "-l", window, str(png)]
        return bool(window) and subprocess.call(command) == 0, windows
    else:
        finder = subprocess.run(
            ["xdotool", "search", "--onlyvisible", "--pid", str(pid)],
            capture_output=True, text=True, env=env,
        )
        window = finder.stdout.split()[-1] if finder.stdout.split() else ""
        command = ["import", "-window", window, str(png)]
    return bool(window) and subprocess.call(command, env=env) == 0, ""


def blank_forensics(pid: int, screenshot: Path, wait: float, output) -> None:
    """Records why a macOS window is still blank: every thread's stack, from
    `sample`, and a second capture after another `wait`, which tells a slow
    first frame from one that never comes."""
    stacks = screenshot.with_suffix(".sample.txt")
    subprocess.call(["sample", str(pid), "2", "-file", str(stacks)], stdout=subprocess.DEVNULL)
    time.sleep(wait)
    late = screenshot.with_suffix(".late.png")
    captured, _ = capture_window("macos", pid, late)
    colors = png_content_colors(late, window=True) if captured and late.is_file() else -1
    output.write(f"\n{RUNNER_NOTE} blank capture; {colors} colors {wait:.0f} s later\n".encode())


def linux_colors(path: Path) -> int:
    # ImageMagick's import encodes a blank X window as a 1-bit grayscale
    # PNG, outside the 8-bit decoder above. Its color counter also handles
    # indexed captures. Xvfb runs without a window manager or system bars.
    return int(subprocess.check_output(["identify", "-format", "%k", path]))


def is_blank(platform: str, screenshot: Path) -> bool:
    """Whether a captured desktop window shows a single color."""
    if platform == "linux":
        return linux_colors(screenshot) == 1
    return png_content_colors(screenshot, window=True) == 1


def run_desktop(
    platform: str, binary: Path, screenshot: Path, log: Path, wait: float, display: str | None
) -> int:
    """Runs a desktop example and captures its window; returns non-zero
    when the example exited early or showed no window."""
    # `cargo run` sets it too: the app finds its files through it.
    env = {**os.environ, "CARGO_MANIFEST_DIR": str(ROOT / "examples" / binary.stem)}
    if display:
        env["DISPLAY"] = display
    screenshot.unlink(missing_ok=True)
    with log.open("wb") as output:
        process = subprocess.Popen([binary], cwd=ROOT, stdout=output, stderr=subprocess.STDOUT, env=env)
        try:
            time.sleep(wait)
            running = process.poll() is None
            captured, windows = False, ""
            if running:
                captured, windows = capture_window(platform, process.pid, screenshot, env)
            # With a cold shader cache the software renderer may still be
            # compiling after the usual wait, most of all while the other
            # workers compile too. The first app on a new machine may not even
            # have its window yet. Give a live app up to 20s more before it
            # fails, or the existing blank-image retry launches a fresh one.
            if platform in ("linux", "windows"):
                for _ in range(10):
                    if not running or (captured and not is_blank(platform, screenshot)):
                        break
                    time.sleep(2)
                    running = process.poll() is None
                    if not running:
                        break
                    captured, windows = capture_window(platform, process.pid, screenshot, env)
            if windows:
                output.write(f"\n{WINDOW_NOTE} {windows}\n".encode())
            if captured and platform == "macos" and is_blank(platform, screenshot):
                blank_forensics(process.pid, screenshot, wait, output)
        finally:
            process.kill()
            process.wait()
        if not running:
            note = f"exited with code {process.returncode} before the screenshot"
        elif not captured:
            note = "showed no window to capture"
        else:
            return 0
        tail = log.read_text(encoding="utf-8", errors="replace").strip().splitlines()[-3:]
        output.write(f"\n{RUNNER_NOTE} {binary.name} {note}; last output: {' / '.join(tail)}\n".encode())
    print(f"{binary.name} {note}; see {log}")
    return 1 if not running else 2


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("platform", choices=PLATFORMS)
    parser.add_argument("--build-only", action="store_true")
    parser.add_argument("--release", action="store_true")
    parser.add_argument("--abi", default="x86_64")
    parser.add_argument("--wait", type=float, default=10)
    parser.add_argument("--examples", help="comma-separated subset")
    parser.add_argument("--out", type=Path)
    parallel = parser.add_mutually_exclusive_group()
    parallel.add_argument("--displays", nargs="+", help="one isolated X display per Linux worker")
    parallel.add_argument("--jobs", type=int, default=1, help="concurrent Windows captures")
    args = parser.parse_args()
    if args.displays and (args.platform != "linux" or len(set(args.displays)) != len(args.displays)):
        parser.error("--displays requires distinct Linux displays")
    if args.jobs < 1 or (args.jobs != 1 and args.platform != "windows"):
        parser.error("use --jobs with a positive count on Windows")
    displays = args.displays or [None] * args.jobs

    selected = args.examples.split(",") if args.examples else None
    apps = examples(selected)
    out = (args.out or ROOT / "target" / "incular" / "screenshots" / args.platform).resolve()
    out.mkdir(parents=True, exist_ok=True)
    if args.platform in DESKTOP:
        # Desktop examples build in one Cargo invocation and run directly.
        profile = "release" if args.release else "debug"
        build = ["cargo", "build", "--locked"] + (["--release"] if args.release else [])
        for _, package in apps:
            build += ["-p", package]
        subprocess.check_call(build, cwd=ROOT)
        if args.build_only:
            return 0
        binaries = Path(target_directory()) / profile
    else:
        cli = build_cli()

    def capture(name, package, display):
        screenshot = out / f"{name}.png"
        log = screenshot.with_suffix(".log")
        if args.platform in DESKTOP:
            command = None
        else:
            command = [str(cli), "build" if args.build_only else "run", args.platform]
            command += ["-p", package, "--locked"]
            if args.release:
                command.append("--release")
            if args.platform == "android":
                command += ["--abi", args.abi]
            if not args.build_only:
                command += ["--screenshot", str(screenshot), "--wait", f"{args.wait:g}"]
        started = time.monotonic()
        # A cold emulator sometimes captures before the first frame lands,
        # so a blank screenshot gets one more launch.
        for attempt in range(2):
            # GitHub log groups cannot overlap.
            prefix = "::group::" if len(displays) == 1 else ""
            print(f"{prefix}{name}" + (" (retry)" if attempt else ""), flush=True)
            if command is None:
                binary = binaries / (name + (".exe" if args.platform == "windows" else ""))
                status = run_desktop(args.platform, binary, screenshot, log, args.wait, display)
            else:
                status = subprocess.call(command, cwd=ROOT)
            if len(displays) == 1:
                print("::endgroup::", flush=True)
            outcome = "ok" if status == 0 else f"failed ({status})"
            colors = -1
            if not args.build_only and screenshot.is_file():
                if args.platform == "linux":
                    colors = linux_colors(screenshot)
                else:
                    colors = png_content_colors(screenshot, window=args.platform in DESKTOP)
            if status != 0 or colors != 1:
                break
            outcome = "blank"
            # Keep the first blank attempt's files, which the retry would
            # overwrite, as <name>.blank.*.
            for path in (log, screenshot, *out.glob(f"{name}.sample.txt"), *out.glob(f"{name}.late.png")):
                if attempt == 0 and path.is_file():
                    path.replace(path.with_name(f"{name}.blank{path.name[len(name):]}"))
        problem = first_problem(log) or ""
        if outcome == "blank" and log.is_file():
            # A blank capture says nothing about the window it came from.
            notes = [
                line for line in log.read_text(encoding="utf-8", errors="replace").splitlines()
                if line.startswith(WINDOW_NOTE)
            ]
            problem = problem or (notes[-1][:240] if notes else "")
        # A panic off the main thread can leave the process, and its last
        # frame, alive.
        if outcome == "ok" and "panicked" in problem:
            outcome = "panicked"
        if outcome == "ok" and (report := framework_report(log)):
            outcome, problem = "reported an error", report
        if colors >= 0:
            outcome += f" ({colors} colors)"
        return name, outcome, time.monotonic() - started, problem

    def capture_group(index):
        # Each worker owns its display for both attempts and every child
        # process. Never set DISPLAY in the parent while threads are active.
        return [capture(name, package, displays[index]) for name, package in apps[index::len(displays)]]

    if len(displays) == 1:
        results = capture_group(0)
    else:
        results = []
        if args.platform == "linux" and apps:
            # Let Mesa populate its shader cache before four software
            # renderers compete to compile the same shaders on first launch.
            first, apps = apps[0], apps[1:]
            results.append(capture(*first, displays[0]))
        with ThreadPoolExecutor(max_workers=len(displays)) as pool:
            groups = pool.map(capture_group, range(len(displays)))
            results.extend(sorted(result for group in groups for result in group))

    failures = [name for name, outcome, _, _ in results if not outcome.startswith("ok")]
    # GitHub shows at most ten annotations of each level per step, so every
    # example goes into one annotation. It is also saved, because the Android
    # emulator action does not forward workflow commands; a later step
    # prints the file.
    report = "\n".join(
        f"{name}: {outcome}" + (f" | {problem}" if problem else "")
        for name, outcome, _, problem in results
    )
    level = "error" if failures else "notice"
    annotation = f"::{level} title={args.platform} results::{escape(report)}"
    print(annotation, flush=True)
    lines = [
        f"### {args.platform}: {len(results) - len(failures)}/{len(results)} examples ok",
        "",
        "| Example | Result | Seconds | First log problem |",
        "| --- | --- | ---: | --- |",
        *(
            f"| `{name}` | {outcome} | {elapsed:.0f} | {problem.replace('|', '/')} |"
            for name, outcome, elapsed, problem in results
        ),
    ]
    summary = "\n".join(lines) + "\n"
    print(summary)
    (out / "SUMMARY.md").write_text(summary, encoding="utf-8")
    (out / "annotations.txt").write_text(annotation + "\n", encoding="utf-8")
    if step_summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(step_summary, "a", encoding="utf-8") as file:
            file.write(summary)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
