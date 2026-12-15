"""Measure the native release app's idle memory on Linux; standard library only.

Applies QuickGUI's idle policy (reference/quickgui-macos.json "methodology"):
three fresh launches, at least 30 s after readiness, 15 s of CPU <= 1% of one
core with memory spread <= max(1 MB, 1%), then ten further stable one-second
samples, within 180 s. Median per launch, then the median of launch medians.

Linux has no macOS physical footprint. The closest counterpart is the
process's dirty private memory (Private_Dirty + Swap from smaps_rollup):
anonymous and written pages, excluding clean file-backed pages such as the
mapped executable. USS, PSS and RSS are recorded beside it. Do not compute
cross-platform speedups from these numbers.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess
import time

ROOT = Path(__file__).resolve().parents[2]
TICK = os.sysconf("SC_CLK_TCK")
POLICY = {"minimum_wait": 30.0, "stable_window": 15, "samples": 10, "deadline": 180.0,
          "cpu_percent": 1.0, "spread_bytes": 1_000_000, "spread_ratio": 0.01}


def memory(pid):
    fields = {}
    for line in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines()[1:]:
        name, value = line.split(":", 1)
        fields[name] = int(value.split()[0]) * 1024
    return {"rss": fields["Rss"], "pss": fields["Pss"],
            "uss": fields["Private_Clean"] + fields["Private_Dirty"],
            "dirty": fields["Private_Dirty"] + fields.get("Swap", 0)}


def cpu_seconds(pid):
    stat = Path(f"/proc/{pid}/stat").read_text()
    fields = stat[stat.rindex(")") + 2:].split()
    return (int(fields[11]) + int(fields[12])) / TICK


def children(pid):
    found = []
    for entry in Path("/proc").iterdir():
        if entry.name.isdigit():
            try:
                stat = (entry / "stat").read_text()
            except OSError:
                continue
            if int(stat[stat.rindex(")") + 2:].split()[1]) == pid:
                found.append(int(entry.name))
    return found


def stable(window):
    values = [sample["dirty"] for sample in window]
    limit = max(POLICY["spread_bytes"], POLICY["spread_ratio"] * statistics.median(values))
    return (max(values) - min(values) <= limit
            and all(sample["cpu"] <= POLICY["cpu_percent"] for sample in window[1:]))


def launch(executable, output, run):
    ready = output / f"ready-{run}.txt"
    ready.unlink(missing_ok=True)
    env = {key: value for key, value in os.environ.items() if not key.startswith("INCULAR_BENCH_")}
    env["INCULAR_BENCH_READY"] = str(ready)
    process = subprocess.Popen([str(executable)], env=env, stdout=subprocess.DEVNULL,
                               stderr=subprocess.DEVNULL)
    try:
        started = time.monotonic()
        while not ready.exists():
            if process.poll() is not None or time.monotonic() - started > 30:
                raise RuntimeError(f"run {run}: no readiness marker within 30 s")
            time.sleep(0.05)
        ready_at = time.monotonic()
        trace, window = [], []
        last_cpu, last_time = cpu_seconds(process.pid), ready_at
        while True:
            time.sleep(1.0)
            now = time.monotonic()
            if process.poll() is not None:
                raise RuntimeError(f"run {run}: the app exited")
            if children(process.pid):
                raise RuntimeError(f"run {run}: unexpected child processes")
            cpu = cpu_seconds(process.pid)
            sample = memory(process.pid)
            sample["cpu"] = 100.0 * (cpu - last_cpu) / (now - last_time)
            sample["elapsed"] = round(now - ready_at, 3)
            last_cpu, last_time = cpu, now
            trace.append(sample)
            if now - ready_at > POLICY["deadline"]:
                raise RuntimeError(f"run {run}: never idle within {POLICY['deadline']} s")
            if sample["elapsed"] < POLICY["minimum_wait"] - POLICY["stable_window"]:
                continue
            window.append(sample)
            if not stable(window):
                window = [sample]
                continue
            # Idle once 15 stable seconds end at or after the 30 s wait; then
            # ten further stable samples are the measurement.
            measured = window[-POLICY["samples"]:]
            if (len(window) >= POLICY["stable_window"] + POLICY["samples"]
                    and measured[0]["elapsed"] >= POLICY["minimum_wait"]):
                break
        result = {"run": run, "idle_at_s": measured[0]["elapsed"], "trace": trace}
        for key in ("dirty", "uss", "pss", "rss"):
            result[key] = statistics.median(sample[key] for sample in measured)
        result["cpu"] = statistics.median(sample["cpu"] for sample in measured)
        return result
    finally:
        process.terminate()
        process.wait(timeout=10)
        ready.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--executable", type=Path,
                        default=ROOT / "target/release/issue_tracker")
    parser.add_argument("--output", type=Path,
                        default=ROOT / "benchmarks/desktop/results/linux")
    parser.add_argument("--runs", type=int, default=3)
    args = parser.parse_args()
    executable = args.executable.resolve()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    runs = [launch(executable, output, run + 1) for run in range(args.runs)]
    summary = {"platform": f"{platform.system()} {platform.machine()} {platform.release()}",
               "measuredAt": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
               "executable": executable.name,
               "executableBytes": executable.stat().st_size,
               "executableSha256": hashlib.sha256(executable.read_bytes()).hexdigest(),
               "display": os.environ.get("DISPLAY"), "policy": POLICY, "runs": runs}
    for key in ("dirty", "uss", "pss", "rss"):
        medians = [run[key] for run in runs]
        summary[key] = {"median": statistics.median(medians), "min": min(medians),
                        "max": max(medians)}
    (output / "idle-memory.json").write_text(json.dumps(summary, indent=1) + "\n")
    for key, name in (("dirty", "Dirty private"), ("uss", "Private (USS)"),
                      ("pss", "PSS"), ("rss", "RSS")):
        value = summary[key]
        print(f"{name}: {value['median'] / 1e6:.1f} MB "
              f"({value['min'] / 1e6:.1f} to {value['max'] / 1e6:.1f})")
    print(f"Executable: {summary['executableBytes'] / 1e6:.2f} MB")


if __name__ == "__main__":
    main()
