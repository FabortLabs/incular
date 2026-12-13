"""Drive a real pinned Flutter legacy preview through a new-file reload.

Run with a writable HOME and a populated PUB_CACHE, and set CHROME_EXECUTABLE
to the browser executable. This offline authored probe does not replace the
unmodified Flutter integration fixture or count as an upstream registration.
"""

import os
from pathlib import Path
import signal
import subprocess
import tempfile
import time


PIN = "ab2912035e160d9cad6306df307576da6128ebdb"


def wait_for(log, process, marker, seconds, offset=0, updated_registry=None):
    deadline = time.monotonic() + seconds
    with log.open("rb") as events:
        events.seek(offset)
        found = False
        trailing = b""
        while time.monotonic() < deadline:
            incoming = trailing + events.read()
            found |= marker in incoming
            trailing = incoming[-len(marker):]
            if found and (updated_registry is None or (
                updated_registry.is_file()
                and "incularNewPreview" in updated_registry.read_text(encoding="utf-8")
            )):
                return
            if process.poll() is not None:
                raise RuntimeError(
                    f"preview exited with {process.returncode} before {marker!r}; see {log}"
                )
            time.sleep(0.2)
    raise TimeoutError(f"preview did not reach {marker!r} within {seconds}s; see {log}")


def main():
    repo = Path(__file__).resolve().parents[3]
    sdk = repo / ".tmp/flutter"
    revision = subprocess.check_output(
        ["git", "-C", sdk, "rev-parse", "HEAD"], text=True
    ).strip()
    if revision != PIN:
        raise SystemExit(f"Expected pinned Flutter checkout {PIN}")
    chrome = os.environ.get("CHROME_EXECUTABLE")
    if not chrome or not os.access(chrome, os.X_OK):
        raise SystemExit("Set CHROME_EXECUTABLE to an executable Chrome or Chromium browser.")

    flutter = sdk / "bin/flutter"
    scratch = repo / ".tmp/flutter350-full-audit"
    scratch.mkdir(parents=True, exist_ok=True)
    evidence = Path(tempfile.mkdtemp(prefix="linux-legacy-preview-add-", dir=scratch))
    log = evidence / "flutter.log"
    print(f"Evidence: {evidence}", flush=True)
    env = dict(
        os.environ,
        CI="true",
        FLUTTER_SUPPRESS_ANALYTICS="true",
        DART_SUPPRESS_ANALYTICS="1",
        FLUTTER_SKIP_UPDATE_CHECK="true",
        CHROME_EXECUTABLE=str(Path(chrome).resolve()),
    )
    with tempfile.TemporaryDirectory(prefix="incular-flutter-legacy-add-") as temp, log.open("wb") as out:
        project = Path(temp)
        lib = project / "lib"
        lib.mkdir()
        (project / "pubspec.yaml").write_text(
            "name: incular_legacy_add_reference\npublish_to: none\nenvironment:\n"
            "  sdk: ^3.13.0-0\ndependencies:\n  flutter:\n    sdk: flutter\n",
            encoding="utf-8",
        )
        (lib / "main.dart").write_text(
            "import 'package:flutter/widgets.dart';\n"
            "void main() => runApp(const SizedBox.shrink());\n",
            encoding="utf-8",
        )
        subprocess.run(
            [flutter, "pub", "get", "--offline"],
            cwd=project, env=env, stdout=out, stderr=subprocess.STDOUT, check=True, timeout=45,
        )
        process = subprocess.Popen(
            [flutter, "widget-preview", "start", "--legacy-preview-detection",
             "--pub", "--offline", "--headless"],
            cwd=project, env=env, stdout=out, stderr=subprocess.STDOUT, start_new_session=True,
        )
        registry = project / ".widget_preview/lib/src/generated_preview.dart"
        try:
            wait_for(log, process, b"Done loading previews.", 210)
            assert "incularNewPreview" not in registry.read_text(encoding="utf-8")
            print("Pinned legacy browser preview ready before the source change.", flush=True)
            offset = log.stat().st_size
            (lib / "new_preview.dart").write_text(
                "import 'package:flutter/widgets.dart';\n"
                "import 'package:flutter/widget_previews.dart';\n"
                "@Preview()\n"
                "Widget incularNewPreview() => const SizedBox(width: 12, height: 34);\n",
                encoding="utf-8",
            )
            wait_for(log, process, b"Triggering reload based on change to preview set:",
                     60, offset, registry)
            (evidence / "generated_preview.dart").write_bytes(registry.read_bytes())
            print("New annotated file scheduled a legacy reload and entered the registry.")
        finally:
            # The probe owns this process, not any user or other test sessions.
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=15)
                except subprocess.TimeoutExpired:
                    os.killpg(process.pid, signal.SIGTERM)
                    process.wait(timeout=10)


if __name__ == "__main__":
    main()
