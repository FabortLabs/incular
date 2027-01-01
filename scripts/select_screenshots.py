"""Select examples for a pull request. An unknown input needs the full suite."""
import os
from pathlib import Path
import re
import subprocess


# These files cannot change an example binary or the screenshot runner.
OTHER_CHECKS = {
    ".config/nextest.toml",
    ".github/workflows/benchmarks.yml",
    ".github/workflows/build.yml",
    ".github/workflows/package.yml",
    "scripts/bench.py",
    "scripts/test_bench.py",
    "scripts/check_linux_tests.py",
    "scripts/check-package.py",
    "scripts/fetch-test-fixtures.py",
    "scripts/tests/test_check_linux_tests.py",
}


def select(paths, examples=Path("examples")):
    """Return None for all examples, an empty set for none, or the changed apps."""
    if not paths:
        return None
    names = set()
    for path in paths:
        if (path in OTHER_CHECKS or path.endswith(".md")
                or path.startswith(("docs/", "harness/", "benchmarks/", ".github/readme/"))
                or re.fullmatch(r"crates/[^/]+/(tests|benches)/.+\.rs", path)):
            continue
        # Each app owns its Rust sources. Manifests, shared UI, assets and
        # removing an app can affect the whole workspace.
        match = re.fullmatch(r"examples/([a-z0-9_]+)/.+\.rs", path)
        if not match or not (examples / match[1] / "Incular.toml").is_file():
            return None
        names.add(match[1])
    return names


def changed_paths(base):
    """Compare the checkout with the actual base, including both sides of moves."""
    try:
        parent = subprocess.check_output(["git", "rev-parse", "HEAD^1"], text=True).strip()
        if not base or base != parent:
            return []
        diff = subprocess.check_output([
            "git", "diff", "--no-renames", "--name-only", "-z", parent, "HEAD", "--",
        ])
    except (OSError, subprocess.CalledProcessError):
        return []
    return [os.fsdecode(name) for name in diff.split(b"\0") if name]


if __name__ == "__main__":
    names = select(changed_paths(os.environ.get("BASE_SHA")))
    if names is None:
        print("Full screenshot suite")
    elif names:
        apps = ",".join(sorted(names))
        print(f"Selected examples: {apps}")
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
            print(f"examples={apps}", file=output)
    else:
        print("No example, framework or screenshot inputs changed")
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
            print("skip=true", file=output)
