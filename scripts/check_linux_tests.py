"""Run the full Linux suite and verify existing failures against the base."""
import os
from pathlib import Path
import re
import subprocess
import sys
import xml.etree.ElementTree as ET


ROOT = Path(__file__).resolve().parents[1]
PROFILE = "linux-ci"


def quote_source(panic: str, directory: Path) -> str:
    """Name the panic location by its code, which edits above it do not move."""
    location = re.match(r"(.+?):(\d+)(?::\d+)?:?\n", panic)
    if location is None:
        return panic
    try:
        lines = (directory / location[1]).read_text(encoding="utf-8").splitlines()
    except OSError:  # Such as a location inside the standard library.
        return panic
    start = int(location[2]) - 1
    # An assertion often spans lines and starts with a bare `assert_eq!(`.
    code = " ".join(line.strip() for line in lines[start:start + 3])
    return f"{location[1]}: {code}\n{panic[location.end():]}" if code else panic


def failures(report: Path, directory: Path = ROOT) -> dict[tuple[str, str], str]:
    """Compare the failing test, panicking code and message, excluding the PID."""
    root = ET.parse(report).getroot()
    found = {}
    for case in root.iter("testcase"):
        failure = case.find("failure")
        if failure is None:
            continue
        name = case.attrib["classname"], case.attrib["name"]
        panic = (failure.text or "").partition(" panicked at ")[2]
        if not panic or failure.get("type") != "test failure with exit code 101":
            raise RuntimeError(f"Unexpected termination in {name}")
        found[name] = quote_source(panic, directory)
    if not found or root.get("errors") != "0" or len(found) != int(root.attrib["failures"]):
        raise RuntimeError("Incomplete or invalid failure report")
    return found


def run(directory: Path, names=()):
    # Nextest writes reports relative to its workspace even when both
    # checkouts share Cargo's compiled artifacts via CARGO_TARGET_DIR.
    report = directory / "target" / "nextest" / PROFILE / "results.xml"
    report.unlink(missing_ok=True)
    command = [
        "cargo", "test-all", "--locked", "--no-fail-fast", "--status-level", "fail",
        "--profile", PROFILE, "--config-file", str(ROOT / ".config/nextest.toml"),
        # The pixel tests of the facade, which Mesa's software driver renders.
        "--features", "incular-tests/vulkan",
    ]
    if names:
        command.extend(["--", "--exact", *sorted(names)])
    result = subprocess.run(command, cwd=directory)
    if result.returncode == 0:
        return {}
    if result.returncode != 100:  # nextest reserves 100 for a failed test run.
        result.check_returncode()
    return failures(report, directory)


def compare(current, previous, summary) -> int:
    regressions = 0
    for key, message in sorted(current.items()):
        changed = previous.get(key) != message
        regressions += changed
        status = "New or changed" if changed else "Also failed on base"
        print(f"- {status} — `{key[0]} {key[1]}`", file=summary)
    print(f"{regressions} new or changed failures, {len(current) - regressions} also on base")
    return int(regressions != 0)


def main() -> int:
    current = run(ROOT)
    if not current:
        return 0
    base = os.environ.get("TEST_BASE", "")
    if not re.fullmatch("[0-9a-f]{40}", base) or base == "0" * 40:
        return 1

    # Use the same toolchain, Flutter files, GPU driver and installed fonts.
    # Only the failing tests need to run twice. A missing test is a regression.
    checkout = Path(os.environ["RUNNER_TEMP"]) / "test-base"
    subprocess.run(["git", "worktree", "add", "--detach", str(checkout), base],
                   cwd=ROOT, check=True)
    (checkout / ".tmp").mkdir(exist_ok=True)
    (checkout / ".tmp/flutter").symlink_to(ROOT / ".tmp/flutter", target_is_directory=True)
    previous = run(checkout, {name for _, name in current})
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as summary:
        print(f"### Linux failures compared with `{base[:12]}`\n", file=summary)
        return compare(current, previous, summary)


if __name__ == "__main__":
    sys.exit(main())
