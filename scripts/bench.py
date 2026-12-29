#!/usr/bin/env python3
"""Run every workspace benchmark and compare two runs.

Benchmarks live in `crates/<crate>/benches/` and come in two kinds:

* timing benchmarks use Criterion (`criterion_main!`);
* count benchmarks have their own `main` and print `metric=value` pairs
  (allocation counts, heap bytes, cache misses), which are exact rather
  than timed.

Usage:

    python scripts/bench.py list
    python scripts/bench.py build --out .tmp/programs/head [--filter text] [--suite other] [--root dir]
    python scripts/bench.py run --label head --out .tmp/bench [--filter text] [--root dir]
        [--suite other --shard 1/4] [--targets-of .tmp/bench/head.json] [--programs .tmp/programs]
    python scripts/bench.py compare .tmp/bench/base.json .tmp/bench/head.json \
        [--threshold 10] [--summary report.md]
    python scripts/bench.py ab --base-root ../base-worktree --filter text_layout [--rounds 4]

`run` writes `<out>/<label>.json`. Each benchmark target gets its own
Criterion directory (`CRITERION_HOME`), so equal benchmark names in
different crates never overwrite each other. Results are keyed
`<crate>/<target>/<benchmark id>`.

`--shard K/N` runs the K-th of N groups of targets, balanced by the CI
seconds recorded in `benchmarks/ci-target-seconds.json`, so CI can measure
the groups on separate runners. `--targets-of` reuses the targets and case
filters of an earlier result file so the base measures what its head did.

`compare` prints a Markdown table and exits with status 1 when a timing
benchmark slowed down by more than the threshold with non-overlapping
confidence intervals, or when an allocation or miss count grew.

`ab` runs the `--filter`ed targets in two checkouts, alternating them for
`--rounds` rounds (base first, then head first, and so on), and prints each
timing's change paired round by round. Use it to tell a local change from
noise; one run of each proves nothing below about 10% on a laptop.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import platform
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

# The checkout whose benchmarks run; `--root` points it at another checkout
# (CI benchmarks the base commit with this script from the head commit).
ROOT = Path(__file__).resolve().parent.parent
METRIC = re.compile(r"([A-Za-z][\w.]*)=(-?\d+(?:\.\d+)?)")
# Criterion's defaults (3 s warm-up, 5 s measurement) would take about
# twice as long with no tighter intervals on a shared runner.
CRITERION_ARGS = ["--warm-up-time", "1", "--measurement-time", "3", "--noplot"]
# Count metrics named with one of these must never grow.
MUST_NOT_GROW = ("allocations", "misses")
# Seconds each target took on the CI runner, used only to balance shards.
# Refresh it from the `seconds` of a recent CI result file when a target is
# added or changes a lot; a target missing here counts as the median.
SHARD_SECONDS = Path(__file__).resolve().parent.parent / "benchmarks" / "ci-target-seconds.json"


def targets(root: Path | None = None) -> list[dict]:
    """Every bench target of the workspace, with its kind."""
    metadata = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--no-deps", "--format-version", "1"], cwd=root or ROOT
        )
    )
    found = []
    for package in metadata["packages"]:
        for target in package["targets"]:
            if "bench" not in target["kind"]:
                continue
            source = Path(target["src_path"]).read_text(encoding="utf-8")
            found.append(
                {
                    "package": package["name"],
                    "directory": Path(package["manifest_path"]).parent,
                    "name": target["name"],
                    "kind": "timing" if "criterion_main!" in source else "allocation",
                    "features": target.get("required-features", []),
                }
            )
    return sorted(found, key=lambda t: (t["package"], t["name"]))


def selected_targets(root: Path, args: argparse.Namespace):
    """Build and measure exactly the same subset on each revision."""
    suite = getattr(args, "suite", "all")
    for target in targets(root):
        key = f"{target['package']}/{target['name']}"
        if args.filter and args.filter not in key:
            continue
        if getattr(args, "targets", None) is not None and key not in args.targets:
            continue
        # These two packages share the widget dependency graph and account
        # for half the measurement time. New packages enter the other set.
        group = "widgets" if target["package"] in ("incular-widgets", "incular-runtime") else "other"
        if suite in ("all", group):
            yield key, target


def shard(keys: list[str], spec: str) -> dict[str, str | None]:
    """Assign longest targets first. A value limits a target to those Criterion cases."""
    index, _, count = spec.partition("/")
    index, count = int(index), int(count)
    if not 1 <= index <= count:
        raise SystemExit(f"--shard {spec}: expected K/N with 1 <= K <= N")
    seconds = json.loads(SHARD_SECONDS.read_text(encoding="utf-8")) if SHARD_SECONDS.is_file() else {}
    known = sorted(seconds.values())
    default = known[len(known) // 2] if known else 1
    totals = [0.0] * count
    groups = [{} for _ in range(count)]
    parts = []
    total = sum(seconds.get(key, default) for key in keys)
    for key in sorted(keys):
        cost = seconds.get(key, default)
        if key == "incular-rendering/flatten" and cost * count > total:
            # This target alone would take longer than a balanced shard.
            # Every case builds a fresh tree. The complementary filters also
            # cover new names, including those present on only one revision.
            parts.extend([(cost / 2, key, "^[a-f]"), (cost / 2, key, "^(?:[^a-f]|$)")])
        else:
            parts.append((cost, key, None))
    for cost, key, pattern in sorted(parts, key=lambda part: -part[0]):
        available = (i for i, group in enumerate(groups) if key not in group)
        group = min(available, key=lambda i: totals[i])
        totals[group] += cost
        groups[group][key] = pattern
    return groups[index - 1]


def bench_command(target: dict) -> list[str]:
    command = ["cargo", "bench", "--locked", "-p", target["package"], "--bench", target["name"]]
    if target["features"]:
        command += ["--features", ",".join(target["features"])]
    return command


def build_env() -> dict:
    """The environment to build a checkout in, without a shared target directory.

    Cargo names a workspace crate's artifacts by its path inside the workspace
    and tells whether they are current by file times. A second checkout that
    builds into the same directory therefore links crates of the first one.
    """
    env = dict(os.environ)
    env.pop("CARGO_TARGET_DIR", None)
    return env


def run_bench(target: dict, extra: list[str], env: dict, program: Path | None):
    if program is not None:
        command = [str(program), "--bench", *extra]
        cwd = target["directory"]
    else:
        command = bench_command(target)
        if extra:
            command += ["--", *extra]
        cwd = ROOT
    print("+", " ".join(command), flush=True)
    return subprocess.run(command, cwd=cwd, env=env, text=True, stdout=subprocess.PIPE)


def criterion_results(home: Path, label: str) -> dict:
    """Median estimates Criterion saved under `label` in `home`."""
    results = {}
    for estimates in home.rglob(f"{label}/estimates.json"):
        info = json.loads((estimates.parent / "benchmark.json").read_text(encoding="utf-8"))
        median = json.loads(estimates.read_text(encoding="utf-8"))["median"]
        interval = median["confidence_interval"]
        results[info["full_id"]] = {
            "ns": median["point_estimate"],
            "low": interval["lower_bound"],
            "high": interval["upper_bound"],
        }
    return results


def command_output(*command: str) -> str | None:
    try:
        return subprocess.run(
            command, cwd=ROOT, text=True, capture_output=True, timeout=30
        ).stdout.strip() or None
    except (OSError, subprocess.SubprocessError):
        return None


def cpu_model() -> str | None:
    system = platform.system()
    if system == "Linux":
        for line in Path("/proc/cpuinfo").read_text(encoding="utf-8").splitlines():
            if line.startswith("model name"):
                return line.split(":", 1)[1].strip()
    elif system == "Darwin":
        return command_output("sysctl", "-n", "machdep.cpu.brand_string")
    elif system == "Windows":
        import winreg

        key = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0"
        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, key) as handle:
            return str(winreg.QueryValueEx(handle, "ProcessorNameString")[0]).strip()
    return platform.processor() or None


def memory_bytes() -> int | None:
    system = platform.system()
    if system == "Linux":
        for line in Path("/proc/meminfo").read_text(encoding="utf-8").splitlines():
            if line.startswith("MemTotal:"):
                return int(line.split()[1]) * 1024
    elif system == "Darwin":
        value = command_output("sysctl", "-n", "hw.memsize")
        return int(value) if value else None
    elif system == "Windows":
        import ctypes

        class MemoryStatus(ctypes.Structure):
            _fields_ = [
                ("length", ctypes.c_ulong),
                ("load", ctypes.c_ulong),
                ("total_physical", ctypes.c_ulonglong),
                ("available_physical", ctypes.c_ulonglong),
                ("total_page_file", ctypes.c_ulonglong),
                ("available_page_file", ctypes.c_ulonglong),
                ("total_virtual", ctypes.c_ulonglong),
                ("available_virtual", ctypes.c_ulonglong),
                ("available_extended_virtual", ctypes.c_ulonglong),
            ]

        status = MemoryStatus(length=ctypes.sizeof(MemoryStatus))
        if ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(status)):
            return status.total_physical
    return None


def gpus() -> list[str] | None:
    """Display adapters the OS reports. A runner without one renders the
    incular-wgpu benchmarks in software (Mesa lavapipe on Linux)."""
    system = platform.system()
    if system == "Linux":
        listing = command_output("lspci") or ""
        found = [
            line.split(": ", 1)[1]
            for line in listing.splitlines()
            if any(kind in line for kind in ("VGA", "3D controller", "Display controller"))
        ]
        icds = Path("/usr/share/vulkan/icd.d")
        if icds.is_dir():
            found += [f"Vulkan ICD {icd.stem}" for icd in sorted(icds.glob("*.json"))]
        return found or None
    if system == "Windows":
        listing = command_output(
            "powershell",
            "-NoProfile",
            "-Command",
            "(Get-CimInstance Win32_VideoController).Name",
        )
        return listing.splitlines() if listing else None
    if system == "Darwin":
        listing = command_output("system_profiler", "SPDisplaysDataType") or ""
        found = [line.split(":", 1)[1].strip() for line in listing.splitlines() if "Chipset Model" in line]
        return found or None
    return None


def environment() -> dict:
    """The machine and toolchain a run measured on, so results can be told apart."""
    try:
        cpu = cpu_model()
    except OSError:
        cpu = None
    try:
        memory = memory_bytes()
    except (OSError, ValueError):
        memory = None
    load = os.getloadavg() if hasattr(os, "getloadavg") else None
    rustc = command_output("rustc", "-vV") or ""
    runner = {
        name: os.environ[variable]
        for name, variable in (
            ("name", "RUNNER_NAME"),
            ("image", "ImageOS"),
            ("image_version", "ImageVersion"),
            ("run", "GITHUB_RUN_ID"),
        )
        if os.environ.get(variable)
    }
    return {
        "os": f"{platform.system()} {platform.release()}",
        "os_version": platform.version(),
        "arch": platform.machine(),
        "cpu": cpu,
        "logical_cpus": os.cpu_count(),
        "usable_cpus": len(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else None,
        "memory_gib": round(memory / 2**30, 1) if memory else None,
        "gpus": gpus(),
        "load_average": [round(value, 2) for value in load] if load else None,
        "rustc": next((line for line in rustc.splitlines() if line.startswith("rustc ")), None),
        "llvm": next((line.split(": ", 1)[1] for line in rustc.splitlines() if line.startswith("LLVM version")), None),
        "commit": command_output("git", "rev-parse", "HEAD"),
        "dirty": bool(command_output("git", "status", "--porcelain", "--untracked-files=no")),
        "python": platform.python_version(),
        "runner": runner or None,
        "started": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
    }


def run(args: argparse.Namespace) -> int:
    global ROOT
    ROOT = Path(args.root).resolve()
    out = Path(args.out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    report = {
        "label": args.label,
        "environment": environment(),
        "timing": {},
        "allocation": {},
        "failed": [],
        "targets": [],
        "seconds": {},
    }
    print("Environment:", json.dumps(report["environment"], indent=1), flush=True)
    run_started = time.monotonic()
    selected = list(selected_targets(ROOT, args))
    filters = getattr(args, "case_filters", {})
    if spec := getattr(args, "shard", None):
        chosen = shard([key for key, _ in selected], spec)
        selected = [(key, target) for key, target in selected if key in chosen]
        filters = {key: pattern for key, pattern in chosen.items() if pattern}
    report["case_filters"] = filters
    for key, target in selected:
        report["targets"].append(key)
        env = build_env()
        started = time.monotonic()
        program = args.programs.resolve() / args.label / key if getattr(args, "programs", None) else None
        if program is not None and program.with_suffix(".failed").is_file():
            print(f"Could not compile {key} on this revision", file=sys.stderr)
            report["failed"].append(key)
            continue
        if target["kind"] == "timing":
            home = out / "criterion" / target["package"] / target["name"]
            env["CRITERION_HOME"] = str(home)
            options = [*CRITERION_ARGS, "--save-baseline", args.label]
            if key in filters:
                options.append(filters[key])
            done = run_bench(target, options, env, program)
            sys.stdout.write(done.stdout)
            for name, value in criterion_results(home, args.label).items():
                report["timing"][f"{key}/{name}"] = value
        else:
            done = run_bench(target, [], env, program)
            sys.stdout.write(done.stdout)
            for name, value in METRIC.findall(done.stdout):
                report["allocation"][f"{key}/{name}"] = float(value)
        if done.returncode != 0:
            report["failed"].append(key)
        report["seconds"][key] = round(time.monotonic() - started)
        print(f"  {key}: {report['seconds'][key]} s", flush=True)
    report["environment"]["duration_s"] = round(time.monotonic() - run_started)
    path = out / f"{args.label}.json"
    path.write_text(json.dumps(report, indent=1, sort_keys=True), encoding="utf-8")
    print(f"Wrote {path}: {len(report['timing'])} timings, {len(report['allocation'])} metrics")
    if report["failed"]:
        print("Failed benchmark targets:", ", ".join(report["failed"]), file=sys.stderr)
        return 1
    return 0


def duration(ns: float) -> str:
    for unit, scale in (("s", 1e9), ("ms", 1e6), ("µs", 1e3)):
        if ns >= scale:
            return f"{ns / scale:.3g} {unit}"
    return f"{ns:.3g} ns"


def environment_table(base: dict, head: dict) -> list[str]:
    """Both runs' machines side by side, with a warning when they differ."""
    old, new = base.get("environment") or {}, head.get("environment") or {}
    if not old and not new:
        return []
    rows = ["| | Base | Head |", "|---|---|---|"]
    for key in ("cpu", "logical_cpus", "memory_gib", "gpus", "os", "arch", "rustc", "commit", "load_average", "duration_s", "runner"):
        a, b = old.get(key), new.get(key)
        if a is None and b is None:
            continue
        rows.append(f"| {key} | {shown(key, a)} | {shown(key, b)} |")
    lines = ["<details><summary>Environment</summary>\n", *rows, "\n</details>\n"]
    machine = ("cpu", "logical_cpus", "memory_gib", "os", "rustc")
    if old and new and any(old.get(key) != new.get(key) for key in machine):
        lines.insert(
            0,
            "⚠️ **The two runs measured on different machines or toolchains; "
            "timings are not comparable.**\n",
        )
    return lines


