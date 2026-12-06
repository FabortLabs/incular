"""Verify the first-frame DOM event against the actual WGPU/Chromium host."""
import argparse
import base64
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
SMOKE_PATH = ROOT / "scripts" / "web-smoke.py"
spec = importlib.util.spec_from_file_location("incular_web_smoke", SMOKE_PATH)
smoke = importlib.util.module_from_spec(spec)
spec.loader.exec_module(smoke)

PAGE = """<!doctype html><html><head><meta charset="utf-8"></head><body>
<script type="module">
import init, {start_first_frame_fixture, release_first_frame, repaint_fixture}
  from "./app.js";
await init();
start_first_frame_fixture();
window.fixture = {release_first_frame, repaint_fixture};
</script></body></html>"""

EVENT_PROBE = """
window.readinessEvents = [];
window.canvasSubmissions = [];
let animationTurn = 0;
const originalRequestFrame = window.requestAnimationFrame.bind(window);
window.requestAnimationFrame = callback => originalRequestFrame(time => {
  animationTurn++;
  callback(time);
});
if (window.GPUCanvasContext) {
  // Distinguish real submissions to the swap chain from offscreen work or
  // just acquiring a surface texture. Multisample passes use resolveTarget.
  const surfaces = new WeakSet(), surfaceViews = new WeakSet();
  const surfaceEncoders = new WeakSet(), surfaceBuffers = new WeakSet();
  const texture = GPUCanvasContext.prototype.getCurrentTexture;
  GPUCanvasContext.prototype.getCurrentTexture = function (...args) {
    const result = texture.apply(this, args);
    surfaces.add(result);
    return result;
  };
  const view = GPUTexture.prototype.createView;
  GPUTexture.prototype.createView = function (...args) {
    const result = view.apply(this, args);
    if (surfaces.has(this)) surfaceViews.add(result);
    return result;
  };
  const renderPass = GPUCommandEncoder.prototype.beginRenderPass;
  GPUCommandEncoder.prototype.beginRenderPass = function (descriptor) {
    if (Array.from(descriptor.colorAttachments).some(attachment =>
      attachment && (surfaceViews.has(attachment.view) || surfaceViews.has(attachment.resolveTarget)))) {
      surfaceEncoders.add(this);
    }
    return renderPass.call(this, descriptor);
  };
  const copy = GPUCommandEncoder.prototype.copyTextureToTexture;
  GPUCommandEncoder.prototype.copyTextureToTexture = function (source, destination, size) {
    if (surfaces.has(destination.texture)) surfaceEncoders.add(this);
    return copy.call(this, source, destination, size);
  };
  const finish = GPUCommandEncoder.prototype.finish;
  GPUCommandEncoder.prototype.finish = function (...args) {
    const result = finish.apply(this, args);
    if (surfaceEncoders.has(this)) surfaceBuffers.add(result);
    return result;
  };
  const submit = GPUQueue.prototype.submit;
  GPUQueue.prototype.submit = function (buffers) {
    const submitted = Array.from(buffers);
    submit.call(this, submitted);
    if (submitted.some(buffer => surfaceBuffers.has(buffer))) {
      window.canvasSubmissions.push(animationTurn);
      window.lastCanvasQueue = this;
    }
  };
}
window.addEventListener("flutter-first-frame", event => {
  window.readinessEvents.push({
    tag: event.type,
    targetWasWindow: event.target === window,
    frames: window.__smoke.frames,
    submitted: window.canvasSubmissions.length,
    animationTurn,
  });
});
"""


def evaluate(browser, session, expression, *, promise=False):
    result = browser.call(
        "Runtime.evaluate",
        {"expression": expression, "awaitPromise": promise, "returnByValue": True},
        session=session,
    )
    if "exceptionDetails" in result:
        raise RuntimeError(str(result["exceptionDetails"]))
    return result["result"].get("value")


def wait_for(browser, session, expression, seconds=18):
    limit = time.monotonic() + seconds
    while time.monotonic() < limit:
        if evaluate(browser, session, expression):
            return
        if errors := evaluate(browser, session, "window.__smoke?.errors"):
            raise AssertionError(errors)
        time.sleep(0.05)
    raise AssertionError(
        (expression, evaluate(browser, session, "[window.__smoke, window.readinessEvents]"))
    )


def animation_turns(browser, session, count):
    evaluate(
        browser, session,
        f"new Promise(resolve => {{ let n = {count}; function tick() {{ "
        "if (--n === 0) setTimeout(resolve, 0); else requestAnimationFrame(tick); } "
        "requestAnimationFrame(tick); })",
        promise=True,
    )


