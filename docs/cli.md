# Afterimage from a terminal

The [native binary](../crates/cli/src/main.rs) uses the same Rust session, loader, instruction stream and recorder as the browser. Build once from the repository root. The examples below use only Rust and a shell.

```sh
cargo build --locked --release -p afterimage
ai=./target/release/afterimage
"$ai" --help
"$ai" pixel eclipse 97 78
"$ai" compare eclipse --save target/eclipse.json
"$ai" replay target/eclipse.json --branch 1 --against 0 --pixel 97,78
```

In the original frame the selected pixel is `[255,132,206,255]`. Inspection lands at cursor 79,217 before the store at `0x50`. The fork changes x9 from 4 to 0 after event 76,048. Its store of `[255,242,173,255]` occurs at event 79,219. Both branches have retired 99,068 instructions at their first marker. The extra event on the fork is the register edit.

## Reproduce all three investigations

```sh
"$ai" compare eclipse --at 76048 --reg x9 --value 0 \
  --peer-rgba target/original.rgba --rgba target/repaired.rgba --mask target/changed.rgba
"$ai" compare orbit --json > target/orbit-result.json
"$ai" sample signal 1792
"$ai" compare signal --sample 1792
"$ai" compare signal --pcm target/repaired.pcm
```

| Bundled guest | First marker with default edit | Evidence |
| --- | --- | --- |
| Eclipse | 247 changed pixels | 624 unequal RGBA bytes. The first changed executed result on the child is event 76,051, followed by the first different output at event 76,055. |
| Orbit | 207 changed pixels | Control flow first differs at child event 76,529. At tick 17 the plotted position changes from (102, 20) to (104, 20). |
| Signal | 2,302 changed samples out of 4,096 | Sample index 1,792 changes from 8,714 to 14,121. Its one-based ordinal in the divergence report is 1,793. |

[Independent scalar tests](../crates/engine/tests/guest_math.rs) check both inputs for each program. The [CLI tests](../crates/cli/tests/terminal.rs) launch the binary, compare each of the 16,000 mask pixels and import a branched replay.

## Choose a time coordinate

`GUEST` accepts the case-insensitive names `eclipse`, `orbit` or `signal`, a UTF-8 assembly file or a static ELF32 image. A bundled identifier enables a curated question and default edit. Passing [the assembly file](../guests/eclipse.s) instead loads a custom guest without hints. Address and count arguments accept decimal or hexadecimal with a `0x` prefix.

A **cursor** of `k` means k events have completed. The first event has ID 1. Inspecting event 1 lands at cursor zero. A **reference** records the state used to answer a pixel or sample query. Its surface can stay visible after inspection rewinds the live CPU.

```sh
"$ai" run eclipse --frames 2
"$ai" run eclipse --steps 0
"$ai" pixel eclipse 97 78 --at 79218
"$ai" trace eclipse 79189
"$ai" previous eclipse 0x8c484
"$ai" run eclipse --break 0x38
"$ai" run eclipse --watch 0x8c484
"$ai" replay target/eclipse.json --branch 0 --reverse --watch 0x8c484
```

- A fresh guest runs to its first presentation marker, halt, trap or event limit by default. `--frames N` selects a marker count and `--steps N` selects an event count from reset. Zero requests the initial image. A halt or trap can stop either run early.
- Use `--at K` to seek within the recorded interval. For a fresh guest the horizon is established first, so use `--frames 2 --at K` to investigate between the first two markers. On replay the seek precedes any requested stepping. With an edit, `--at K` specifies the fork position.
- `pixel GUEST X Y` queries the latest producer of all four bytes. Coordinates start at the top left. `sample GUEST INDEX` uses a zero-based sample index. `trace GUEST EVENT` selects a dynamic event and follows its recorded dependencies. `previous GUEST ADDRESS` rewinds before the most recent write covering that byte.
- `--break PC` checks the resulting PC after each event. `--watch ADDR` checks whether a write covers the specified byte. A forward watch stops after the write, while a reverse watch stops before it. A stop condition searches past presentation markers up to `--steps N` or the event limit. A breakpoint at the initial PC does not prevent the first step.
- Replay restores the saved cursor by default. `--branch ID` switches to that branch's reference. `--against ID` selects a different peer. Both options return the active branch to its reference and clear any inspection. `--reverse` walks backward toward a marker, breakpoint, watched write, step count or reset.
- Add one inspection to `compare` or `replay` with `--pixel X,Y`, `--sample INDEX`, `--event ID` or `--previous ADDR`.

## Assemble, edit and create a third outcome

```sh
"$ai" assemble guests/eclipse.s --out target/eclipse.bin --json > target/eclipse-map.json
"$ai" run guests/prism.elf
"$ai" compare eclipse --at 76048 --reg x9 --value 1 --name "One entry over" \
  --save target/alternate.json
"$ai" replay target/alternate.json --branch 1 --at 76049 --reg x9 --value 0 \
  --name "Corrected" --save target/three.json
"$ai" replay target/three.json --branch 2 --against 0
```

