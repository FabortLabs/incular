"""Verify the Linux regression job against nextest's JUnit output."""
import io
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from scripts import check_linux_tests as ci


def report(pid=1, message="wrong pixel", kind="test failure with exit code 101"):
    return io.StringIO(f"""
    <testsuites failures="1" errors="0">
        <testsuite name="suite">
            <testcase classname="suite" name="renders">
                <failure type="{kind}">thread 'renders' ({pid}) panicked at tests/pixel.rs:8:
{message}</failure>
            </testcase>
        </testsuite>
    </testsuites>""")


class LinuxRegressionTests(unittest.TestCase):
    def test_base_reads_its_own_report_with_shared_cargo_builds(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            checkout = root / "base"
            output = checkout / "target" / "nextest" / ci.PROFILE / "results.xml"
            output.parent.mkdir(parents=True)
            output.write_text("stale", encoding="utf-8")

            def execute(command, cwd):
                self.assertEqual(cwd, checkout)
                self.assertFalse(output.exists())
                output.write_text(report().getvalue(), encoding="utf-8")
                return ci.subprocess.CompletedProcess(command, 100)

            with patch.dict(os.environ, {"CARGO_TARGET_DIR": str(root / "shared")}):
                with patch.object(ci.subprocess, "run", side_effect=execute):
                    self.assertEqual(ci.run(checkout, {"renders"}), ci.failures(report()))

    def test_only_a_matching_failure_on_base_is_accepted(self):
        current = ci.failures(report())
        summary = io.StringIO()
        self.assertEqual(ci.compare(current, ci.failures(report(pid=2)), summary), 0)
        self.assertIn("Also failed on base", summary.getvalue())
        self.assertEqual(ci.compare(current, {}, summary), 1)
        self.assertEqual(ci.compare(current, ci.failures(report(message="new")), summary), 1)
        self.assertEqual(ci.compare(current, {("other", "renders"): "wrong pixel"}, summary), 1)

    def test_unexpected_termination_and_incomplete_results_are_errors(self):
        with self.assertRaises(RuntimeError):
            ci.failures(report(kind="timeout"))
        with self.assertRaises(RuntimeError):
            ci.failures(io.StringIO('<testsuites failures="1" errors="0"/>'))

    @patch.dict(os.environ, {"TEST_BASE": ""})
    @patch.object(ci, "run")
    def test_manual_runs_are_strict(self, run):
        run.return_value = ci.failures(report())
        self.assertEqual(ci.main(), 1)
        run.return_value = {}
        self.assertEqual(ci.main(), 0)
