# What a cursor means

The debugger keeps one live [RV32IM CPU](../crates/engine/src/cpu.rs). Its [history](../crates/engine/src/history.rs) contains the effects needed to reconstruct every retained state. A branch has a cursor and a recorded tip. Cursor **0** is the loaded image. Cursor **k** is the state immediately **after** event **k**. An inspection jump to event **k** lands at **k − 1**, so the debugger shows the operands and old memory before that instruction executes.

A loop can execute the same PC thousands of times. Each event has a one-based position within its branch and a stable run-local UID. For a newly recorded event, the UID is `origin_branch * 500_000 + position`. Inherited events keep their UIDs. Reconstructing a parent to its tip before rebuilding its children therefore preserves event identities even if the user alternated between branches.

## Events and retirement

| Event | Cursor increment | Retired increment | Effect |
| --- | ---: | ---: | --- |
| Ordinary instruction | 1 | 1 | Recorded CPU result |
| Store to frame or sample device | 1 | 1 | RAM write and a marker or sample at the same boundary |
| ECALL or EBREAK | 1 | 1 | Halt in this bare-metal ABI |
| Trap | 1 | 0 | Preserve PC and architectural values, enter a trap status |
| Register edit, RAM edit or input | 1 | 0 | Start a child branch and apply the edit |

Calling `step` inside an existing recording replays the next effect. Calling it at a running tip executes one guest instruction. A stopped tip produces no more events. Device state lives in RAM, including repeated writes of the same value. [Session](../crates/engine/src/session.rs) indexes frame and sample events and limits playback to the selected cursor. Reading, rendering and playing audio never advance guest time.

Each guest effect contains the PC, instruction word, next PC, status, source and destination register identifiers, register values and an optional memory access with address, width, old bytes and new bytes. The recorder captures input register values before executing and reads its producer index before updating it. For `addi x1, x1, 1`, the input edge therefore points to the preceding writer even though the destination is also x1.

## Why a writer can be correct when no color changed

A word store followed by a same-value byte store leaves the picture unchanged. The second instruction still owns its byte. To answer a pixel query, the debugger reads all four byte producers, removes duplicates and orders the IDs newest first. A missing ID means the byte still comes from the initial image. An unwritten pixel has an empty writer list.

The [overlap test](../crates/engine/tests/history.rs) executes these events.

| Event | Operation | Byte producers for one RGBA pixel |
| ---: | --- | --- |
| 3 | Store word `0x00000002` | 3, 3, 3, 3 |
| 4 | Store zero to byte 1, already zero | 3, 4, 3, 3 |
| 5 | Store halfword 2 to bytes 2 and 3 | 3, 4, 5, 5 |
| 6 | Load the word | The load has edges to 3, 4 and 5 |

A store's value and address edges are separate. A load can point to several byte producers plus its address producer. Branch operands are labeled as conditions. A `control` edge records the last executed conditional branch as context. That edge alone cannot establish that the branch caused an error. The [query layer](../crates/engine/src/session/view.rs) expands dependencies on demand. Guided paths search up to approximately 512 discovered events, then fall back to a short data path. The recorded graph stays available for manual traversal.

The reference and live pictures may differ after a jump. Selecting another reference pixel first restores its reference cursor. Selecting the live picture instead uses the state immediately in front of the debugger. The [host review](../crates/engine/tests/host_review.rs) checks both choices on two stores to the same address.

## Short and long seeks

Undo restores the old register or memory value, previous producer for every overwritten byte, previous conditional branch, PC, status and retirement count. Redo reapplies the recorded after-values and installs the event's own writer ID. Neither operation has to infer how a lossy instruction, such as a right shift, could be inverted.

For a longer seek the recorder binary-searches the active branch's checkpoints. It may use a checkpoint **after** the target and undo the intervening events. Moving to a checkpoint must save more than 256 delta applications to justify its restore cost. Branch switching starts with the nearest checkpoint before walking to that branch's parked cursor.

