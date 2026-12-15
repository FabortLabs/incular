"""Measure one native Incular issue tracker, not a WebKit/helper coalition."""
import argparse
import ctypes as c
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import plistlib
from statistics import median
import subprocess
import tempfile
import time

REFERENCE = Path(__file__).with_name("reference") / "quickgui-macos.json"
READY = "three frames presented; 1000 records; page size 100; first issue selected"


def bundle(app):
    """Count regular file contents once, never following links out of the app."""
    if app.suffix != ".app" or not app.is_dir():
        raise ValueError("expected an uncompressed .app directory")
    seen, size = set(), 0

    def fail(error):
        raise error

    for directory, _, names in os.walk(app, onerror=fail):
        for name in names:
            path = Path(directory) / name
            if path.is_symlink():
                continue
            if not path.is_file():
                raise ValueError(f"unexpected non-file: {path}")
            info = path.stat()
            key = info.st_dev, info.st_ino
            if key not in seen:
                seen.add(key)
                size += info.st_size
    return size


# XNU bsd/sys/resource.h: rusage_info_v0, not the larger current version.
class Usage(c.Structure):
    _fields_ = [("uuid", c.c_uint8 * 16)] + [(name, c.c_uint64) for name in (
        "user", "system", "idle_wakeups", "interrupt_wakeups", "pageins",
        "wired", "resident", "footprint", "start", "exit")]


class Native:
    def __init__(self):
        lib = c.CDLL("/usr/lib/libSystem.B.dylib", use_errno=True)
        self.usage = c.CDLL("/usr/lib/libproc.dylib", use_errno=True).proc_pid_rusage
        self.usage.argtypes = [c.c_int, c.c_int, c.c_void_p]
        self.usage.restype = c.c_int
        self.clock = lib.mach_absolute_time
        self.clock.argtypes = []
        self.clock.restype = c.c_uint64

    def read(self, pid):
        # Incular has no renderer helpers. Reject extra processes rather than
        # undercounting them. ps is a child of the observer, not the app.
        parents = subprocess.check_output(["/bin/ps", "-axo", "ppid="]).split()
        if not parents or str(pid).encode() in parents:
            raise RuntimeError("cannot establish a single-process workload")
        usage = Usage()
        if self.usage(pid, 0, c.byref(usage)):
            error = c.get_errno()
            raise OSError(error, os.strerror(error))
        if not usage.footprint or usage.exit:
            raise RuntimeError("missing footprint or terminated process")
        # XNU fill_task_rusage uses task_power_info_locked: Mach absolute
        # time for both CPU fields. Ratio to the same clock needs no timebase.
        return self.clock(), usage.user + usage.system, usage.footprint


def stable_samples(trace, policy):
    count = policy["samplesPerRun"]
    interval = policy["intervalMs"]
    warm = policy["minimumWaitMs"]
    stable = policy["stableWindowMs"]
    window = trace[-(math.ceil(stable / interval) + count):]
    if len(window) < math.ceil(stable / interval) + count:
        return None
    # Each sample accounts for the completed interval, including the first.
    if window[-count - 1]["ms"] < warm or window[-count - 1]["ms"] - window[0]["fromMs"] < stable:
        return None
    if any(sample["cpuPercent"] > policy["maximumCpuPercent"] for sample in window):
        return None
    memory = [sample["bytes"] for sample in window]
    limit = max(policy["maximumMemorySpreadBytes"], median(memory) * policy["maximumMemorySpreadRatio"])
    if max(memory) - min(memory) > limit:
        return None
    return memory[-count:]


def launch(executable, policy, native, ready):
    env = {k: v for k, v in os.environ.items() if not k.startswith("INCULAR_BENCH_")}
    env["INCULAR_BENCH_READY"] = str(ready)
    process = subprocess.Popen([str(executable)], env=env, stdout=subprocess.DEVNULL)
    try:
        end = time.monotonic() + 30
        while not ready.exists() or not ready.stat().st_size:
            if process.poll() is not None or time.monotonic() >= end:
                raise RuntimeError("no tracker readiness marker (check benchmark-probe)")
            time.sleep(0.05)
        if ready.read_text() != READY:
            raise RuntimeError("unexpected workload marker")
        started = time.monotonic()
        clock, cpu, _ = native.read(process.pid)
        previous, trace = 0, []
        while True:
            time.sleep(policy["intervalMs"] / 1000)
            if process.poll() is not None:
                raise RuntimeError("tracker exited before measurement")
            now, total, size = native.read(process.pid)
            elapsed = (time.monotonic() - started) * 1000
            if elapsed > policy["maximumWaitMs"]:
                raise RuntimeError("no stable idle window within deadline")
            if now <= clock or total < cpu:
                raise RuntimeError("non-monotonic counters")
            trace.append({"fromMs": previous, "ms": elapsed, "bytes": size,
                          "cpuPercent": 100 * (total - cpu) / (now - clock)})
            clock, cpu, previous = now, total, elapsed
            samples = stable_samples(trace, policy)
            if samples:
                return {"medianBytes": median(samples), "trace": trace}
    finally:
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()


def summarize(runs):
    values = [run["medianBytes"] for run in runs]
    return {"median": median(values), "min": min(values), "max": max(values)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--app", type=Path, required=True)
    parser.add_argument("--bundle-only", action="store_true")
    parser.add_argument("--scale", type=float, help="observed backing scale of the benchmark display")
    args = parser.parse_args()
    app = args.app.resolve(strict=True)
    result = {"app": app.name, "bundleBytes": bundle(app)}
    if not args.bundle_only:
        if platform.system() != "Darwin" or platform.machine() != "arm64":
            parser.error("run footprint sampling on native Apple Silicon")
        if not args.scale or not math.isfinite(args.scale) or args.scale <= 0:
            parser.error("provide a positive --scale for the current display")
        contents = app / "Contents"
        with (contents / "Info.plist").open("rb") as handle:
            name = plistlib.load(handle)["CFBundleExecutable"]
        binary = (contents / "MacOS" / name).resolve(strict=True)
        if binary.parent != contents / "MacOS" or binary.name != name:
            parser.error("expected an executable directly in Contents/MacOS")
        method = json.loads(REFERENCE.read_text())["methodology"]
        policy = method["idlePolicy"]
        native = Native()
        with tempfile.TemporaryDirectory() as directory:
            runs = [launch(binary, policy, native, Path(directory) / f"ready-{i}")
                    for i in range(method["runs"])]
        result.update(platform=platform.platform(), reportedScale=args.scale,
                      executableSha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                      idlePolicy=policy, runs=runs, physicalFootprintBytes=summarize(runs))
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
