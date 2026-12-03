"""Run Incular's actual File Image constructor in Chromium WebAssembly."""
import argparse
import importlib.util
from pathlib import Path
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("web_smoke", ROOT / "scripts/web-smoke.py")
smoke = importlib.util.module_from_spec(spec)
spec.loader.exec_module(smoke)

PAGE = """<!doctype html><meta charset="utf-8"><script type="module">
try {
  const {default: init, open_local_image} = await import('./fixture.js');
  await init();
  try {
    open_local_image();
    window.fixtureResult = {trap: false, panic: null};
  } catch (error) {
    window.fixtureResult = {
      trap: error instanceof WebAssembly.RuntimeError,
      panic: window.incularFileImagePanic ?? null,
    };
  }
} catch (error) {
  window.fixtureResult = {loadError: String(error)};
}
</script>"""


def main():
    args = argparse.ArgumentParser()
    args.add_argument("wasm", type=Path)
    args.add_argument("--browser", required=True)
    args.add_argument("--wasm-bindgen", required=True)
    config = args.parse_args()

    with tempfile.TemporaryDirectory(prefix="incular-image-file-") as out:
        subprocess.run([
            config.wasm_bindgen, "--target", "web", "--out-dir", out,
            "--out-name", "fixture", str(config.wasm),
        ], check=True)
        (Path(out) / "index.html").write_text(PAGE, encoding="utf-8")
        server, port = smoke.serve(out)
        try:
            with smoke.Chrome(config.browser, False, False) as chrome:
                target = chrome.call("Target.createTarget", {"url": "about:blank"})["targetId"]
                session = chrome.call(
                    "Target.attachToTarget", {"targetId": target, "flatten": True}
                )["sessionId"]
                chrome.call("Page.navigate", {"url": f"http://127.0.0.1:{port}"}, session=session)
                deadline = time.monotonic() + 30
                state = None
                while state is None and time.monotonic() < deadline:
                    result = chrome.call("Runtime.evaluate", {
                        "expression": "window.fixtureResult", "returnByValue": True,
                    }, session=session)
                    state = result.get("result", {}).get("value")
                    if state is None:
                        time.sleep(0.1)

                assert state and state.get("trap"), state
                assert "Image.file is not supported on the web." in (state["panic"] or ""), state
                assert "Image::asset or a browser-compatible Image::provider" in state["panic"], state
                print("Chromium WebAssembly rejected the local file constructor and reported alternatives.")
        finally:
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    main()