def shown(key: str, value: object) -> str:
    if value is None:
        return "—"
    if isinstance(value, list):
        return ", ".join(str(item) for item in value)
    if isinstance(value, dict):
        return ", ".join(f"{name} {item}" for name, item in value.items())
    return f"`{value}`" if key in ("commit", "rustc") else str(value)


def slowdown(old: dict, new: dict) -> tuple[float, bool]:
    """The relative change of a median, and whether the intervals separate."""
    separated = new["low"] > old["high"] or new["high"] < old["low"]
    return new["ns"] / old["ns"] - 1, separated


# Each case here builds a fresh layer tree, text engine or widget tree.
# Other targets can share state across cases, such as clipped_frames' GPU
# renderer. Run those targets (including new ones) in full on both sides.
INDEPENDENT_CASES = {
    "incular-rendering/flatten",
    "incular-text/text_layout",
    "incular-widgets/reconciliation",
}


def compile_benches(root: Path, group: list[dict]) -> dict[str, tuple[Path, Path]]:
    """Build targets from one package with the same features in parallel."""
    command = bench_command(group[0])
    for target in group[1:]:
        command += ["--bench", target["name"]]
    command += ["--no-run", "--message-format=json-render-diagnostics"]
    print("+", " ".join(command), flush=True)
    output = subprocess.check_output(command, cwd=root, env=build_env(), text=True)
    programs = {}
    for event in map(json.loads, output.splitlines()):
        if (event.get("reason") != "compiler-artifact" or not event.get("executable")
                or "bench" not in event["target"]["kind"]):
            continue
        name = event["target"]["name"]
        if name in programs:
            raise RuntimeError(f"duplicate benchmark executable for {name}")
        programs[name] = Path(event["executable"]), Path(event["manifest_path"]).parent
    if programs.keys() != {target["name"] for target in group}:
        raise RuntimeError(f"unexpected benchmark executables for {command}")
    return programs


