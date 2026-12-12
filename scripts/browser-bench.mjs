// End-to-end worker timings against the exact production artifacts. The timer
// includes serialization, native postMessage scheduling and framebuffer copies.
import { preview } from 'vite'
import { chromium } from 'playwright'
import { cpus, totalmem, platform, arch } from 'node:os'
import { readFileSync, writeFileSync } from 'node:fs'
import { createHash } from 'node:crypto'
import { execFileSync } from 'node:child_process'

const server = await preview({
  root: 'web',
  base: '/afterimage/',
  preview: { host: '127.0.0.1', port: 4488, strictPort: true },
})
const browser = await chromium.launch()
try {
  const page = await browser.newPage()
  await page.addInitScript(() => {
    const Native = Worker
    window.Worker = class extends Native {
      constructor(...args) {
        super(...args)
        window.workerUrl = args[0].toString()
      }
    }
  })
  await page.goto('http://127.0.0.1:4488/afterimage/')
  await page.getByTestId('investigate').waitFor()
  const results = await page.evaluate(async () => {
    const worker = new Worker(window.workerUrl)
    worker.postMessage({ url: new URL('engine.wasm', location.href).href })
    let id = 0,
      seed = 0x419cd31
    function next(n) {
      seed ^= seed << 13
      seed ^= seed >>> 17
      seed ^= seed << 5
      return (seed >>> 0) % n
    }
    const warmup = 5
    const summary = (raw) => {
      const sorted = raw.slice().sort((a, b) => a - b)
      const p = (q) => sorted[Math.ceil(sorted.length * q) - 1]
      return { count: raw.length, p50_ms: p(0.5), p95_ms: p(0.95), raw_ms: raw }
    }
    async function send(command) {
      return new Promise((resolve, reject) => {
        const start = performance.now()
        worker.onmessage = ({ data }) => {
          if (data.error) reject(new Error(data.error))
          else resolve({ elapsed: +(performance.now() - start).toFixed(4), state: data.state })
        }
        worker.onerror = (e) => reject(Error(e.message))
        worker.postMessage({ id: ++id, command })
      })
    }
    const boot = { op: 'load', guest: 'Eclipse' }
    let state
    for (let i = 0; i < warmup; i++) ({ state } = await send(boot))
    const hash = state.hash,
      retired = state.retired
    const loads = [],
      seeks = [],
      pixels = [],
      forks = []
    for (let n = 0; n < 25; n++) {
      const r = await send(boot)
      if (r.state.hash !== hash) throw Error('Non-repeatable guest')
      loads.push(r.elapsed)
    }
    for (let i = 0; i < 160; i++) {
      const r = await send({ op: 'seek', cursor: next(retired + 1) })
      seeks.push(r.elapsed)
    }
    await send({ op: 'reset' })
    for (let i = 0; i < 160; i++) {
      const r = await send({ op: 'inspect', x: next(160), y: next(100) })
      if (r.state.cursor + 1 !== r.state.selection.writers[0]) throw Error('Incorrect writer')
      pixels.push(r.elapsed)
    }
    for (let i = 0; i < 25; i++) {
      await send(boot)
      const r = await send({
        op: 'fork',
        cursor: state.hint.cursor,
        edit: { reg: state.hint.reg, value: state.hint.value },
      })
      if (r.state.compare.changed !== 247) throw Error('Unexpected difference count')
      forks.push(r.elapsed)
    }
    worker.terminate()
    return {
      guest: 'Eclipse',
      hash,
      retired,
      warmup,
      seed: '0x419cd31',
      random: 'xorshift32 (13,17,5)',
      boot: summary(loads),
      seek: summary(seeks),
      inspect: summary(pixels),
      fork_and_compare: summary(forks),
      end_to_end_mips: +((retired * loads.length) / loads.reduce((a, b) => a + b, 0) / 1000).toFixed(3),
    }
  })
  const raw = {
    browser: 'Chromium ' + browser.version(),
    architecture: arch(),
    os: platform(),
    cpu: cpus()[0].model,
    memory_bytes: totalmem(),
    rustc: execFileSync('rustc', ['--version'], { encoding: 'utf8' }).trim(),
    profile: 'cargo release, wasm32-unknown-unknown, Vite production',
    wasm_sha256: createHash('sha256').update(readFileSync('web/dist/engine.wasm')).digest('hex'),
    method:
      'performance.now, round trip through production worker including state and RGBA transfer, excluding React and paint',
    ...results,
  }
  writeFileSync(process.argv[2] ?? 'docs/benchmarks/browser.json', JSON.stringify(raw, null, 2) + '\n')
  if (!process.argv[2]) {
    const doc = 'docs/benchmarks/browser.md'
    const rows = [
      ['Assemble, boot and present', raw.boot],
      ['Random seek', raw.seek],
      ['Inspect one reference pixel', raw.inspect],
      ['Fork, execute and compare', raw.fork_and_compare],
    ].map(
      ([label, r]) =>
        '| ' +
        label +
        ' | ' +
        r.count +
        ' | ' +
        r.p50_ms.toFixed(1) +
        ' ms | ' +
        r.p95_ms.toFixed(1) +
        ' ms |',
    )
    const block = [
      '<!-- results -->',
      'On ' +
        raw.cpu +
        ' (' +
        raw.architecture +
        ', ' +
        raw.memory_bytes / 2 ** 30 +
        ' GiB), ' +
        raw.browser +
        ' delivered **' +
        raw.end_to_end_mips.toFixed(2) +
        ' million guest instructions per second** across the timed boot requests. This is aggregate throughput with recording enabled.',
      '',
      '| Request | Trials | Median | p95 |',
      '| --- | ---: | ---: | ---: |',
      ...rows,
      '<!-- end-results -->',
    ].join('\n')
    writeFileSync(
      doc,
      readFileSync(doc, 'utf8').replace(/<!-- results -->[\s\S]*?<!-- end-results -->/, block),
    )
  }
  console.log('MIPS', results.end_to_end_mips)
  for (const key of ['boot', 'seek', 'inspect', 'fork_and_compare']) {
    const { count, p50_ms, p95_ms } = results[key]
    console.log(key, count, p50_ms, p95_ms)
  }
} finally {
  await browser.close()
  await server.close()
}
