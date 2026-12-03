"""Check the Incular preview HTTP host and inspect its real WebGPU frame."""

import argparse
import base64
import http.client
import importlib.util
import os
from pathlib import Path
from urllib.parse import urlsplit


SPEC = importlib.util.spec_from_file_location(
    "first_frame", Path(__file__).with_name("check-web-first-frame.py")
)
first_frame = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(first_frame)
smoke = first_frame.smoke


def check_response(port, route, expected_type, expected_body):
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    try:
        connection.request("GET", route)
        response = connection.getresponse()
        assert response.status == 200, (route, response.status)
        assert response.headers.get_content_type() == expected_type, response.headers
        assert response.read() == expected_body, route
    finally:
        connection.close()


def bundle_directory(port):
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    try:
        connection.request("HEAD", "/")
        response = connection.getresponse()
        if response.status == 200:
            return "/"
        assert response.status == 307, response.status
        location = response.headers["Location"]
        assert location.startswith("/.incular-preview/") and location.endswith("/"), location
        return location
    finally:
        connection.close()


def screenshot_after_ready(browser, url):
    target = browser.call("Target.createTarget", {"url": "about:blank"})["targetId"]
    session = browser.call(
        "Target.attachToTarget", {"targetId": target, "flatten": True}
    )["sessionId"]
    try:
        browser.call("Runtime.enable", session=session)
        browser.call("Page.enable", session=session)
        browser.call(
            "Emulation.setDeviceMetricsOverride",
            {"width": 800, "height": 600, "deviceScaleFactor": 1, "mobile": False},
            session=session,
        )
        browser.call(
            "Page.addScriptToEvaluateOnNewDocument",
            {"source": 'const BACKEND = "webgpu";\n' + smoke.PROBE + first_frame.EVENT_PROBE},
            session=session,
        )
        browser.call("Page.navigate", {"url": url}, session=session)
        first_frame.wait_for(browser, session, "window.readinessEvents?.length > 0", seconds=40)
        readiness = first_frame.evaluate(browser, session, "window.readinessEvents")
        assert len(readiness) == 1 and readiness[0]["submitted"] > 0, readiness
        first_frame.evaluate(browser, session, "window.lastCanvasQueue.onSubmittedWorkDone()", promise=True)
        first_frame.animation_turns(browser, session, 5)
        probe = first_frame.evaluate(browser, session, "window.__smoke")
        assert "webgpu" in probe["contexts"] and not probe["errors"], probe
        image = browser.call("Page.captureScreenshot", {"format": "png"}, session=session)
        return base64.b64decode(image["data"]), readiness[0]["submitted"]
    finally:
        browser.call("Target.closeTarget", {"targetId": target})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("web", type=Path)
    parser.add_argument("url")
    parser.add_argument("--selected-red", type=int, default=113)
    args = parser.parse_args()
    address = urlsplit(args.url)
    assert address.scheme == "http" and address.hostname == "127.0.0.1", args.url
    port = address.port
    directory = bundle_directory(port)
    check_response(port, directory, "text/html", (args.web / "index.html").read_bytes())
    check_response(port, directory + "app_bg.wasm", "application/wasm", (args.web / "app_bg.wasm").read_bytes())
    with smoke.Chrome(
        os.environ.get("CHROME_EXECUTABLE") or smoke.find_browser(),
        headed=False, software=True,
    ) as browser:
        png, frames = screenshot_after_ready(browser, args.url)
    _, _, rows, stride = smoke.decode_png(png)

    def count_color(rgb):
        return sum(row[i:i + 3] == rgb for row in rows for i in range(0, len(row), stride))

    selected = count_color(bytes((args.selected_red, 9, 15)))
    assert selected == 34 * 20, f"expected a 34 × 20 preview, got {selected} pixels"
    second = count_color(bytes((157, 9, 15)))
    assert second == 22 * 12, f"expected a 22 × 12 second preview, got {second} pixels"
    assert count_color(bytes((71, 9, 15))) == 0, "unselected project's preview painted"
    if args.selected_red != 113:
        assert count_color(bytes((113, 9, 15))) == 0, "stale selected preview painted"
    print(f"Generated preview: Incular HTTP 200, {frames} WebGPU submissions at readiness, {selected + second} expected pixels across both previews")


if __name__ == "__main__":
    main()
