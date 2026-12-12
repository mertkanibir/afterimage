#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
# Keep local checkout and registry paths out of panic locations in the binary.
sep=$(printf '\037')
remap="--remap-path-prefix=$PWD=.$sep--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo$sep--remap-path-prefix=$HOME=/home"
export CARGO_ENCODED_RUSTFLAGS="${CARGO_ENCODED_RUSTFLAGS:+$CARGO_ENCODED_RUSTFLAGS$sep}$remap"
cargo build --locked --release --target wasm32-unknown-unknown -p wasm
mkdir -p web/public
cp target/wasm32-unknown-unknown/release/wasm.wasm web/public/engine.wasm
node scripts/notices.mjs
