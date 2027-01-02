"""Shadow-only selection for the unchanged Linux Rust regression suite.

Never runs tests or changes CI's test filter. Includes the monolithic
integration suite even for leaf-only changes: it mounts other crates' tests
by path, outside Cargo's dependency graph.
"""
import argparse
from collections import defaultdict, deque
from pathlib import Path, PurePosixPath
import json
import os
import re
import shlex
import subprocess
import tomllib
import xml.etree.ElementTree as ET


ROOT = Path(__file__).resolve().parents[1]
REPORT = ROOT / "target/nextest/linux-ci/results.xml"
INTEGRATION = "incular-tests"


def run(root, *command):
    return subprocess.check_output(command, cwd=root, timeout=90)


def reference_packages(root):
    """Read the exact package set rather than duplicating the CI alias."""
    config = tomllib.loads((root / ".cargo/config.toml").read_text(encoding="utf-8"))
    words = shlex.split(config["alias"]["test-all"])
    args = words[2:]
    if (words[:2] != ["nextest", "run"] or not args or len(args) % 2
            or any(flag != "-p" for flag in args[::2])
            or any(not re.fullmatch(r"[a-zA-Z0-9_-]+", name) for name in args[1::2])):
        raise ValueError("unrecognised test-all alias")
    packages = set(args[1::2])
    if INTEGRATION not in packages:
        raise ValueError("integration package absent from reference")
    return packages


def changed_files(root, base, head):
    if not all(re.fullmatch(r"[0-9a-f]{40}", rev) and rev != "0" * 40
               for rev in (base, head)):
        raise ValueError("missing or invalid base/head")
    # Incomparable histories can have a different dependency graph. Widen.
    run(root, "git", "merge-base", "--is-ancestor", base, head)
    raw = run(root, "git", "diff", "--name-only", "-z", "--no-renames", base, head, "--")
    return [path.decode("utf-8") for path in raw.split(b"\0") if path]


def metadata(root):
    # No target filter, no feature filtering or registry download. Manifest
    # dependencies include normal, optional, build, dev and all target cfgs.
    return json.loads(run(root, "cargo", "metadata", "--locked", "--no-deps",
                          "--all-features", "--format-version=1"))


def plan(root, reference, files, graph):
    """Return (candidate package set, explanation); uncertainty means full."""
    packages = graph["packages"]
    if ({p["id"] for p in packages} != set(graph["workspace_members"])
            or Path(graph["workspace_root"]).resolve() != root.resolve()):
        return reference, "incomplete workspace metadata"
    names = {p["name"]: p for p in packages}
    if len(names) != len(packages) or not reference <= names.keys():
        return reference, "ambiguous or missing package"
    paths = {Path(p["manifest_path"]).resolve().parent: name for name, p in names.items()}
    if len(paths) != len(packages) or any(not p.is_relative_to(root.resolve()) for p in paths):
        return reference, "ambiguous or outside workspace package"
    reverse = defaultdict(set)
    macro = set()
    for name, package in names.items():
        if any("proc-macro" in target["kind"] for target in package["targets"]):
            macro.add(name)
        for dep in package["dependencies"]:
            path = dep.get("path")
            if path:
                dependency = paths.get(Path(path).resolve())
                if dependency is None:
                    return reference, "unmapped local dependency"
                reverse[dependency].add(name)
            elif dep["name"] in names:
                # A name match without a path may have a registry override.
                reverse[dep["name"]].add(name)

    roots = set()
    for file in files:
        relative = PurePosixPath(file)
        if relative.is_absolute() or ".." in relative.parts:
            return reference, "unknown changed path"
        full = root.resolve() / Path(relative)
        if full.is_symlink() or full.resolve() != full:
            return reference, "symlink or redirected input"
        candidates = [p for p in paths if full.is_relative_to(p)]
        if not candidates:
            return reference, "shared/unknown input"
        package = max(candidates, key=lambda p: len(p.parts))
        parts = full.relative_to(package).parts
        # Manifest/feature/lock changes, build scripts, shaders/assets, native
        # platform glue, fixtures and any unknown layout always widen.
        if (len(parts) < 2 or parts[0] not in {"src", "tests"}
                or relative.suffix != ".rs" or "fixtures" in parts
                or "build.rs" in parts):
            return reference, "non-ordinary Rust input (manifest, asset, build or fixture)"
        roots.add(paths[package])
        if paths[package] == INTEGRATION:
            return reference, "shared integration harness"

    if not roots:
        return reference, "empty diff"
    affected = set(roots)
    queue = deque(roots)
    while queue:
        for parent in reverse[queue.popleft()]:
            if parent not in affected:
                affected.add(parent)
                queue.append(parent)
    if affected & macro:
        return reference, "procedural macro affected"
    # The central suite imports other crate/example test files by path.
    # Even if Cargo metadata has no edge, retain that entire suite.
    return (affected & reference) | {INTEGRATION}, "reverse dependencies + shared integration suite"


