#!/usr/bin/env bash
# Builds the web version into dist/: index.html, the wasm module and its JS glue.
# Needs the wasm32 target and a wasm-bindgen CLI matching Cargo.lock:
#   rustup target add wasm32-unknown-unknown
#   cargo install wasm-bindgen-cli --version <version of wasm-bindgen in Cargo.lock>
# wasm-opt (from binaryen) is used when it is installed.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --profile web --target wasm32-unknown-unknown
rm -rf dist
mkdir -p dist
wasm-bindgen --target web --no-typescript --out-dir dist \
  target/wasm32-unknown-unknown/web/two-op-fm-keys.wasm
if command -v wasm-opt >/dev/null; then
  wasm-opt -Oz --enable-bulk-memory --enable-nontrapping-float-to-int -o dist/two-op-fm-keys_bg.wasm dist/two-op-fm-keys_bg.wasm
fi
cp web/index.html dist/index.html
echo "Built dist/ — serve it with any static server, e.g.: python3 -m http.server -d dist 8080"
