"""Exercise screenshot scheduling without a display or a GPU."""
from contextlib import redirect_stdout
import importlib.util
import io
import json
from pathlib import Path
import struct
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import MagicMock, patch
import zlib

from scripts import screenshots

spec = importlib.util.spec_from_file_location("web_smoke", screenshots.ROOT / "scripts/web-smoke.py")
web = importlib.util.module_from_spec(spec)
spec.loader.exec_module(web)


class ScreenshotWorkers(unittest.TestCase):
    def test_title_bar_and_border_do_not_count_as_rendered_content(self):
        def chunk(kind, data):
            return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

        header = struct.pack(">IIBBBBB", 80, 240, 8, 0, 0, 0, 0)
        # One filter byte followed by 80 grayscale pixels per row.
        title = bytes(81) * 28
        body = (bytes(2) + bytes([246]) * 78 + bytes(1)) * 212
        png = (screenshots.PNG_SIGNATURE + chunk(b"IHDR", header)
               + chunk(b"IDAT", zlib.compress(title + body)) + chunk(b"IEND", b""))
        path = MagicMock()
        path.read_bytes.return_value = png
        self.assertGreater(screenshots.png_content_colors(path), 1)
        self.assertEqual(screenshots.png_content_colors(path, window=True), 1)

    def test_linux_waits_for_a_live_window_to_finish_drawing(self):
        with (
            TemporaryDirectory() as out,
            patch.object(screenshots.subprocess, "Popen") as launch,
            patch.object(screenshots.time, "sleep") as sleep,
            patch.object(screenshots, "capture_window", return_value=(True, "")) as capture,
            patch.object(screenshots, "linux_colors", side_effect=[1, 1, 42]),
        ):
            launch.return_value.poll.return_value = None
            path = Path(out) / "counter"
            self.assertEqual(screenshots.run_desktop(
                "linux", path, path.with_suffix(".png"), path.with_suffix(".log"), 10, ":99"
            ), 0)
            self.assertEqual([call.args[0] for call in sleep.call_args_list], [10, 2, 2])
            self.assertEqual(capture.call_count, 3)
            launch.assert_called_once()
            launch.return_value.kill.assert_called_once()

    def test_linux_waits_for_the_window_of_a_slow_first_start(self):
        for opens, status in ((True, 0), (False, 2)):
            with (
                self.subTest(opens=opens),
                TemporaryDirectory() as out,
                patch.object(screenshots.subprocess, "Popen") as launch,
                patch.object(screenshots.time, "sleep") as sleep,
                patch.object(screenshots, "capture_window") as capture,
                patch.object(screenshots, "linux_colors", return_value=42),
                redirect_stdout(io.StringIO()),
            ):
                launch.return_value.poll.return_value = None
                capture.side_effect = [(False, "")] * 2 + [(opens, "")] * 9
                path = Path(out) / "counter"
                self.assertEqual(screenshots.run_desktop(
                    "linux", path, path.with_suffix(".png"), path.with_suffix(".log"), 10, ":99"
                ), status)
                self.assertEqual(sleep.call_count, 3 if opens else 11)
                launch.return_value.kill.assert_called_once()

    def test_an_early_exit_while_waiting_for_the_first_frame_still_fails(self):
        with (
            TemporaryDirectory() as out,
            patch.object(screenshots.subprocess, "Popen") as launch,
            patch.object(screenshots.time, "sleep"),
            patch.object(screenshots, "capture_window", return_value=(True, "")) as capture,
            patch.object(screenshots, "linux_colors", return_value=1),
            redirect_stdout(io.StringIO()),
        ):
            launch.return_value.poll.side_effect = [None, 1]
            path = Path(out) / "counter"
            self.assertEqual(screenshots.run_desktop(
                "linux", path, path.with_suffix(".png"), path.with_suffix(".log"), 10, ":99"
            ), 1)
            capture.assert_called_once()
            launch.return_value.wait.assert_called_once()

    def test_each_display_gets_distinct_apps_and_a_blank_retries_on_its_own_display(self):
        seen = []

        def desktop(platform, binary, screenshot, log, wait, display):
            seen.append((display, binary.name))
            screenshot.write_bytes(b"image")
            log.write_text("Exception caught by widgets" if binary.name == "b" else "")
            return 0

        def colors(command):
            self.assertEqual(command[:3], ["identify", "-format", "%k"])
            path = command[3]
            return 1 if path.stem == "c" and not path.with_suffix(".blank.png").exists() else 5

        apps = [(name, "example-" + name) for name in "abcde"]
        with (
            TemporaryDirectory() as out,
            patch.object(sys, "argv", ["screenshots", "linux", "--out", out, "--displays", ":1", ":2"]),
            patch.dict(screenshots.os.environ, GITHUB_STEP_SUMMARY=""),
            patch.object(screenshots, "examples", return_value=apps),
            patch.object(screenshots, "target_directory", return_value=out),
            patch.object(screenshots.subprocess, "check_call") as build,
            patch.object(screenshots, "run_desktop", desktop),
            patch.object(screenshots.subprocess, "check_output", colors),
            redirect_stdout(io.StringIO()),
        ):
            self.assertEqual(screenshots.main(), 1)
            build.assert_called_once()
            self.assertCountEqual(seen, [(":1", n) for n in "abd"] + [(":2", n) for n in "cce"])
            summary = (Path(out) / "SUMMARY.md").read_text()
            self.assertIn("4/5 examples ok", summary)
            self.assertIn("reported an error", summary)

    def smoke_page(self, *states):
        """Checks a page that records `states` one after another."""
        states = list(states)

        def call(method, params=None, session=None):
            if method == "Runtime.evaluate":
                state = states.pop(0) if len(states) > 1 else states[0]
                return {"result": {"value": json.dumps(state)}}
            return {
                "Target.createTarget": {"targetId": "t"},
                "Target.attachToTarget": {"sessionId": "s"},
                "Page.captureScreenshot": {"data": ""},
                "Page.getLayoutMetrics": {"cssLayoutViewport": {"clientWidth": 1, "clientHeight": 1}},
            }.get(method, {})

        chrome = web.Chrome.__new__(web.Chrome)
        chrome.events = []
        chrome.call = call
        clock = iter(range(1000))
        with (
            patch.object(web.time, "sleep"),
            patch.object(web.time, "monotonic", lambda: next(clock)),
            patch.object(web, "is_blank", return_value=False),
        ):
            return chrome.check("http://page", "webgl", 4)["problems"]

    def test_a_page_that_starts_late_passes_and_one_that_never_does_fails(self):
        waiting = {"errors": [], "frames": 0, "contexts": []}
        running = {"errors": [], "frames": 3, "contexts": ["webgl2"]}
        self.assertEqual(self.smoke_page(waiting, waiting, waiting, running), [])
        self.assertIn("no frame presented", self.smoke_page(waiting))
        panicked = {**waiting, "errors": ["panicked"]}
        self.assertIn("panicked", self.smoke_page(waiting, panicked))

    def test_browsers_keep_all_results_including_a_failed_page(self):
        names = ["a", "b", "c", "d", "e"]
        calls = []

        class Browser:
            def __init__(self, *args):
                self.pages = []
                calls.append(self.pages)

            def __enter__(self):
                return self

            def __exit__(self, *args):
                pass

            def check(self, url, backend, settle, lose_gpu):
                name = url.rstrip("/").split("/")[-1]
                self.pages.append((name, backend))
                return {"problems": ["blank"] if name == "b" else [], "frames": 2, "screenshot": b"png"}

        with (
            TemporaryDirectory() as out,
            patch.object(sys, "argv", ["web-smoke", "--browser", "chrome", "--jobs", "2", "--out", out]),
            patch.object(web, "build", return_value=names),
            patch.object(web, "serve", return_value=(MagicMock(), 1234)),
            patch.object(web, "Chrome", Browser),
            redirect_stdout(io.StringIO()),
        ):
            for name in names:
                (Path(out) / name).mkdir()
            with self.assertRaises(SystemExit) as result:
                web.main()
            self.assertEqual(result.exception.code, 1)
            self.assertEqual(len(calls), 2)
            self.assertCountEqual(
                [page for group in calls for page in group],
                [(name, backend) for name in names for backend in ("webgpu", "webgl")],
            )
            self.assertEqual(len(list(Path(out).glob("*/*.png"))), 10)
