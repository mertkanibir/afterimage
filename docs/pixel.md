# How a pixel remembers its past

The magenta reflection in Eclipse looks like one mistake. Zoom in and it is 247 pixels. To explain them, start with just one.

![The selected texel, its reference frame and its dynamic writer chain](../media/trace.png)

Run this from the repository root.

```sh
cargo run --locked --release -p afterimage -- pixel eclipse 97 78
```

The answer begins with an ordinary store, `sw x11, 0(x6)`. [Line 27](../guests/eclipse.s#L27) spells it `sw a1, 0(t1)`. Those are two names for the same registers. This instruction runs 16,000 times while drawing the first frame. A breakpoint at its program counter, `0x50`, would first stop at the top-left corner. Our pixel is much farther into the loop.

## A coordinate becomes four questions

The display is a 160 × 100 window onto RAM. Each pixel occupies four consecutive bytes. For the pixel at (97, 78), the address is

```text
0x80000 + 4 × (78 × 160 + 97) = 0x8c484
```

Who last wrote `0x8c484`? What about the three addresses after it? A word store can answer all four questions, but a program can also update alpha alone or write half a pixel. A store can even write the same value twice. Comparing screenshots would miss that second write.

The [recorder](../crates/engine/src/history.rs) maintains the latest producer for each byte and each register. Here all four byte entries point to the same dynamic event, **79,218**. Selecting it restores cursor **79,217**. The selected address still contains four zero bytes. The completed image stays pinned while the live CPU is about to make the write.

That small distinction matters. Without the reference, clicking another pixel farther down the picture might ask about a store that has yet to happen.

## Six events, read backward

These values come from the bundled image with checksum `2d86c67fc06ce423`. The [regression test](../crates/engine/tests/investigations.rs) checks the entire route, including event IDs, source lines, addresses and values.

| Event | PC | Executed instruction | Evidence |
| ---: | ---: | --- | --- |
| 79,218 | `0x50` | `sw x11, 0(x6)` | x6 points to `0x8c484`. x11 contains `0xffce84ff`. |
| 79,189 | `0x4c` | `lw x11, 0(x10)` | A word at `0x21f38` supplies the color. |
| 79,188 | `0x48` | `add x10, x10, x8` | Palette base `0x21e5c` plus 220 bytes gives `0x21f38`. |
| 79,187 | `0x44` | `slli x10, x7, 2` | Four bytes per entry turn index 55 into offset 220. |
| 79,186 | `0x40` | `add x7, x7, x9` | The original intensity 51 plus 4 selects entry 55. |
| 76,048 | `0x38` | `addi x9, x0, 4` | The guest initializes its reflected-light offset once. |

The color word is little-endian. Its bytes in memory are `ff 84 ce ff`, which the canvas displays as **#FF84CE** at full opacity. The gap between the load and the store is real. The guest reuses one loaded color across a horizontal span while advancing the destination pointer.

Look closely at the fifth row. The instruction reads and writes x7. If the recorder updated the register producer before collecting its input edges, x7 would point straight back to the event being recorded. The [history tests](../crates/engine/tests/history.rs) exercise this failure alongside overlapping stores and unchanged bytes. The implementation saves the input producers first.

A related boundary appears in the second row. The color comes from initialized palette data. Its bytes have no preceding guest store. The address still has an illuminating history, so the inspector lets you follow the address edge.

## Change one input and let the guest decide

A dependency tells us where the four came from. It cannot tell us what a reflection should look like. The artist's [palette and span convention](../scripts/art.mjs) assigns reflected light to entries 48 through 51. The next four entries are valid magenta colors. A bounds check would happily accept every bad lookup.

Fork immediately **after** the initialization and write zero to x9. Doing it one instruction earlier would let the guest overwrite the correction.

```sh
target/release/afterimage compare eclipse --at 76048 --reg x9 --value 0 --save target/tide.json
target/release/afterimage replay target/tide.json --pixel 97,78 --json
```

The edit becomes event 76,049 in the new branch and retires no instruction. Both sides next execute the same flag update. At event 76,051 the new branch first computes a different result. The first changed framebuffer store follows at 76,055, at address `0x8bcd4`, pixel **(85, 75)**. Our selected pixel comes later.

The repaired lookup uses entry 51 at `0x21f28`, returning **#FFF2AD**. The next frame marker occurs at cursor 99,068 in the original and 99,069 in the fork. Both retired exactly 99,068 instructions. Control flow stayed identical. The extra event is the edit.

![The original and corrected images divided across the reflected light](../media/fork.png)

Scanning all 64,000 display bytes finds 624 differing bytes across **247 pixels**. The test independently assembles a program with the initial offset corrected, executes it from reset and checks that its entire output equals the fork. It checks every mask byte too. A [different program](../crates/engine/tests/blind.rs) moves the bug to another address, another color and x23. The same query finds it.

## How much past should the computer keep?

Copying 1 MiB of RAM after every instruction in this frame would take about 96.75 GiB before recording any registers. Instead, each effect records the old and new values it needs to cross one event in either direction. Long jumps use checkpoints. A checkpoint shares unchanged pages, including their producer indexes, with earlier checkpoints. A fork shares immutable event blocks through its cut.

A complete event occupies 100 bytes in the measured native build. Where to place checkpoints is an engineering choice. More checkpoints cost memory and shorten the remaining walk.

| Spacing in events | Checkpoint storage | Median seek | p95 seek |
| ---: | ---: | ---: | ---: |
| 512 | 2.87 MiB | 4.750 µs | 9.042 µs |
| 4,096 | 0.67 MiB | 12.459 µs | 22.666 µs |
| 16,384 | 0.43 MiB | 35.917 µs | 72.167 µs |
| 500,000, initial checkpoint only | 0.06 MiB | 167.833 µs | 540.000 µs |

These are 512 random seeks per spacing in a release build on an Apple M1 Pro. The default of 4,096 events keeps the checkpoint payload under a MiB for this guest. The [benchmark protocol](benchmarks/README.md) explains what the estimates include.

![Checkpoint memory against measured seek time](benchmarks/seek.svg)

## What travels in a replay

Open [the Eclipse case](../cases/eclipse.json) as text. It contains branch ancestry, the edit, lengths, cursors, the guest identifier and checksums. There is no image of a repaired lake. The [importer](../crates/engine/src/session/replay.rs) reconstructs the root, forks at the recorded cursor, executes the suffix and checks the parked state and the tip of each branch.

Why verify both? Someone might save the session while looking at a point before the edit. At that cursor the original and a tampered future can have exactly the same state. [This regression](../crates/engine/tests/portable.rs) changes the recorded edit while leaving the cursor in the common past. The second checksum catches the difference.

That is the useful part of remembering a pixel. You can return to the machine state that produced it, make a concrete prediction, and run an experiment that can prove you wrong.
