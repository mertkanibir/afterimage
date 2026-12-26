<p align="center"><img src="web/public/mark.svg" width="48" height="48" alt="Afterimage offset frames" /></p>

<h1 align="center">Afterimage</h1>

<p align="center">Click a pixel. Trace its history. Change its future.</p>

<p align="center">
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-000000?style=plastic&logo=rust&logoColor=white" alt="Rust" /></a>
  <a href="https://webassembly.org/"><img src="https://img.shields.io/badge/WebAssembly-654FF0?style=plastic&logo=webassembly&logoColor=white" alt="WebAssembly" /></a>
  <a href="https://riscv.org/"><img src="https://img.shields.io/badge/RISC--V-283272?style=plastic&logo=riscv&logoColor=white" alt="RISC-V" /></a>
</p>

<p align="center">
  <a href="https://react.dev/"><img src="https://img.shields.io/badge/React-149ECA?style=plastic&logo=react&logoColor=white" alt="React" /></a>
  <a href="https://www.typescriptlang.org/"><img src="https://img.shields.io/badge/TypeScript-3178C6?style=plastic&logo=typescript&logoColor=white" alt="TypeScript" /></a>
  <a href="https://vite.dev/"><img src="https://img.shields.io/badge/Vite-646CFF?style=plastic&logo=vite&logoColor=white" alt="Vite" /></a>
</p>

Afterimage is a reversible RISC-V debugger. Select a pixel or audio sample, step back to the instruction that wrote it, change a register, and compare both executions side by side.

The browser and command line use the same Rust interpreter. In the browser, it runs as WebAssembly in a Web Worker. No backend, account, or API keys are required.

## 15-second demo

Follow a magenta pixel back to its palette lookup. Change one register and see which 247 pixels differ.

https://github.com/user-attachments/assets/d1ea6411-a00d-4950-bd05-4746edf7692f

<details>
<summary>Animated preview and original walkthrough</summary>

<p align="center">
  <a href="media/demo.mp4"><img src="media/preview.gif" alt="Tracing a magenta pixel through a palette lookup, changing x9, and comparing the two reflections in Eclipse" width="960" /></a>
</p>

</details>

<details>
<summary>View the full-resolution workbench, instruction trace, and mobile layout</summary>

<p align="center">
  <a href="media/afterimage.png"><img src="media/afterimage.png" alt="Eclipse paused after drawing the first frame" width="960" /></a>
</p>

<p align="center">
  <a href="media/trace.png"><img src="media/trace.png" alt="The six instructions behind the selected pixel and the proposed register edit" width="960" /></a>
</p>

<p align="center">
  <a href="media/touch.png"><img src="media/touch.png" alt="Afterimage pixel inspector and playback controls on a phone" width="390" /></a>
</p>

</details>

## Why I built it

The hardware courses I took at Binghamton University made me want to dig deeper into how a CPU works. So what better way to do that than to build a RISC-V emulator in Rust and make it run backward? lol

The same store instruction runs **16,000 times** to draw the first frame of Eclipse. A breakpoint at that instruction stops at the top-left corner. The pixel I care about is halfway across the lake.

I wanted to start with the pixel and work backward. Selecting **(97, 78)** takes you to the exact execution of that store, just before it writes to `0x8c484`. Follow the value back through the palette lookup and you can see why the reflection is magenta.

## Run locally

