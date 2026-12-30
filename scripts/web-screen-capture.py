"""Presses the buttons of the screen_capture example in headless Chrome, whose
test flags answer the browser's dialog with a made-up screen.

    python scripts/web-smoke.py --examples screen_capture
    python scripts/web-screen-capture.py target/web-smoke/screen_capture
"""
import argparse
import importlib.util
import json
import sys
import time
from pathlib import Path

spec = importlib.util.spec_from_file_location("web_smoke", Path(__file__).with_name("web-smoke.py"))
web_smoke = importlib.util.module_from_spec(spec)
spec.loader.exec_module(web_smoke)

# The page mirrors its texts and buttons once a screen reader asks for them.
FIND = """
(() => {
  const all = [...document.querySelectorAll("[role], [aria-label], span, button")];
  const text = element => (element.getAttribute("aria-label") ?? element.textContent).trim();
  const enable = all.find(element => text(element) === "Enable accessibility");
  if (enable) { enable.click(); return null; }
  const found = all.filter(element => new RegExp("^(" + %s + ")$").test(text(element))).pop();
  if (!found) return null;
  const { x, y, width, height } = found.getBoundingClientRect();
  return { x: x + width / 2, y: y + height / 2, text: text(found) };
})()
"""

# Lets `STOP` end a capture as the browser's own button does.
KEEP_STREAMS = """
(() => {
  window.streams = [];
  const ask = MediaDevices.prototype.getDisplayMedia;
  MediaDevices.prototype.getDisplayMedia = async function (...args) {
    const stream = await ask.apply(this, args);
    streams.push(stream);
    return stream;
  };
})()
"""
STOP = "streams.at(-1).getVideoTracks()[0].dispatchEvent(new Event('ended'))"
HIDE_WEBGPU = "Object.defineProperty(Navigator.prototype, 'gpu', {get: () => undefined})"
RUNNING = "streams.filter(stream => stream.getTracks().some(track => track.readyState === 'live')).length"


class Page:
    def __init__(self, chrome, url, webgl):
        self.chrome = chrome
        target = chrome.call("Target.createTarget", {"url": "about:blank"})["targetId"]
        self.session = chrome.call("Target.attachToTarget", {"targetId": target, "flatten": True})["sessionId"]
        # All of the example is in view, so that a click finds each button.
        chrome.call("Emulation.setDeviceMetricsOverride",
                    {"width": 1024, "height": 1400, "deviceScaleFactor": 1, "mobile": False}, session=self.session)
        chrome.call("Page.enable", session=self.session)
        if webgl:
            chrome.call("Page.addScriptToEvaluateOnNewDocument", {"source": HIDE_WEBGPU}, session=self.session)
        chrome.call("Page.navigate", {"url": url}, session=self.session)

    def evaluate(self, expression):
        answer = self.chrome.call("Runtime.evaluate", {"expression": expression, "returnByValue": True},
                                  session=self.session)
        if "exceptionDetails" in answer:
            sys.exit(f"{answer['exceptionDetails']}")
        return answer["result"].get("value")

    def find(self, pattern):
        """Where the text that matches the whole pattern is, once it is there."""
        deadline = time.time() + 20
        while time.time() < deadline:
            found = self.evaluate(FIND % json.dumps(pattern))
            if found:
                return found
            time.sleep(0.2)
        sys.exit(f"the page does not show {pattern!r}")

    def click(self, text):
        found = self.find(text)
        place = {"x": found["x"], "y": found["y"], "button": "left", "clickCount": 1}
        for kind in ("mouseMoved", "mousePressed", "mouseReleased"):
            self.chrome.call("Input.dispatchMouseEvent", {"type": kind, **place}, session=self.session)

    def expect_running(self, count):
        running = self.evaluate(RUNNING)
        if running != count:
            sys.exit(f"{running} captures run, not {count}")


def check(chrome, url, webgl):
    page = Page(chrome, url, webgl)
    page.find("Nothing is captured")
    page.evaluate(KEEP_STREAMS)

    page.click("Capture")
    page.find("Stop")
    page.expect_running(1)
    page.click("Stop")
    page.find("Nothing is captured")
    page.expect_running(0)
    print("The app ends its capture.")

    page.click("Capture")
    page.find("Stop")
    page.evaluate(STOP)
    page.find("Nothing is captured")
    print("The user ends it in the browser.")

    page.click("Take a screenshot")
    print(f"A screenshot has {page.find('[1-9][0-9]* by [1-9][0-9]* pixels')['text']}.")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("page", help="directory that web-smoke.py built the example to")
    parser.add_argument("--browser", help="path to Chrome, Chromium or Edge")
    args = parser.parse_args()

    server, port = web_smoke.serve(Path(args.page))
    # Software rendering loses the WebGL context when a capture starts, so the
    # second page also has to get over that.
    for webgl in (False, True):
        print("WebGL2:" if webgl else "The browser's best:", flush=True)
        with web_smoke.Chrome(args.browser or web_smoke.find_browser(), headed=False, software=True) as chrome:
            check(chrome, f"http://127.0.0.1:{port}/index.html", webgl)
    server.shutdown()


if __name__ == "__main__":
    main()
