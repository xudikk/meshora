#!/bin/sh
# Build the npm package (WebAssembly) into npm/pkg. Needs: rustup target wasm32-unknown-unknown,
# wasm-bindgen-cli with the same version as the wasm-bindgen crate.
set -e
cd "$(dirname "$0")/.."
RUSTFLAGS="-C link-arg=-zstack-size=134217728" cargo build --profile wasm -p meshora-wasm --target wasm32-unknown-unknown
wasm-bindgen --target nodejs --out-dir npm/pkg target/wasm32-unknown-unknown/wasm/meshora_wasm.wasm
rm -f npm/pkg/.gitignore
cp llms.txt llms-full.txt npm/
