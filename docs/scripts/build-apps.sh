#!/bin/sh
# Builds the examples that the landing page runs into public/apps. Needs the
# wasm32-unknown-unknown target and the wasm-bindgen of Cargo.lock.
set -eu

apps="issue_tracker counter"
cd "$(dirname "$0")/../.."

packages=""
for app in $apps; do
    packages="$packages -p incular-$(echo "$app" | tr _ -)-example --bin $app"
done
# shellcheck disable=SC2086 # one argument per word
cargo build $packages --locked --profile dist --target wasm32-unknown-unknown \
    --no-default-features --features web,controls,material

for app in $apps; do
    wasm-bindgen --target web --no-typescript \
        --remove-name-section --remove-producers-section \
        --out-name app --out-dir "docs/public/apps/$app" \
        "target/wasm32-unknown-unknown/dist/$app.wasm"
done