def build(args: argparse.Namespace) -> int:
    """Produce the programs for one revision, without timing anything."""
    root = Path(args.root).resolve()
    args.out.mkdir(parents=True, exist_ok=True)
    if any(args.out.iterdir()):
        raise ValueError(f"Expected an empty output directory: {args.out}")
    groups = {}
    for _, target in selected_targets(root, args):
        # Never unify features across packages or differently gated benches.
        groups.setdefault((target["package"], tuple(target["features"])), []).append(target)

    def save(group):
        directory = args.out / group[0]["package"]
        directory.mkdir(parents=True, exist_ok=True)
        for name, (executable, _) in compile_benches(root, group).items():
            shutil.copy2(executable, directory / name)

    for group in groups.values():
        try:
            save(group)
        except subprocess.CalledProcessError:
            if not args.allow_failed_targets:
                raise
            # On an older base one broken target must not hide the others.
            for target in group:
                try:
                    save([target])
                except subprocess.CalledProcessError:
                    # Distinguish a known build failure from an incomplete
                    # transfer, which must still fail the measurement job.
                    program = args.out / target["package"] / target["name"]
                    program.with_suffix(".failed").touch()
    return 0


def prepare_bench(root: Path, target: dict, directory: Path) -> tuple[Path, Path]:
    """Snapshot Cargo's actual executable, so that nothing rebuilds it between passes."""
    executable, cwd = compile_benches(root, [target])[target["name"]]
    directory.mkdir()
    return Path(shutil.copy2(executable, directory)), cwd


