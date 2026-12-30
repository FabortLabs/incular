"""Check in headless Chrome that routes and the address bar follow each other,
with the `routes` example.

    python scripts/web-smoke.py --examples routes --out target/web-smoke
    python scripts/web-routes.py target/web-smoke/routes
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
  const text = element => element.getAttribute("aria-label") ?? element.textContent;
  const enable = all.find(element => text(element) === "Enable accessibility");
  if (enable) { enable.click(); return null; }
  const found = all.filter(element => text(element).trim() === %s).pop();
  if (!found) return null;
  const { x, y, width, height } = found.getBoundingClientRect();
  return { x: x + width / 2, y: y + height / 2 };
})()
"""


class Page:
    def __init__(self, chrome, url):
        self.chrome = chrome
        target = chrome.call("Target.createTarget", {"url": url})["targetId"]
        self.session = chrome.call("Target.attachToTarget", {"targetId": target, "flatten": True})["sessionId"]

    def run(self, script):
        answer = self.chrome.call("Runtime.evaluate", {"expression": script, "returnByValue": True},
                                  session=self.session)
        if "exceptionDetails" in answer:
            sys.exit(f"{answer['exceptionDetails']}")
        return answer["result"].get("value")

    def wait(self, script, wanted, what):
        deadline = time.time() + 20
        while time.time() < deadline:
            result = self.run(script)
            if wanted(result):
                return result
            time.sleep(0.2)
        sys.exit(f"{what}; the address is {self.run('location.hash')!r}")

    def shows(self, text):
        return self.wait(FIND % json.dumps(text), bool, f"the page does not show {text!r}")

    def is_at(self, address):
        self.wait("location.hash", lambda now: now == address, f"the page is not at {address!r}")

    def click(self, text):
        place = {**self.shows(text), "button": "left", "clickCount": 1}
        for kind in ("mouseMoved", "mousePressed", "mouseReleased"):
            self.chrome.call("Input.dispatchMouseEvent", {"type": kind, **place}, session=self.session)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("page", help="directory that web-smoke.py built the example to")
    parser.add_argument("--browser", help="path to Chrome, Chromium or Edge")
    args = parser.parse_args()

    server, port = web_smoke.serve(Path(args.page))
    with web_smoke.Chrome(args.browser or web_smoke.find_browser(), headed=False, software=True) as chrome:
        page = Page(chrome, f"http://127.0.0.1:{port}/index.html#/notes/1")
        page.shows("Travel")
        page.is_at("#/notes/1")
        print("The address opens its route.")

        page.click("Back")
        page.is_at("#/notes")
        page.click("Groceries")
        page.is_at("#/notes/0")
        page.shows("Oats, lemons and coffee.")
        print("The address follows the route.")

        page.run("history.back()")
        page.is_at("#/notes")
        page.shows("The order is in the path, so a link keeps it.")
        page.run("location.hash = '#/nowhere'")
        page.shows("No page /nowhere")
        page.click("Home")
        page.is_at("#/")
        page.run("history.back()")
        page.shows("No page /nowhere")
        print("The route follows the browser's history.")
    server.shutdown()


if __name__ == "__main__":
    main()
