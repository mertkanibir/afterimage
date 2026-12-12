# Afterimage launch notes

## Repository description

A reversible RV32IM computer in Rust and WebAssembly. Click a pixel, trace the instructions behind it, edit the past and compare both executions.

## Portfolio entry

I built Afterimage, a reversible RISC-V debugger that lets you select a pixel or sound sample and follow it back to the instructions that produced it. In its Eclipse demo, changing one register repairs 247 pixels while the original execution stays available for side-by-side inspection.

## Résumé

- Built a reversible RV32IM interpreter in Rust and WebAssembly with byte-level provenance and shared branch history, measured 38.9 million recorded instructions/s on an Apple M1 Pro, and matched QEMU at 7,052 instruction boundaries.

The throughput figure is from the native release harness on the [Eclipse workload](benchmarks/README.md). The [reference log](reference.json) covers 46 mnemonics and excludes board-specific halt, exceptions, privileged state, device semantics and misaligned accesses.

## Thirty-second demonstration

| Time | Action and narration |
| --- | --- |
| 0–5 s | Show the lake. “A RISC-V program drew every pixel here. Why is this reflection magenta?” |
| 5–11 s | Click the target at (97, 78). “We just went back to the instruction before this pixel was written. The full image is pinned.” |
| 11–17 s | Open the load. “The program read palette entry 55. Its original intensity was 51, and x9 added four.” |
| 17–23 s | Set x9 to zero and choose **Fork & fix**. “Same program, one different input. The first run survives.” |
| 23–30 s | Drag the divider. Select **Difference** and **Active**. “That one edit changed 247 pixels. I can export the experiment and reproduce it from the terminal.” |

## Interview questions

**How do you undo an instruction that destroys information?**

The recorder saves the old register or memory bytes with their writer IDs, PC and execution status. Undo restores that delta. It never attempts to invert the arithmetic. For a long seek, the engine restores a nearby checkpoint and crosses the remaining events forward or backward.

**How do you know the selected instruction really produced a pixel?**

Each memory byte has its own latest producer. Selecting an RGBA pixel queries four entries and deduplicates dynamic event IDs. A later byte store can own alpha even when it stores the same byte. The recorder also captures the old register producers before a self-dependent instruction overwrites its destination.

**How can two branches be compared when their instruction counts differ?**

The engine finds their last shared dynamic event, distinguishes the first edit from the first differing instruction effect and separately records the first control split. Frame comparisons pair guest presentation ordinals and audio comparisons pair sample positions. A branch that halts early cannot supply a matching later frame. In Eclipse the corrected branch is one event longer at the first marker because edits do not retire instructions.
