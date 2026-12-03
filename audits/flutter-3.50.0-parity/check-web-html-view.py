"""Run an actual Chrome canvas and check the hosted HTML view lifecycle."""
import importlib.util
from pathlib import Path
import sys

FRAME_PATH = Path(__file__).with_name("check-web-first-frame.py")
spec = importlib.util.spec_from_file_location("incular_web_first_frame", FRAME_PATH)
frame = importlib.util.module_from_spec(spec)
spec.loader.exec_module(frame)

frame.PAGE = """<!doctype html><html><head><meta charset="utf-8"></head><body>
<script type="module">
import init, {start_html_view_fixture, resize_html_view, remove_html_view, creation_callbacks}
  from "./app.js";
await init();
start_html_view_fixture();
window.fixture = {resize_html_view, remove_html_view, creation_callbacks};
</script></body></html>"""

SELECTOR = "'[data-incular-platform-view]'"
GET = f"document.querySelector({SELECTOR})"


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
            {"source": 'const BACKEND = "webgpu";\n' + frame.smoke.PROBE + frame.EVENT_PROBE},
            session=session,
        )
        browser.call("Page.navigate", {"url": url}, session=session)
        frame.wait_for(browser, session, "!!window.fixture && window.readinessEvents.length === 1")
        frame.presented_pixel(browser, session)

        frame.wait_for(browser, session, f"!!{GET} && window.fixture.creation_callbacks() === 1")
        frame.evaluate(browser, session, f"window.saved = {GET}")
        assert frame.evaluate(browser, session, "window.saved.tagName") == "DIV"
        assert frame.evaluate(browser, session, f"document.querySelectorAll({SELECTOR}).length") == 1
        frame.wait_for(
            browser, session,
            f"{GET}.getBoundingClientRect().width === 200 && {GET}.getBoundingClientRect().height === 100",
        )

        assert frame.evaluate(browser, session, "window.saved.dataset.incularPlatformView !== ''")
        assert frame.evaluate(
            browser, session,
            "window.saved.getBoundingClientRect().x === (innerWidth - 200) / 2 && "
            "window.saved.getBoundingClientRect().y === (innerHeight - 100) / 2",
        )
        assert frame.evaluate(
            browser, session, "document.elementFromPoint(innerWidth / 2, innerHeight / 2) === window.saved"
        )

        frame.evaluate(browser, session, "window.fixture.resize_html_view()")
        frame.wait_for(
            browser, session,
            f"{GET}.getBoundingClientRect().width === 100 && {GET}.getBoundingClientRect().height === 50",
        )
        assert frame.evaluate(browser, session, f"{GET} === window.saved")
        assert frame.evaluate(browser, session, "window.fixture.creation_callbacks()") == 1

        frame.evaluate(browser, session, "window.fixture.remove_html_view()")
        frame.wait_for(browser, session, f"!{GET} && !window.saved.isConnected")
        assert frame.evaluate(browser, session, "window.fixture.creation_callbacks()") == 1
        assert frame.evaluate(browser, session, "window.__smoke.errors") == []
        print("DIV mounted, resized without recreation, and detached; one creation callback.")
    finally:
        browser.call("Target.closeTarget", {"targetId": target})


if __name__ == "__main__":
    frame.check = check
    sys.argv[0] = str(Path(__file__))
    frame.main()