def measure_pass(program: tuple[Path, Path], home: Path, side: str, key: str, cases: list[str]) -> dict:
    executable, cwd = program
    command = [str(executable), "--bench", *CRITERION_ARGS, "--save-baseline", side]
    if key in INDEPENDENT_CASES:
        command.append("^(?:" + "|".join(map(re.escape, cases)) + ")$")
    print(f"{side} +", " ".join(command), flush=True)
    subprocess.run(command, cwd=cwd, env=dict(os.environ, CRITERION_HOME=str(home)), check=True)
    values = criterion_results(home, side)
    for case in cases:
        if case not in values:
            raise RuntimeError(f"{side} missing confirmation result: {key}/{case}")
        value = values[case]
        if not (0 < value["low"] <= value["ns"] <= value["high"] < math.inf):
            raise RuntimeError(f"{side} invalid confirmation result: {key}/{case}")
    return values


def paired_estimate(values: list[dict]) -> dict:
    """Combine medians and bounds; these are not new bootstrap intervals."""
    return {k: statistics.geometric_mean(v[k] for v in values) for k in ("ns", "low", "high")}


def slower(old: dict, new: dict, threshold: float) -> bool:
    change, separated = slowdown(old, new)
    return separated and change > threshold


def confirm(args: argparse.Namespace, names: list[str], threshold: float) -> dict[str, tuple]:
    """Confirm flagged cases back to back, in both orders, without intervening builds."""
    roots = {"base": Path(args.confirm_base).resolve(), "head": Path(args.head_root).resolve()}
    available = {
        side: {f"{t['package']}/{t['name']}": t for t in targets(root) if t["kind"] == "timing"}
        for side, root in roots.items()
    }
    groups = {}
    for name in names:
        package, target, case = name.split("/", 2)
        groups.setdefault(f"{package}/{target}", []).append(case)

    out = Path(args.base).resolve().parent / "confirm"
    out.mkdir(exist_ok=True)
    results = {}
    for key, cases in groups.items():
        print(f"Confirming {key}: {', '.join(cases)}", flush=True)
        with tempfile.TemporaryDirectory(dir=out) as tmp:
            work = Path(tmp)
            programs = {}
            report = {"target": key, "cases": cases, "sha256": {}, "passes": []}
            for side, root in roots.items():
                if key not in available[side]:
                    raise RuntimeError(f"{side} missing timing target {key}")
                target = available[side][key]
                if getattr(args, "programs", None):
                    programs[side] = args.programs.resolve() / side / key, target["directory"]
                else:
                    programs[side] = prepare_bench(root, target, work / side)
                digest = hashlib.sha256()
                with programs[side][0].open("rb") as binary:
                    while block := binary.read(1024 * 1024):
                        digest.update(block)
                report["sha256"][side] = digest.hexdigest()
            # Binary identity is diagnostic only: external inputs can still differ.
            print(f"Executable SHA-256: {report['sha256']}", flush=True)
            evidence = out / (key.replace("/", "--") + ".json")
            samples = {case: {"base": [], "head": []} for case in cases}
            pending = cases
            for order in (("base", "head", "head", "base"), ("head", "base", "base", "head")):
                for side in order:
                    home = work / f"pass-{len(report['passes'])}"
                    values = measure_pass(programs[side], home, side, key, pending)
                    for case in pending:
                        samples[case][side].append(values[case])
                    report["passes"].append({"side": side, "timing": values})
                    evidence.write_text(json.dumps(report, indent=1), encoding="utf-8")

                # If one pair alone could have tipped the decision, take one
                # opposite-order block. Keep *all* samples, not the best run.
                disputed = []
                for case in pending:
                    base, head = samples[case]["base"], samples[case]["head"]
                    old, new = paired_estimate(base), paired_estimate(head)
                    change, separated = slowdown(old, new)
                    repeated = separated and change > threshold
                    results[f"{key}/{case}"] = (old, new, change, repeated)
                    if len(base) == 2 and repeated and any(
                        not slower(a, b, threshold) for a, b in zip(base, head)
                    ):
                        disputed.append(case)
                if not disputed:
                    break
                pending = disputed
                print(f"Rechecking split pairs in {key}: {', '.join(pending)}", flush=True)
    return results


