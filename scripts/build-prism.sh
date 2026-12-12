#!/bin/sh
# Install once with rustup target add riscv32im-unknown-none-elf.
set -eu
cd "$(dirname "$0")/.."
output=${1:-guests/prism.elf}
rustc --edition 2024 --crate-name prism --target riscv32im-unknown-none-elf \
    --remap-path-prefix "$PWD"=. \
    -C panic=abort -C opt-level=s -C codegen-units=1 \
    -C link-arg=-Tguests/prism.ld -C link-arg=--build-id=none \
    -C link-arg=-zmax-page-size=256 guests/prism.rs -o "$output"
chmod 644 "$output"
