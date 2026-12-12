# Local verification and static hosting

## Build

Use a POSIX shell with Git, [rustup](https://rustup.rs/), Node 22.12 or newer and npm. With a fresh rustup installation, open a new shell or run `. "$HOME/.cargo/env"`. The pinned toolchain supplies Rust 1.100.1, rustfmt, Clippy, WebAssembly and bare-metal RV32IM. No wasm-bindgen installation is required. Rust exports a small buffer interface directly.

```sh
npm ci
npm run build
npm run preview -- --host 127.0.0.1
```

Open the URL Vite prints. For a repository-subpath check, use `npm run preview -- --host 127.0.0.1 --base /afterimage/`. Serve the **contents of web/dist** over HTTP. Relative JS, font, worker, image and Wasm URLs allow an arbitrary directory prefix. The app uses no server routes. The session link lives in the fragment. Serve .wasm as `application/wasm` and keep index.html and engine.wasm on compatible cache lifetimes. Update them atomically with the hashed asset directory. No live hosting is configured.

## Check the complete tree

```sh
npx playwright install chromium --only-shell
npm run verify
```

The [verification script](../scripts/verify.sh) checks Rust formatting, Clippy, Rust tests, the native binary, reproducible ELF and board constants, scenery generation, frontend formatting, TypeScript, Wasm, the production package, native and Wasm parity, browser interactions and release contents. Test servers bind only to loopback. Use `AFTERIMAGE_PORT` if the default test port 4376 is occupied.

For all three Playwright engines, use the following commands. On a fresh Linux host the `--with-deps` option can install required system libraries.

```sh
npx playwright install chromium webkit firefox
ALL_BROWSERS=1 npm run verify
```

For an isolated check, first stage only the files intended for release. The command below archives the **Git index**, installs dependencies under a temporary directory, repeats verification there and removes that copy. Unstaged and ignored files cannot supply missing inputs. Existing toolchains and package caches may be reused.

```sh
ALL_BROWSERS=1 ./scripts/clean-check.sh
```

The [GitHub Actions workflow](../.github/workflows/ci.yml) runs the same verification on Ubuntu for pushes and pull requests. It has read-only repository permissions and contains no publishing job.

## Evidence and regeneration

| Task | Command |
| --- | --- |
| Rebuild the freestanding ELF | `./scripts/build-prism.sh target/prism.elf` |
| Rebuild the indexed guest assets and palette words | `node scripts/art.mjs` |
| Refresh the TypeScript board constants | `cargo run -q -p engine --example board > web/src/board.ts` |
| Compare native and Wasm execution after building both | `node scripts/parity.mjs` |
| Inspect every pixel in the original and repaired Eclipse and Orbit frames | `cargo run --locked --release -p engine --example pixel_audit` |
| Independently compare LLVM encoding and QEMU state | `python3 scripts/check-reference.py --out target/reference.json` |
| Gather native samples and chart the tradeoff | [Benchmark protocol](benchmarks/README.md) |
| Time the packaged worker | `npm run bench:browser` |
| Capture walkthrough, looping GIF and stills | `npm run capture` |

The [parity check](../scripts/parity.mjs) runs the packaged Wasm directly in Node. It compares native and Wasm state, exported replay bytes, raw framebuffer and comparison planes, and RAM windows at 97 snapshots. It independently computes each full machine hash from a native dump. The cases include random seeks, nested edits, reverse execution and replay imports in both directions.

The reference check needs Python 3 and `qemu-system-riscv32`. Differential scope and exclusions are in [the board reference](isa.md). The media script needs Chromium and FFmpeg with libx264 and GIF encoding. It captures a running app under a local subpath on port 4490. Browser measurements use port 4488. Both scripts expect an existing production build and close their temporary servers.

Inspect every changed golden output after a guest revision. The [case recipes](../cases) embed image checksums and deliberately reject mismatched images. Confirm the [third-party notices](provenance.md), [social preview](../media/social.png) and project licensing choice before any public release.
