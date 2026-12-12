# Native measurements

The first frame of [Eclipse](../../guests/eclipse.s) took **99,068 guest instructions** through its first presentation store. Both benchmark variants reached machine checksum `93dba2adedddaae8`. The recorded run took 2.545 ms at the median, including operand tracking, byte-level writers and periodic checkpoints.

These are local Rust engine measurements. Each time excludes source assembly, machine construction, JSON, rendering and thread communication. The [benchmark](../../crates/engine/examples/perf.rs) checks the final CPU, registers, status and every RAM byte against plain execution before accepting any throughput sample.

![Short checkpoint intervals reduce median random seek time and use more memory](seek.svg)

## Reproduce

Run from the repository root. The quick command measures the current engine. The paired command copies the Cargo sources and guests into a fresh temporary directory, restores the older tail-copy implementation there, benchmarks it, reverses the patch and benchmarks current code. It rejects inconsistent guest checksums, instruction counts, fork positions, seeds, compilers and profiles. It requires Git, Cargo and Python 3.10 or later with only the standard library.

```sh
mkdir -p target
cargo run --locked --release -p engine --example perf > target/local-native.json

python3 docs/benchmarks/reproduce.py target/history-bench
python3 docs/benchmarks/chart.py target/history-bench
```

The raw [current](native.json) and [copy-tail](native-before.json) measurements include timing vectors, cursor positions, warmups, memory estimates and compiler metadata. The [reverse patch](copy-tail.patch) isolates the old allocation strategy without adding a second execution path to the library.

## Protocol

Measurements used one Apple M1 Pro machine with 8 CPU cores and 16 GiB RAM, macOS 27.3, aarch64, Rust 1.100.1 and Cargo release optimizations with thin LTO and one code generation unit. Each run was single-threaded, without processor affinity or frequency locking. The machine also ran other development tasks. Cross-machine comparisons and very small differences are sensitive to scheduling.

All durations use `std::time::Instant` with integer nanoseconds. Timing medians and p95 use the nearest-rank definition. The median allocation increase averages the two middle values from eight sessions. The xorshift32 generator starts at `0x98f5470d`. Random seeks and pixel queries use modulo reduction over the available cursor or pixel range. Durations include the elapsed-time read. An empty timer probe measured 0 ns at the median and 42 ns at p95.

| Operation | Warmup | Timed samples | Median | p95 |
| --- | ---: | ---: | ---: | ---: |
| Plain RV32IM frame | 4 | 25 | 1.272 ms | 1.454 ms |
| Recorded frame | 4 | 25 | 2.545 ms | 3.238 ms |
| Random seek, 4,096-event spacing | 64 | 512 | 12.459 µs | 22.666 µs |
| Four-byte pixel query and short slice | 256 | 2,048 | 0.709 µs | 1.000 µs |
| 128 four-byte writer lookups, batched | 256 | 2,048 | 0.334 µs | 1.041 µs |
| 128 immediate dependency lists, batched | 256 | 2,048 | 14.917 µs | 19.916 µs |
| Register fork at historical cursor | 4 per run | 384 | 0.375 µs | 1.500 µs |

Plain and recorded runs alternate execution order. Dividing the instruction count by median elapsed time gives **77.91 million instructions/s plain** and **38.93 million instructions/s recorded**. Recording took 2.001 times as long as the plain interpreter. The CPU returns a validated effect in both cases.

The individual pixel query takes the latest writer among four framebuffer bytes, then asks for up to six successive dependency lists, following the first data edge. This matches a short unassisted investigation. It excludes the separate seek and UI formatting. The two batch rows report the duration of **all 128 operations** to avoid measuring isolated sub-tick lookups.

## What changed at a fork

The first implementation shared complete blocks of 512 events. Forking halfway through a block copied its partial tail and could immediately reallocate that copy on the next append. The new [block representation](../../crates/engine/src/history.rs) keeps a link to that tail, stores the cut position and appends only the new events. A lookup may walk a short chain when several branches split inside the same block.

