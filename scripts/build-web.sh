#!/usr/bin/env bash
# Builds the web version into dist/: index.html, the app's wasm module and its JS glue, and the
# synth engine's own small wasm module with the AudioWorklet script that runs it.
# Needs the wasm32 target and a wasm-bindgen CLI matching Cargo.lock:
#   rustup target add wasm32-unknown-unknown
#   cargo install wasm-bindgen-cli --version <version of wasm-bindgen in Cargo.lock>
set -euo pipefail
cd "$(dirname "$0")/.."
T=wasm32-unknown-unknown
rm -rf dist
mkdir -p dist

# The engine for the AudioWorklet, named after its contents (as is its script) so browsers
# never pair a cached old one with a new app.
cargo build -p synth-worklet --profile web --target $T
hash() { sha256sum "$1" | cut -c1-10; }
wasm="synth-$(hash target/$T/web/synth_worklet.wasm).wasm"
js="worklet-$(hash web/worklet.js).js"
cp target/$T/web/synth_worklet.wasm "dist/$wasm"
cp web/worklet.js "dist/$js"

SYNTH_WORKLET_WASM="$wasm" SYNTH_WORKLET_JS="$js" \
  cargo build -p two-op-fm-keys --profile web --target $T
wasm-bindgen --target web --no-typescript --out-dir dist \
  target/$T/web/two-op-fm-keys.wasm
cp web/index.html dist/index.html
echo "Built dist/ — serve it with any static server, e.g.: python3 -m http.server -d dist 8080"
