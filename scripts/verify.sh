#!/bin/sh
# Run after npm ci and npx playwright install chromium --only-shell.
set -eu
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --workspace --locked
cargo build --locked --release -p afterimage
cargo run -q --locked --release -p engine --example pixel_audit
./scripts/build-prism.sh target/prism.elf
cmp target/prism.elf guests/prism.elf
cargo run -q --locked -p engine --example board > target/board.ts
cmp target/board.ts web/src/board.ts
node scripts/art.mjs --check
npm run style
npm run build
node scripts/parity.mjs
npm test
node scripts/check-release.mjs
