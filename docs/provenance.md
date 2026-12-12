# Source, assets and notices

Afterimage is a standalone local project. No project license has been chosen. A public release needs an explicit licensing decision from the owner. The notices below apply to their respective components.

## Guest art and audio

The [scenery generator](../scripts/art.mjs) builds original indexed artwork from geometric primitives, seeded noise and a small color table. It writes [Eclipse spans](../guests/eclipse.rle) and [Orbit spans](../guests/orbit.rle) and regenerates the palette declarations at the bottom of both assembly files. Each run is a length byte and an intensity byte. A zero length ends the stream. These assets contain no execution records, paired outcomes or RGBA frames.

The [Eclipse guest](../guests/eclipse.s) expands the spans, calculates palette offsets, loads the colors and stores every displayed word. The subsequent ripple uses the guest frame counter. The [Orbit guest](../guests/orbit.s) paints a static sky, integrates Q8.8 positions and draws its trajectory. Its initial conditions and impulse threshold live in the assembly. [Signal](../guests/signal.s) generates its own waveform from eight frequency increments and a triangle oscillator. There are no recorded instruments or external audio samples.

The [freestanding example](../guests/prism.rs) is built from the included Rust source and [linker script](../guests/prism.ld). The [blind guest](../crates/engine/tests/fixtures/relocated.s) was authored independently of the Eclipse renderer. It exercises generic assembly and inspection without a lesson hint.

The offset-frame [mark](../web/public/mark.svg), [architecture drawing](architecture.svg), benchmark charts and documentation illustrations belong to this project. The [capture script](../scripts/capture.mjs) uses Chromium to exercise the production workbench. A pointer following real mouse events makes the headless cursor visible. The video and looping GIF combine captured browser frames with explicit dwell times. Playback duration is an editorial choice and does not measure execution speed.

## Software

The browser contains React, React DOM and Scheduler under MIT, Lucide React under its bundled ISC and inherited icon notices, and locally served Geist and Geist Mono variable fonts distributed via Fontsource under the SIL Open Font License. No Google Fonts request or external CDN is used. [The exact notices](../web/public/THIRD-PARTY.txt) are generated from resolved package files and copied into the static distribution.

The native engine and Wasm crate use Serde and serde_json. Their Rust dependency graph and the JavaScript build/test tools are pinned in [Cargo.lock](../Cargo.lock) and [package-lock.json](../package-lock.json). The [notice generator](../scripts/notices.mjs) copies MIT terms and the additional Unicode notice for unicode-ident. Rust's standard library and toolchain are distributed under their [upstream terms](https://github.com/rust-lang/rust/blob/master/COPYRIGHT). Vite, TypeScript, Playwright, axe-core, Prettier, FFmpeg, Python, LLVM and QEMU are development or verification tools. Their executables are not bundled in the web app.

To review or regenerate, run `npm ci`, `cargo fetch --locked`, then `node scripts/notices.mjs`. Run `node scripts/art.mjs` from the repository root to regenerate the scenery and palette data. Save any intentional palette changes first.
