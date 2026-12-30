#!/bin/sh
# Requires the repository toolchain with the wasm32-unknown-unknown target.
set -eu
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}/speech-wasm"
RUSTFLAGS="-C target-feature=+simd128" cargo build --manifest-path tools/speech-wasm/Cargo.toml --release --locked --target wasm32-unknown-unknown
cp "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/grove_speech_wasm.wasm" web/speech.wasm
chmod 644 web/speech.wasm
