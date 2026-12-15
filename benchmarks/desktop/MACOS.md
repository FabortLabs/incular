# Native issue tracker: Apple Silicon measurement

This is an **Incular-only, single-process** collector, not a result or a
general benchmark for WebKit/Electron. The portable tests do not exercise
the macOS ABI, display, signing or native application. No new CI jobs.

Use the same Mac, OS build, screen, backing scale, fonts, and power settings
for both applications. Keep the 1100 × 720 logical window visible, showing
the unchanged 1,000-record first page (100 rows, first issue selected).
Check screenshots and interactions **in a separate launch**, never during
sampling. Do not force cache purges, memory pressure or GC. Record the
revision, build profile, features, toolchain, hardware and display settings
alongside the report. Do not compare a Linux executable, RSS, software
Vulkan or requested allocator bytes against a macOS app or its footprint.

1. Package the native controls example as a release-mode, uncompressed
   `.app` with the readiness hook enabled. On revisions where automation
   is feature gated, use `desktop,controls,benchmark-probe` with default
   features off. Otherwise use `desktop,controls`. Do not profile the
   diagnostic allocator binary. The collector starts the application's own
   executable directly; only use a trusted local build. Pass the observed
   display scale (the example assumes 2×; the script does not detect it).
2. Measure shipping size independently with the actual distribution app,
   without the optional probe. Do not report the instrumented bundle's size
   as shipping size. For the same-build metric use the bundle byte count
   from the footprint report itself.

```sh
python3 benchmarks/desktop/run-macos.py --app /path/to/Measured.app --scale 2 > idle.json
python3 benchmarks/desktop/run-macos.py --app /path/to/Shipping.app --bundle-only > bundle.json
python3 benchmarks/desktop/test_macos_footprint.py
```

The collector waits for the tracker's three-frame readiness marker. It
uses the [pinned reference](reference/quickgui-macos.json) idle thresholds
and launch count: at least 30 s since readiness, 15 stable one-second
intervals and ten more stable samples, restarting the observation after
activity, with a 180 s deadline. The range and median are across three
launch medians. Footprint and bundle counts are bytes (divide by 1,000,000
for decimal MB). Files in the bundle include resources, signatures and
frameworks. Hard links count once. Symlinks add no file contents and are
never followed to system frameworks.

The native counter is [XNU rusage_info_v0](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/sys/resource.h)
via [proc_pid_rusage](https://github.com/apple-oss-distributions/xnu/blob/main/libsyscall/wrappers/libproc/libproc.h).
[CPU time](https://github.com/apple-oss-distributions/xnu/blob/main/osfmk/kern/bsd_kern.c)
uses [Mach ticks](https://github.com/apple-oss-distributions/xnu/blob/main/osfmk/kern/task.c)
as a percentage of one core. A sampled child process invalidates the run.
The script does **not** attribute coalition services. Use QuickGUI's own
collector for its helpers and WebKit processes on that same machine.
Never infer a same-machine result from the historical reference alone.
