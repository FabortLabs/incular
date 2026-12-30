"""Check the bundle size report and its limits on small hand-made modules."""
import contextlib
import copy
import io
import json
import tempfile
import unittest
from pathlib import Path

from scripts import wasm_size as size

WIDGET = "_RNvMs_NtCsdbbrUESbhuj_15incular_widgets4treeNtB4_4Tree5build"
CORE = "_RNvMNtCszmZzrkA6DC_4core3stre5parse"
SETTINGS = {key: "1" for key in size.SETTINGS}


def leb(value: int) -> bytes:
    encoded = b""
    while True:
        value, low = value >> 7, value & 0x7F
        encoded += bytes([low | (0x80 if value else 0)])
        if not value:
            return encoded


def text(value: str) -> bytes:
    return leb(len(value)) + value.encode()


def section(kind: int, body: bytes) -> bytes:
    return bytes([kind]) + leb(len(body)) + body


def module(functions: list[tuple[str, int]], data: bytes = b"", names: bool = False) -> bytes:
    """One imported function, then `functions` with bodies of the given sizes."""
    imports = leb(2) + text("m") + text("f") + b"\0\0" + text("m") + text("t") + b"\x01\x70\x01\x01\x02"
    code = leb(len(functions)) + b"".join(leb(length) + b"\0" * length for _, length in functions)
    made = b"\0asm\1\0\0\0" + section(2, imports) + section(10, code) + section(11, data)
    if names:
        table = leb(len(functions) + 1) + leb(0) + text("imported")
        for index, (name, _) in enumerate(functions, 1):
            table += leb(index) + text(name)
        made += section(0, text("name") + b"\1" + leb(len(table)) + table)
    return made


def report(functions, data=b"", script=b"js", settings=None) -> dict:
    # Compression has its own test; a real one here would need `brotli`.
    whole, size.compressed = size.compressed, lambda bytes_: {"raw": len(bytes_)}
    try:
        return size.measure(module(functions, data), module(functions, data, names=True), script,
                            settings or dict(SETTINGS))
    finally:
        size.compressed = whole


class Attribution(unittest.TestCase):
    def test_every_byte_of_a_module_is_in_one_section(self):
        made = module([(WIDGET, 300)], b"data")
        self.assertEqual(len(made), 8 + sum(length for _, length, _ in size.sections(made)))

    def test_functions_count_for_the_crate_that_defines_them(self):
        made = report([(WIDGET, 300), (CORE, 100), (WIDGET, 10)])
        self.assertEqual(made["crates"]["incular_widgets"], {"bytes": 302 + 11, "functions": 2})
        self.assertEqual(made["crates"]["core"], {"bytes": 101, "functions": 1})

    def test_crates_add_up_to_the_code_section(self):
        made = report([(WIDGET, 300), ("memcpy", 50), ("_Rbroken", 7)])
        self.assertEqual(made["crates"][size.UNATTRIBUTED], {"bytes": 51 + 8, "functions": 2})
        # The section has a kind, a length and a function count besides them.
        overhead = 1 + 2 + 1
        self.assertEqual(sum(entry["bytes"] for entry in made["crates"].values()) + overhead,
                         made["sections"]["code"])

    def test_v0_symbols(self):
        for symbol, crate in {
            WIDGET: "incular_widgets",
            # A generic function belongs to its crate, not to the one that uses it.
            "_RINvMNtCsjGPLWqvjYkG_5alloc5sliceSh9to_vec_inNtNtB5_5alloc6GlobalECsdbbrUESbhuj_3std": "alloc",
            # <incular_widgets::Tree as core::fmt::Debug>::fmt
            "_RNvXs_NtCsdbbrUESbhuj_15incular_widgets4treeNtB4_4TreeNtNtCszmZzrkA6DC_4core3fmt5Debug3fmt":
                "incular_widgets",
            # A trait's default method, called for a slice of bytes.
            "_RNvYShNtCsdbbrUESbhuj_15incular_widgets5Paint4sizeB6_": "incular_widgets",
            # A closure's shim, with constants, references and function pointers in between.
            "_RNCINvCsdbbrUESbhuj_7incular3runFUKCRL_ShAhj2_EuE0B3_": "incular",
            "memcpy": None,
            "_R": None,
            "_RNvB_3foo": None,
        }.items():
            with self.subTest(symbol):
                self.assertEqual(size.crate_of(symbol), crate)

    def test_a_missing_name_section_or_other_code_is_an_error(self):
        plain = module([(WIDGET, 300)])
        with self.assertRaisesRegex(size.SizeError, "no function names"):
            size.measure(plain, plain, b"", {})
        with self.assertRaisesRegex(size.SizeError, "different code"):
            size.measure(plain, module([(WIDGET, 301)], names=True), b"", {})
        with self.assertRaises(size.SizeError):
            size.sections(plain[:-1])