def compare(args: argparse.Namespace) -> int:
    empty = {"label": "missing", "timing": {}, "allocation": {}, "failed": ["(no results)"]}
    base_path = Path(args.base)
    base = json.loads(base_path.read_text(encoding="utf-8")) if base_path.exists() else empty
    head = json.loads(Path(args.head).read_text(encoding="utf-8"))
    threshold = args.threshold / 100
    lines, regressions = [], []

    timing = []
    for name in sorted(set(base["timing"]) | set(head["timing"])):
        old, new = base["timing"].get(name), head["timing"].get(name)
        if old is None or new is None:
            timing.append((name, "new" if old is None else "removed", old, new, None))
            continue
        change, separated = slowdown(old, new)
        if separated and change > threshold:
            verdict = "🔴 slower"
            regressions.append(name)
        elif separated and change < -threshold:
            verdict = "🟢 faster"
        else:
            verdict = ""
        timing.append((name, verdict, old, new, change))

    confirmed = {}
    slower = list(regressions)
    confirmation_error = None
    if slower and args.confirm_base:
        try:
            confirmed = confirm(args, slower, threshold)
        except (OSError, RuntimeError, ValueError, subprocess.CalledProcessError) as error:
            confirmation_error = str(error)
    if confirmed:
        regressions = [name for name in slower if confirmed[name][3]]
        timing = [
            (name, "⚪ not repeated" if name in confirmed and not confirmed[name][3] else verdict, *rest)
            for name, verdict, *rest in timing
        ]

    allocation = []
    for name in sorted(set(base["allocation"]) | set(head["allocation"])):
        old, new = base["allocation"].get(name), head["allocation"].get(name)
        if old == new:
            continue
        verdict = ""
        if old is not None and new is not None:
            grew = new > old
            verdict = "🔴 more" if grew else "🟢 fewer"
            if grew and any(word in name for word in MUST_NOT_GROW):
                regressions.append(name)
        allocation.append((name, verdict, old, new))

    lines.append(f"## Benchmarks: `{base['label']}` → `{head['label']}`\n")
    lines.append(
        f"Timing: median, flagged beyond ±{args.threshold:g}% when the 95% confidence "
        "intervals do not overlap. Count metrics are exact; only changed ones are listed.\n"
    )
    lines += environment_table(base, head)
    for label, report in (("base", base), ("head", head)):
        if report["failed"]:
            lines.append(f"**Failed in {label}:** {', '.join(report['failed'])}\n")
    if confirmation_error:
        lines.append(f"**Confirmation failed:** {confirmation_error}. No slowdown was cleared.\n")
    if confirmed:
        repeated = sum(result[3] for result in confirmed.values())
        lines.append(
            f"### Confirmation ({repeated} of {len(confirmed)} slowdowns repeated)\n\n"
            "Confirmation ran base → head → head → base. Split pairs with an overall "
            "slowdown get one opposite-order block. Values combine each side's medians "
            "and bounds geometrically, not as a new bootstrap interval.\n"
        )
        lines += ["| Benchmark | Base | Head | Change | |", "|---|---:|---:|---:|---|"]
        for name, (old, new, change, repeated) in confirmed.items():
            lines.append(
                f"| `{name}` | {duration(old['ns']) if old else '—'} | "
                f"{duration(new['ns']) if new else '—'} | "
                f"{'' if change is None else f'{change:+.1%}'} | "
                f"{'🔴 repeated' if repeated else '⚪ noise'} |"
            )
        lines.append("")
    flagged = [row for row in timing if row[1]]
    lines.append(f"### Changed timings ({len(flagged)} of {len(timing)})\n")
    if flagged:
        lines += ["| Benchmark | Base | Head | Change | |", "|---|---:|---:|---:|---|"]
        for name, verdict, old, new, change in flagged:
            lines.append(
                f"| `{name}` | {duration(old['ns']) if old else '—'} | "
                f"{duration(new['ns']) if new else '—'} | "
                f"{'' if change is None else f'{change:+.1%}'} | {verdict} |"
            )
    else:
        lines.append("No timing changed beyond the noise threshold.")
    lines.append(f"\n### Changed count metrics ({len(allocation)})\n")
    if allocation:
        lines += ["| Metric | Base | Head | |", "|---|---:|---:|---|"]
        for name, verdict, old, new in allocation:
            lines.append(f"| `{name}` | {'—' if old is None else f'{old:g}'} | {'—' if new is None else f'{new:g}'} | {verdict} |")
    else:
        lines.append("No count metric changed.")
    lines.append("\n<details><summary>All timings</summary>\n")
    lines += ["| Benchmark | Base | Head | Change |", "|---|---:|---:|---:|"]
    for name, _, old, new, change in timing:
        lines.append(
            f"| `{name}` | {duration(old['ns']) if old else '—'} | "
            f"{duration(new['ns']) if new else '—'} | "
            f"{'' if change is None else f'{change:+.1%}'} |"
        )
    lines.append("\n</details>")

    text = "\n".join(lines) + "\n"
    print(text)
    if args.summary:
        with open(args.summary, "a", encoding="utf-8") as summary:
            summary.write(text)
    # A base that fails to build or run is reported, not held against head.
    if regressions or head["failed"]:
        print(f"{len(regressions)} regression(s): {', '.join(regressions)}", file=sys.stderr)
        return 1
    return 0


