"""Conservative shadow selection, not a replacement for full CI."""
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from scripts import select_rust_regressions as select


class RustRegressionSelection(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name).resolve()
        self.reference = {"incular-tests", "leaf", "runtime", "host", "unrelated", "derive"}
        self.packages = []

        def package(name, deps=(), kinds=("lib",)):
            self.packages.append({
                "id": name, "name": name,
                "manifest_path": str(self.root / "crates" / name / "Cargo.toml"),
                "targets": [{"kind": list(kinds)}],
                "dependencies": [{
                    "name": dependency, "path": str(self.root / "crates" / dependency),
                    "kind": kind, "optional": True, "target": "cfg(windows)",
                    "rename": "renamed_" + dependency
                } for dependency, kind in deps],
            })

        package("leaf")
        package("runtime", [("leaf", "dev")])
        package("host", [("runtime", "build")])
        package("unrelated")
        package("derive", kinds=("proc-macro",))
        # No manifest edge for shared integration test imports.
        package("incular-tests")
        self.graph = {
            "workspace_root": str(self.root),
            "workspace_members": [p["id"] for p in self.packages],
            "packages": self.packages,
        }

    def plan(self, *files):
        return select.plan(self.root, self.reference, files, self.graph)[0]

    def test_transitive_dev_build_optional_target_and_renamed_edges(self):
        self.assertEqual(self.plan("crates/leaf/src/lib.rs"),
                         {"leaf", "runtime", "host", "incular-tests"})
        self.assertEqual(self.plan("crates/runtime/tests/behavior.rs"),
                         {"runtime", "host", "incular-tests"})
        self.assertEqual(self.plan("crates/unrelated/src/lib.rs"),
                         {"unrelated", "incular-tests"})
        self.assertEqual(self.plan("crates/host/src/lib.rs", "crates/unrelated/src/lib.rs"),
                         {"host", "unrelated", "incular-tests"})

    def test_shared_and_uncertain_changes_widen(self):
        for path in ("Cargo.lock", "Cargo.toml", ".cargo/config.toml", "build.rs",
                     ".github/workflows/build.yml", "vendor/wgpu/src/lib.rs",
                     "crates/leaf/build.rs", "crates/leaf/Cargo.toml",
                     "crates/leaf/src/shader.wgsl", "crates/leaf/android/Jni.java",
                     "crates/leaf/tests/fixtures/raw.rs", "crates/leaf/src/font.bin",
                     "crates/incular-tests/tests/main.rs",
                     "crates/derive/src/lib.rs", "unknown/src/lib.rs",
                     "../leaf/src/lib.rs", "/etc/lib.rs"):
            with self.subTest(path=path):
                self.assertEqual(self.plan(path), self.reference)
        self.assertEqual(self.plan(), self.reference)

    def test_macro_transitive_and_unknown_path_dependencies_widen(self):
        macro = next(p for p in self.packages if p["name"] == "derive")
        macro["dependencies"] = [{"name": "leaf", "path": None}]
        self.assertEqual(self.plan("crates/leaf/src/lib.rs"), self.reference)
        macro["dependencies"] = [{"name": "custom", "path": "/unknown"}]
        self.assertEqual(self.plan("crates/unrelated/src/lib.rs"), self.reference)

    def test_missing_members_or_alias_packages_widen(self):
        self.graph["workspace_members"].remove("host")
        self.assertEqual(self.plan("crates/leaf/src/lib.rs"), self.reference)
        self.graph["workspace_members"].append("host")
        self.reference.add("missing")
        self.assertEqual(self.plan("crates/leaf/src/lib.rs"), self.reference)

    def test_reference_alias_is_authority(self):
        config = self.root / ".cargo/config.toml"
        config.parent.mkdir()
        config.write_text('[alias]\ntest-all = "nextest run -p incular-tests -p leaf -p new"')
        self.assertEqual(select.reference_packages(self.root), {"incular-tests", "leaf", "new"})
        config.write_text('[alias]\ntest-all = "nextest run --workspace"')
        self.assertRaises(ValueError, select.reference_packages, self.root)

    def test_real_git_diff_renames_deletes_and_missing_base(self):
        def git(*args):
            return select.run(self.root, "git", *args).decode().strip()
        git("init", "-q")
        git("config", "user.name", "Selection test")
        git("config", "user.email", "selection@example.invalid")
        path = self.root / "crates/leaf/src/before.rs"
        path.parent.mkdir(parents=True)
        path.write_text("fn a() {}")
        git("add", ".")
        git("commit", "-qm", "before")
        before = git("rev-parse", "HEAD")
        path.rename(path.with_name("after.rs"))
        git("add", "-A")
        git("commit", "-qm", "rename")
        head = git("rev-parse", "HEAD")
        self.assertCountEqual(select.changed_files(self.root, before, head),
                              ["crates/leaf/src/before.rs", "crates/leaf/src/after.rs"])
        with self.assertRaises(ValueError):
            select.changed_files(self.root, "0" * 40, head)
        with self.assertRaises(subprocess.CalledProcessError):
            select.changed_files(self.root, head, before)

    def test_dirty_checkout_widens_before_metadata(self):
        with (patch.object(select, "reference_packages", return_value=self.reference),
              patch.object(select, "run", return_value=b"?? unknown"),
              patch.object(select, "metadata") as metadata):
            reference, candidate, reason = select.selected(self.root, "a" * 40, "b" * 40)
        self.assertEqual(reference, candidate)
        self.assertIn("working tree", reason)
        metadata.assert_not_called()

    def test_failed_metadata_widens_not_skips(self):
        with (patch.object(select, "reference_packages", return_value=self.reference),
              patch.object(select, "run", return_value=b""),
              patch.object(select, "changed_files", return_value=["crates/leaf/src/lib.rs"]),
              patch.object(select, "metadata", side_effect=subprocess.CalledProcessError(1, "cargo"))):
            reference, candidate, reason = select.selected(self.root, "a" * 40, "b" * 40)
        self.assertEqual(reference, candidate)
        self.assertIn("inconclusive", reason)

    def test_report_counts_omissions_even_for_failed_reference(self):
        report = self.root / "results.xml"
        report.write_text("""<testsuites tests="3" failures="1" errors="1">
          <testsuite name="incular-tests::suite">
            <testcase classname="incular-tests::suite" name="leaf" time="2"/>
          </testsuite><testsuite name="leaf">
            <testcase classname="leaf" name="can_fail" time="1"><failure/></testcase>
          </testsuite><testsuite name="unrelated">
            <testcase classname="unrelated" name="fatal" time="4"><error/></testcase>
          </testsuite></testsuites>""")
        result = select.compare_report(report, self.reference, {"incular-tests", "leaf"})
        self.assertEqual(result, {"tests": 3, "candidate": 2, "seconds": 7.,
                                  "candidate_seconds": 3., "failures": 2, "missed": 1})
        message = select.describe(self.reference, {"incular-tests", "leaf"}, "test", report)
        self.assertIn("Omitted failures/errors: 1/2", message)
        self.assertIn("not wall time", message)
        self.assertIn("not executed", message)
        self.assertIn("mandatory full", message)

    def test_unknown_or_partial_junit_never_claims_zero_misses(self):
        report = self.root / "results.xml"
        for raw in (
                '<testsuites tests="2" failures="0" errors="0"><testsuite>'
                '<testcase classname="leaf" time="1"/></testsuite></testsuites>',
                '<testsuites tests="1" failures="0" errors="0"><testsuite>'
                '<testcase classname="mystery" time="1"/></testsuite></testsuites>',
                '<testsuites tests="1" failures="0" errors="0"><testsuite>'
                '<testcase classname="leaf" time="NaN"/></testsuite></testsuites>'):
            report.write_text(raw)
            message = select.describe(self.reference, {"incular-tests"}, "test", report)
            self.assertIn("inconclusive", message)
            self.assertNotIn("Omitted failures/errors", message)


if __name__ == "__main__":
    unittest.main()
