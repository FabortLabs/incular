"""Get the Flutter files that the parity tests read.

`incular_tests::fonts` loads Flutter's test fonts from `.tmp/flutter`, a
checkout of the Flutter repository. A full clone is large, so this gets only
the three files it opens, and checks each against its SHA-256. All three are
the same at tag 3.35.0 and at the parity revision, 3.50.0.

Files already present with the right hash are kept. In a git worktree the
main checkout's files are copied; anything else is downloaded.
"""
import hashlib
import subprocess
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DESTINATION = ROOT / ".tmp" / "flutter"
TAG = "3.35.0"
FILES = {
    "packages/flutter_tools/static/Ahem.ttf":
        "63d2abd0041c3e3b4b52ad8d382353b53c51c6785e76ce56ed9dacad2d2e31c4",
    "engine/src/flutter/testing/resources/RobotoSlab-VariableFont_wght.ttf":
        "181c83564e9cd1e0426a573dedf3ed6d9191c710c268aeb458e18ec5ad1031fd",
    "engine/src/flutter/runtime/test_font_data.cc":
        "c4ee3004a5599abf46fb9a9b257ea9ad9c29103e2d9258ddb535aac52564b72a",
}


def matches(path: Path, expected: str) -> bool:
    if not path.is_file():
        return False
    data = path.read_bytes()
    if path.suffix == ".cc":  # Git may check source out with CRLF on Windows.
        data = data.replace(b"\r\n", b"\n")
    return sha256(data) == expected


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def main_checkout() -> Path:
    """The checkout this worktree belongs to, or this one if it has none."""
    result = subprocess.run(
        ["git", "rev-parse", "--path-format=absolute", "--git-common-dir"],
        cwd=ROOT, capture_output=True, text=True)
    return Path(result.stdout.strip()).parent if result.returncode == 0 else ROOT


def main() -> int:
    shared = main_checkout() / ".tmp" / "flutter"
    for relative, expected in FILES.items():
        target = DESTINATION / relative
        if matches(target, expected):
            continue
        if matches(shared / relative, expected):
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes((shared / relative).read_bytes())
            print(f"copied {relative}")
            continue
        url = f"https://raw.githubusercontent.com/flutter/flutter/{TAG}/{relative}"
        with urllib.request.urlopen(url, timeout=60) as response:
            data = response.read()
        if sha256(data) != expected:
            print(f"{relative}: unexpected SHA-256 from {url}", file=sys.stderr)
            return 1
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
        print(f"fetched {relative}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
