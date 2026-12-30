#!/usr/bin/env python3
"""Measure an example's browser bundle and compare it with a reviewed baseline.

    python scripts/wasm_size.py report --out .tmp/web-size/report.json
    python scripts/wasm_size.py compare benchmarks/web/issue_tracker.json .tmp/web-size/report.json
    python scripts/wasm_size.py update benchmarks/web/issue_tracker.json .tmp/web-size/report.json

`report` builds the example twice through `wasm-bindgen`: the shipping module,
without symbols, gives the download sizes and sections; the same module with
its names gives each crate's shallow code bytes. Both must hold the same
functions, so the attribution describes what ships. All sizes are download
sizes: they say nothing about the memory the running page uses.

`compare` exits with 1 when a size or a crate grew by more than
`max(2%, 16 KiB)`, and with 2 when the two reports cannot be compared
(missing file, other settings, other toolchain). Growth below the limit adds
up against the same baseline until it crosses the limit. `update` prints the
same comparison and then replaces the baseline, for review in a pull request.

Needs Python 3.10+, the wasm32-unknown-unknown target, `brotli` and the
wasm-bindgen-cli of Cargo.lock.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TARGET = "wasm32-unknown-unknown"
SCHEMA = 1
UNATTRIBUTED = "(unattributed)"
SECTIONS = ("custom", "type", "import", "function", "table", "memory", "global", "export", "start",
            "element", "code", "data", "data count", "tag")
# Settings that change sizes on their own. Reports that differ in one of them
# are not comparable.
SETTINGS = ("example", "features", "profile", "rustc", "wasm-bindgen", "brotli", "zlib")


class SizeError(Exception):
    """A report that cannot be made or compared."""


# --- Reading a module -----------------------------------------------------


class Reader:
    def __init__(self, data: bytes, at: int = 0):
        self.data, self.at = data, at

    def leb(self) -> int:
        result = shift = 0
        while True:
            if self.at >= len(self.data):
                raise SizeError("the module ends inside a number")
            byte = self.data[self.at]
            self.at += 1
            result |= (byte & 0x7F) << shift
            if byte < 0x80:
                return result
            shift += 7

    def take(self, count: int) -> bytes:
        if self.at + count > len(self.data):
            raise SizeError("the module ends inside a section")
        self.at += count
        return self.data[self.at - count:self.at]

    def name(self) -> str:
        return self.take(self.leb()).decode("utf-8", "replace")


def sections(module: bytes) -> list[tuple[str, int, bytes]]:
    """Each section's name, its bytes with the header, and its contents."""
    if module[:8] != b"\0asm\1\0\0\0":
        raise SizeError("not a WebAssembly module")
    reader, found = Reader(module, 8), []
    while reader.at < len(module):
        start = reader.at
        kind = reader.leb()
        body = reader.take(reader.leb())
        name = SECTIONS[kind] if kind < len(SECTIONS) else f"section {kind}"
        if kind == 0:
            custom = Reader(body)
            name = f"custom:{custom.name()}"
            body = body[custom.at:]
        found.append((name, reader.at - start, body))
    return found


def imported_functions(body: bytes) -> int:
    reader, count = Reader(body), 0
    for _ in range(reader.leb()):
        reader.name()
        reader.name()
        kind = reader.take(1)[0]
        if kind == 0:  # function
            reader.leb()
            count += 1
        elif kind in (1, 2):  # table (after its element type), memory
            if kind == 1:
                reader.take(1)
            flags = reader.leb()
            reader.leb()
            if flags & 1:
                reader.leb()
        elif kind == 3:  # global
            reader.take(2)
        elif kind == 4:  # tag
            reader.take(1)
            reader.leb()
        else:
            raise SizeError(f"unknown import kind {kind}")
    return count


def function_names(body: bytes) -> dict[int, str]:
    reader = Reader(body)
    while reader.at < len(body):
        kind = reader.leb()
        table = Reader(reader.take(reader.leb()))
        if kind == 1:
            return {table.leb(): table.name() for _ in range(table.leb())}
    return {}


def function_sizes(body: bytes) -> list[int]:
    """Bytes of each function, with its length prefix."""
    reader, sizes = Reader(body), []
    for _ in range(reader.leb()):
        start = reader.at
        reader.take(reader.leb())
        sizes.append(reader.at - start)
    return sizes


# --- Attributing functions to crates --------------------------------------


