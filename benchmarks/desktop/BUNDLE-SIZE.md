# Distribution bundle size

## Optional Linux x86-64 download archive

To distribute a **finished** GNU/Linux Issue Tracker binary, run these
commands from the repository root. Use an output directory on a filesystem
with hard links, Bash, GNU coreutils, GNU tar, GNU readelf, cmp and XZ Utils.

```bash
cargo incular build --app examples/issue_tracker --dist --locked
mkdir -p target/downloads
benchmarks/desktop/package-linux-download.sh target/dist/issue_tracker target/downloads
# Small packaging regressions only; no GUI required.
python3 benchmarks/desktop/test_linux_download.py
```

The helper prints the SHA-256 of `issue_tracker-linux-x86_64.tar.xz`.
For the optional packed build below, pass its path instead; the output
has a distinct `-relr.tar.xz` suffix and retains the newer glibc requirement.
It checks the ELF and loader, **not** the Cargo features: do not supply a
benchmark-probe build. It normalizes the tar metadata, uses the x86 branch
filter before LZMA2, verifies the decompressed payload, then publishes
without replacing existing files. Use a fresh directory for each release.
Extract with `tar -xJf ARCHIVE` in an empty directory. The sole member is
`issue_tracker` (mode 0755); system libraries are not bundled.

Matched **download bytes**, not a smaller installed app. Both inputs are
the actual `fc60033` binaries described below. Each column compresses
the same normalized tar stream, with GNU tar 1.35, gzip 1.13 and XZ Utils
5.8.1. Repeated packages were identical and both extracted executables
matched their inputs byte-for-byte. No runtime unpacker is linked.

| GNU/Linux build | gzip -n -9 | XZ -4 | XZ -4 with x86 filter |
| --- | ---: | ---: | ---: |
| Ordinary | 11,254,811 | 8,697,428 | 8,339,944 |
| Packed RELR | 11,200,713 | 8,664,576 | 8,302,640 |

For the ordinary build the download is 25.9% smaller than gzip, but
decompression is slower. Median wall time for five alternating warm
decodes to `/dev/null` on the Linux test host was 224 ms for gzip and
453 ms for single-thread XZ. Decoder peak RSS (Linux `wait4`) was 896 vs
5,120 KiB. These figures exclude tar extraction and application startup.
Recheck on the deployment machine; for a matched gzip comparison, pipe
`xz -T1 -dc ARCHIVE` through `gzip -n -9 | wc -c`.

## Optional Linux x86-64 package for modern glibc

For deployments that guarantee a compatible loader, run
`benchmarks/desktop/package-linux-relr.sh` from this checkout. It builds
`target/linux-relr/x86_64-unknown-linux-gnu/dist/issue_tracker` in its own
Cargo target directory, so the first build recompiles dependencies but
doesn't replace the portable build. This is the shipping configuration
(`desktop,controls`, no default features), not a benchmark-probe binary.

