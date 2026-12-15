#!/usr/bin/env bash
# Opt-in issue tracker build for modern GNU/Linux. Never replace normal dist.
set -eu
export LC_ALL=C
cd "$(dirname "$0")/../.."
target=target/linux-relr
triple=x86_64-unknown-linux-gnu
binary=$target/$triple/dist/issue_tracker

if ! rustc -vV | grep -Fxq "host: $triple"; then
    echo 'Requires a native x86_64-unknown-linux-gnu toolchain.' >&2
    exit 1
fi

cargo rustc --locked -j1 --profile dist --target-dir "$target" --target "$triple" \
    -p incular-issue-tracker-example --no-default-features \
    --features desktop,controls --bin issue_tracker -- \
    -C link-arg=-Wl,-z,pack-relative-relocs

# Some linkers only warn on unsupported -z flags. Check the output, including
# the version requirement that lets an older loader reject the binary safely.
if ! readelf -dW "$binary" | grep -Fq '(RELR)' ||
   ! readelf -VW "$binary" | grep -Fq 'Name: GLIBC_ABI_DT_RELR '; then
    echo 'Missing DT_RELR or GLIBC_ABI_DT_RELR; do not distribute this build.' >&2
    exit 1
fi
echo "Packed executable (requires a compatible glibc loader): $binary"
