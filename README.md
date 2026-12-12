# Afterimage

**Click a pixel. Trace its history. Change its future.**

[![Eclipse running in Afterimage. Inspect a magenta reflection, follow a palette load, change x9 and drag the split across both executions.](media/preview.gif)](media/demo.mp4)

[16-second recording](media/demo.mp4) · [Full-resolution workbench](media/afterimage.png) · [How a pixel remembers its past](docs/pixel.md) · [Architecture](docs/architecture.md)

Afterimage is a reversible RV32IM computer written in Rust. The browser runs the same interpreter as the command line, inside a Web Worker. Each guest draws its own output. Select a pixel or a recorded sample and the debugger stops **one event before the write**. Follow the executed instructions, edit an earlier register or byte, then compare the resulting timelines.

In Eclipse, one register edit changes **247 of 16,000 pixels**. Both runs execute the same guest image. The original remains available for inspection.

## Try it locally

Install [rustup](https://rustup.rs/) and [Node.js](https://nodejs.org/) 22.12 or newer. Run from the repository root. The [toolchain file](rust-toolchain.toml) pins Rust and both cross-compilation targets.

```sh
npm ci
npm run dev
```

Open the local URL printed by Vite. No service, account, hosted font or guest network access is needed. The first build downloads compiler components and locked dependencies.

| Investigation | First move | What to look for |
| --- | --- | --- |
| [Eclipse](guests/eclipse.s) | Click **Why is this pixel magenta?** Open the palette load and choose **Fork & fix**. | Register x9 added four extra entries. Drag the [divider](media/fork.png) or select **Difference** to see every changed pixel. |
| [Orbit](guests/orbit.s) | Select the highlighted position, then **Jump to branch**. Try the proposed threshold. | At simulation tick 17 the original fires a radial impulse. Open **Changed output** to see the [paths](media/orbit.png) split from (102, 20) to (104, 20). |
| [Signal](guests/signal.s) | Trace the highlighted sample, change the loop length from 7 to 8, then listen to either run. | The [waveforms](media/signal.png) first differ at sample 1,792. Audio starts only when requested. |

Use **Reference** to keep looking around the finished frame after a jump. **Live** shows the earlier machine state. Expand an instruction for source, register operands, memory effects and additional edges. An edge identifies a contributing value or preceding branch. The proposed edit is a hypothesis you can test.

The arrow keys step through events. Shift plus an arrow continues to a breakpoint, watchpoint or marker. Space runs or pauses. Drag the timeline or select its event number to seek directly. Press **?** for the remaining shortcuts. The source editor and input fields keep their own keyboard behavior.

## Run the experiment without a browser

```sh
cargo build --locked --release -p afterimage
target/release/afterimage pixel eclipse 97 78
target/release/afterimage compare eclipse --save target/tide.json
target/release/afterimage replay target/tide.json --json
target/release/afterimage compare orbit
target/release/afterimage sample signal 1792
target/release/afterimage bench eclipse
```

The pixel query reports a store at PC `0x50`, event **79,218**. The corrected execution shares the first **76,048** events with the original. Its edit is event 76,049, its first differing result is event 76,051 and its first different framebuffer store is event 76,055. [Read the exact trace](docs/pixel.md) or follow the [CLI guide](docs/cli.md) for raw frame, mask, PCM and memory exports.

## Bring your own program

- Edit **Source**, then choose **Assemble & run**. **Files** keeps recent runs in the current page. Export a replay before leaving to preserve one permanently.
- Drag [prism.elf](guests/prism.elf), a [freestanding Rust guest](guests/prism.rs), onto the workbench. Inspect any pixel. Rebuild it with `./scripts/build-prism.sh`.
- Try the [relocated palette fixture](crates/engine/tests/fixtures/relocated.s). Inspect the lime rectangle at (31, 24) and the untouched background at (97, 78). There are no lesson hints in this program.
- Drop a replay from [Eclipse](cases/eclipse.json), [Orbit](cases/orbit.json) or [Signal](cases/signal.json). Each is a small recipe containing edits, cursors and verification hashes. The engine reconstructs the actual events.
- **Share** copies a URL fragment for a bundled guest on the current host. A local URL requires the same app at that address. For imported assembly and ELF files, use **Files → Export replay**. Files can contain the complete source or binary.

The [board and assembler reference](docs/isa.md) covers memory addresses, pseudoinstructions, directives, diagnostics and the static ELF ABI.

## Inside the machine

![CPU, history, provenance, forks and the two Afterimage front ends](docs/architecture.svg)

1. [CPU](crates/engine/src/cpu.rs) decodes a word and validates the effect before committing. [Assembler](crates/engine/src/asm.rs) and [ELF loader](crates/engine/src/elf.rs) produce the same image type.
2. [History](crates/engine/src/history.rs) records operands, previous register and byte producers, register effects, accesses and status. Checkpoints share clean memory pages. Forks share immutable prefixes.
3. [Queries](crates/engine/src/session/view.rs) recover overlapping writers and walk actual dependencies. [Divergence](crates/engine/src/history/divergence.rs) distinguishes a different computed result, a change in control flow and a change in output.
4. [Session](crates/engine/src/session.rs) supplies the [CLI](crates/cli/src/main.rs) and [Wasm boundary](crates/wasm/src/lib.rs). The [worker](web/src/worker.ts) transfers RGBA planes to the [React viewer](web/src/Frame.tsx).

### Measurements

On an Apple M1 Pro, Eclipse retired 99,068 instructions through its first presentation marker. In the native release harness, median throughput was **77.91 million instructions/s** without recording and **38.93 million/s** with history. A recorded event occupies 100 bytes on this target. The estimated live machine plus recorder used 15.16 MiB. Random seeks across that frame took 12.459 µs at the median and 22.666 µs at p95.

[Native protocol and raw results](docs/benchmarks/README.md) · [Production browser measurements](docs/benchmarks/browser.md) · [History and capacity](docs/history.md)

### Support and boundaries

| Area | Implemented and tested | Boundary |
| --- | --- | --- |
| CPU | Little-endian RV32IM, one hart, 48 mnemonic cases, aligned loads and stores, traps, halt | No compressed, floating-point, atomic, vector, privileged or OS execution. ECALL and EBREAK halt. |
| Images | Two-pass assembly, symbols and source lines, static ELF32 load segments, zero fill, symbol tables | No dynamic linking, Linux ABI or DWARF source decoding. Custom assembly up to 256 KiB, ELF up to 2 MiB. |
| History | Delta undo/redo, checkpoint seeks, register, RAM and input edits, nested branches | 500,000 events per branch, 1.5 million unique events and 64 branches. Recording stops at capacity. Existing events stay available. |
| Analysis | Byte producers, operands, selectable edges, paired markers, pixel mask and sample comparison | A preceding conditional is temporal context. Only corresponding presentation markers establish paired frames. No claim of automatic root-cause proof. |
| Replay | Versioned local files, portable guest identity, parked and tip checksums | 6 MiB file limit. Checksums detect drift, provide no authentication and require compatible guest bytes. |
| Browser | Chromium, WebKit and Firefox under Playwright, keyboard and emulated touch | Real mobile hardware and assistive technology require separate validation. |

## Verify or contribute

```sh
npm ci
npx playwright install chromium --only-shell
npm run verify
```

For all three browser engines, install them with `npx playwright install chromium firefox webkit`, then run `ALL_BROWSERS=1 npm run verify`. The [CI workflow](.github/workflows/ci.yml) runs the same checks. [Release instructions](docs/releasing.md) cover a clean archive, static subpath hosting, optional reference checks and regenerating the media.

The [executable ISA matrix](docs/isa-cases.tsv), [QEMU and LLVM comparison](docs/reference.json), [100,000-instruction history tests](crates/engine/tests/history.rs), [counterfactual pixel proof](crates/engine/tests/investigations.rs), [independent guest models](crates/engine/tests/guest_math.rs), [native and Wasm parity](scripts/parity.mjs) and [production browser suite](tests/workbench.spec.ts) are good starting points for review.

See [asset and dependency provenance](docs/provenance.md). No project license has been selected. Third-party components retain their own terms.
