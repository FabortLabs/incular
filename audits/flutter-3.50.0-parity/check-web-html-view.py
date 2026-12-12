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
import init, {start_html_view_fixture, set_html_view_mode, creation_callbacks, connected_at_creation, tap_count, last_created_element}
  from "./app.js";
await init();
start_html_view_fixture();
window.fixture = {set_html_view_mode, creation_callbacks, connected_at_creation, tap_count, last_created_element};
</script></body></html>"""

SELECTOR = "'[data-incular-platform-view]'"
GET = f"document.querySelector({SELECTOR})"


def click_center(browser, session):
    x, y = frame.evaluate(browser, session, "[innerWidth / 2, innerHeight / 2]")
    for kind, buttons in (("mousePressed", 1), ("mouseReleased", 0)):
        browser.call(
            "Input.dispatchMouseEvent",
            {"type": kind, "x": x, "y": y, "buttons": buttons, "button": "left", "clickCount": 1},
            session=session,
        )
    frame.animation_turns(browser, session, 4)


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
        browser.call(
            "Emulation.setDeviceMetricsOverride",
            {"width": 800, "height": 600, "deviceScaleFactor": 1, "mobile": False},
            session=session,
        )
        browser.call("Page.navigate", {"url": url}, session=session)
        frame.wait_for(browser, session, "!!window.fixture && window.readinessEvents.length === 1")
        frame.presented_pixel(browser, session)

        frame.wait_for(browser, session, f"!!{GET} && window.fixture.creation_callbacks() === 1")
        frame.evaluate(browser, session, f"window.saved = {GET}")
        assert frame.evaluate(browser, session, "window.saved.tagName") == "DIV"
        assert frame.evaluate(browser, session, "window.saved.dataset.fixtureCreated") == "DIV"
        assert frame.evaluate(browser, session, "window.fixture.connected_at_creation()") is False
        assert frame.evaluate(browser, session, f"document.querySelectorAll({SELECTOR}).length") == 1
        frame.wait_for(
            browser, session,
            f"{GET}.getBoundingClientRect().width === 200 && {GET}.getBoundingClientRect().height === 100",
        )

        first_id = int(frame.evaluate(browser, session, "window.saved.dataset.incularPlatformView"))
        assert first_id >= 0
        assert frame.evaluate(browser, session, "window.fixture.tap_count()") == 0
        assert frame.evaluate(
            browser, session,
            "window.saved.getBoundingClientRect().x === (innerWidth - 200) / 2 && "
            "window.saved.getBoundingClientRect().y === (innerHeight - 100) / 2",
        )
        assert frame.evaluate(
            browser, session, "document.elementFromPoint(innerWidth / 2, innerHeight / 2) === window.saved"
        )

        click_center(browser, session)
        assert frame.evaluate(browser, session, "window.fixture.tap_count()") == 0

        frame.evaluate(browser, session, "window.fixture.set_html_view_mode(1)")
        frame.wait_for(
            browser, session,
            f"{GET}.getBoundingClientRect().width === 100 && {GET}.getBoundingClientRect().height === 50",
        )
        assert frame.evaluate(browser, session, f"{GET} === window.saved")
        assert frame.evaluate(browser, session, "window.fixture.creation_callbacks()") == 1

        frame.evaluate(browser, session, "window.fixture.set_html_view_mode(2)")
        frame.wait_for(browser, session, f"!{GET} && !window.saved.isConnected")
        assert frame.evaluate(browser, session, "window.fixture.creation_callbacks()") == 1
        frame.evaluate(browser, session, "window.fixture.set_html_view_mode(3)")
        frame.wait_for(
            browser, session,
            f"{GET}?.tagName === 'SCRIPT' && window.fixture.creation_callbacks() === 2",
        )
        assert int(frame.evaluate(browser, session, f"{GET}.dataset.incularPlatformView")) == first_id + 1
        assert frame.evaluate(browser, session, f"{GET}.dataset.fixtureCreated") == "SCRIPT"
        assert frame.evaluate(browser, session, f"{GET}.getBoundingClientRect().width") == 0
        frame.evaluate(browser, session, f"window.hiddenNode = {GET}")

        frame.evaluate(browser, session, "window.fixture.set_html_view_mode(4)")
        frame.wait_for(
            browser, session,
            f"{GET}?.tagName === 'TABLE' && !window.hiddenNode.isConnected "
            "&& window.fixture.creation_callbacks() === 3",
        )
        assert int(frame.evaluate(browser, session, f"{GET}.dataset.incularPlatformView")) == first_id + 2
        assert frame.evaluate(browser, session, f"{GET}.dataset.fixtureCreated") == "TABLE"
        assert frame.evaluate(browser, session, f"getComputedStyle({GET}).display") == "table"
        assert frame.evaluate(
            browser, session,
            "document.elementFromPoint(innerWidth / 2, innerHeight / 2).tagName === 'CANVAS'",
        )
        assert frame.evaluate(browser, session, f"document.querySelectorAll({SELECTOR}).length") == 1
        assert frame.evaluate(browser, session, "window.fixture.connected_at_creation()") is False
        click_center(browser, session)
        frame.wait_for(browser, session, "window.fixture.tap_count() === 1")

        frame.evaluate(browser, session, "window.fixture.set_html_view_mode(5)")
        frame.wait_for(browser, session, f"!{GET}")
        frame.evaluate(browser, session, "window.fixture.set_html_view_mode(6)")
        frame.wait_for(browser, session, f"{GET}?.dataset.fixtureFactory === 'webview' "
                       "&& window.fixture.creation_callbacks() === 4")
        frame.evaluate(browser, session, f"window.registeredNode = {GET}")
        assert frame.evaluate(browser, session, "window.registeredNode.dataset.fixtureParams") == "absent"
        assert frame.evaluate(
            browser, session,
            "window.registeredNode.dataset.fixtureFactoryId === window.registeredNode.dataset.incularPlatformView",
        )
        frame.wait_for(browser, session, "window.registeredNode.getBoundingClientRect().width === 200")

        frame.evaluate(browser, session, "window.fixture.set_html_view_mode(7)")
        frame.wait_for(browser, session, "window.registeredNode.getBoundingClientRect().width === 100 "
                       "&& window.registeredNode.getBoundingClientRect().height === 50")
        assert frame.evaluate(browser, session, f"{GET} === window.registeredNode")
        assert frame.evaluate(browser, session, "window.fixture.creation_callbacks()") == 4

        frame.evaluate(browser, session, "window.fixture.set_html_view_mode(8)")
        frame.wait_for(browser, session, f"{GET}?.dataset.fixtureFactory === 'maps' "
                       "&& !window.registeredNode.isConnected && window.fixture.creation_callbacks() === 5")
        frame.evaluate(browser, session, f"window.mapsNode = {GET}")
        assert frame.evaluate(browser, session, "window.mapsNode.tagName") == "SECTION"
        assert frame.evaluate(
            browser, session,
            "Number(window.mapsNode.dataset.incularPlatformView) "
            "=== Number(window.registeredNode.dataset.incularPlatformView) + 1",
        )

        frame.evaluate(browser, session, "window.fixture.set_html_view_mode(9)")
        frame.wait_for(
            browser, session,
            f"document.querySelectorAll({SELECTOR}).length === 2 && !window.mapsNode.isConnected "
            "&& window.fixture.creation_callbacks() === 7",
        )
        assert frame.evaluate(
            browser, session,
            f"Array.from(document.querySelectorAll({SELECTOR}))"
            ".sort((a,b) => a.getBoundingClientRect().y - b.getBoundingClientRect().y)"
            ".map(n => JSON.parse(n.dataset.fixtureParams))",
        ) == ["foobar", 123]
        assert frame.evaluate(
            browser, session,
            f"Array.from(document.querySelectorAll({SELECTOR}))"
            ".every(n => n.dataset.fixtureFactoryId === n.dataset.incularPlatformView)",
        )

        frame.evaluate(browser, session, "window.fixture.set_html_view_mode(10)")
        frame.wait_for(browser, session, f"!{GET}")
        assert frame.evaluate(browser, session, "window.fixture.connected_at_creation()") is False
        # Reject ownership of the same DOM object by two mounted views.
        frame.evaluate(browser, session, "window.fixture.set_html_view_mode(11)")
        frame.wait_for(browser, session, f"{GET}?.dataset.fixtureFactory === 'shared' "
                       "&& window.fixture.creation_callbacks() === 8")
        frame.evaluate(browser, session, f"window.sharedNode = {GET}")
        frame.animation_turns(browser, session, 4)
        assert frame.evaluate(browser, session, f"document.querySelectorAll({SELECTOR}).length") == 1
        assert frame.evaluate(browser, session, "window.fixture.creation_callbacks()") == 8

        frame.evaluate(browser, session, "window.fixture.set_html_view_mode(12)")
        frame.wait_for(browser, session, "!window.sharedNode.isConnected")
        frame.evaluate(browser, session, "window.fixture.set_html_view_mode(13)")
        frame.wait_for(browser, session, f"{GET} === window.sharedNode && window.fixture.creation_callbacks() === 9")

        frame.evaluate(browser, session, "window.fixture.set_html_view_mode(10)")
        frame.wait_for(browser, session, f"!{GET}")
        frame.evaluate(browser, session, "window.fixture.set_html_view_mode(14)")
        frame.wait_for(browser, session, f"!!{GET} && window.fixture.creation_callbacks() === 10")
        frame.evaluate(browser, session, f"window.keyed = {GET}")
        assert frame.evaluate(browser, session, "window.keyed.getBoundingClientRect().x") == 300
        assert frame.evaluate(browser, session, "window.keyed.getBoundingClientRect().y") == 250

        frame.evaluate(browser, session, "window.fixture.set_html_view_mode(15)")
        frame.wait_for(browser, session, "window.keyed.getBoundingClientRect().x === 600 "
                       "&& window.keyed.getBoundingClientRect().y === 500")
        assert frame.evaluate(browser, session, f"{GET} === window.keyed")
        assert frame.evaluate(browser, session, "window.fixture.creation_callbacks()") == 10

        frame.evaluate(
            browser, session,
            "Array.from(document.querySelectorAll('button')).find("
            "e => e.getAttribute('aria-label') === 'Enable accessibility').click()",
        )
        frame.evaluate(browser, session, "window.fixture.set_html_view_mode(16)")
        platform_id = frame.evaluate(browser, session, "window.keyed.dataset.incularPlatformView")
        semantic = ("Array.from(document.querySelectorAll('[data-incular-embedded-view]'))"
                    f".find(n => n.dataset.incularEmbeddedView === '{platform_id}')")
        frame.wait_for(browser, session, f"!!{semantic} && {semantic}.getAttribute('aria-owns')")
        assert frame.evaluate(
            browser, session,
            f"document.getElementById({semantic}.getAttribute('aria-owns')).contains(window.keyed)",
        )
        assert frame.evaluate(
            browser, session,
            f"(() => {{ const r = {semantic}.getBoundingClientRect(); "
            "return [r.x, r.y, r.width, r.height]; })()",
        ) == [600, 500, 200, 100]
        assert frame.evaluate(browser, session, f"{semantic}.children.length") == 0
        assert frame.evaluate(browser, session, "window.fixture.creation_callbacks()") == 10

        browser.call("DOM.enable", session=session)
        root = browser.call("DOM.getDocument", {"depth": 0}, session=session)["root"]["nodeId"]
        selector = '[data-incular-embedded-view="' + platform_id + '"]'
        virtual_node = browser.call(
            "DOM.querySelector", {"nodeId": root, "selector": selector}, session=session
        )["nodeId"]
        virtual_backend = browser.call(
            "DOM.describeNode", {"nodeId": virtual_node}, session=session
        )["node"]["backendNodeId"]
        browser.call("Accessibility.enable", session=session)
        ax = browser.call("Accessibility.getFullAXTree", session=session)["nodes"]
        by_id = {node["nodeId"]: node for node in ax}
        region = next(node for node in ax
                      if node.get("name", {}).get("value") == "Registered native view"
                      and node.get("role", {}).get("value") == "region")
        parent_chain = []
        while parent_id := region.get("parentId"):
            region = by_id[parent_id]
            parent_chain.append(region.get("backendDOMNodeId"))
        assert virtual_backend in parent_chain, parent_chain

        frame.evaluate(browser, session, "window.fixture.set_html_view_mode(10)")
        frame.wait_for(browser, session, f"!{GET} && !{semantic}")
        frame.evaluate(browser, session, "window.fixture.set_html_view_mode(17)")
        frame.wait_for(browser, session, "window.fixture.creation_callbacks() === 11")
        frame.evaluate(browser, session, "window.zeroNode = window.fixture.last_created_element()")
        assert frame.evaluate(browser, session, "window.zeroNode.getBoundingClientRect().width") == 0
        frame.evaluate(browser, session, "window.fixture.set_html_view_mode(18)")
        frame.wait_for(browser, session, f"{GET} === window.zeroNode && "
                       "window.zeroNode.getBoundingClientRect().width === 100")
        assert frame.evaluate(browser, session, "window.fixture.creation_callbacks()") == 11
        frame.evaluate(browser, session, "window.fixture.set_html_view_mode(10)")
        frame.wait_for(browser, session, f"!{GET} && !window.zeroNode.isConnected")
        blue, green = [15, 60, 220], [0, 255, 0]
        for mode, clip_rect, expected, hit in [
            (20, [320, 250, 100, 100], [blue, green], [True, False]),
            (21, [360, 250, 100, 100], [green, blue], [False, True]),
            (22, [300, 240, 200, 120], [blue, blue], [True, True]),
            (20, [320, 250, 100, 100], [blue, green], [True, False]),
        ]:
            frame.evaluate(browser, session, f"window.fixture.set_html_view_mode({mode})")
            frame.wait_for(
                browser, session,
                f"!!{GET} && (() => {{ const r = {GET}.parentElement.parentElement.getBoundingClientRect(); "
                f"return JSON.stringify([r.x,r.y,r.width,r.height]) === '{str(clip_rect).replace(' ', '')}'; }})()",
            )
            frame.evaluate(browser, session, f"window.clippedView ??= {GET}")
            assert frame.evaluate(browser, session, f"{GET} === window.clippedView")
            assert frame.evaluate(browser, session, "window.fixture.creation_callbacks()") == 12
            assert frame.evaluate(
                browser, session,
                "[340,440].map(x => document.elementFromPoint(x,300) === window.clippedView)",
            ) == hit
            assert [frame.presented_pixel(browser, session, x, 300) for x in (340, 440)] == expected
        print("The same HTML view followed moved and disabled clips; browser pixels and hits agreed.")
        assert frame.evaluate(browser, session, "window.__smoke.errors") == []
        print("Built-in tags and registered factories passed creation, resize, replacement, parameters, and disposal.")
    finally:
        browser.call("Target.closeTarget", {"targetId": target})


if __name__ == "__main__":
    frame.check = check
    sys.argv[0] = str(Path(__file__))
    frame.main()
