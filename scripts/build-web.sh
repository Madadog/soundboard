#!/usr/bin/env bash
# Builds the web version into dist/: index.html, the wasm module and its JS glue.
# Needs the wasm32 target and a wasm-bindgen CLI matching Cargo.lock:
#   rustup target add wasm32-unknown-unknown
#   cargo install wasm-bindgen-cli --version <version of wasm-bindgen in Cargo.lock>
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --profile web --target wasm32-unknown-unknown
rm -rf dist
mkdir -p dist
wasm-bindgen --target web --no-typescript --out-dir dist \
  target/wasm32-unknown-unknown/web/two-op-fm-keys.wasm
cp web/index.html dist/index.html
echo "Built dist/ — serve it with any static server, e.g.: python3 -m http.server -d dist 8080"
