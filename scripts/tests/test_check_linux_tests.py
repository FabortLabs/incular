"""Verify the Linux regression job against nextest's JUnit output."""
import io
import os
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