`assemble` emits the complete zero-initialized 1 MiB address space with code and data loaded. The JSON result contains the entry address, symbols and instruction-to-source map. The raw RAM image is useful for inspection. Use source or [ELF](isa.md) as the executable input.

An edit always forks. A replay edit compares the new child with its parent. Issue a separate replay command to switch peers or advance an existing case. `--no-run` parks the child immediately after the edit. Otherwise it runs toward a matching presentation, or the next one when the edit is already at a marker.

| Edit | Example | Constraints |
| --- | --- | --- |
| Register | `--at 76048 --reg x9 --value 0` | Writable registers x1 to x31. A bundled hint supplies defaults for its own register after normal boot. With steps, watchpoints or breakpoints, supply the cursor and value explicitly. Custom guests require the cursor and value. |
| RAM | `--at 0 --mem 0x20000 --size 2 --value 0xbeef` | Width 1, 2 or 4 bytes, default 4. Address must be naturally aligned. |
| External input | `--at 0 --input 0xffe2e678` | Records a write to the input register at `0xff004`. |

Numeric edit values are unsigned bit patterns. Use `0xffffffff` for a 32-bit −1. Memory and input edits default to cursor zero. To read input from a small guest, save the following program as `target/sensor.s`.

```asm
    lui t0, 0xff
    lui t1, 0x80
    lw a0, 4(t0)
    sw a0, 0(t1)
    sw a0, 8(t0)
    sw a0, 0(t0)
    ebreak
```

```sh
"$ai" compare target/sensor.s --at 2 --input 0xffe2e678 --pixel 0,0
"$ai" compare target/sensor.s --at 2 --mem 0xff004 --size 2 --value 0xbeef --pixel 0,0
```

The first experiment makes the pixel cyan. The second changes only the low two bytes of the word read by the guest.

## Export and automate

| Option | Contents |
| --- | --- |
| `--rgba FILE` | Live surface at the CPU cursor, 64,000 raw RGBA bytes. |
| `--reference FILE` | Pinned active surface used by inspection. |
| `--peer-rgba FILE` | Other branch's reference surface in a comparison. |
| `--mask FILE` | One RGBA word per reference pixel. Changed is `ff c3 64 ff`, unchanged is `0d 12 16 ff`. |
| `--ram FILE` | Complete live 1 MiB RAM, including the framebuffer and memory-backed devices. |
| `--pcm FILE` | Signed little-endian 16-bit samples through the live cursor. A pre-sample inspection excludes the selected sample from this file. |
| `--save FILE` | Versioned [portable replay](architecture.md#rebuilding-a-case) for the CLI or browser. |

Output directories must exist. Each destination is staged in a temporary subdirectory of the destination directory and replaced by rename. Names must be distinct under the volume’s case and Unicode normalization rules. Existing regular files at explicitly requested output paths can be replaced. The CLI rejects reusing the input path, duplicate destinations and symlink outputs. Each rename is atomic. A later failure can leave earlier outputs in place.

`--json` prints one compact JSON object to stdout. `--full` includes the disassembly window, memory window, activity histogram, breakpoint positions and reference samples. An excerpt from `compare eclipse --json` follows.

```json
{
  "operation": "compare",
  "branch": 1,
  "cursor": 99069,
  "retired": 99068,
  "hash": "9d766e2d80469bad",
  "compare": {
    "changed": 247,
    "changedRegisters": [{"reg": 9, "active": 0, "peer": 4}]
  }
}
```

`hash`, `pc` and `regs` describe the live machine. `referenceCursor`, `sampleCount`, the selected color or sample, and comparison counts describe reference states. `compare.divergence` describes the full recorded histories. An absent divergence is null. The sample difference count includes unmatched samples on either side.

Invalid host arguments, malformed files and rejected edits exit with a nonzero status and a diagnostic on stderr. Machine mode returns an error object such as `{"error":"Choose a writable register x1..x31"}`. A guest trap is a successful debugger observation. Check `status` and `limit` to distinguish it from a completed frame.

## Measure a local run

```sh
"$ai" bench eclipse --iterations 25 --json > target/cli-timing.json
cargo test --locked -p afterimage --test terminal
```

`bench` performs one untimed warmup and 1–1,000 measured runs. Each starts with a fresh session. The timer covers advancement to the first marker or stop. Assembly, session setup, destruction and comparison against the warmup checksum happen outside that interval. The report contains raw nanoseconds, nearest-rank median and p95, total retired count and aggregate million instructions per second. The [full benchmark suite](benchmarks/README.md) separately measures tracing overhead, retained storage, seeks and forks.