* The standard interval is 4,096 events. `History::with_interval` accepts test intervals and clamps them to 256 through 500,000.
* Each snapshot includes the register file, register producers, PC, status, retirement count, latest conditional and 1,024 shared page references.
* Each page contains 1 KiB of RAM and 1,024 four-byte producer IDs. One zero page can back many untouched regions. A store marks a page dirty even when the bytes stay equal. Natural alignment keeps accesses inside their page.
* A checkpoint copies dirty pages and shares the rest. Restore compares page identities and copies only differing or dirty pages into the flat live arrays.
* Snapshot allocation has a budget of 10,240 distinct pages, up to 50 MiB of page payload. If a new checkpoint would exceed it, the recorder skips that checkpoint and continues recording deltas. A seek can then traverse a much longer suffix. The budget excludes events, page-reference tables, live state and frontend data.

On the recorded Eclipse frame, the default retained 25 checkpoints using approximately 0.669 MiB, including the reset checkpoint and shared pages. See the [measurements and reproduction commands](benchmarks/README.md).

![Measured seek latency and checkpoint storage at different intervals](benchmarks/seek.svg)

## How forks share history

```text
                                 ┌── E5 ──── E6 ─── E7    original
reset ── E1 ── E2 ── E3 ── E4 ───┤
                                 └── edit ── E6′ ── E7′   child
```

Both branches can seek before the fork. Editing at cursor four records a new event at position five without discarding the old fifth event. The edit preserves the current PC and execution status. Forks reject x0, invalid registers, misaligned or out-of-bounds addresses, unsupported widths and values that do not fit their memory width. Input edits write the designated device register.