class Symbol:
    """Finds the crate whose source defines a Rust v0-mangled function.

    A trait implementation's method counts for the crate of the `impl` block, a
    trait's default method for the crate of the trait, and a generic function
    for the crate that defines it, whichever crate instantiated it.
    """

    def __init__(self, mangled: str):
        self.text, self.at = mangled, 0

    def next(self) -> str:
        if self.at >= len(self.text):
            raise ValueError("the symbol ends early")
        self.at += 1
        return self.text[self.at - 1]

    def eat(self, wanted: str) -> bool:
        if self.text.startswith(wanted, self.at):
            self.at += 1
            return True
        return False

    def base62(self) -> int:
        digits = "0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ"
        value = 0
        if self.eat("_"):
            return 0
        while (digit := self.next()) != "_":
            value = value * 62 + digits.index(digit)
        return value + 1

    def disambiguator(self) -> None:
        if self.eat("s"):
            self.base62()

    def identifier(self) -> str:
        self.disambiguator()
        self.eat("u")
        length = re.compile(r"0|[1-9]\d*").match(self.text, self.at)
        if not length:
            raise ValueError("expected an identifier")
        self.at = length.end()
        self.eat("_")
        self.at += int(length[0])
        return self.text[self.at - int(length[0]):self.at]

    def backref(self, read):
        """Reads the earlier part that a back reference names."""
        start = self.at - 1
        target = self.base62()
        if target >= start:
            raise ValueError("a back reference points forward")
        resume, self.at = self.at, target
        result = read()
        self.at = resume
        return result

    def path(self) -> str:
        tag = self.next()
        if tag == "C":
            return self.identifier()
        if tag == "N":
            self.next()
            crate = self.path()
            self.identifier()
            return crate
        if tag in "MX":
            self.disambiguator()
            crate = self.path()
            self.type()
            if tag == "X":
                self.path()
            return crate
        if tag == "Y":
            self.type()
            return self.path()
        if tag == "I":
            crate = self.path()
            while not self.eat("E"):
                self.generic_argument()
            return crate
        if tag == "B":
            return self.backref(self.path)
        raise ValueError(f"unknown path {tag}")

    def generic_argument(self) -> None:
        if self.eat("L"):
            self.base62()
        elif self.eat("K"):
            self.const()
        else:
            self.type()

    def binder(self) -> None:
        if self.eat("G"):
            self.base62()

    def type(self) -> None:
        tag = self.next()
        if tag in "abcdefhijlmnopstuvxyz":
            return
        if tag == "A":
            self.type()
            self.const()
        elif tag in "SPO":
            self.type()
        elif tag in "RQ":
            if self.eat("L"):
                self.base62()
            self.type()
        elif tag == "T":
            while not self.eat("E"):
                self.type()
        elif tag == "F":
            self.binder()
            self.eat("U")
            if self.eat("K") and not self.eat("C"):
                self.identifier()
            while not self.eat("E"):
                self.type()
            self.type()
        elif tag == "D":
            self.binder()
            while not self.eat("E"):
                self.path()
                while self.eat("p"):
                    self.identifier()
                    self.type()
            if self.eat("L"):
                self.base62()
        elif tag == "B":
            self.backref(self.type)
        else:
            self.at -= 1
            self.path()

    def const(self) -> None:
        if self.eat("p"):
            return
        if self.eat("B"):
            self.backref(self.const)
            return
        self.type()
        self.eat("n")
        while self.next() != "_":
            pass


def crate_of(symbol: str) -> str | None:
    """The crate that defines a function, or None for one that is not Rust's."""
    # wasm-bindgen and LLVM append suffixes such as `.llvm.123` or ` externref shim`.
    if not symbol.startswith("_R"):
        return None
    try:
        return Symbol(symbol[2:]).path()
    except (ValueError, RecursionError):
        return None


# --- Reports ----------------------------------------------------------------


def compressed(data: bytes) -> dict[str, int]:
    """Transfer sizes: gzip level 9 without a name or time, and Brotli 11 with
    a 16 MiB window. Neither depends on the clock or the file."""
    packer = zlib.compressobj(9, zlib.DEFLATED, 31, 9)
    gzip = len(packer.compress(data)) + len(packer.flush())
    try:
        brotli = subprocess.run(["brotli", "--quality=11", "--lgwin=24", "--stdout", "-"],
                                input=data, capture_output=True, check=True).stdout
    except (OSError, subprocess.CalledProcessError) as error:
        raise SizeError(f"brotli failed: {error}") from error
    return {"raw": len(data), "gzip": gzip, "brotli": len(brotli)}