The script passes [`-z pack-relative-relocs`](https://sourceware.org/binutils/docs/ld/Options.html)
only at the executable link. It requires GNU readelf and checks for both
the packed address table and the loader version requirement. Use
[glibc 2.36 or newer](https://sourceware.org/pipermail/libc-alpha/2022-August/141193.html)
with `GLIBC_ABI_DT_RELR` support **in addition to** the application's
other library requirements. Test on the oldest deployment image. For
older or unknown environments, use the ordinary `dist` build. No workspace
flags, runtime features, GPU backends or defaults change.

Paired measurement on the #103 candidate (`fc60033`, not a later master
build), x86-64 Linux, Rust 1.100.1, LLD 23.1.5, glibc 2.41. Both builds
used the same locked native `dist` cache and sources; only the final
`cargo rustc` invocation added `-- -C link-arg=-Wl,-z,pack-relative-relocs`.
The packaging script isolates its output instead of sharing that cache.

| Issue tracker | Ordinary | Packed |
| --- | ---: | ---: |
| Executable bytes | 22,780,520 | 22,247,600 |
| `gzip -n -9` bytes | 11,254,802 | 11,200,750 |
| `.rela.dyn` + `.relr.dyn` bytes | 545,424 | 12,424 |

All 22,507 relative relocations decoded to the same source and target
section offsets, including the addends stored in-place in the packed build.
Both binaries reached the same no-display error at window initialization
with `LD_BIND_NOW=1`. This checks loading and startup through issue data
initialization, not window rendering, speed or memory consumption.

## Linux size options

Linux x86-64 GNU, rustc 1.100.1, Issue Tracker built with
`cargo build --locked -p incular-issue-tracker-example --bin issue_tracker
--no-default-features --features <features> --profile <profile>`. Stripped
executable bytes on disk, and `gzip -9 -n` of the same file:

| Profile | Features | Executable | gzip |
| --- | --- | ---: | ---: |
| `dist` | `desktop,controls` | 22,729,672 | 11,219,497 |
| `dist` | `incular/desktop-minimal,controls` | 21,515,728 | 10,672,583 |
| `dist-abort` | `desktop,controls` | 20,378,952 | 10,114,268 |
| `dist-abort` | `incular/desktop-minimal,controls` | 19,383,504 | 9,662,081 |

`desktop-minimal` leaves out the D-Bus tray (`linux-tray`), notifications
(`linux-notifications`) and Winit's Adwaita-style Wayland frames
(`linux-adwaita-decorations`), saving 1.21 MB (5.3%). It now also leaves out
the JPEG, WebP and GIF decoders (see below). Tray and notification
capabilities then report unsupported, and GNOME on Wayland gets Winit's plain
frame without a title. On Windows and macOS `desktop-minimal` builds the same
binary as `desktop`.

`dist-abort` is `dist` with `panic = "abort"`. It drops unwind tables and
landing pads, saving 2.35 MB (10.3%), but a panic in an event handler then ends
the process instead of being reported and skipped at the runtime's callback
boundary. Both together save 3.35 MB (14.7%). Neither is the default, and
`cargo incular build --dist` still uses `dist`; build with
`cargo build --profile dist-abort` to opt in.

### Compressed word-break dictionaries

On Linux, macOS, Android and iOS, text segmentation links ICU's word
dictionaries for Chinese and Japanese, Burmese, Khmer, Lao and Thai, about
3.8 MB. `incular-segmenter` links them DEFLATE-compressed (about 2.3 MB) and
unpacks each one the first time a paragraph in its script is laid out or
segmented. Measured as above:

| Profile | Features | ICU's dictionaries | Compressed | gzip before | gzip after |
| --- | --- | ---: | ---: | ---: | ---: |
| `dist` | `desktop,controls` | 22,726,984 | 21,266,104 | 11,218,751 | 11,100,445 |
| `dist-abort` | `incular/desktop-minimal,controls` | 19,382,480 | 17,926,464 | 9,661,679 | 9,547,655 |

That saves 1.46 MB (6.4% and 7.5%). The first Chinese or Japanese paragraph
unpacks its 2 MB dictionary in about 9 ms, and the others take 1 to 3 ms;
text in other scripts unpacks none. A build without Incular's patched
`parley_engine` keeps ICU's compiled dictionaries, and its size is unchanged.

### Optional image decoders

PNG decoding is always built in. JPEG, WebP and GIF are the facade's `jpeg`,
`webp` and `gif` features (together `image-formats`), which `desktop`, `web`
and `mobile` turn on and `desktop-minimal` does not. Measured as above, after
the dictionary change:

| Profile | Features | With decoders | Without | gzip before | gzip after |
| --- | --- | ---: | ---: | ---: | ---: |
| `dist` | `incular/desktop-minimal,controls` | 20,053,952 | 19,571,520 | 10,554,482 | 10,325,181 |
| `dist-abort` | `incular/desktop-minimal,controls` | 17,926,464 | 17,476,928 | 9,547,655 | 9,336,848 |

That saves 0.45 to 0.48 MB (2.4% and 2.5%): `image-webp`, `zune-jpeg`,
`jpeg-decoder` and `gif` with their glue. `desktop,controls` is unchanged at
21,266,104 bytes. An app that shows only PNG (and vector) images can use
`desktop-minimal`, or `desktop-host` with a backend, and add back only the
formats it loads; an image in a left-out format fails to load with an
unsupported-format error.

### Optional Chinese and Japanese word dictionary

The Chinese and Japanese word dictionary is the facade's
`chinese-japanese-dictionary` feature, which `desktop` and `mobile` turn on
and `desktop-minimal` does not. Measured as above, after the image decoder
change:

| Profile | Features | With dictionary | Without | gzip before | gzip after |
| --- | --- | ---: | ---: | ---: | ---: |
| `dist-abort` | `incular/desktop-minimal,controls` | 17,476,928 | 16,021,664 | 9,336,778 | 7,882,137 |

That saves 1.46 MB (8.3%). Without the dictionary a word ends after every
Han character, UAX #29's default, and kana runs stay one word, so
double-click selection and word-wise caret moves step one character at a
time through Chinese. Line breaking never used the dictionary and is
unchanged, and so are the Burmese, Khmer, Lao and Thai dictionaries.
`desktop` keeps the dictionary: its `dist` `desktop,controls` build goes
from 21,266,104 to 21,265,592 bytes.

## Windows counter and issue tracker

Windows x86-64 MSVC, Rust 1.99.1, executable bytes on disk. Each comparison
uses the same Cargo profile and compiler settings for both applications. GPUI
is version 0.2.2. The Incular counter is the regular workspace example,
including its simulation support. Checks ran against each project's lockfile.

| Counter build | Incular bytes | GPUI bytes |
| --- | ---: | ---: |
| Standard release, previous Incular default | 20,790,272 | 11,185,664 |
| Standard release, current default | 14,740,992 | 11,185,664 |
| Distribution, current default | 9,739,776 | 4,852,224 |

The new default saves 6,049,280 bytes (29.1%) in the standard release.
With all native backends and bundled dictionaries enabled, the current
counter is 20,381,184 bytes. The issue tracker is 15,314,432 bytes with the
default features and 20,955,648 bytes with those full features. Initial and
post-increment window captures matched byte-for-byte across the two current
counter configurations on the test machine.

Reproduce the standard release from the workspace root:

```powershell
cargo build --locked --release -p incular-counter-example -p incular-issue-tracker-example
cargo build --locked --release --manifest-path .tmp/gpui-counter/Cargo.toml
```

The GPUI fixture lives in the local scratch directory. For the distribution
comparison, apply the workspace `[profile.dist]` settings to its standalone
manifest too. Both use optimization level `s`, fat LTO, one codegen unit and
symbol stripping. Sizes exclude PDBs, system DLLs and build intermediates.

## Earlier distribution measurements

The opt-in `dist` Cargo profile uses size optimization (`s`), fat LTO, one codegen unit and symbol stripping. The regular release profile remains available for throughput comparisons. Panic unwinding is preserved because the runtime catches callback panics. GPU backends and application features are unchanged.

```powershell
cargo build --profile dist -p incular-issue-tracker-example --bin issue_tracker --no-default-features --features desktop,controls
powershell -NoProfile -File benchmarks/desktop/package-windows.ps1 -Profile dist
# Build QA separately so it cannot replace the shipping artifact.
cargo build --profile dist --target-dir target/desktop-benchmark/qa -p incular-issue-tracker-example --bin issue_tracker --no-default-features --features desktop,controls,benchmark-probe
python benchmarks/desktop/capture.py --executable target/desktop-benchmark/qa/dist/issue_tracker.exe --states --output benchmarks/desktop/results/bundle-dist/visuals
```

Measured installed bytes include the executable and VC runtime DLL; PDB files are excluded from both builds. The system Arial fonts and Windows-provided components are excluded from both.

| Build | Installed bundle |
| --- | ---: |
| Previous release | 16.79 MB |
| Size-optimized distribution, before profiler separation | 12.24 MB |
| Distribution, profiler code excluded | 12.17 MB |
| Distribution, build-time shader parsing | 11.79 MB |
| Distribution, shared fonts and compressed dataset | 10.99 MB |
| Distribution, fat LTO | **10.31 MB** |

The current bundle is 10,992,056 bytes, approximately 34.5% smaller than the original release. Making GPU profiling truly optional saved 72,192 bytes. Moving built-in and WGPU-internal shader parsing to build time then saved another 375,296 bytes (3.1%) with the same distribution compiler settings and capabilities. See [shader implementation and validation](SHADER-PRECOMPILATION.md).

The latest change shares font source bytes and losslessly compresses the example's embedded dataset, reducing the installed bundle by another 797,696 bytes (6.8%). The exact 817,825-byte reference JSON is stored as 15,132 bytes of DEFLATE data; it is decoded once with a 1 MiB output limit, and the temporary buffer is dropped after parsing. No records or features were removed. This asset saving belongs to the benchmark application, not every Incular application. The normal library gains font source sharing. See [paired memory and disk measurements](MEMORY-DISK.md).

All five captured UI states are pixel-identical to the previous release; the initial capture clears hover deterministically. Exact bytes and hashes are in the [manifest](results/bundle-dist/bundle-manifest.json). The supplied chart lists QuickGUI Rust at 13.7 MB and GPUI at 6.3 MB on macOS; these are directional targets, not same-platform wins.

Validation of the shader changes included DX12/Vulkan/OpenGL and native-window regressions. The latest font and asset changes use focused font-cache/rasterization tests, an exact dataset round-trip test, a distribution build, five-state screenshot comparison and interaction smoke, formatting, workspace compilation and targeted Clippy. No full test suite was rerun. Current distribution memory measurements are recorded separately in [the paired report](MEMORY-DISK.md).

Fat LTO then saved about 0.66 MB over ThinLTO and made frame and layout benchmarks 6-11% faster, with the same `s` optimization level. `opt-level = "z"` would reach 9.19 MB but costs 18-39% CPU in those benchmarks, so it is not used.

GPU backends are Cargo features of the `incular` facade. These historical builds used the earlier all-backend desktop default. Current desktop builds select DX12 on Windows, Metal on macOS and Vulkan on Linux. Applications can add backends explicitly. Issue tracker executables with the `dist` profile (VC runtime DLL excluded):

| Backends | Executable |
| --- | ---: |
| DX12, Vulkan, OpenGL (default `desktop`) | 10.16 MB |
| DX12, Vulkan | 9.73 MB |
| DX12, OpenGL | 9.28 MB |
| Vulkan | 9.09 MB |
| DX12 | 8.83 MB |

The benchmark keeps the default backends.

Further size investigations should attribute linked code before changing capabilities: WGPU backend selection, text shaping/font fallback and image decoders. Optional GPU profiling has now been separated. Neither measured change establishes that Incular can reach the chart's GPUI size while retaining all native backends. No feature set was reduced for these measurements. Removing Vulkan fallback or supported codecs merely to lower this number would change the supported feature set.

[Cargo profile settings](https://doc.rust-lang.org/cargo/reference/profiles.html) document these build controls; size optimization is measured here rather than assumed to be smaller.
