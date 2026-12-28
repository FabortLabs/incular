"""Exercise screenshot scheduling without a display or a GPU."""
from contextlib import redirect_stdout
import importlib.util
import io
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import MagicMock, patch

from scripts import screenshots

spec = importlib.util.spec_from_file_location("web_smoke", screenshots.ROOT / "scripts/web-smoke.py")
web = importlib.util.module_from_spec(spec)
spec.loader.exec_module(web)


class ScreenshotWorkers(unittest.TestCase):
    def test_each_display_gets_distinct_apps_and_a_blank_retries_on_its_own_display(self):
        seen = []

        def desktop(platform, binary, screenshot, log, wait, display):
            seen.append((display, binary.name))
            screenshot.write_bytes(b"image")
            log.write_text("Exception caught by widgets" if binary.name == "b" else "")
            return 0

        def colors(path):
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
            patch.object(screenshots, "png_content_colors", colors),
            redirect_stdout(io.StringIO()),
        ):
            self.assertEqual(screenshots.main(), 1)
            build.assert_called_once()
            self.assertCountEqual(seen, [(":1", n) for n in "acce"] + [(":2", n) for n in "bd"])
            summary = (Path(out) / "SUMMARY.md").read_text()
            self.assertIn("4/5 examples ok", summary)
            self.assertIn("reported an error", summary)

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
