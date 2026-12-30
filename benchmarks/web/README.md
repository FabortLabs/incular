# Browser bundle size

[`scripts/wasm_size.py`](../../scripts/wasm_size.py) measures the module that the
Issue Tracker sends to a browser (`dist` profile, features
`web,controls,material`) and compares it with the reviewed baseline in
[`issue_tracker.json`](issue_tracker.json):

```text
python scripts/wasm_size.py report --out .tmp/web-size/report.json
python scripts/wasm_size.py compare benchmarks/web/issue_tracker.json .tmp/web-size/report.json
```

A report holds the raw, gzip 9 and Brotli 11 bytes of the module and of its
script, the bytes of each section, and the code bytes of each crate. The bytes
of a crate are shallow: its own functions, without what they call. A generic
function counts for the crate that defines it, not for the one that uses it.
Names come from a second module made by `wasm-bindgen` from the same build,
and the report fails unless both hold the same code, so the numbers describe
the module without symbols that ships. Functions that no Rust crate defines
are listed as `(unattributed)`; data has no owner in the module and is only
counted as a section.

`compare` fails when one of these sizes grew by more than 2% and more than
16 KiB, even when others shrank by as much. Small growth adds up against the
same baseline until it crosses that limit. To accept a change, replace the
baseline in the pull request that causes it and say there what the bytes buy:

```text
python scripts/wasm_size.py update benchmarks/web/issue_tracker.json .tmp/web-size/report.json
```

Reports made with another compiler, `wasm-bindgen`, compressor, profile or
feature set are refused rather than compared.
[`web-size.yml`](../../.github/workflows/web-size.yml) runs the check weekly, by
hand on any branch, and on pull requests that change the baseline, with the
Rust version the baseline names; its `web-size` artifact is a report that
`update` accepts.

These are download sizes. They are not the memory a page uses while it runs,
and not comparable with the installed native bundles in
[`desktop/BUNDLE-SIZE.md`](../desktop/BUNDLE-SIZE.md).
