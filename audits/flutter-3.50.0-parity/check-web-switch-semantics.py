"""Verify declared switch state through a real WebGPU host and Chromium accessibility."""
import importlib.util
from pathlib import Path

spec = importlib.util.spec_from_file_location(
    "incular_web_first_frame", Path(__file__).with_name("check-web-first-frame.py")
)
frame = importlib.util.module_from_spec(spec)
spec.loader.exec_module(frame)
frame.PAGE = """<!doctype html><html><head><meta charset="utf-8"></head><body>
<script type="module">
import init, {start_switch_fixture, set_switch_value} from "./app.js";
await init();
start_switch_fixture();
window.fixture = {set_switch_value};
</script></body></html>"""

SWITCH = "document.querySelector('[role=switch][aria-label=\"Test switch\"]')"
CHECKBOX = "document.querySelector('[role=checkbox][aria-label=\"Checked control\"]')"
COMMAND = "document.querySelector('[role=button][aria-label=\"Command control\"]')"


def check(browser, url):
    target = browser.call("Target.createTarget", {"url": "about:blank"})["targetId"]
    session = browser.call(
        "Target.attachToTarget", {"targetId": target, "flatten": True}
    )["sessionId"]

    def evaluate(source):
        return frame.evaluate(browser, session, source)

    def checked(name, role):
        nodes = browser.call("Accessibility.getFullAXTree", session=session)["nodes"]
        node = next(
            node for node in nodes
            if node.get("name", {}).get("value") == name
            and node.get("role", {}).get("value") == role
        )
        return next(
            (prop["value"]["value"] for prop in node.get("properties", [])
             if prop["name"] == "checked"),
            None,
        )

    try:
        browser.call("Runtime.enable", session=session)
        browser.call("Page.enable", session=session)
        browser.call("Accessibility.enable", session=session)
        browser.call(
            "Page.addScriptToEvaluateOnNewDocument",
            {"source": 'const BACKEND = "webgpu";\n' + frame.smoke.PROBE + frame.EVENT_PROBE},
            session=session,
        )
        browser.call("Page.navigate", {"url": url}, session=session)
        frame.wait_for(browser, session, "!!window.fixture && window.readinessEvents.length === 1")
        assert "webgpu" in evaluate("window.__smoke.contexts")
        assert evaluate("window.canvasSubmissions.length") > 0
        assert frame.presented_pixel(browser, session) == [18, 52, 86]
        evaluate(
            "Array.from(document.querySelectorAll('button')).find("
            "e => e.getAttribute('aria-label') === 'Enable accessibility').click()"
        )
        frame.wait_for(browser, session, f"!!{SWITCH} && !!{CHECKBOX} && !!{COMMAND}")
        evaluate(f"window.originalSwitch = {SWITCH}")
        initial = evaluate(f"{SWITCH}.getAttribute('aria-checked')")
        assert initial == "false", f"explicit off was projected as {initial!r}"
        assert checked("Test switch", "switch") == "false"

        assert evaluate(f"{CHECKBOX}.getAttribute('aria-checked')") == "true"
        assert checked("Checked control", "checkbox") == "true"
        assert evaluate(f"{COMMAND}.getAttribute('aria-checked')") is None
        assert checked("Command control", "button") is None

        for value, expected in [(1, "true"), (2, None), (0, "false")]:
            evaluate(f"window.fixture.set_switch_value({value})")
            literal = "null" if expected is None else f"'{expected}'"
            frame.wait_for(
                browser, session, f"{SWITCH}.getAttribute('aria-checked') === {literal}"
            )
            assert evaluate(f"{SWITCH} === window.originalSwitch")
            # Chromium defaults an incomplete switch's AX value to false;
            # the unset step is only an assertion about DOM declaration.
            if expected is not None:
                assert checked("Test switch", "switch") == expected
        assert evaluate("window.__smoke.errors") == []
        print("Stable switch projected off, on, unspecified, then off in real Chromium.")
    finally:
        browser.call("Target.closeTarget", {"targetId": target})


if __name__ == "__main__":
    frame.check = check
    frame.main()
