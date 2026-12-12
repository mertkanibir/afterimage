# Browser measurements

The [production worker harness](../../scripts/browser-bench.mjs) measures a message round trip. Each reply includes the debugger state and two or four 64,000-byte RGBA buffers. The timer includes worker scheduling, JSON handling, the machine checksum and buffer transfer. It excludes React layout, canvas painting, browser startup, network fetch and compilation of the Wasm module.

Run `npm run build`, then `npm run bench:browser`. A loopback server serves the production subpath. The script opens Chromium and instantiates the exact Vite worker bundle. Five complete boots warm that worker. Each measured load assembles Eclipse, constructs a fresh machine and recorder, and executes 99,068 instructions through the first presentation marker. The harness checks the checksum after every boot, checks each writer position and verifies the 247-pixel count after every edit.

The random generator is xorshift32 with shifts 13, 17 and 5 and initial seed `0x419cd31`. It chooses 160 uniform-modulo event positions followed by 160 pixel coordinates. A reset restores the completed frame before the first pixel query. Fork timing includes re-executing the corrected suffix, comparing both runs and returning the difference mask. Each timed fork starts after a separate untimed reset to a new machine. The clock is `performance.now()` with browser-dependent precision. Percentiles use nearest rank.

<!-- results -->
On Apple M1 Pro (arm64, 16 GiB), Chromium 160.0.8195.19 delivered **9.91 million guest instructions per second** across the timed boot requests. This is aggregate throughput with recording enabled.

| Request | Trials | Median | p95 |
| --- | ---: | ---: | ---: |
| Assemble, boot and present | 25 | 9.9 ms | 10.5 ms |
| Random seek | 160 | 1.9 ms | 2.9 ms |
| Inspect one reference pixel | 160 | 2.1 ms | 3.1 ms |
| Fork, execute and compare | 25 | 5.4 ms | 7.2 ms |
<!-- end-results -->

See [the raw timing vectors](browser.json) for every observation, the browser version, CPU, compiler and Wasm SHA-256. The [native benchmark](README.md) isolates interpreter and recorder costs. Its scope differs from the end-to-end worker measurement.