def selected(root, base, head):
    try:
        reference = reference_packages(root)
    except (OSError, ValueError, KeyError, TypeError):
        return set(), set(), "unrecognised reference suite; full alias only"
    try:
        if run(root, "git", "status", "--porcelain", "--untracked-files=normal"):
            return reference, reference, "working tree differs from HEAD"
        files = changed_files(root, base, head)
        candidate, reason = plan(root, reference, files, metadata(root))
    except (OSError, ValueError, KeyError, TypeError, RuntimeError, subprocess.SubprocessError):
        candidate, reason = reference, "missing/inconclusive diff or Cargo metadata"
    return reference, candidate, reason


def compare_report(path, reference, candidate):
    """Observe actual test counts, summed durations and omitted failures.

    Nextest's JUnit binary id is the package for a library or
    package::target (possibly package::kind/target) for other binaries.
    An unknown id/report is inconclusive, not evidence of no missed failures.
    """
    root = ET.parse(path).getroot()
    if root.tag != "testsuites" or not reference or int(root.get("skipped", "0")) != 0:
        raise ValueError("not a recognised full-suite report")
    totals = {"tests": 0, "candidate": 0, "seconds": 0., "candidate_seconds": 0.,
              "failures": 0, "missed": 0}
    for suite in root.iter("testsuite"):
        cases = list(suite.findall("testcase"))
        for case in cases:
            binary = case.attrib["classname"]
            package = binary.split("::", 1)[0]
            if package not in reference or "skipped" in {c.tag for c in case}:
                raise ValueError("unknown binary or incomplete test result")
            elapsed = float(case.attrib["time"])
            if not 0 <= elapsed < float("inf"):
                raise ValueError("invalid duration")
            failure = case.find("failure") is not None or case.find("error") is not None
            totals["tests"] += 1
            totals["seconds"] += elapsed
            totals["failures"] += int(failure)
            if package in candidate:
                totals["candidate"] += 1
                totals["candidate_seconds"] += elapsed
            elif failure:
                totals["missed"] += 1
    if (totals["tests"] == 0 or int(root.attrib["tests"]) != totals["tests"]
            or int(root.attrib["failures"]) + int(root.attrib["errors"]) != totals["failures"]):
        raise ValueError("incomplete test report")
    return totals


def describe(reference, candidate, reason, report):
    lines = ["### Rust regression selection (shadow only)",
             "The mandatory full Linux suite remains unchanged; the selector skipped no tests.",
             f"Reason: {reason}."]
    if reference:
        lines.append(f"Candidate: {len(candidate)}/{len(reference)} reference packages.")
        lines.append("Selected: " + ", ".join(sorted(candidate)))
        if candidate != reference:
            expression = " | ".join(f"package(={name})" for name in sorted(candidate))
            lines.append("Proposed filter (not executed): `cargo test-all --locked "
                         "--features incular-tests/vulkan -E " + shlex.quote(expression) + "`")
    try:
        result = compare_report(report, reference, candidate)
        lines.append(f"Full report: {result['candidate']}/{result['tests']} tests selected; "
                     f"{result['candidate_seconds']:.2f}/{result['seconds']:.2f} summed test seconds "
                     "(not wall time or build savings).")
        lines.append(f"Omitted failures/errors: {result['missed']}/{result['failures']}. "
                     "Any omission disproves the proposed filter; a clean report does not prove safety.")
    except (OSError, ValueError, KeyError, ET.ParseError):
        lines.append("Full report missing or inconclusive; cannot compare test execution or omissions.")
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", default=os.environ.get("TEST_BASE", ""))
    parser.add_argument("--report", type=Path, default=REPORT)
    args = parser.parse_args()
    try:
        head = run(ROOT, "git", "rev-parse", "HEAD").decode().strip()
    except (OSError, ValueError, subprocess.SubprocessError):
        head = ""
    result = describe(*selected(ROOT, args.base, head), args.report)
    print(result)
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8") as out:
            print(result, file=out)


if __name__ == "__main__":
    main()
