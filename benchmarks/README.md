# Benchmarks

Incular has two levels of benchmarks:

- **Crate benchmarks** in `crates/<crate>/benches/`, which measure one
  mechanism (layout, reconciliation, text shaping, the GPU renderer). CI runs
  them on every push.
- **Application benchmarks** in [`desktop/`](desktop/README.md), which run a
  real application window against Electron on Windows. They need a GPU and a
  desktop session, so they run by hand.

## Crate benchmarks

Each file in `benches/` is one Cargo bench target, declared in the crate's
`Cargo.toml` with `harness = false` and starting with a `//!` comment that
says what it measures. There are two kinds:

| Kind | How it's written | What it reports |
|---|---|---|
| Timing | Criterion: `criterion_group!` / `criterion_main!` | Median time per iteration with a confidence interval |
| Count | Its own `main`, often with a counting `#[global_allocator]` | Exact counts (allocations, cache misses) printed as `metric=value` pairs, one or more per line |

Count metric names must be unique within their target. Names containing
`allocations` or `misses` are treated as counts that must not grow.

[`scripts/bench.py`](../scripts/bench.py) finds every bench target through
`cargo metadata` and tells the kinds apart by `criterion_main!`:

```text
python scripts/bench.py list
python scripts/bench.py run --label before --out .tmp/bench            # every target
python scripts/bench.py run --label after --out .tmp/bench --filter incular-widgets/
python scripts/bench.py compare .tmp/bench/before.json .tmp/bench/after.json
```

`run` gives each target its own Criterion directory, so results are keyed
`<crate>/<target>/<benchmark id>` and equal ids in different crates never
collide. It uses 1 s of warm-up and 3 s of measurement per benchmark. To run
one target with Criterion's full defaults, use
`cargo bench -p <crate> --bench <target>`.

Each result file also records the environment it was measured in:
- **machine:** CPU model, logical and usable CPUs, RAM, and display adapters (including Vulkan drivers on Linux);
- **OS and toolchain:** OS and version, `rustc` and LLVM versions;
- **run:** the commit and whether the checkout was dirty, the load average, the start time and duration, and the GitHub runner image when in CI.

`compare` shows both environments and warns when the CPU, RAM, OS or compiler differ, since such timings aren't comparable.

`compare` flags a timing when its median moved by more than the threshold
(10% by default) and the two confidence intervals don't overlap. With
`--confirm-base <base checkout>` it rechecks slower timings in both orders,
as described below. Allocation and miss counts are gated directly: any
growth fails. The comparison exits with status 1 on any regression or
failed confirmation.

On a laptop two runs of identical code differ by about ±10%, so one run of
each side proves nothing smaller. To measure a local change, check the base
out in a second worktree and let `ab` alternate them:

```text
git worktree add ../incular-base HEAD
python scripts/bench.py ab --base-root ../incular-base --filter incular-text/text_layout --rounds 4
```

Each round runs both checkouts, swapping which goes first, and `ab` reports
every timing's change paired round by round: the median, the range, and in
how many rounds head was slower. A change is real when the whole range sits
on one side of zero. The table is also written to `<out>/ab.md`.

## CI

[`.github/workflows/benchmarks.yml`](../.github/workflows/benchmarks.yml)
runs on every push to `master` and every pull request, separately from the
build workflow. It builds each revision in two groups on `ubuntu-24.04`.
The `widgets` group covers widgets and runtime. The `other` group covers
everything else, including any new packages. Within each build Cargo can
compile targets of the same package and required features together.
Each group sends its executables to four measurement jobs. A filtered
manual run uses just one build per side and one measurement job.

Each measurement job restores both revisions, runs its part of the new
commit, then measures the same cases on the same runner for the base
commit. The workflow chooses the base as follows.

- for a push, the previous head of the branch;
- for a pull request, the base branch;
- for a manual run, the `base` input (by default the parent commit).

Each shard's comparison table is in the run's summary page, and the
`Benchmarks (Linux)` check passes only when every shard does. The raw
results are uploaded as one `benchmarks-<sha>-<suite>-<shard>` artifact
per shard.

Shards are balanced by measurement time, kept in
[`ci-target-seconds.json`](ci-target-seconds.json). Missing targets use the
median. Refresh the file from the `seconds` of recent prebuilt runs,
summing the times of any split target across shards. When the large
`incular-rendering/flatten` target would exceed the average shard time,
it is divided by the first letter of the Criterion ID. Its cases each
build a fresh tree. The two filters cover every name, including previously
unseen names. `run --suite other --shard K/4` runs one shard of the other
group locally. `run --targets-of <file>` reuses the target list and case
filters of an earlier run.

Measuring both commits on the same machine back to back matters. Hosted
runners are shared virtual machines on varying CPUs, so numbers from
different runs differ by 5–15% with no code change. Within one job the
noise is much smaller, but not gone: the runner drifts over a long job, and
even two passes minutes apart have flagged the same workload as slower.
For each target with a flagged timing, CI reuses both measured executables
in **base → head → head → base** order. Local comparisons without
`--programs` build and copy both executables first because Cargo can
overwrite the same artifact path. For targets in `INDEPENDENT_CASES`,
only the exact flagged Criterion IDs are
remeasured. Other targets run in full so earlier benchmarks still warm any
shared state. Each pass uses a fresh Criterion directory and the usual
warm-up and measurement times.

The confirmation compares the geometric mean of each side's two medians.
This puts both measurements at the same midpoint under steady multiplicative
drift. The lower and upper bounds are combined the same way (not a new
bootstrap interval). A slowdown must still exceed the configured threshold
with separated bounds. If the aggregate is slow but one adjacent pair
does not confirm it, one opposite-order block (head → base → base → head)
settles the disagreement using **all eight** measurements. A failed run or
missing measurement fails the check. The shard artifact includes
`confirm/*.json` with executable SHA-256 hashes and every measurement.
Matching executables are diagnostic only: external inputs can change.
Run the comparison tests locally with
`python -m unittest discover -s scripts -p test_bench.py`.

Hosted runners have no GPU. The `incular-wgpu` benchmarks render with Mesa
lavapipe there, so in CI they track the renderer's CPU work (recording,
batching, packing and uploads), not GPU time.

## Adding a benchmark

1. Add `benches/<name>.rs` with a `//!` comment saying what it measures.
2. Add a `[[bench]]` entry with `name = "<name>"` and `harness = false` to the
   crate's `Cargo.toml`. Add `criterion` to its dev-dependencies if it is a
   timing benchmark.
3. Keep setup outside the timed closure, and give each benchmark a stable id:
   renaming an id loses its comparison for one run.
4. Run `python scripts/bench.py run --label try --filter <crate>/<name>`.
