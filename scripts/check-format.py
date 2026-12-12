"""Check formatting in batches of Cargo targets.

`cargo fmt --all` hands every target of the workspace members to a single
rustfmt command, which outgrows the Windows command line limit. Some packages
also exceed that limit on their own, so each command checks a batch of targets
that share the same Rust edition.
"""
import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TARGETS_PER_BATCH = 64


def main():
    metadata = json.loads(
        subprocess.run(
            ["cargo", "metadata", "--no-deps", "--format-version", "1", "--locked"],
            cwd=ROOT,
            check=True,
            capture_output=True,
            text=True,
        ).stdout
    )
    members = set(metadata["workspace_members"])
    local = sorted(
        (package for package in metadata["packages"] if package["id"] in members),
        key=lambda package: package["name"],
    )
    failed = []
    for package in local:
        print("Checking formatting: " + package["name"], flush=True)
        sources = sorted({target["src_path"] for target in package["targets"]})
        command = ["rustfmt", "--check", "--edition", package["edition"]]
        package_failed = False
        for offset in range(0, len(sources), TARGETS_PER_BATCH):
            batch = sources[offset : offset + TARGETS_PER_BATCH]
            if subprocess.run([*command, *batch], cwd=ROOT).returncode != 0:
                package_failed = True
        if package_failed:
            failed.append(package["name"])
    if failed:
        raise SystemExit("Unformatted packages: " + ", ".join(failed))


if __name__ == "__main__":
    main()