def measure(shipping: bytes, named: bytes, script: bytes, settings: dict[str, str]) -> dict:
    """The report of one build: `named` is `shipping` with its name section."""
    by_name: dict[str, int] = {}
    for name, size, _ in sections(shipping):
        by_name[name] = by_name.get(name, 0) + size
    parts = {name: body for name, _, body in sections(named)}
    shipped = {name: body for name, _, body in sections(shipping)}
    if parts.get("code") != shipped.get("code"):
        raise SizeError("the named and the shipping module hold different code")
    names = function_names(parts.get("custom:name", b""))
    if not names:
        raise SizeError("the named module has no function names to attribute")
    first = imported_functions(parts.get("import", b"\0"))
    crates: dict[str, dict[str, int]] = {}
    for index, size in enumerate(function_sizes(parts["code"]), first):
        crate = crate_of(names.get(index, "")) or UNATTRIBUTED
        entry = crates.setdefault(crate, {"bytes": 0, "functions": 0})
        entry["bytes"] += size
        entry["functions"] += 1
    return {
        "schema": SCHEMA,
        "settings": settings,
        "sha256": hashlib.sha256(shipping).hexdigest(),
        "wasm": compressed(shipping),
        "javascript": compressed(script),
        "sections": dict(sorted(by_name.items())),
        "crates": dict(sorted(crates.items(), key=lambda item: (-item[1]["bytes"], item[0]))),
    }


def tool(*command: str) -> str:
    try:
        return subprocess.run(command, capture_output=True, text=True, check=True).stdout.strip()
    except (OSError, subprocess.CalledProcessError) as error:
        raise SizeError(f"`{' '.join(command)}` failed: {error}") from error


def build(example: str, features: str, profile: str) -> dict:
    lock = (ROOT / "Cargo.lock").read_text(encoding="utf-8")
    wanted = re.search(r'name = "wasm-bindgen"\nversion = "([^"]+)"', lock)[1]
    bindgen = tool("wasm-bindgen", "--version").split()[-1]
    if bindgen != wanted:
        raise SizeError(f"wasm-bindgen {bindgen} does not match Cargo.lock; "
                        f"install it with: cargo binstall -y wasm-bindgen-cli@{wanted}")
    settings = {
        "example": example,
        "features": features,
        "profile": profile,
        "rustc": tool("rustc", "--version"),
        "wasm-bindgen": bindgen,
        "brotli": tool("brotli", "--version"),
        "zlib": zlib.ZLIB_RUNTIME_VERSION,
    }
    env = dict(os.environ)
    # The names stay in Cargo's output: wasm-bindgen below makes the module
    # that ships without them.
    env[f"CARGO_PROFILE_{profile.upper().replace('-', '_')}_STRIP"] = "none"
    # Panic messages hold source paths, whose lengths differ between machines.
    cargo_home = Path(env.get("CARGO_HOME") or Path.home() / ".cargo")
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(
        [f"--remap-path-prefix={cargo_home}=/cargo", f"--remap-path-prefix={ROOT}=/incular"])
    package = f"incular-{example.replace('_', '-')}-example"
    command = ["cargo", "build", "--locked", "--target", TARGET, "--profile", profile, "-p", package,
               "--bin", example, "--no-default-features", "--features", features]
    print("Building: " + " ".join(command), file=sys.stderr, flush=True)
    if subprocess.run(command, cwd=ROOT, env=env).returncode:
        raise SizeError("the build failed")
    target = Path(env.get("CARGO_TARGET_DIR") or ROOT / "target")
    built = ROOT / target / TARGET / ("debug" if profile == "dev" else profile) / f"{example}.wasm"
    with tempfile.TemporaryDirectory() as directory:
        def bind(name: str, *flags: str) -> tuple[bytes, bytes]:
            out = Path(directory) / name
            subprocess.run(["wasm-bindgen", "--target", "web", "--no-typescript", "--out-name", "app",
                            "--out-dir", str(out), *flags, str(built)], check=True)
            return (out / "app_bg.wasm").read_bytes(), (out / "app.js").read_bytes()

        shipping, script = bind("shipping", "--remove-name-section", "--remove-producers-section")
        named, _ = bind("named", "--no-demangle")
    return measure(shipping, named, script, settings)


# --- Comparing --------------------------------------------------------------


def load(path: Path) -> dict:
    try:
        report = json.loads(path.read_text(encoding="utf-8"))
    except FileNotFoundError as error:
        raise SizeError(f"no report at {path}; make one with `wasm_size.py report` and accept it "
                        "with `wasm_size.py update`") from error
    except ValueError as error:
        raise SizeError(f"{path} is not a size report: {error}") from error
    if not isinstance(report, dict) or report.get("schema") != SCHEMA:
        raise SizeError(f"{path} does not have report schema {SCHEMA}; make it again")
    return report


