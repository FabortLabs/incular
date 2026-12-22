"""Focused unit tests: python -m unittest discover -s scripts -p test_bench.py."""
import argparse
import contextlib
import io
import json
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import bench


def measurement(ns):
    return {"ns": ns, "low": ns * 0.99, "high": ns * 1.01}


class BuildEnvironmentTests(unittest.TestCase):
    def test_checkouts_never_build_into_a_shared_target_directory(self):
        built = []

        def execute(command, **options):
            built.append(options["env"])
            return subprocess.CompletedProcess(command, 0, "")

        target = {"package": "incular-text", "name": "text_layout", "features": []}
        with patch.dict(bench.os.environ, {"CARGO_TARGET_DIR": "shared", "CARGO_TERM_COLOR": "never"}):
            with patch.object(bench.subprocess, "run", side_effect=execute):
                bench.cargo_bench(target, [], bench.build_env())
            with patch.object(bench.subprocess, "check_output", side_effect=lambda command, **options:
                              execute(command, **options).stdout):
                with self.assertRaises(RuntimeError):
                    bench.prepare_bench(Path("base"), target, Path("unused"))
        self.assertEqual(len(built), 2)
        for env in built:
            self.assertNotIn("CARGO_TARGET_DIR", env)
            self.assertEqual(env["CARGO_TERM_COLOR"], "never")


class ConfirmationTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.args = argparse.Namespace(
            base=self.root / "base.json", head=self.root / "head.json", threshold=10,
            confirm_base=self.root / "base", head_root=self.root / "head",
            summary=self.root / "summary.md",
        )
        self.key = "incular-text/text_layout"
        self.case = "cold_scripts/a.+[1]"
        self.events = []
        self.runs = []
        self.values = [100, 120, 120, 100]
        self.missing = False
        self.same_binary = False

    def compare(self, *, allocation=False):
        package, name = self.key.split("/")
        target = {"name": name, "package": package, "kind": "timing", "features": []}
        for side, ns in [("base", 100), ("head", 130)]:
            cwd = self.root / side
            cwd.mkdir()
            report = {
                "label": side, "timing": {f"{self.key}/{self.case}": measurement(ns)},
                "allocation": {"allocations": ns} if allocation else {}, "failed": [],
            }
            (self.root / f"{side}.json").write_text(json.dumps(report))
        with patch.object(bench, "targets", return_value=[target]), \
             patch.object(subprocess, "check_output", self.build), \
             patch.object(subprocess, "run", self.execute), \
             contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            return bench.compare(self.args)

    def build(self, command, *, cwd, env, text):
        self.assertNotIn("CARGO_TARGET_DIR", env)
        self.events.append(("build", cwd.name))
        self.assertIn("--no-run", command)
        # A later build may replace the executable at the path Cargo reports.
        binary = self.root / "shared"
        binary.write_text("identical" if self.same_binary else cwd.name)
        return json.dumps({
            "reason": "compiler-artifact",
            "target": {"name": self.key.split("/")[1], "kind": ["bench"]},
            "executable": str(binary), "manifest_path": str(cwd / "Cargo.toml"),
        })

    def execute(self, command, *, cwd, env, check):
        self.assertTrue(check)
        self.events.append(("run", cwd.name))
        self.assertEqual(Path(command[0]).read_text(), "identical" if self.same_binary else cwd.name)
        self.assertEqual(command[command.index("--save-baseline") + 1], cwd.name)
        self.runs.append(command)
        output = Path(env["CRITERION_HOME"]) / "id" / cwd.name
        self.assertFalse(output.exists())
        output.mkdir(parents=True)
        value = self.values.pop(0)
        if value is None:
            raise subprocess.CalledProcessError(1, command)
        if self.missing:
            return
        median = {"point_estimate": value, "confidence_interval": {
            "lower_bound": value * 0.99, "upper_bound": value * 1.01,
        }}
        (output / "estimates.json").write_text(json.dumps({"median": median}))
        (output / "benchmark.json").write_text(json.dumps({"full_id": self.case}))

    def test_regression_and_order(self):
        self.assertEqual(self.compare(), 1)
        self.assertEqual(self.events, [
            ("build", "base"), ("build", "head"), ("run", "base"),
            ("run", "head"), ("run", "head"), ("run", "base"),
        ])
        self.assertIn("+20.0%", self.args.summary.read_text(encoding="utf-8"))
        for command in self.runs:
            self.assertTrue(re.search(command[-1], self.case))
            self.assertFalse(re.search(command[-1], "cold_scripts/aX1"))
            self.assertFalse(re.search(command[-1], self.case + "/extra"))
        artifact = json.loads((self.root / "confirm/incular-text--text_layout.json").read_text())
        self.assertEqual(len(artifact["passes"]), 4)
        self.assertNotEqual(artifact["sha256"]["base"], artifact["sha256"]["head"])

    def test_equal_executable_bytes_do_not_exempt_a_runtime_regression(self):
        self.same_binary = True
        self.assertEqual(self.compare(), 1)
        self.assertIn("+20.0%", self.args.summary.read_text(encoding="utf-8"))

    def test_custom_threshold_preserved(self):
        self.args.threshold = 25
        self.assertEqual(self.compare(), 0)
        self.assertEqual(len(self.runs), 4)

    def test_confidence_overlap_is_not_a_confirmed_regression(self):
        self.values = [100, 101.5, 101.5, 100]
        self.args.threshold = 1
        self.assertEqual(self.compare(), 0)
        self.assertEqual(len(self.runs), 4)

    def test_clock_drift_cancels(self):
        self.values = [100, 120, 144, 172.8]
        self.assertEqual(self.compare(), 0)
        self.assertIn("not repeated", self.args.summary.read_text(encoding="utf-8"))

    def test_drift_does_not_mask_real_slowdown(self):
        self.values = [100, 120 * 1.15, 144 * 1.15, 172.8, 115, 100, 100, 115]
        self.assertEqual(self.compare(), 1)
        self.assertIn("+15.0%", self.args.summary.read_text(encoding="utf-8"))

    def test_split_pairs_get_one_opposite_order_block(self):
        self.values = [100, 130, 100, 100, 100, 100, 100, 100]
        self.assertEqual(self.compare(), 0)
        self.assertEqual([side for action, side in self.events if action == "run"], [
            "base", "head", "head", "base", "head", "base", "base", "head",
        ])
        self.assertIn("+6.8%", self.args.summary.read_text(encoding="utf-8"))

    def test_split_pairs_cannot_discard_the_original_slowdown(self):
        self.values = [100, 150, 100, 100, 100, 100, 100, 100]
        self.assertEqual(self.compare(), 1)
        self.assertIn("+10.7%", self.args.summary.read_text(encoding="utf-8"))

    def test_count_growth_still_fails(self):
        self.values = [100] * 4
        self.assertEqual(self.compare(allocation=True), 1)
        self.assertIn("🔴 more", self.args.summary.read_text(encoding="utf-8"))

    def test_unknown_or_stateful_benchmark_runs_in_full(self):
        self.key = "incular-wgpu/clipped_frames"
        self.assertEqual(self.compare(), 1)
        self.assertTrue(all(command[-1] in ("head", "base") for command in self.runs))

    def test_missing_result_cannot_reuse_a_stale_file(self):
        self.missing = True
        out = self.root / "confirm"
        out.mkdir()
        (out / "base.json").write_text('{"timing":{}}')
        self.assertEqual(self.compare(), 1)
        self.assertIn("missing confirmation result", self.args.summary.read_text(encoding="utf-8"))

    def test_failed_process_is_not_noise(self):
        self.values = [100, 100, None]
        self.assertEqual(self.compare(), 1)
        self.assertIn("Confirmation failed", self.args.summary.read_text(encoding="utf-8"))

    def test_invalid_timing_is_not_noise(self):
        self.values = [100, 0]
        self.assertEqual(self.compare(), 1)
        self.assertIn("invalid confirmation result", self.args.summary.read_text(encoding="utf-8"))