| Measurement | Copied partial tail | Shared partial tail |
| --- | ---: | ---: |
| Median fork time | 1,709 ns | 375 ns |
| p95 fork time | 4,583 ns | 1,500 ns |
| Median additional capacity across 52 forks | 2,523,244 B | 74,312 B |
| Original recording before forks | 15,896,392 B | 15,899,496 B |

Eight independent sessions each made 52 register edits at seeded historical positions on the original branch. Each new branch retained its single edit. Timing starts after the seek and ends before switching back. The first four timings per session are warmups, leaving 384 observations. The allocation row takes the median of the eight increases after all 52 edits, including warmups. It measures the incremental cost of edit-only forks. Re-executed tails consume their own storage.

On this workload the shared representation reduced incremental capacity by **97.05%** and added 3,104 bytes to the original recording. Single-branch seek latency also varied. The 4,096-event median moved from 11.750 to 12.459 µs across the two runs.

## Where memory goes

At the default interval the engine retained 25 checkpoints, including reset. The 100-byte event payload accounts for most of the history. The [allocation estimator](../../crates/engine/src/history.rs) counts reserved vector capacity, shared object headers, 95 distinct snapshot pages and page-reference tables. It counts shared objects once. Allocator bookkeeping, fragmentation, temporary buffers, browser state and the session's derived indexes are outside this estimate.

| Component | Bytes |
| --- | ---: |
| Live CPU, RAM, flat producer index and page references | 5,252,544 |
| Event blocks and branch metadata | 9,945,776 |
| Checkpoints and pages | 701,176 |
| **Total retained by the recorder** | **15,899,496** |

The recorder held **15.16 MiB**, or **107.47 bytes per instruction** when accounting for event and checkpoint storage above the fixed live state. The same 512 random cursor destinations were used at every spacing. The last row sets the interval beyond this guest's first frame.

| Interval in events | Checkpoint storage | Median seek | p95 seek |
| ---: | ---: | ---: | ---: |
| 512 | 2.866 MiB | 4.750 µs | 9.042 µs |
| 1,024 | 1.602 MiB | 5.666 µs | 10.917 µs |
| 2,048 | 0.977 MiB | 8.042 µs | 13.750 µs |
| **4,096** | **0.669 MiB** | **12.459 µs** | **22.666 µs** |
| 8,192 | 0.512 MiB | 22.333 µs | 60.250 µs |
| 16,384 | 0.434 MiB | 35.917 µs | 72.167 µs |
| Initial only | 0.057 MiB | 167.833 µs | 540.000 µs |

The default spends about 0.61 MiB above the initial checkpoint and cuts median seek time by a factor of 13.5 in this run. The smallest tested interval saves another 7.7 µs at the median for about 2.2 MiB more. Guests that repeatedly dirty many unrelated pages will have a different cost curve. See the [history model](../history.md) for the page budget and fallback behavior.

## Shared output indexes

The session maintains sorted logs for stores, frame boundaries and samples. To test branch sharing under a much denser workload than Eclipse, the [storage regression](../../crates/engine/src/history/output_log.rs) constructs two indexes with 249,990 write IDs and an equal number of signed sample entries. It forks 63 children at the same position, measures the shared representation and then appends a distinct sample to each child.

| Storage across 64 branches on a 64-bit host | Bytes |
| --- | ---: |
| Lower bound for copied payloads alone | 383,984,640 |
| Shared chunks, before appending | 6,295,872 |
| Shared chunks, after one append per child | 6,706,128 |

The baseline is arithmetic using the native widths of `usize` and `(usize, i16)`. The shared estimates use allocated capacities and deduplicate chunks by pointer identity. They cover the two indexes only. The [raw result](output-log.json) can be reproduced with the following test.

```sh
cargo test --locked -p engine --lib shared_prefix_storage -- --nocapture
```

A separate [guest-level test](../../crates/engine/tests/host_review.rs) cuts across chunk boundaries and compares serialized samples, markers and all 256 activity bins against a direct scan of actual events.