class Compression(unittest.TestCase):
    def test_compressing_twice_gives_the_same_sizes(self):
        data = b"incular " * 4096
        first = size.compressed(data)
        self.assertEqual(first, size.compressed(data))
        self.assertEqual(first["raw"], len(data))
        self.assertLess(first["brotli"], first["gzip"])
        self.assertLess(first["gzip"], first["raw"])


class Limits(unittest.TestCase):
    def grown(self, base, head, percent=2.0, floor=1024):
        return size.compare(base, head, percent, floor)

    def test_equal_reports_pass(self):
        grown, text_ = self.grown(report([(WIDGET, 300)]), report([(WIDGET, 300)]))
        self.assertEqual(grown, [])
        self.assertNotIn("| --- |", text_)

    def test_growth_beyond_the_floor_names_the_crate(self):
        base = report([(WIDGET, 3000), (CORE, 9000)])
        # The core crate shrinks as much, so the module's own size hides the growth.
        grown, text_ = self.grown(base, report([(WIDGET, 6000), (CORE, 6000)]))
        self.assertEqual(grown, ["crate incular_widgets"])
        self.assertIn("**over:** crate incular_widgets", text_)

    def test_growth_up_to_the_limit_passes(self):
        base = report([(WIDGET, 3000)])
        self.assertEqual(self.grown(base, report([(WIDGET, 3000 + 1024)]))[0], [])
        self.assertIn("crate incular_widgets", self.grown(base, report([(WIDGET, 3000 + 1025)]))[0])

    def test_large_sizes_use_the_percentage(self):
        base = report([(WIDGET, 100_000)])
        self.assertEqual(self.grown(base, report([(WIDGET, 101_900)]))[0], [])
        self.assertIn("crate incular_widgets", self.grown(base, report([(WIDGET, 102_100)]))[0])

    def test_shrinking_and_removed_crates_pass_and_ask_for_a_new_baseline(self):
        grown, text_ = self.grown(report([(WIDGET, 9000), (CORE, 9000)]), report([(CORE, 9000)]))
        self.assertEqual(grown, [])
        self.assertIn("shrank", text_)

    def test_a_new_crate_and_lost_attribution_count_as_growth(self):
        base = report([(WIDGET, 9000)])
        self.assertIn("crate core", self.grown(base, report([(WIDGET, 9000), (CORE, 2000)]))[0])
        self.assertIn(f"crate {size.UNATTRIBUTED}", self.grown(base, report([("renamed", 9000)]))[0])

    def test_growth_of_data_is_not_hidden_in_the_code(self):
        base = report([(WIDGET, 9000)])
        self.assertIn("section data", self.grown(base, report([(WIDGET, 9000)], b"d" * 2000))[0])

    def test_other_settings_are_not_comparable(self):
        base = report([(WIDGET, 300)])
        for key in size.SETTINGS:
            with self.subTest(key), self.assertRaisesRegex(size.SizeError, key):
                self.grown(base, report([(WIDGET, 300)], settings={**SETTINGS, key: "2"}))


class Commands(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)
        self.base, self.head = self.directory / "base.json", self.directory / "head.json"
        self.small, self.large = report([(WIDGET, 300)]), report([(WIDGET, 60_000)])

    def run_command(self, *arguments):
        output = io.StringIO()
        with contextlib.redirect_stdout(output), contextlib.redirect_stderr(output):
            status = size.main([str(argument) for argument in arguments])
        return status, output.getvalue()

    def test_growth_fails_and_is_added_to_the_summary(self):
        size.write(self.base, self.small)
        size.write(self.head, self.large)
        summary = self.directory / "summary.md"
        status, output = self.run_command("compare", self.base, self.head, "--summary", summary)
        self.assertEqual(status, 1)
        self.assertIn("wasm_size.py update", output)
        self.assertIn("crate incular_widgets", summary.read_text(encoding="utf-8"))
        # The other way round it shrinks.
        self.assertEqual(self.run_command("compare", self.head, self.base)[0], 0)

    def test_a_missing_broken_or_old_baseline_is_an_error_not_a_pass(self):
        size.write(self.head, self.small)
        self.assertEqual(self.run_command("compare", self.base, self.head)[0], 2)
        self.base.write_text("not json", encoding="utf-8")
        self.assertEqual(self.run_command("compare", self.base, self.head)[0], 2)
        old = copy.deepcopy(self.small)
        old["schema"] = 0
        size.write(self.base, old)
        status, output = self.run_command("compare", self.base, self.head)
        self.assertEqual(status, 2)
        self.assertIn("schema", output)

    def test_update_shows_the_growth_it_accepts(self):
        size.write(self.head, self.large)
        self.assertIn("No comparison", self.run_command("update", self.base, self.head)[1])
        size.write(self.base, self.small)
        status, output = self.run_command("update", self.base, self.head)
        self.assertEqual(status, 0)
        self.assertIn("**over:** crate incular_widgets", output)
        self.assertEqual(json.loads(self.base.read_text(encoding="utf-8")), self.large)


if __name__ == "__main__":
    unittest.main()
