# How the debugger fits together

A pixel query has two time coordinates. The **reference** names the frame the visitor clicked. The **cursor** names the state used for execution. They normally coincide. A click separates them so the original picture can stay visible while the CPU rewinds to the instruction that drew it.

![One Rust engine feeds a native CLI and WebAssembly worker. The Eclipse timeline branches after event 76,048 and presents two different versions of frame 1.](architecture.svg)

[The figure's regression test](../crates/engine/tests/diagram.rs) reruns Eclipse and checks both pixel colors, the edit position, the register values, the writer IDs and the presentation events shown above.

## Source map

| Layer | Starting point | What to inspect |
| --- | --- | --- |
| Inputs | [Assembler](../crates/engine/src/asm.rs) · [ELF loader](../crates/engine/src/elf.rs) · [Board ABI](isa.md) | How two input formats become an [Image](../crates/engine/src/lib.rs) with RAM, symbols, entry and optional source lines. |
| Execution | [Cpu::step](../crates/engine/src/cpu.rs) | How a complete effect is checked before any architectural write commits. |
| Time travel | [History](../crates/engine/src/history.rs) | How a store remembers the identities of all previous writers it displaced. |
| Debugger | [Session](../crates/engine/src/session.rs) · [Queries](../crates/engine/src/session/view.rs) · [Replay](../crates/engine/src/session/replay.rs) | How output markers, branch positions and user actions map to the same recorder. |
| Native | [CLI](../crates/cli/src/main.rs) | How to [run an investigation](cli.md) and export raw bytes without a browser. |
| Browser | [Wasm boundary](../crates/wasm/src/lib.rs) · [Worker](../web/src/worker.ts) · [Protocol](../web/src/protocol.ts) | How a command returns debugger state and two or four RGBA planes. |
| Presentation | [Canvas](../web/src/Frame.tsx) · [Inspector](../web/src/Inspector.tsx) · [Timeline](../web/src/Timeline.tsx) | How pointer positions become guest coordinates and event IDs become navigation targets. |

## One instruction, one decision

A CPU step first computes an `Effect`. It includes the instruction address, fetched word, operand register numbers, next PC, resulting status and any register or memory change. A memory effect carries its address, width and raw bytes on both sides. A fault preserves the PC and commits no register or RAM write.

History captures the register values **before** execution. After the CPU commits, the history index still describes the old state. The recorder reads its producer IDs before replacing them. This order matters in `add x7, x7, x9`. The first operand must lead to the prior value of x7. Replacing that producer too early would create a self-loop.

The coordinate system has three parts.

- Cursor `k` denotes the state after the first `k` events on one branch. Cursor zero is the loaded image. Inspecting event `k` lands at `k − 1`.
- Successful guest instructions count toward retirement. An edit, external input or trap consumes one event and retires zero instructions. A guest marker is a property of a store. It adds no second instruction or extra event.
- An event's UID uses its originating branch ID and event position. Descendants keep the original UID for shared events. This lets the comparator binary-search the shared prefix even when identical PCs occur thousands of times. The branch-local position remains the navigation coordinate.

## Finding a writer

For each register and RAM byte, a flat table stores the latest event position. Zero denotes the initial state. A write receives a new identity even if the old and new values are equal. A four-byte load captures up to four distinct producers. An input edit becomes the producer of the bytes at `0xff004`.

To inspect `(97, 78)`, the session seeks the reference and queries the four bytes beginning at `0x8c484`. It sorts distinct nonzero writer IDs newest first. Event 79,218 wins in this run. Its instruction is at `0x50`, and the live cursor becomes 79,217. A partially overwritten pixel can have several current writers. An untouched pixel has none. Sample selection uses the event ID stored with the sample, since many samples pass through the same address.

The [dependency query](../crates/engine/src/history.rs) labels store **value** and **address**, load **loaded bytes** and **address**, and branch **condition lhs** and **condition rhs**. The control edge identifies the preceding executed conditional branch. That gives useful context, especially for Orbit, but cannot prove static control dependence. Initial values have no event to jump to. The viewer expands dependencies on demand.

A bundled hint proposes an experiment. The [path builder](../crates/engine/src/session/view.rs) searches actual links for a route to that input. An unconnected pixel still has its own writer and a data-flow path. The [blind fixture](../crates/engine/tests/blind.rs) changes register, color, store address and footprint in a custom guest with no hint.

## Undo, checkpoint and fork

For a short rewind, undo copies old values and displaced producer IDs back into the machine and restores prior control context, status and retirement count. Redo applies the same recorded effect in the forward direction. Seeking beyond the recorded tip is rejected. Running at the tip executes fresh instructions.

The default interval is 4,096 events. Each checkpoint retains CPU metadata and a table of references to 1,024 pages. A page contains 1,024 RAM bytes and 1,024 32-bit producer IDs. Naturally aligned accesses of at most four bytes touch only one page. Only dirty pages need new snapshots. Restore skips unchanged shared pages. A long seek uses the nearest checkpoint on either side when it saves more than 256 event applications, then walks the remaining deltas.

A child starts at a selected parent cursor and appends one edit. A block holds up to 512 events. The child shares earlier blocks and checkpoints by reference. A fork inside a block links to the prior fragment at the cut and appends its own suffix. This trades a short chain of lookups for avoiding a copy of the partially filled block. The session stores marker, sample and store positions in [shared chunks](../crates/engine/src/history/output_log.rs) of 1,024 entries. A child exposes a prefix by length and copies a shared partial tail only on append. Those derived indexes are outside the recorder's allocation estimate.

The recorder stops extending a branch at 500,000 events and the session at 1,500,000 unique events. It allows up to 64 branches. Existing history remains seekable from zero. At a budget of 10,240 snapshot pages, a checkpoint that would exceed the budget is skipped. Later seeks can therefore take more work on write-heavy programs. The [history design notes](history.md) describe the invariants. The [benchmark report](benchmarks/README.md) gives measured storage, random-seek costs and the impact of sharing partial blocks.

## Comparing two executions

The [comparator](../crates/engine/src/history/divergence.rs) distinguishes several questions.

| Question | Evidence |
| --- | --- |
| Where did the runs stop sharing history? | Last common UID and the edit at the cut on each side, if present. |
| Which instruction changed first? | Paired executed effects after skipping edits. The comparison includes destination, result, memory effect and control outcome. |
| Where did control flow change? | First different PC, next PC or status. Instruction-by-instruction pairing stops here. |
| When did output change? | Aligned instructions can reveal a different framebuffer lane or sample immediately. After a control split, the comparator pairs actual changes, samples and presentation boundaries in order. An unmatched tail is reported separately. |
| Which presentation was different? | The first pair of markers with the same ordinal and different framebuffer bytes. The scan replays framebuffer writes and maintains a running count of unequal bytes. |
| What differs on screen now? | Exact comparison of all four channels per pixel in the two reference surfaces. The mask counts one changed pixel regardless of how many channels differ. |

Output order and presented frames answer different questions. Two programs can write in different orders and still show the same frame. Marker alignment uses the guest's presentation sequence. Between markers, synchronized navigation estimates relative progress within a completed interval or advances by the available event distance. The view reports matching only at shared positions or corresponding markers. A missing marker cannot establish a frame match.

## Crossing the browser boundary

The [client](../web/src/client.ts) gives each request an ID and cancels stale seeks. Each worker owns a single Wasm instance. It reserves a Rust-owned byte vector, writes UTF-8 JSON, and calls `dispatch`. Ordinary run commands execute in quanta of at most 8,192 events. The worker yields between quanta so a pause can be observed at an event boundary. A new load or replay runs inside a disposable worker. The previous machine remains available until the replacement returns its first verified view. Cancelling an import terminates the replacement. Individual view queries execute synchronously inside the worker.

A completed response begins with the little-endian JSON length and its UTF-8 payload. Successful views append 64,000-byte planes for the live and reference surfaces, followed in comparison mode by the other reference and the mask. The worker reacquires Wasm memory after the call, copies each plane into a typed array and transfers those buffers to the UI. The canvas scales the recorded pixels. Audio playback consumes recorded sample values, so scheduling and speaker state cannot change CPU results.

## Rebuilding a case

Version 1 [replay files](../crates/engine/src/session/replay.rs) contain a bundled identifier, custom assembly or hexadecimal ELF bytes. They also carry the image checksum, ordered parent and edit records, branch cursors and lengths, selected investigation and two state checksums per branch. The importer rebuilds parents before descendants, runs each suffix and verifies both the parked cursor and the complete tip. The latter detects a changed future even while the inspector is parked before the edit. The [portable tests](../crates/engine/tests/portable.rs) cover that case and a 2 MiB ELF round trip.

Checksums are 64-bit FNV-1a over the architectural PC, register file, RAM, retirement count and serialized status. They detect state drift. They do not authenticate a file, cover every intermediate event or distinguish source comments that emit identical code. Session limits apply before replay can run. The replay JSON ceiling is 6 MiB. URL fragments use a compact representation for bundled guests only, and feed the same import validator. A changed bundled image fails its checksum.

## Reproduce the diagram

```sh
cargo run --locked -p afterimage -- pixel eclipse 97 78
cargo run --locked -p afterimage -- compare eclipse --json
cargo test --locked -p engine --test diagram --test blind --test history --test portable
```
