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
                bench.run_bench(target, [], bench.build_env(), None)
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
        with patch.object(bench, "targets", side_effect=lambda root: [dict(target, directory=root)]), \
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

    def test_confirmation_reuses_the_exact_measured_programs(self):
        self.args.programs = self.root / "programs"
        for side in ("base", "head"):
            program = self.args.programs / side / self.key
            program.parent.mkdir(parents=True)
            program.write_text(side)
        self.assertEqual(self.compare(), 1)
        self.assertEqual(self.events, [("run", side) for side in ["base", "head", "head", "base"]])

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


class PrebuiltTests(unittest.TestCase):
    def test_suites_partition_all_packages_with_and_without_a_filter(self):
        targets = [{"package": package, "name": name}
                   for package in ["incular-widgets", "incular-runtime", "incular-new"]
                   for name in ["one", "two"]]

        def keys(suite, pattern):
            args = argparse.Namespace(suite=suite, filter=pattern)
            return set(dict(bench.selected_targets(Path("."), args)))

        with patch.object(bench, "targets", return_value=targets):
            for pattern in [None, "one"]:
                widgets = keys("widgets", pattern)
                others = keys("other", pattern)
                self.assertFalse(widgets & others)
                self.assertEqual(widgets | others, keys("all", pattern))
                self.assertIn("incular-new/one", others)
                self.assertIn("incular-runtime/one", widgets)
                self.assertEqual(len(widgets | others), 3 if pattern else 6)

    def test_base_replays_head_case_filter_even_when_more_targets_exist(self):
        key = "incular-rendering/flatten"
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            report = root / "head.json"
            report.write_text(json.dumps({"targets": [key], "case_filters": {key: "^[a-f]"}}))
            targets = [{"package": "incular-rendering", "name": name, "kind": "timing", "directory": root}
                       for name in ["flatten", "base_only"]]
            argv = ["bench.py", "run", "--root", temp, "--out", temp, "--label", "base",
                    "--targets-of", str(report), "--programs", temp]
            with (patch.object(bench, "ROOT", root), patch.object(bench, "targets", return_value=targets),
                  patch.object(bench, "environment", return_value={}), patch.object(bench.sys, "stdout"),
                  patch.object(bench.sys, "argv", argv), patch.object(bench, "run_bench") as execute):
                execute.return_value = subprocess.CompletedProcess([], 0, stdout="")
                self.assertEqual(bench.main(), 0)
            self.assertEqual(execute.call_count, 1)
            self.assertEqual(execute.call_args.args[1][-1], "^[a-f]")
            self.assertEqual(execute.call_args.args[3], root / "base" / key)
            data = json.loads((root / "base.json").read_text())
            self.assertEqual(data["targets"], [key])
            self.assertEqual(data["case_filters"], {key: "^[a-f]"})

    def test_shards_cover_each_case_once_including_future_and_removed_names(self):
        flat = "incular-rendering/flatten"
        other = "new-crate/some_bench"
        for count in [1, 4, 8]:
            groups = [bench.shard([other, flat], f"{i + 1}/{count}") for i in range(count)]
            self.assertEqual(sum(other in group for group in groups), 1)
            for name in ["anchored/item", "flatten/scroll", "repaints/40", "new", "2", "Δ"]:
                matches = [group[flat] for group in groups if flat in group
                           and (not group[flat] or re.search(group[flat], name))]
                self.assertEqual(len(matches), 1, (count, name))

    def test_group_by_crate_and_features_and_preserve_other_base_targets(self):
        targets = [
            {"package": "pkg", "name": "one", "features": []},
            {"package": "pkg", "name": "broken", "features": []},
            {"package": "pkg", "name": "extra", "features": ["opt"]},
            {"package": "second", "name": "one", "features": []},
        ]
        builds = []

        def compile_group(root, group):
            names = [t["name"] for t in group]
            builds.append(names)
            if "broken" in names:
                raise subprocess.CalledProcessError(1, "cargo")
            return {n: (root / "source", root) for n in names}

        with (tempfile.TemporaryDirectory() as temp,
              patch.object(bench, "targets", return_value=targets),
              patch.object(bench, "compile_benches", compile_group)):
            root = Path(temp)
            (root / "source").write_bytes(b"program")
            args = argparse.Namespace(root=root, out=root / "head", filter=None, allow_failed_targets=False)
            with self.assertRaises(subprocess.CalledProcessError):
                bench.build(args)
            builds.clear()
            args.allow_failed_targets = True
            args.out = root / "base"
            self.assertEqual(bench.build(args), 0)
            self.assertEqual(builds, [["one", "broken"], ["one"], ["broken"], ["extra"], ["one"]])
            self.assertTrue((args.out / "pkg/broken.failed").exists())
            for key in ["pkg/one", "pkg/extra", "second/one"]:
                self.assertEqual((args.out / key).read_bytes(), b"program")
            # A previous build's failure marker must never mask a new executable.
            with self.assertRaises(ValueError):
                bench.build(args)

    def test_prebuilt_program_uses_cargo_working_directory_and_arguments(self):
        target = {"directory": Path("crates/foo")}
        with patch.object(bench.subprocess, "run") as execute:
            bench.run_bench(target, ["--save-baseline", "head"], {}, Path("/tmp/foo"))
            self.assertEqual(execute.call_args.args[0], ["/tmp/foo", "--bench", "--save-baseline", "head"])
            self.assertEqual(execute.call_args.kwargs["cwd"], target["directory"])

    def test_missing_program_is_not_a_successful_base_run(self):
        with tempfile.TemporaryDirectory() as temp, contextlib.redirect_stdout(io.StringIO()):
            root = Path(temp)
            target = {"package": "p", "name": "absent", "directory": root, "kind": "allocation"}
            args = argparse.Namespace(root=root, out=root, label="base", programs=root, filter=None)
            with (patch.object(bench, "ROOT", root), patch.object(bench, "environment", return_value={}),
                  patch.object(bench, "targets", return_value=[target]), self.assertRaises(FileNotFoundError)):
                bench.run(args)
            self.assertFalse((root / "base.json").exists())