def presented_pixel(browser, session, x=20, y=20):
    # Queue.submit alone can succeed before Chromium discovers an
    # unusable canvas device. Require its work and a real browser crop.
    evaluate(browser, session, "window.lastCanvasQueue.onSubmittedWorkDone()", promise=True)
    animation_turns(browser, session, 5)
    screenshot = browser.call(
        "Page.captureScreenshot",
        {"format": "png", "clip": {"x": x, "y": y, "width": 1, "height": 1, "scale": 1}},
        session=session,
    )
    _, _, rows, _ = smoke.decode_png(base64.b64decode(screenshot["data"]))
    return list(rows[0][:3])


def check(browser, url):
    target = browser.call("Target.createTarget", {"url": "about:blank"})["targetId"]
    session = browser.call(
        "Target.attachToTarget", {"targetId": target, "flatten": True}
    )["sessionId"]
    try:
        browser.call("Runtime.enable", session=session)
        browser.call("Page.enable", session=session)
        browser.call(
            "Page.addScriptToEvaluateOnNewDocument",
            {"source": 'const BACKEND = "webgpu";\n' + smoke.PROBE + EVENT_PROBE},
            session=session,
        )
        browser.call("Page.navigate", {"url": url}, session=session)
        wait_for(browser, session, "!!window.fixture && !!document.querySelector('canvas')")
        animation_turns(browser, session, 5)
        assert evaluate(browser, session, "window.readinessEvents.length") == 0
        assert evaluate(browser, session, "window.__smoke.frames") == 0

        assert evaluate(browser, session, "window.canvasSubmissions.length") == 0
        evaluate(browser, session, "window.fixture.release_first_frame()")
        wait_for(browser, session, "window.canvasSubmissions.length > 0")
        first_pixel = presented_pixel(browser, session)
        assert first_pixel == [230, 0, 20], first_pixel
        try:
            wait_for(browser, session, "window.readinessEvents.length > 0")
        except AssertionError as error:
            turns = evaluate(browser, session, "window.canvasSubmissions")
            raise AssertionError(
                f"WebGPU canvas submissions {turns} drew {first_pixel}; no readiness event: {error}"
            ) from error
        ready = evaluate(browser, session, "window.readinessEvents")
        assert len(ready) == 1 and ready[0]["frames"] > 0 and ready[0]["submitted"] > 0, ready
        assert ready[0]["tag"] == "flutter-first-frame" and ready[0]["targetWasWindow"], ready
        first_submit_turn = evaluate(browser, session, "window.canvasSubmissions[0]")
        assert ready[0]["animationTurn"] > first_submit_turn, (ready, first_submit_turn)
        assert "webgpu" in evaluate(browser, session, "window.__smoke.contexts")

        previous = evaluate(browser, session, "window.canvasSubmissions.length")
        evaluate(browser, session, "window.fixture.repaint_fixture()")
        wait_for(browser, session, f"window.canvasSubmissions.length > {previous}")
        second_pixel = presented_pixel(browser, session)
        assert second_pixel == [0, 30, 220], second_pixel
        assert evaluate(browser, session, "window.readinessEvents") == ready
        assert evaluate(browser, session, "window.__smoke.errors") == []
        print(json.dumps({
            "renderer": "wgpu/WebGPU", "event": ready[0], "deduplicated": True,
            "first_pixel": first_pixel, "second_pixel": second_pixel,
        }))
    finally:
        browser.call("Target.closeTarget", {"targetId": target})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("wasm", type=Path)
    parser.add_argument("--browser", default=os.environ.get("CHROME_EXECUTABLE"))
    parser.add_argument("--wasm-bindgen", default="wasm-bindgen")
    parser.add_argument(
        "--swiftshader-icd", type=Path,
        help="Linux SwiftShader Vulkan ICD from the Chrome for Testing bundle",
    )
    args = parser.parse_args()
    flags = []
    if args.swiftshader_icd is not None:
        icd = args.swiftshader_icd.resolve(strict=True)
        os.environ["VK_ICD_FILENAMES"] = os.environ["VK_DRIVER_FILES"] = str(icd)
        library_path = os.environ.get("LD_LIBRARY_PATH")
        os.environ["LD_LIBRARY_PATH"] = str(icd.parent) + (
            os.pathsep + library_path if library_path else ""
        )
        flags = [
            "--use-angle=vulkan", "--enable-features=Vulkan",
            "--disable-vulkan-surface", "--disable-gpu-sandbox",
        ]
    with tempfile.TemporaryDirectory(prefix="incular-web-first-frame-") as directory:
        subprocess.run(
            [args.wasm_bindgen, "--target", "web", "--no-typescript", "--out-dir",
             directory, "--out-name", "app", str(args.wasm)],
            check=True,
        )
        (Path(directory) / "index.html").write_text(PAGE, encoding="utf-8")
        server, port = smoke.serve(directory)
        try:
            with smoke.Chrome(
                args.browser or smoke.find_browser(), headed=False, software=True, extra_flags=flags
            ) as browser:
                check(browser, f"http://127.0.0.1:{port}/")
        finally:
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    main()
