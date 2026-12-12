#!/bin/sh
# Verify the staged snapshot in isolation. Never mutate the source checkout.
set -eu
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/afterimage-release.XXXXXX")
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
tree=$(git write-tree)
echo "Checking tree $tree"
git archive "$tree" | tar -x -C "$tmp"
cd "$tmp"
npm ci
npx --no-install playwright install chromium --only-shell
if [ -n "${ALL_BROWSERS:-}" ]; then
  npx --no-install playwright install firefox webkit
fi
./scripts/verify.sh
