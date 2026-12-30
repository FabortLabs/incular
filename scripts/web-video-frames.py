"""Reads frames of a video element in headless Chrome, where the element may
show something else by the time a frame is read.

    python scripts/web-video-frames.py
"""
import argparse
import importlib.util
import json
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location("web_smoke", Path(__file__).with_name("web-smoke.py"))
web_smoke = importlib.util.module_from_spec(spec)
spec.loader.exec_module(web_smoke)

PAGE = """<!doctype html><script type="module">
import init, { keep } from "./app.js";

// A video of one color.
async function play(color, width, height) {
  const canvas = Object.assign(document.createElement("canvas"), { width, height });
  const context = canvas.getContext("2d");
  const paint = () => { context.fillStyle = color; context.fillRect(0, 0, canvas.width, canvas.height); };
  paint();
  const timer = setInterval(paint, 30);
  const video = Object.assign(document.createElement("video"), { muted: true, srcObject: canvas.captureStream() });
  await video.play();
  return { canvas, video, timer };
}
const answer = frame => frame.read().then(pixels => [pixels.length, ...pixels.slice(0, 4)], error => String(error));

window.checks = (async () => {
  await init();
  const red = await play("#f00", 64, 48);
  const kept = keep(red.video);
  const fresh = await answer(kept);
  const resized = new Promise(done => red.video.addEventListener("resize", done, { once: true }));
  red.canvas.height = 20;
  await resized;
  // The canvas was empty until it was painted again.
  await new Promise(done => setTimeout(done, 500));
  const shrunk = await answer(kept);
  const blue = await play("#00f", 64, 48);
  const other = await answer(keep(blue.video));
  clearInterval(red.timer);
  red.video.srcObject = null;
  return { fresh, shrunk, other, closed: await answer(kept) };
})();
</script>"""
EXPECTED = {
    "fresh": [64 * 48 * 4, 255, 0, 0, 255],
    "shrunk": [64 * 48 * 4, 255, 0, 0, 255],
    "other": [64 * 48 * 4, 0, 0, 255, 255],
    # Neither black nor the blue that was read last.
    "closed": "the device or its system is not available now",
}


def build(out):
    command = ["cargo", "test", "--locked", "--no-run", "--target", web_smoke.TARGET, "-p", "incular-video",
               "--test", "web", "--message-format", "json"]
    lines = subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True).stdout.splitlines()
    built = next(path for path in (json.loads(line).get("executable") for line in lines) if path)
    subprocess.run(["wasm-bindgen", "--target", "web", "--no-typescript", "--out-dir", out, "--out-name", "app", built],
                   check=True)
    Path(out, "index.html").write_text(PAGE, encoding="utf-8")


def close_to(answer, expected):
    if isinstance(answer, str) or isinstance(expected, str):
        return answer == expected
    # Colors change a little on their way through a video.
    return len(answer) == len(expected) and answer[0] == expected[0] and all(
        abs(a - b) <= 12 for a, b in zip(answer[1:], expected[1:]))


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--browser", help="path to Chrome, Chromium or Edge")
    args = parser.parse_args()
    with TemporaryDirectory() as out:
        build(out)
        server, port = web_smoke.serve(out)
        with web_smoke.Chrome(args.browser or web_smoke.find_browser(), headed=False, software=True) as chrome:
            target = chrome.call("Target.createTarget", {"url": "about:blank"})["targetId"]
            session = chrome.call("Target.attachToTarget", {"targetId": target, "flatten": True})["sessionId"]
            chrome.call("Page.navigate", {"url": f"http://127.0.0.1:{port}/index.html"}, session=session)
            # The page's own script may not have run yet.
            wait = "(async () => { while (!window.checks) await new Promise(done => setTimeout(done, 50)); return checks; })()"
            result = chrome.call("Runtime.evaluate", {"expression": wait, "awaitPromise": True, "returnByValue": True},
                                 session=session)
        server.shutdown()
    if "exceptionDetails" in result:
        sys.exit(f"{result['exceptionDetails']}")
    answers = result["result"]["value"]
    wrong = [name for name, expected in EXPECTED.items() if not close_to(answers[name], expected)]
    for name in wrong:
        print(f"{name}: {answers[name]}, not {EXPECTED[name]}")
    sys.exit(f"{len(wrong)} frames read wrong" if wrong else print("Every frame read what it should."))


if __name__ == "__main__":
    main()
