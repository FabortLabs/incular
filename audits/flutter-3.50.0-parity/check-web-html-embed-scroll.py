"""Check real embedded-canvas DOM placement while its page scrolls."""
import importlib.util
from pathlib import Path
import sys

FRAME_PATH = Path(__file__).with_name("check-web-first-frame.py")
spec = importlib.util.spec_from_file_location("incular_web_first_frame", FRAME_PATH)
frame = importlib.util.module_from_spec(spec)
spec.loader.exec_module(frame)

frame.PAGE = """<!doctype html><html><head><meta charset="utf-8"></head>
<body style="margin:0">
<div id="scroller" style="position:fixed;left:40px;top:30px;width:620px;height:360px;overflow:auto">
  <div style="height:70px"></div>
  <canvas id="embedded-canvas" style="display:block;width:600px;height:400px"></canvas>
  <div style="height:500px"></div>
</div>
<script type="module">
import init, {start_html_view_fixture, creation_callbacks} from "./app.js";
await init();
start_html_view_fixture();
window.fixture = {creation_callbacks};
</script></body></html>"""

GET = "document.querySelector('[data-incular-platform-view]')"
CLIP = "window.saved.parentElement.parentElement"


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
        frame.evaluate(browser, session, "window.lastCanvasQueue.onSubmittedWorkDone()", promise=True)
        frame.wait_for(browser, session, f"!!{GET} && window.fixture.creation_callbacks() === 1")
        frame.evaluate(browser, session, f"window.saved = {GET}; "
                       "window.canvas = document.getElementById('embedded-canvas'); "
                       "window.scroller = document.getElementById('scroller')")
        assert frame.evaluate(browser, session, "document.querySelectorAll('canvas').length") == 1
        frame.wait_for(browser, session, "window.saved.getBoundingClientRect().width === 200")
        assert frame.evaluate(
            browser, session,
            "window.saved.getBoundingClientRect().x - window.canvas.getBoundingClientRect().x",
        ) == 200
        assert frame.evaluate(
            browser, session,
            "window.saved.getBoundingClientRect().y - window.canvas.getBoundingClientRect().y",
        ) == 150

        # Startup transfers keyboard focus without scrolling the enclosing page.
        assert frame.evaluate(browser, session, "document.activeElement === window.canvas")
        frame.evaluate(
            browser, session,
            "window.canvas.addEventListener('keydown', e => window.canvasKey = e.key, {once:true})",
        )
        for kind in ("keyDown", "keyUp"):
            browser.call(
                "Input.dispatchKeyEvent",
                {"type": kind, "key": "a", "code": "KeyA",
                 "windowsVirtualKeyCode": 65, "nativeVirtualKeyCode": 65},
                session=session,
            )
        frame.wait_for(browser, session, "window.canvasKey === 'a'")
        outer_offset = frame.evaluate(browser, session, "window.scroller.scrollTop")
        assert outer_offset == 0, f"canvas startup moved outer scrollTop to {outer_offset}"
        assert frame.evaluate(browser, session, "window.canvas.getBoundingClientRect().y") == 100
        assert frame.evaluate(browser, session, "window.saved.getBoundingClientRect().y") == 250

        frame.evaluate(
            browser, session,
            "Array.from(document.querySelectorAll('button')).find("
            "e => e.getAttribute('aria-label') === 'Enable accessibility').click()",
        )
        embedded_owner = ("Array.from(document.querySelectorAll('[data-incular-embedded-view]'))"
                          ".find(n => n.dataset.incularEmbeddedView === window.saved.dataset.incularPlatformView)")
        frame.wait_for(browser, session, f"!!{embedded_owner}")
        owner_metrics = frame.evaluate(
            browser, session,
            f"(() => {{ const n = {embedded_owner}; return [n.getBoundingClientRect().y, "
            "n.style.top, n.parentElement?.getAttribute('data-incular-semantics'), "
            "getComputedStyle(document.querySelector('[data-incular-semantics=host]')).transform, "
            "window.saved.getBoundingClientRect().y, window.canvas.getBoundingClientRect().y]; })()",
        )
        assert owner_metrics[0] == 250, owner_metrics

        frame.evaluate(browser, session, "window.scroller.scrollTop = 80")
        frame.animation_turns(browser, session, 5)
        assert frame.evaluate(browser, session, "window.canvas.getBoundingClientRect().y") == 20
        assert frame.evaluate(browser, session, "window.saved.getBoundingClientRect().y") == 170
        assert frame.evaluate(browser, session, f"{embedded_owner}.getBoundingClientRect().y") == 170

        frame.evaluate(browser, session, "window.scroller.scrollTop = 290")
        frame.animation_turns(browser, session, 5)
        assert frame.evaluate(
            browser, session,
            f"(() => {{ const r = {CLIP}.getBoundingClientRect(); return [r.y, r.height]; }})()",
        ) == [30, 30]
        assert frame.evaluate(browser, session, "document.elementFromPoint(340, 40) === window.saved")
        assert frame.evaluate(browser, session, "document.elementFromPoint(340, 20) !== window.saved")

        frame.evaluate(browser, session, "window.scroller.scrollTop = 350")
        frame.animation_turns(browser, session, 5)
        assert frame.evaluate(browser, session, f"getComputedStyle({CLIP}).display") == "none"
        assert frame.evaluate(browser, session, "window.saved.isConnected")

        frame.evaluate(browser, session, "window.scroller.scrollTop = 0")
        frame.animation_turns(browser, session, 5)
        assert frame.evaluate(browser, session, f"{GET} === window.saved")
        assert frame.evaluate(browser, session, "window.saved.getBoundingClientRect().y") == 250
        assert frame.evaluate(browser, session, "window.fixture.creation_callbacks()") == 1
        assert frame.evaluate(browser, session, "window.__smoke.errors") == []
        print("DOM view tracked a scrolled WebGPU canvas, clipped externally, and retained identity.")
    finally:
        browser.call("Target.closeTarget", {"targetId": target})


if __name__ == "__main__":
    frame.check = check
    sys.argv[0] = str(Path(__file__))
    frame.main()
