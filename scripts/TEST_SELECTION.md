# Rust regression selection (shadow only)

The Linux regression job still executes the same required `cargo test-all`
suite and compares failures with the base revision. A non-gating step **after**
that run proposes a package selection, and compares it with the actual full
Nextest JUnit report. It does not run a second, filtered Incular test suite or
change which tests run. Do not turn it into a required filter on the evidence
of a clean shadow report.

To propose a selection locally, with a clean checkout and the comparison
revision available:

```sh
python scripts/select_rust_regressions.py --base "$(git rev-parse HEAD^)"
```

Without a full JUnit report the output is a package proposal only. If you
already have a full Linux-CI report from the same revision and test settings,
pass `--report /path/to/results.xml` to count selected tests, omitted failures,
and summed test durations. The script never launches Rust tests. It reads the
package list from the actual `test-all` Cargo alias, so new test owners are
included automatically. It keeps the entire `incular-tests` integration
binary because its test modules import other crates' files by path. Manifest
graph traversal includes optional, renamed, target-specific, development and
build dependencies; missing/unknown information, shared files, lockfiles,
manifests, build scripts, shaders, native files, fixtures and procedural macros
widen to the full reference. An unknown or incomplete JUnit report stays
inconclusive. The selector does not promise discovery of arbitrary custom
cross-package file references through the compiler, generated code, or
external tooling. That is why it remains shadow-only.

Actual historical checkout replays (each revision's own Cargo metadata and
test alias, no tests built or run):

| Revision | Candidate packages / full reference | Reason |
| --- | ---: | --- |
| `3aba0374` (#320 desktop input fix) | 4 / 10 | Reverse dependencies and shared integration |
| `c4c8f79b` (#342 runtime bindings) | 8 / 11 | Reverse dependencies and shared integration |
| `2a041dbf` (#175 text segmentation) | 7 / 7 | Shared input |
| `7eddba4c` (#244 web-size workflow) | 11 / 11 | Shared input |
| `ec892ce9` (#302 updater/manifest) | 13 / 13 | Shared input |

On the development Linux machine, analysis of those checkouts took
approximately 0.25–0.37 seconds each (child CPU 0.24–0.34 seconds). These are
package counts, not estimates of saved build time or test execution time.
The actual pinned Nextest 0.9.150 was also exercised on a **three-test
synthetic fixture**: the candidate filter ran two tests and omitted an
intentional failure in the third; the comparator correctly reported 1/1
omitted failures. A real missed regression in future shadow output is a
reason to broaden the selector, not to waive a failing test. The full
Incular suite was not run locally to obtain these numbers.

Focused tests for the selector:

```sh
python -m unittest scripts.tests.test_select_rust_regressions
```