The history is partitioned into blocks of 512 events. A fork copies vectors of block and checkpoint **references** up to the cut. A partial block can reference its predecessor and own a private suffix. A lookup first addresses the block directly and then follows only the fragments needed for that slot. Links are local to one block and bounded by the branch count. The parent can also keep recording. Shared UIDs allow a binary search for the last common event. Session-level [output indexes](../crates/engine/src/history/output_log.rs) share chunks of 1,024 writes, sample records or marker positions. A shortened final chunk retains a logical length until the next append makes that chunk private. Accessors and serialization respect that length. Timeline histograms use the sorted write index to count events at 256 bucket boundaries when the log has at least 4,096 stores. These derived indexes are measured [separately](benchmarks/README.md#shared-output-indexes) from the recorder.

The retained range starts at zero. The recorder stops accepting new events at **500,000 events per branch** or **1,500,000 distinct events per session**, with **64 branches including the root**. It never silently evicts the beginning of a run. At capacity, seeking, inspecting and replaying retained effects remain possible. Creating a new branch at an earlier cursor consumes a fresh edit event and requires remaining global capacity.

## Comparing unequal executions

The [comparison](../crates/engine/src/history/divergence.rs) uses complete recorded branch tips for divergence analysis. The visible split and difference mask compare the current reference planes. These can be earlier than the tips.

1. Find the last shared event by UID. Identify the edit on either side of that cut. Two siblings may have edited at different times. A later edit cannot stand in for the state that the other sibling actually shared.
2. Pair executed instructions after the fork. An edit holds the unedited peer at its current cursor. A RAM edit to the framebuffer can itself produce the first visible change. Stop treating instructions as aligned at the first PC, next-PC or execution-status split.
3. While instructions align, a store that changes only one side is visible at that pair. After a control split, compare changed framebuffer lanes, signed 16-bit samples and presentation boundaries in order. A redundant store on a detour keeps its producer ID without shifting the visible stream. An output with no peer is recorded as unmatched.
4. Independently compare sample ordinals and the framebuffer at paired frame-marker ordinals. A running count of unequal bytes permits constant-time equality checks at each marker. The first differing write and the first visibly different presented frame are distinct facts.

The synchronized scrubber aligns matching presentation ordinals. Between markers it can project fractional progress or move by an available partial offset. Explicit event pairs allow inspection of both PCs after a control split. The views are marked matched only at the same shared cursor or corresponding presentation markers. An earlier halt can leave one side without a matching marker.

### What happens during a long synchronized run

A direct synchronized seek only visits recorded states. Within the shared prefix both branches land on the exact same event. For a run, the [worker](../web/src/worker.ts) asks the Rust [runtime](../crates/wasm/src/lib.rs) for a quantum of up to 8,192 execution steps. The selected branch spends part or all of that budget. Once its command finishes, the peer can spend the remaining steps catching up to the requested presentation ordinal or partial offset. Each subsequent quantum resumes just the unfinished work. A peer that cannot emit another marker stops at its own halt, trap or capacity.

Before every yield the engine saves both positions and returns to the selected branch. A pause drops the pending command and keeps every complete event. The user can inspect either partial result or export a replay at that point. The quantum limits executed steps. Cost for restoring checkpoints, serializing a view or rebuilding indexes varies with the recording.

The [host review](../crates/engine/tests/host_review.rs) compares the same commands under budgets of 1, 2, 7, 43 and 8,192. It also pauses a peer inside a 20,000-iteration delay, exports and restores that state, then checks that completing the pair yields the same replay as uninterrupted execution. A separate guest path never presents another frame and runs exactly to the peer's 500,000-event limit.

## Replays and checksums

A [versioned replay](../crates/engine/src/session/replay.rs) carries the program, image checksum, ordered branch ancestry, edits, cursors, reference positions, selected investigation and checksums. Import validates sizes and ancestry, rebuilds each branch through the same CPU and checks both its parked state and its tip. The latter check matters when a branch is parked before its own edit.

The 64-bit FNV-1a state checksum covers PC, all registers in order, RAM, the retirement count and serialized CPU status. Numeric fields use little-endian bytes. Writer indexes are reconstructed and tested separately. The checksum detects accidental state differences and provides no authentication. Bundled programs require a matching loaded image. Custom source and ELF payloads travel inside the file.

## Verify the invariants

```sh
cargo test --locked -p engine --test history --test host_review --test blind
```

The [seeded regression](../crates/engine/tests/history.rs) runs 100,000 instructions, then compares 40 destinations with fresh CPU execution and an independently reconstructed producer table. It checks all registers, all 1 MiB of RAM including framebuffer and devices, status, PC, retirement and every producer. [Blind inspection](../crates/engine/tests/blind.rs) moves the pixel, store PC, color and offset register. [Host-level tests](../crates/engine/tests/host_review.rs) exercise interleaved replay IDs, unequal loops, early halt, live inspection and both directions of breakpoints and watchpoints.

### Independent branch model

The [branch model](../crates/engine/tests/branch_model.rs) keeps a flat sequence of instructions and edits for each branch. It reconstructs machine state from reset with the plain CPU, builds its own map of written bytes and compares the recorder against that model. It checks every ordered pair of branches for shared ancestry, the first changed control target, differing sample ordinals and the first mismatching presentation and the number of differing bytes there. It exercises the recorder independently while relying on the same instruction interpreter.

The debug suite uses eight branches per seed. Run the full matrix with the release profile.

```sh
cargo test --release --locked -p engine --test branch_model -- --nocapture
```

| Seed | Checkpoint interval | Unique events | Random restores | Ordered branch pairs |
| --- | ---: | ---: | ---: | ---: |
| `0x35a617f9` | 256 | 152,028 | 512 | 4,096 |
| `0x5f12842b` | 4,096 | 158,507 | 512 | 4,096 |
| `0xdd330a22` | 16,384 | 152,078 | 512 | 4,096 |

Each full run reaches the 64-branch limit. Cuts can precede a parent's own edit. Register, RAM and device-input changes perturb both the stored texture and the guest's presentation cadence.