Requires [Rustup](https://rustup.rs/), [Node.js](https://nodejs.org/) **22.12 or newer**, and npm. The [pinned Rust toolchain](rust-toolchain.toml) includes the WebAssembly and bare-metal RISC-V targets.

```bash
git clone https://github.com/mertkanibir/afterimage.git
cd afterimage
npm ci
npm run dev -- --host 127.0.0.1
```

Open **http://127.0.0.1:5173** or the URL Vite prints if that port is in use. The first run builds the interpreter and opens Eclipse with a completed frame.

```bash
npm run build                       # Type-check and build web/dist/
npm run preview -- --host 127.0.0.1  # Serve the production build locally
```

The production build includes the worker, WebAssembly module, fonts, and guest programs. It can be [served from a subdirectory](docs/releasing.md) on a static host.

## Try the pixel investigation

1. Click **Why is this pixel magenta?** The cursor moves to **79,217**, immediately before store **79,218**. **Reference** keeps the finished picture visible. Switch to **Live** to see the framebuffer at the current instruction.
2. Select the `lw` instruction. It loaded palette entry **55**. The guest added the offset in `x9` to the original intensity, so **51 + 4** selected a valid but unintended color.
3. Change `x9` from **4** to **0** and choose **Fork & fix**. Afterimage keeps the original run and re-executes the same machine code from the edit.
4. Drag the divider, then select **Difference**. The two frames differ at **247 of 16,000 pixels**. Open **Different result** and **Changed output** to see the calculation and the first store it affected.

<p align="center">
  <a href="media/fork.png"><img src="media/fork.png" alt="Original and corrected Eclipse frames with the edit, first differing result, and first changed output" width="960" /></a>
</p>

[How a pixel remembers its past](docs/pixel.md) follows all six instructions and explains how the recorder handles overlapping stores and registers that read their own previous value.

### Other programs

| Program | What to try | Result with the suggested edit |
| --- | --- | --- |
| [Orbit](guests/orbit.s) | Trace the highlighted position, select **Jump to branch**, and change the burn threshold from 17 to 0. | At tick 17 the branch skips the impulse. The first different position is **(104, 20)** instead of **(102, 20)**. |
| [Signal](guests/signal.s) | Select the highlighted sample and change the loop length from 7 to 8. Play either recording or compare the waveforms silently. | Sample **1,792** changes from 8,714 to 14,121. In total, **2,302 of 4,096 samples** differ. |

<details>
<summary>View the orbital paths and waveform comparison</summary>

<p align="center">
  <a href="media/orbit.png"><img src="media/orbit.png" alt="Orbit comparing the paths with and without the impulse at tick 17" width="960" /></a>
</p>

<p align="center">
  <a href="media/signal.png"><img src="media/signal.png" alt="Signal overlaying the two recorded waveforms and identifying the first changed sample" width="960" /></a>
</p>

</details>

## What it does

- Step forward or backward, drag and zoom the timeline, set PC breakpoints and memory write watchpoints, or jump to the previous write to a byte.
- Follow register and memory dependencies through executed instructions. A pixel can have four different byte writers, including stores that wrote the same value again.
- Edit registers, RAM, or external input at a historical cursor. Rename branches, create nested forks, and compare output at corresponding presentation markers.
- Inspect assembly, source lines, registers, memory, and the stack. Change [Eclipse](guests/eclipse.s), Orbit, or Signal in **Source** and select **Assemble & run**. **Files** keeps recent runs for the current page.
- Drag [prism.elf](guests/prism.elf) onto the workbench to inspect a freestanding [Rust guest](guests/prism.rs). Rebuild it with `./scripts/build-prism.sh`.
- Drop a replay for [Eclipse](cases/eclipse.json), [Orbit](cases/orbit.json), or [Signal](cases/signal.json) onto the page. **Share** copies a link for bundled programs. **Files → Export replay** also works with custom source and ELF files.

For an example without built-in hints, open the [relocated palette fixture](crates/engine/tests/fixtures/relocated.s) and inspect the lime rectangle at **(31, 24)**. Compare its writer with the background at **(97, 78)**.

Use the **arrow keys** to step, **Shift + arrow** to continue, **Space** to run or pause, and **?** to see the remaining shortcuts.

Replay links use the current host, so a localhost link requires a local copy at the same address. Exported files can contain the complete source or binary of an imported program. Review them before sharing.

## Command line

The native debugger can reproduce the same investigation without a browser.

```bash
cargo build --locked --release -p afterimage

target/release/afterimage pixel eclipse 97 78
target/release/afterimage compare eclipse --save target/tide.json
target/release/afterimage replay target/tide.json --json
target/release/afterimage compare orbit
target/release/afterimage sample signal 1792
target/release/afterimage bench eclipse
```

Both Eclipse runs share the first **76,048 events**. The edit is event **76,049**, the first different instruction result is **76,051**, and the first different framebuffer store is **76,055**. Both runs retire **99,068 instructions**. The fork has one extra event because editing a register does not execute a guest instruction.

The [CLI guide](docs/cli.md) covers custom edits, branch selection, and raw framebuffer, difference mask, PCM, and RAM exports.

## Architecture

![Afterimage interpreter, history, and provenance shared by the native debugger and browser worker](docs/architecture.svg)

| Area | Implementation | Responsibility |
| --- | --- | --- |
| Guest programs | [Assembler](crates/engine/src/asm.rs), [ELF loader](crates/engine/src/elf.rs) | Build a memory image with an entry point, symbols, and available source mappings. |
| CPU | [RV32IM interpreter](crates/engine/src/cpu.rs) | Decode and validate each instruction before committing register, memory, or device effects. |
| History | [Recorder](crates/engine/src/history.rs), [divergence](crates/engine/src/history/divergence.rs) | Undo and redo events, share immutable history across branches, and distinguish changes in results, control flow, and output. |
| Debugger | [Session](crates/engine/src/session.rs), [queries](crates/engine/src/session/view.rs), [replay](crates/engine/src/session/replay.rs) | Resolve byte writers, follow dependencies, and reconstruct saved branches from the guest image and ordered edits. |
| Frontends | [CLI](crates/cli/src/main.rs), [Wasm](crates/wasm/src/lib.rs), [worker](web/src/worker.ts), [React](web/src/Frame.tsx) | Run the same machine natively and in the browser. The worker transfers the actual RGBA buffers to the canvas. |

### Decisions and tradeoffs

**Reversible execution.** Short seeks apply recorded changes in either direction. Longer jumps restore a checkpoint and walk the remaining events. Checkpoints share unchanged memory pages. Branches share their execution history up to the edit.

**Instruction identity.** A program counter identifies an instruction in memory. The recorder also gives each execution its own identity, so a loop can write thousands of pixels at the same PC without losing the connection between each pixel and its writer.

**Comparison.** Different paths can take different numbers of instructions to produce a frame. The debugger compares guest presentation markers and sample positions. If one branch halts before producing an output, the inspector reports the missing counterpart.

[Architecture walkthrough](docs/architecture.md) · [History and retention](docs/history.md) · [Instruction set, assembler, and ELF support](docs/isa.md)

## Measurements

The first Eclipse frame takes 99,068 guest instructions. These results are from release builds on an **Apple M1 Pro with 16 GiB of RAM**.

| Operation | Median | p95 |
| --- | ---: | ---: |
| Native frame without history | 1.272 ms | 1.454 ms |
| Native frame with history | 2.545 ms | 3.238 ms |
| Native random seek | 12.459 µs | 22.666 µs |
| Native register fork | 0.375 µs | 1.500 µs |
| Browser pixel inspection | 2.1 ms | 3.1 ms |
| Browser fork, execution, and comparison | 5.4 ms | 7.2 ms |

The native interpreter recorded **38.93 million instructions per second**. The first frame retained an estimated **15.16 MiB** for the machine and recorder. Sharing partially filled history blocks reduced the median additional allocation for 52 edit-only forks from **2,523,244 to 74,312 bytes**.

Browser measurements include worker scheduling, serialization, checksums, and buffer transfer. They exclude React layout and canvas painting. The [native benchmarks](docs/benchmarks/README.md) and [browser results](docs/benchmarks/browser.md) include raw samples, warmups, hardware, and reproduction commands.

## Verify it

```bash
npx playwright install chromium --only-shell
npm run verify
```

For all three browsers, run `npx playwright install chromium firefox webkit`, then `ALL_BROWSERS=1 npm run verify`. The [GitHub Actions workflow](.github/workflows/ci.yml) runs the full suite on Ubuntu.

| Check | Evidence |
| --- | --- |
| Instruction execution | [48 instruction cases](docs/isa-cases.tsv) cover the board. A separate [QEMU check](docs/reference.json) compares the PC and all 32 general-purpose registers at 7,052 boundaries across 46 mnemonics. |
| Reverse execution | [100,000 instructions](crates/engine/tests/history.rs) with fresh execution at random destinations and a [separate branch model](crates/engine/tests/branch_model.rs). |
| Pixel provenance | [Every mask byte](crates/engine/tests/investigations.rs) checked against a separately corrected guest. A [second fixture](crates/engine/tests/blind.rs) moves the color, store PC, and offset register. |
| Native and Wasm parity | [97 snapshots](scripts/parity.mjs) covering random seeks, raw RGBA planes, RAM windows, and replay imports in both directions. |
| Browser workflows | [Production tests](tests/workbench.spec.ts) and [inspector tests](tests/advanced.spec.ts) covering the repair flow, malformed inputs, keyboard controls, touch layouts, and accessibility scans. |

To check every pixel in both versions of Eclipse and Orbit separately from the suite, run the [full-frame audit](crates/engine/examples/pixel_audit.rs). It reconstructs byte ownership from the store log, visits all **64,000 pixel selections**, and checks the pre-store state and the result of stepping forward.

```bash
cargo run --locked --release -p engine --example pixel_audit
```

## Limitations

- The board runs one little-endian RV32IM hart with 1 MiB of RAM. It supports static ELF32 programs. There is no operating system, dynamic linker, compressed instruction support, or floating-point extension. `ECALL` and `EBREAK` halt the guest.
- Recording stops at 500,000 events per branch or 1.5 million unique events per session. Each session allows up to 64 branches. Existing history stays available.
- Assembly input is limited to 256 KiB, ELF files to 2 MiB, and replay files to 6 MiB. Replay checksums detect state differences and do not authenticate the file.
- A dependency identifies a contributing value. A preceding branch provides context. The suggested edits are experiments you can run and inspect.
- Browser tests use Playwright with emulated touch. Physical phones and assistive technology need separate testing.

## License

No project license has been selected. [Third-party notices and asset provenance](docs/provenance.md) cover the included dependencies, artwork, fonts, and guest programs.