def sizes(report: dict) -> dict[str, int]:
    found = {f"wasm {kind}": size for kind, size in report["wasm"].items()}
    found |= {f"javascript {kind}": size for kind, size in report["javascript"].items()}
    found |= {f"section {name}": size for name, size in report["sections"].items()}
    found |= {f"crate {name}": entry["bytes"] for name, entry in report["crates"].items()}
    return found


def compare(base: dict, head: dict, percent: float, floor: int) -> tuple[list[str], str]:
    """The sizes that grew beyond the limit, and a Markdown report."""
    different = [f"{key}: {base['settings'].get(key)!r} and {head['settings'].get(key)!r}"
                 for key in SETTINGS if base["settings"].get(key) != head["settings"].get(key)]
    if different:
        raise SizeError("the reports were made with different settings, so their sizes cannot be "
                        "compared: " + "; ".join(different))
    before, after = sizes(base), sizes(head)
    grown, rows, shrunk = [], [], 0
    for name in {**before, **after}:
        old, new = before.get(name, 0), after.get(name, 0)
        if old == new:
            continue
        limit = max(old * percent / 100, floor)
        over = new - old > limit
        smaller = old - new > limit
        shrunk += smaller
        if over:
            grown.append(name)
        change = f"{(new - old) / old:+.2%}" if old else "new"
        rows.append((not over, -abs(new - old), name, f"| {'**over:** ' if over else ''}{name} | {old:,} | {new:,} "
                     f"| {new - old:+,} | {change} | {limit:,.0f} |"))
    lines = [f"## Browser bundle of `{head['settings']['example']}`", "",
             f"{len(grown)} of {len(after)} sizes grew beyond max({percent:g}%, {floor:,} bytes)."]
    if rows:
        lines += ["", "| Bytes | Baseline | Now | Change | | Limit |", "| --- | ---: | ---: | ---: | ---: | ---: |"]
        shown = sorted(rows)
        lines += [row[-1] for row in shown[:40]]
        if len(shown) > 40:
            lines += ["", f"{len(shown) - 40} smaller changes are not shown."]
    if grown:
        lines += ["", "Find out which change made these grow. If the growth is worth it, accept it with "
                  "`python scripts/wasm_size.py update` and give the reason in the pull request."]
    elif shrunk:
        lines += ["", "Some sizes shrank beyond the limit. Accept them with `python scripts/wasm_size.py "
                  "update` so that later growth is measured from here."]
    return grown, "\n".join(lines) + "\n"


def write(path: Path, report: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8", newline="\n")


def main(arguments: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    report = commands.add_parser("report", help="build an example and measure it")
    report.add_argument("--example", default="issue_tracker")
    report.add_argument("--features", default="web,controls,material")
    report.add_argument("--profile", default="dist")
    report.add_argument("--out", type=Path, required=True)
    for name, text in (("compare", "fail when a size grew beyond the limit"),
                       ("update", "show the changes and replace the baseline")):
        command = commands.add_parser(name, help=text)
        command.add_argument("baseline", type=Path)
        command.add_argument("report", type=Path)
        command.add_argument("--percent", type=float, default=2.0)
        command.add_argument("--floor", type=int, default=16 * 1024, help="bytes that never count as growth")
        command.add_argument("--summary", type=Path, help="also append the Markdown to this file")
    args = parser.parse_args(arguments)
    try:
        if args.command == "report":
            made = build(args.example, args.features, args.profile)
            write(args.out, made)
            print(json.dumps({"wasm": made["wasm"], "javascript": made["javascript"]}))
            return 0
        head = load(args.report)
        if args.command == "update":
            # A new baseline may have no predecessor, or one with other settings.
            try:
                print(compare(load(args.baseline), head, args.percent, args.floor)[1])
            except SizeError as error:
                print(f"No comparison: {error}")
            write(args.baseline, head)
            print(f"Wrote {args.baseline}")
            return 0
        grown, text = compare(load(args.baseline), head, args.percent, args.floor)
    except SizeError as error:
        print(f"error: {error}", file=sys.stderr)
        return 2
    print(text)
    if args.summary:
        with args.summary.open("a", encoding="utf-8") as summary:
            summary.write(text)
    return 1 if grown else 0


if __name__ == "__main__":
    sys.exit(main())