def ab(args: argparse.Namespace) -> int:
    """Alternates the two checkouts for `--rounds` rounds and reports each
    timing's paired change. Consecutive runs of identical code differ by
    about ±10% on a laptop, so one A/B pair proves nothing below that;
    pairing each head run with the base run next to it, and swapping which
    goes first every round (ABBA), cancels the slow drift of a warming or
    throttling machine."""
    out = Path(args.out).resolve()
    roots = {"base": args.base_root, "head": args.head_root}
    rounds: list[dict[str, dict]] = []
    for index in range(args.rounds):
        order = ("base", "head") if index % 2 == 0 else ("head", "base")
        timings = {}
        for side in order:
            label = f"{side}-{index}"
            code = run(
                argparse.Namespace(
                    label=label, out=str(out), filter=args.filter, targets=None, root=roots[side]
                )
            )
            if code != 0:
                print(f"{label}: a benchmark target failed", file=sys.stderr)
                return code
            report = json.loads((out / f"{label}.json").read_text(encoding="utf-8"))
            timings[side] = report["timing"]
        rounds.append(timings)
    names = sorted(set.intersection(*(set(r["base"]) & set(r["head"]) for r in rounds)))
    lines = [
        f"Paired change over {len(rounds)} alternating rounds (head / base − 1):\n",
        "| Benchmark | Base median | Median change | Range | Head slower |",
        "|---|---:|---:|---:|---:|",
    ]
    for name in names:
        changes = sorted(r["head"][name]["ns"] / r["base"][name]["ns"] - 1 for r in rounds)
        middle = changes[len(changes) // 2] if len(changes) % 2 else (
            changes[len(changes) // 2 - 1] + changes[len(changes) // 2]
        ) / 2
        base_ns = sorted(r["base"][name]["ns"] for r in rounds)[len(rounds) // 2]
        slower = sum(change > 0 for change in changes)
        lines.append(
            f"| `{name}` | {duration(base_ns)} | {middle:+.1%} | "
            f"{changes[0]:+.1%} … {changes[-1]:+.1%} | {slower}/{len(changes)} |"
        )
    lines.append(
        "\nA change is real when the whole range sits on one side of zero "
        "(head slower in every round, or in none)."
    )
    report = "\n".join(lines)
    print(report)
    (out / "ab.md").write_text(report + "\n", encoding="utf-8")
    return 0


def main() -> int:
    # Reports use arrows and emoji; Windows consoles default to a code page.
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("list", help="list benchmark targets")
    builder = commands.add_parser("build", help="compile benchmark executables for CI")
    builder.add_argument("--out", required=True, type=Path, help="empty directory for this revision")
    builder.add_argument("--root", default=str(ROOT), help="checkout to compile")
    builder.add_argument("--filter", help="only targets whose <crate>/<target> contains this")
    builder.add_argument("--allow-failed-targets", action="store_true",
                         help="record individual base build failures for comparison")
    runner = commands.add_parser("run", help="run benchmarks and save results")
    runner.add_argument("--label", required=True, help="result name, e.g. base or head")
    runner.add_argument("--out", default=".tmp/bench", help="results directory")
    runner.add_argument("--filter", help="only targets whose <crate>/<target> contains this")
    runner.add_argument("--root", default=str(ROOT), help="checkout to benchmark")
    for command in (runner, builder):
        command.add_argument("--suite", choices=("all", "widgets", "other"), default="all",
                             help="CI build group, defaulting to all packages")
    runner.add_argument("--programs", type=Path, help="executables under <dir>/<label>/<crate>/<target>")
    runner.add_argument("--shard", help="K/N: only the K-th of N balanced groups of targets")
    runner.add_argument(
        "--targets-of", type=Path, help="reuse the targets and case filters of an earlier result"
    )
    comparer = commands.add_parser("compare", help="compare two saved runs")
    comparer.add_argument("base")
    comparer.add_argument("head")
    comparer.add_argument("--threshold", type=float, default=10, help="percent")
    comparer.add_argument("--summary", help="append the Markdown report to this file")
    comparer.add_argument(
        "--confirm-base",
        help="base checkout: confirm flagged timings in both orders against --head-root",
    )
    comparer.add_argument("--head-root", default=str(ROOT), help="head checkout for --confirm-base")
    comparer.add_argument("--programs", type=Path, help="confirm with the original head and base executables")
    paired = commands.add_parser(
        "ab", help="alternate two checkouts several times and report the paired change"
    )
    paired.add_argument("--base-root", required=True, help="base checkout, e.g. a git worktree")
    paired.add_argument("--head-root", default=str(ROOT), help="head checkout")
    paired.add_argument("--filter", required=True, help="only targets whose <crate>/<target> contains this")
    paired.add_argument("--rounds", type=int, default=4, help="base/head pairs to run")
    paired.add_argument("--out", default=".tmp/bench/ab", help="results directory")
    args = parser.parse_args()
    if args.command == "list":
        for target in targets():
            print(f"{target['kind']:<10} {target['package']}/{target['name']}")
        return 0
    if args.command == "build":
        return build(args)
    if args.command == "ab":
        return ab(args)
    if args.command == "run" and args.targets_of:
        report = json.loads(args.targets_of.read_text(encoding="utf-8"))
        args.targets = report["targets"]
        args.case_filters = report.get("case_filters", {})
    return run(args) if args.command == "run" else compare(args)


if __name__ == "__main__":
    sys.exit(main())
