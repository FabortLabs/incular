#!/usr/bin/env bash
# Exercise actual wasm32 application notice collection in a browser.
set -euo pipefail
audit=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$audit/../.." && pwd -P)
cd "$root"
: "${CHROME_EXECUTABLE:?Set CHROME_EXECUTABLE to Chrome or Chromium}"
: "${WASM_BINDGEN:=wasm-bindgen}"
version=$(python3 -c '
import tomllib
with open("Cargo.lock", "rb") as lock:
    print(next(p["version"] for p in tomllib.load(lock)["package"] if p["name"] == "wasm-bindgen"))
')
[[ $("$WASM_BINDGEN" --version) == "wasm-bindgen $version" ]]
mkdir -p .tmp
fixture=$(mktemp -d "$root/.tmp/incular-web-licenses-XXXXXXXX")
TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}"
CARGO_TARGET_DIR="$TARGET_DIR" nice -n 12 cargo build --locked --offline -j1 -p incular-runtime \
    --target wasm32-unknown-unknown --example flutter350_application_license_notices_web
"$WASM_BINDGEN" --target web --out-dir "$fixture" --out-name fixture \
    "$TARGET_DIR/wasm32-unknown-unknown/debug/examples/flutter350_application_license_notices_web.wasm"
cat > "$fixture/index.html" <<'HTML'
<!doctype html>
<meta charset="utf-8">
<title>Packaged license notices</title>
<output id="result">pending</output>
<script type="module">
  import init, {run_notice_checks} from './fixture.js';
  const result = document.getElementById('result');
  try {
    await init();
    await run_notice_checks();
    result.textContent = 'PASS';
  } catch (error) {
    result.textContent = String(error);
  }
</script>
HTML
python3 - "$fixture" "$CHROME_EXECUTABLE" <<'PY'
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from subprocess import run
from sys import argv
from threading import Thread

fixture, chrome = argv[1:]
with ThreadingHTTPServer(
    ("127.0.0.1", 0), partial(SimpleHTTPRequestHandler, directory=fixture)
) as server:
    thread = Thread(target=server.serve_forever, daemon=True)
    thread.start()
    address = "http://127.0.0.1:%d/" % server.server_address[1]
    try:
        result = run(
            [chrome, "--headless", "--no-sandbox", "--disable-dev-shm-usage",
             "--disable-background-networking", "--disable-sync", "--no-first-run",
             "--dump-dom", "--virtual-time-budget=16000",
             f"--user-data-dir={fixture}/chrome-profile", address],
            capture_output=True, check=False, timeout=50, text=True,
        )
    finally:
        server.shutdown()
        thread.join()

Path(fixture, "result.html").write_text(result.stdout)
Path(fixture, "chrome.log").write_text(result.stderr)
if result.returncode or '<output id="result">PASS</output>' not in result.stdout:
    raise SystemExit(f"Browser proof failed; see {fixture}/result.html and chrome.log")
print(f"Application browser notice checks passed: {fixture}")
PY
