"""Check notifications in headless Chrome, with the `notifications` example.

Shows one through the service worker, presses its button and taps it, with the
page open and closed, and looks at what the page says then. A test cannot click
a notification for real, so it sends the worker the event that a click would;
Chrome then refuses to bring the page to the front, which is not checked.

    python scripts/web-smoke.py --examples notifications --out target/web-smoke
    python scripts/web-notifications.py target/web-smoke/notifications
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

WEBGL = 'Object.defineProperty(Navigator.prototype, "gpu", { get: () => undefined });'

SHOWN = """
registration.getNotifications().then(all => all.map(({ title, body, tag, actions }) =>
  ({ title, body, tag, actions: actions.map(({ action }) => action) })))
"""

CLICK = """
registration.getNotifications({ tag: "tea" }).then(([notification]) => {
  dispatchEvent(new NotificationEvent("notificationclick", { notification, action: %s }));
})
"""

TEA = [{"title": "Tea is ready", "body": "It has steeped for 4 minutes.", "tag": "tea",
        "actions": ["longer"]}]


def wait(what, look, page=None):
    deadline = time.time() + 20
    while time.time() < deadline:
        result = look()
        if result:
            return result
        time.sleep(0.2)
    if page:
        page.describe()
    sys.exit(f"timed out: {what}")


class Page:
    def __init__(self, chrome, url):
        self.chrome = chrome
        self.target = chrome.call("Target.createTarget", {"url": "about:blank"})["targetId"]
        self.session = attach(chrome, self.target)
        chrome.call("Runtime.enable", session=self.session)
        chrome.call("Page.enable", session=self.session)
        # Like web-smoke.py on CI: the runners' software WebGPU fails.
        chrome.call("Page.addScriptToEvaluateOnNewDocument", {"source": WEBGL}, session=self.session)
        chrome.call("Page.navigate", {"url": url}, session=self.session)

    def find(self, text):
        return wait(f"the page does not show {text!r}",
                    lambda: evaluate(self.chrome, self.session, FIND % json.dumps(text)), self)

    def describe(self):
        print("The page says:", evaluate(self.chrome, self.session, "document.body.innerText"))
        for event in self.chrome.events:
            params = event.get("params", {})
            if event.get("method") == "Runtime.consoleAPICalled":
                print("Console:", *[part.get("value", part.get("description")) for part in params["args"]])
            elif event.get("method") == "Runtime.exceptionThrown":
                print("Exception:", json.dumps(params["exceptionDetails"])[:1000])

    def click(self, text):
        place = {**self.find(text), "button": "left", "clickCount": 1}
        for kind in ("mouseMoved", "mousePressed", "mouseReleased"):
            self.chrome.call("Input.dispatchMouseEvent", {"type": kind, **place}, session=self.session)

    def close(self):
        self.chrome.call("Target.closeTarget", {"targetId": self.target})


def attach(chrome, target):
    return chrome.call("Target.attachToTarget", {"targetId": target, "flatten": True})["sessionId"]


def evaluate(chrome, session, expression):
    answer = chrome.call("Runtime.evaluate", {"expression": expression, "awaitPromise": True,
                                              "returnByValue": True}, session=session)
    if "exceptionDetails" in answer:
        sys.exit(f"{answer['exceptionDetails']}")
    return answer["result"].get("value")


def worker(chrome):
    def find():
        targets = chrome.call("Target.getTargets")["targetInfos"]
        return next((target["targetId"] for target in targets if target["type"] == "service_worker"), None)

    return attach(chrome, wait("no service worker runs", find))


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("page", help="directory that web-smoke.py built the example to")
    parser.add_argument("--headed", action="store_true", help="show the browser window")
    parser.add_argument("--browser", help="path to Chrome, Chromium or Edge")
    args = parser.parse_args()

    server, port = web_smoke.serve(Path(args.page))
    url = f"http://127.0.0.1:{port}/index.html"
    with web_smoke.Chrome(args.browser or web_smoke.find_browser(), headed=args.headed, software=True) as chrome:
        chrome.call("Browser.grantPermissions",
                    {"origin": f"http://127.0.0.1:{port}", "permissions": ["notifications"]})
        page = Page(chrome, url)
        page.find("Nothing yet.")

        page.click("Show")
        background = worker(chrome)
        shown = lambda: evaluate(chrome, background, SHOWN)
        time.sleep(4)
        print("TRIAL worker", evaluate(chrome, background, """(async () => {
          const before = (await registration.getNotifications()).length;
          let error = null;
          try { await registration.showNotification("x", { tag: "x" }); } catch (e) { error = String(e); }
          const after = (await registration.getNotifications()).length;
          return JSON.stringify([before, error, after, Notification.permission, registration.scope, registration.active?.state]);
        })()"""))
        print("TRIAL page", evaluate(chrome, page.session, """(async () => {
          const all = await navigator.serviceWorker.getRegistrations();
          const out = [];
          for (const r of all) out.push([r.scope, r.active?.state, (await r.getNotifications()).map(n => n.title)]);
          return JSON.stringify([out, Notification.permission, Notification.maxActions, isSecureContext]);
        })()"""))
        wait("the notification does not show", shown, page)
        if shown() != TEA:
            sys.exit(f"shown: {shown()}")
        evaluate(chrome, background, CLICK % '"longer"')
        page.find("You let it steep longer.")
        wait("a pressed notification stays", lambda: shown() == [])
        print("A button reaches the open page.")

        page.click("Show")
        wait("the second notification does not show", shown)
        page.click("Cancel")
        wait("a cancelled notification stays", lambda: shown() == [])
        print("Cancel takes it away.")

        page.click("Show")
        wait("the third notification does not show", shown)
        page.close()
        evaluate(chrome, background, CLICK % '""')
        wait("a tapped notification stays", lambda: shown() == [])
        page = Page(chrome, url)
        page.find("You opened the notification.")
        print("A tap waits for a page that was closed.")
    server.shutdown()


if __name__ == "__main__":
    main()
