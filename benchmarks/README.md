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
`--confirm-base <base checkout>` it then runs the targets of slower timings
again, base first, and counts a slowdown only when this second pass shows
it too. It flags an
allocation or miss count whenever it grew. It exits with status 1 on any regression.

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
build workflow. It splits the targets into four shards that take about
equally long and gives each shard its own `ubuntu-24.04` runner. Each shard
benchmarks its targets for the new commit, then the same targets for the
commit it is compared with:

- for a push, the previous head of the branch;
- for a pull request, the base branch;
- for a manual run, the `base` input (by default the parent commit).

Each shard's comparison table is in the run's summary page, and the
`Benchmarks (Linux)` check passes only when every shard does. The raw
results are uploaded as one `benchmarks-<sha>-<shard>` artifact per shard.

Shards are balanced by the seconds each target took in CI, kept in
[`ci-target-seconds.json`](ci-target-seconds.json). A target missing there
counts as the median, so a new target needs no entry, but when shards drift
apart refresh the file from the `seconds` of recent result files:
`run --shard K/N` runs one shard locally, and `run --targets-of <file>` runs
exactly the targets an earlier result file measured.

Measuring both commits on the same machine back to back matters. Hosted
runners are shared virtual machines on varying CPUs, so numbers from
different runs differ by 5–15% with no code change. Within one job the
noise is much smaller, but not gone: the runner drifts over a long job, and
a single pass has flagged identical code 35% slower. CI therefore confirms
every slowdown with a second pass, run in the opposite order, before
failing. A change under the threshold still can't be told apart from noise;
confirm small wins locally.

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
