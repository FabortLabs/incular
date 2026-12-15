"""Portable checks for run-macos.py; no native process sampling here."""
import ctypes
import json
import os
from pathlib import Path
import runpy
import tempfile
import unittest
from unittest.mock import Mock, patch

runner = runpy.run_path(str(Path(__file__).with_name("run-macos.py")))
policy = json.loads(runner["REFERENCE"].read_text())["methodology"]["idlePolicy"]


def samples(seconds=40, size=30_000_000):
    return [{"ms": i * 1000, "fromMs": (i - 1) * 1000, "cpuPercent": 1.0,
             "bytes": size} for i in range(1, seconds + 1)]


class MacFootprint(unittest.TestCase):
    def test_v0_layout(self):
        usage = runner["Usage"]
        self.assertEqual(ctypes.sizeof(usage), 96)
        self.assertEqual(usage.footprint.offset, 72)

    def test_idle_gates_and_medians(self):
        stable = runner["stable_samples"]
        self.assertIsNone(stable(samples(39), policy))
        trace = samples()
        for i in range(10):
            trace[30 + i]["bytes"] += i
        self.assertEqual(stable(trace, policy), list(range(30_000_000, 30_000_010)))
        self.assertEqual(runner["summarize"]([{"medianBytes": n} for n in (70, 8, 11)]),
                         {"median": 11, "min": 8, "max": 70})

    def test_busy_second_restarts_window_even_during_measurement(self):
        trace = samples(65)
        trace[39]["cpuPercent"] = 1.01
        self.assertIsNone(runner["stable_samples"](trace[:-1], policy))
        self.assertIsNotNone(runner["stable_samples"](trace, policy))

    def test_absolute_and_relative_spread_boundaries(self):
        for size, limit in [(30_000_000, 1_000_000), (200_000_000, 2_000_000)]:
            trace = samples(size=size)
            trace[15]["bytes"] += limit
            self.assertIsNotNone(runner["stable_samples"](trace, policy))
            trace[15]["bytes"] += 1
            self.assertIsNone(runner["stable_samples"](trace, policy))

    def test_sampling_uses_cpu_tick_delta_and_cleans_up_on_timeout(self):
        native = Mock()
        for ticks, timeout in [(10, False), (11, True)]:
            with self.subTest(ticks=ticks), tempfile.TemporaryDirectory() as folder:
                marker = Path(folder) / "marker"
                marker.write_text(runner["READY"])
                process = Mock()
                process.poll.return_value = None
                native.read.side_effect = [(k * 1000, k * ticks, 30_000_000) for k in range(42)]
                short = dict(policy, maximumWaitMs=40_000)
                with patch("subprocess.Popen", return_value=process), patch("time.sleep"), \
                        patch("time.monotonic", side_effect=[0, *range(42)]):
                    if timeout:
                        with self.assertRaisesRegex(RuntimeError, "no stable idle"):
                            runner["launch"]("test", short, native, marker)
                    else:
                        result = runner["launch"]("test", short, native, marker)
                        self.assertEqual(result["medianBytes"], 30_000_000)
                        self.assertEqual(len(result["trace"]), 40)
                process.terminate.assert_called_once()
                process.wait.assert_called_once()

    def test_bundle_counts_files_once_and_excludes_external_symlinks(self):
        with tempfile.TemporaryDirectory() as folder:
            base = Path(folder)
            app = base / "Tracker.app"
            framework = app / "Contents" / "Frameworks"
            framework.mkdir(parents=True)
            (app / "program").write_bytes(b"abc")
            (framework / "library").write_bytes(b"defg")
            os.link(app / "program", app / "duplicate")
            (app / "alias").symlink_to(framework / "library")
            (base / "outside").write_bytes(b"not bundled")
            (app / "external").symlink_to(base / "outside")
            (app / "parent").symlink_to(base, target_is_directory=True)
            self.assertEqual(runner["bundle"](app), 7)


if __name__ == "__main__":
    unittest.main()
