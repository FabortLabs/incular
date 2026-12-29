"""Keep shared inputs on the full suite, even across renames."""
from pathlib import Path
import subprocess
import tomllib
import unittest
from unittest.mock import patch

from scripts import select_screenshots as scope


class ScreenshotSelection(unittest.TestCase):
    def test_app_sources_select_once_per_app(self):
        self.assertEqual(scope.select([
            "examples/issue_tracker/main.rs",
            "examples/issue_tracker/issue_data.rs",
            "examples/counter/main.rs",
            "docs/page.mdx",
        ]), {"issue_tracker", "counter"})

    def test_only_known_unrelated_changes_can_skip(self):
        self.assertEqual(scope.select([
            "crates/incular-text/benches/layout.rs",
            "crates/incular-host/tests/compositor.rs",
            "benchmarks/desktop/run-linux.py",
            "scripts/check_linux_tests.py",
            "scripts/tests/test_check_linux_tests.py",
            ".config/nextest.toml",
            ".github/workflows/build.yml",
        ]), set())

    def test_shared_unknown_or_removed_inputs_keep_full_suite(self):
        for path in [
            ".github/workflows/screenshots.yml", "scripts/select_screenshots.py",
            "scripts/screenshots.py", "scripts/web-smoke.py", "tools/incular-cli/src/ios.rs",
            "crates/incular-text/src/lib.rs", "examples/ui/mod.rs", "examples/tests/scenario.rs",
            "examples/removed/main.rs", "examples/counter/assets/font.ttf",
            "examples/counter/Cargo.toml", "examples/counter/Incular.toml", "Cargo.lock",
            "examples/bad\nname/main.rs", "README.txt",
        ]:
            with self.subTest(path=path):
                self.assertIsNone(scope.select(["examples/counter/main.rs", path]))

    def test_unknown_diff_does_not_skip(self):
        self.assertIsNone(scope.select([]))
        with patch.object(scope.subprocess, "check_output", return_value="other"):
            self.assertIsNone(scope.select(scope.changed_paths("base")))
        with patch.object(scope.subprocess, "check_output",
                          side_effect=subprocess.CalledProcessError(1, "git")):
            self.assertIsNone(scope.select(scope.changed_paths("base")))

    def test_moves_include_the_old_name(self):
        diff = b"examples/ui/shared.rs\0examples/counter/local.rs\0"
        with patch.object(scope.subprocess, "check_output", side_effect=["base\n", diff]) as git:
            self.assertIsNone(scope.select(scope.changed_paths("base")))
            self.assertIn("--no-renames", git.call_args.args[0])
            self.assertIn("-z", git.call_args.args[0])

    def test_all_current_apps_have_the_binary_and_package_names_the_runners_use(self):
        for manifest in Path("examples").glob("*/Incular.toml"):
            name = manifest.parent.name
            with self.subTest(name=name):
                self.assertEqual(scope.select([f"examples/{name}/main.rs"]), {name})
                cargo = tomllib.loads(manifest.with_name("Cargo.toml").read_text(encoding="utf-8"))
                config = tomllib.loads(manifest.read_text(encoding="utf-8"))
                self.assertEqual(cargo["package"]["name"], f"incular-{name.replace('_', '-')}-example")
                self.assertIn(name, [target["name"] for target in cargo["bin"]])
                self.assertEqual(config.get("build", {}).get("bin", name), name)
