"""Read WebGPU pixels from the existing browser opened by the preview command."""

import base64
import importlib.util
import json
import os
from pathlib import Path
import sys
import time

SPEC = importlib.util.spec_from_file_location(
    "generated", Path(__file__).with_name("check-generated-preview-web.py")
)
generated = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(generated)
smoke = generated.smoke


def wait_for(get, seconds=35):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        value = get()
        if value:
            return value
        time.sleep(0.15)
    raise RuntimeError("the browser launched by the preview CLI did not render")


def browser_address(profile_path):
    if profile_path.is_file():
        port_file = Path(profile_path.read_text().strip()) / "DevToolsActivePort"
        if port_file.is_file():
            address = port_file.read_text().splitlines()
            if len(address) >= 2:
                return address[:2]


def main(profile_path, url, red=113, expected_target=None, reveal=False, search=False,
         documentation=False, theme=False):
    port, path = wait_for(lambda: browser_address(profile_path))
    browser = smoke.Chrome.__new__(smoke.Chrome)
    browser.socket = smoke.WebSocket("127.0.0.1", int(port), path)
    browser.next_id = 0
    browser.events = []
    try:
        def opened_page():
            infos = browser.call("Target.getTargets")["targetInfos"]
            return next((page["targetId"] for page in infos if page["url"] == url), None)

        target = wait_for(opened_page)
        if expected_target is not None:
            assert target == expected_target, (target, expected_target)
        session = browser.call("Target.attachToTarget", {
            "targetId": target, "flatten": True,
        })["sessionId"]

        def screenshot_with_preview(verify_top=False, count_blue=False, surface=None):
            ready_frames = generated.first_frame.evaluate(
                browser, session, "window.__previewReadyFrames"
            )
            if not ready_frames:
                return None
            assert ready_frames == 1, ready_frames
            snap = browser.call("Page.captureScreenshot", {"format": "png"}, session=session)
            width, height, rows, stride = smoke.decode_png(base64.b64decode(snap["data"]))
            if surface is not None:
                sample = (width - 6) * stride
                if rows[height - 6][sample:sample + 3] != bytes(surface):
                    return None
            if red is None:
                previous_colors = (bytes((113, 9, 15)), bytes((129, 9, 15)))
                assert not any(row[i:i + 3] in previous_colors for row in rows
                               for i in range(0, len(row), stride))
                return "empty"
            color = bytes((red, 9, 15))
            pixels = sum(row[i:i + 3] == color for row in rows for i in range(0, len(row), stride))
            if verify_top or count_blue:
                top = bytes((11, 93, 162))
                if count_blue:
                    blue = sum(row[i:i + 3] == top for row in rows
                               for i in range(0, len(row), stride))
                    return pixels, blue
                if not any(row[i:i + 3] == top for row in rows
                           for i in range(0, len(row), stride)):
                    return None
                return (pixels,)
            if red != 113 and pixels:
                previous = bytes((113, 9, 15))
                assert not any(row[i:i + 3] == previous for row in rows
                               for i in range(0, len(row), stride))
            if pixels and pixels != 34 * 20:
                points = [(i // stride, y) for y, row in enumerate(rows)
                          for i in range(0, len(row), stride) if row[i:i + 3] == color]
                xs, ys = zip(*points)
                print(f"Preview pixels: {pixels}; bounds {(min(xs), min(ys), max(xs), max(ys))}",
                      flush=True)
            return pixels if pixels else None

        def click(x, y):
            for kind in ("mousePressed", "mouseReleased"):
                browser.call("Input.dispatchMouseEvent", {
                    "type": kind, "x": x, "y": y, "button": "left", "clickCount": 1,
                }, session=session)

        def evaluate(script):
            return generated.first_frame.evaluate(browser, session, script)

        if theme:
            assert wait_for(screenshot_with_preview) == 34 * 20
            for query, red, surface in (
                ("theme=light&backgroundColor=%23fafafa&foregroundColor=%23123456", 113,
                 (250, 250, 250)),
                ("theme=dark&backgroundColor=%2311171f", 129, (17, 23, 31)),
                ("theme=dark&backgroundColor=%23ff9800", 129, (24, 26, 28)),
            ):
                address = url + "?" + query
                browser.call("Page.navigate", {"url": address}, session=session)
                wait_for(lambda: evaluate("location.href") == address)
                assert wait_for(lambda: screenshot_with_preview(surface=surface)) == 34 * 20
            print("The real browser gallery rendered valid IDE surfaces and a mode-appropriate fallback.")
            print(f"target={target}")
            return

        if documentation:
            assert wait_for(screenshot_with_preview) == "empty"
            evaluate("""(() => {
              window.previewDocumentationRequests = [];
              window.open = (...args) => { window.previewDocumentationRequests.push(args); };
              Array.from(document.querySelectorAll('button')).find(
                e => e.getAttribute('aria-label') === 'Enable accessibility'
              ).click();
            })()""")
            point = wait_for(lambda: evaluate("""(() => {
              const link = document.querySelector('[role="link"]');
              if (!link) return null;
              const { x, y, width, height } = link.getBoundingClientRect();
              return width && height ? [x + width / 2, y + height / 2] : null;
            })()"""))
            assert evaluate("window.previewDocumentationRequests.length") == 0
            browser.call("Input.dispatchMouseEvent", {
                "type": "mouseMoved", "x": point[0], "y": point[1],
            }, session=session)
            click(*point)
            request = ["https://github.com/FabortLabs/incular", "_blank", "noopener,noreferrer"]
            wait_for(lambda: evaluate("window.previewDocumentationRequests.length") == 1)
            assert evaluate("window.previewDocumentationRequests") == [request]
            evaluate("document.querySelector('[role=link]').focus()")
            assert evaluate("document.activeElement?.getAttribute('role') === 'link'")
            for kind in ("keyDown", "keyUp"):
                browser.call("Input.dispatchKeyEvent", {
                    "type": kind, "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13,
                }, session=session)
            wait_for(lambda: evaluate("window.previewDocumentationRequests.length") == 2)
            assert evaluate("window.previewDocumentationRequests") == [request, request]
            print("The real empty preview gallery opens documentation on pointer and keyboard activation.")
            print(f"target={target}")
            return

        if reveal:
            assert wait_for(lambda: screenshot_with_preview(verify_top=True)) == (0,)
            print("The first preview is visible and the last starts offscreen.", flush=True)
            # Model a pointer entering the viewport before scrolling. Winit
            # routes wheel deltas using the latest pointer position.
            browser.call("Input.dispatchMouseEvent", {
                "type": "mouseMoved", "x": 400, "y": 300,
            }, session=session)
            browser.call("Input.dispatchMouseEvent", {
                "type": "mouseWheel", "x": 400, "y": 300, "deltaX": 0, "deltaY": 1200,
            }, session=session)
        if search:
            expected = 34 * 20

            def has_cards(red, blue):
                return screenshot_with_preview(count_blue=True) == (red, blue)

            def editor_focused():
                return generated.first_frame.evaluate(
                    browser, session, "document.activeElement instanceof HTMLTextAreaElement"
                )

            wait_for(lambda: has_cards(expected, expected))
            click(160, 16)
            wait_for(editor_focused)
            browser.call("Input.insertText", {"text": "  CLI SELECTED  "}, session=session)
            wait_for(lambda: has_cards(expected, 0))
            click(780, 16)
            wait_for(lambda: has_cards(expected, expected))
            assert editor_focused(), "clearing the preview search blurred the editor"
            browser.call("Input.insertText", {"text": "blue first"}, session=session)
            wait_for(lambda: has_cards(0, expected))
            browser.call("Input.insertText", {"text": " unmatched"}, session=session)
            wait_for(lambda: has_cards(0, 0))
            click(780, 16)
            wait_for(lambda: has_cards(expected, expected))
            assert editor_focused(), "clearing an unmatched search blurred the editor"
            print("The real browser gallery filtered, cleared, and filtered again without refocusing.")
            print(f"target={target}")
            return
        rendered = wait_for(screenshot_with_preview)
        if red is None:
            assert rendered == "empty"
            print("CLI-launched Chromium rendered an empty gallery without stale preview pixels.")
        else:
            assert rendered == 34 * 20, f"expected 680 exact preview pixels, got {rendered}"
            print("CLI-launched Chromium rendered all 680 preview pixels without external navigation.")
        suffix = os.environ.get("INCULAR_PREVIEW_TEST_LOCATION_SUFFIX")
        if suffix:
            # Set the address once, without navigating. Later checks compare
            # the observed location after reload and never reapply settings.
            actual = evaluate(
                f"history.replaceState(null, '', location.pathname + {json.dumps(suffix)});"
                "location.search + location.hash"
            )
            assert actual == suffix
        print(f"target={target}")
    finally:
        browser.socket.close()


if __name__ == "__main__":
    reveal = len(sys.argv) > 3 and sys.argv[3] == "--reveal"
    search = len(sys.argv) > 3 and sys.argv[3] == "--search"
    documentation = len(sys.argv) > 3 and sys.argv[3] == "--documentation"
    theme = len(sys.argv) > 3 and sys.argv[3] == "--theme"
    red = None if documentation else 113
    if len(sys.argv) > 3 and not (reveal or search or documentation or theme):
        red = None if sys.argv[3] == "empty" else int(sys.argv[3])
    main(Path(sys.argv[1]), sys.argv[2], red,
         sys.argv[4] if len(sys.argv) > 4 else None, reveal=reveal, search=search,
         documentation=documentation, theme=theme)
