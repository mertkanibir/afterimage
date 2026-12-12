// Production black-box tests. Observe messages at the actual worker boundary
// without shipping debug globals, then independently read back the visible canvas.
import { test, expect, type Page } from '@playwright/test'
import { execFileSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import AxeBuilder from '@axe-core/playwright'
import type { State } from '../web/src/protocol'

declare global {
  interface Window {
    observed: State
    audioStarted: number
  }
}
const cli = (...args: string[]) =>
  JSON.parse(
    execFileSync(resolve('target/release/afterimage'), [...args, '--json'], { encoding: 'utf8' }),
  )
const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true })
const frame = (page: Page) => page.getByTestId('frame')
const cursor = (page: Page) => page.getByTestId('cursor')
const view = (page: Page) =>
  page.evaluate(() => ({
    cursor: window.observed.cursor,
    hash: window.observed.hash,
    guest: window.observed.guest,
    branch: window.observed.branch,
    selection: window.observed.selection,
    pc: window.observed.pc,
    hint: window.observed.hint,
    comparison: window.observed.compare?.divergence,
    paired: window.observed.compare?.matched,
    trace: window.observed.trace.map((t) => [t.id, t.pc, t.mem?.addr, t.after, t.line]),
  }))
const rendered = async (page: Page) =>
  Buffer.from(
    await frame(page).evaluate((el: HTMLCanvasElement) =>
      Array.from(el.getContext('2d')!.getImageData(0, 0, 160, 100).data),
    ),
  )
async function clickPixel(page: Page, x: number, y: number) {
  const r = (await frame(page).boundingBox())!
  await page.mouse.click(r.x + (r.width * (x + 0.5)) / 160, r.y + (r.height * (y + 0.5)) / 100)
}
const byTest = (page: Page, id: string) => page.getByTestId(id)
async function investigate(page: Page) {
  await byTest(page, 'investigate').click()
  await expect(byTest(page, 'fork')).toBeVisible()
}
async function repair(page: Page) {
  await investigate(page)
  await byTest(page, 'fork').click()
  await expect(byTest(page, 'changed')).toBeVisible()
}
const errors = new WeakMap<Page, string[]>()
test.beforeEach(async ({ page }) => {
  const list: string[] = []
  errors.set(page, list)
  page.on('pageerror', (e) => list.push(e.message))
  page.on('console', (m) => {
    if (m.type() === 'error') list.push(m.text())
  })
  page.on('request', (r) => {
    if (
      !r.url().startsWith('http://127.0.0.1:') &&
      !r.url().startsWith('blob:') &&
      !r.url().startsWith('data:')
    )
      list.push('unexpected request ' + r.url())
  })
  await page.addInitScript(() => {
    const Original = window.Worker
    window.Worker = class extends Original {
      constructor(url: URL | string, options?: WorkerOptions) {
        super(url, options)
        this.addEventListener('message', (e) => {
          if (e.data.state) window.observed = e.data.state
        })
      }
    }
    window.audioStarted = 0
    if (window.AudioContext) {
      const Native = window.AudioContext
      window.AudioContext = class extends Native {
        constructor(...args: ConstructorParameters<typeof Native>) {
          super(...args)
          window.audioStarted++
        }
      }
    }
  })
  await page.goto('./')
  await expect(byTest(page, 'investigate')).toBeVisible()
})
test.afterEach(async ({ page }) => {
  expect(errors.get(page)).toEqual([])
})

test('native and Wasm agree on every displayed byte, dynamic edges and edit', async ({
  page,
}, info) => {
  const output = info.outputPath('output.rgba')
  const mask = info.outputPath('mask.rgba')
  const run = cli('run', 'eclipse', '--rgba', output)
  expect((await view(page)).hash).toBe(run.hash)
  expect((await rendered(page)).equals(readFileSync(output))).toBeTruthy()
  const point = cli('pixel', 'eclipse', '97', '78')
  await clickPixel(page, 97, 78)
  await expect(byTest(page, 'fork')).toBeVisible()
  const state = await view(page)
  expect(state.hash).toBe(point.hash)
  expect(state.cursor).toBe(point.selection.writers[0] - 1)
  expect(state.pc).toBe(point.trace[0].pc)
  expect(state.trace).toEqual(point.trace.map((t: any) => [t.id, t.pc, t.mem?.addr, t.after, t.line]))
  expect(state.trace[0][2]).toBe(0x8c484)
  expect(state.trace.at(-1)?.[3]).toBe(4)
  expect((await rendered(page)).equals(readFileSync(output))).toBeTruthy()
  await button(page, 'Live').click()
  expect((await rendered(page)).subarray(0xc484, 0xc488).toString('hex')).toBe('00000000')
  await button(page, 'Reference').click()
  await byTest(page, 'trace-event').nth(1).click()
  await expect(cursor(page)).toHaveText((point.trace[1].id - 1).toLocaleString('en-US'))
  await expect(page.getByText(/palette entry 55/).first()).toBeVisible()
  await byTest(page, 'fix-value').fill('0x100000000')
  await byTest(page, 'fork').click()
  await expect(page.getByRole('alert')).toBeVisible()
  expect((await view(page)).branch).toBe(0)
  await byTest(page, 'fix-value').fill('0x0')
  await byTest(page, 'fork').click()
  await expect(byTest(page, 'changed')).toHaveText('247 pixels changed')
  const fixed = cli('compare', 'eclipse', '--rgba', output, '--mask', mask)
  expect((await view(page)).hash).toBe(fixed.hash)
  expect((await view(page)).comparison).toEqual(fixed.compare.divergence)
  await button(page, 'Difference').click()
  expect((await rendered(page)).equals(readFileSync(mask))).toBeTruthy()
  await button(page, 'Active').click()
  expect((await rendered(page)).equals(readFileSync(output))).toBeTruthy()
  await button(page, 'Split').click()
  const slider = page.getByRole('slider', { name: 'Split position' })
  await slider.focus()
  await page.keyboard.press('Home')
  expect((await rendered(page)).equals(readFileSync(output))).toBeTruthy()
  await page.keyboard.press('End')
  expect((await rendered(page)).subarray(0xc484, 0xc488).toString('hex')).toBe('ff84ceff')
  await clickPixel(page, 97, 78)
  await expect(page.locator('.write-tags button')).toHaveCount(2)
  expect((await view(page)).branch).toBe(0)
  await page.locator('.write-tags button').last().click()
  await expect.poll(async () => (await view(page)).branch).toBe(1)
  await button(page, 'Back to comparison').click()
  await button(page, 'Continue').click()
  await expect.poll(async () => page.evaluate(() => window.observed.markers.length)).toBe(2)
  expect((await view(page)).paired).toBe(true)
  await button(page, 'Branches').click()
  await button(page, 'Switch').click()
  await expect(byTest(page, 'changed')).toHaveCount(0)
  expect((await view(page)).branch).toBe(0)
  await button(page, 'Reset').click()
  await expect
    .poll(async () => (await view(page)).hash)
    .toBe(cli('run', 'eclipse', '--frames', '2').hash)
})

test('portable replay file and a local fragment both reproduce the fork', async ({
  page,
  browserName,
  context,
}, info) => {
  await repair(page)
  const fixed = await view(page)
  await button(page, 'Files and runs').click()
  const downloaded = page.waitForEvent('download')
  await button(page, 'Export replay').click()
  const path = info.outputPath('branch.json')
  await (await downloaded).saveAs(path)
  expect(cli('replay', path).hash).toBe(fixed.hash)
  await button(page, 'Close').click()
  await button(page, 'Reset').click()
  await expect(byTest(page, 'investigate')).toBeVisible()
  await page.locator('input[type=file]').setInputFiles(path)
  await expect(byTest(page, 'changed')).toHaveText('247 pixels changed')
  expect((await view(page)).hash).toBe(fixed.hash)
  if (browserName === 'chromium') {
    await context.grantPermissions(['clipboard-read', 'clipboard-write'])
    await button(page, 'Share').click()
    await expect(page.getByText('Replay link copied')).toBeVisible()
    const url = await page.evaluate(() => navigator.clipboard.readText())
    expect(url).toContain('/afterimage/#case=')
    await page.goto('about:blank')
    await page.goto(url)
    await expect(byTest(page, 'changed')).toHaveText('247 pixels changed')
    expect((await view(page)).hash).toBe(fixed.hash)
  }
})

test('Orbit takes a different branch and Signal has deterministic PCM, no autoplay', async ({
  page,
}, info) => {
  for (const guest of ['Orbit', 'Signal']) {
    await button(page, guest).click()
    await expect.poll(async () => (await view(page)).guest).toBe(guest)
    expect((await view(page)).hash).toBe(cli('run', guest).hash)
    await repair(page)
    const after = await view(page)
    const path = info.outputPath('samples.raw')
    const native = cli('compare', guest, '--pcm', path)
    expect(after.hash).toBe(native.hash)
    expect(after.comparison).toEqual(native.compare.divergence)
    expect(after.comparison?.control).toBeTruthy()
    if (guest === 'Orbit') {
      await expect(byTest(page, 'changed')).toHaveText('207 pixels changed')
      expect(after.comparison?.control_pc).toBe(0x84)
    } else {
      expect(after.comparison?.sample).toBe(1793)
      const pcm = Int16Array.from(await page.evaluate(() => window.observed.samples))
      expect(Buffer.from(pcm.buffer).equals(readFileSync(path))).toBeTruthy()
      await expect(byTest(page, 'changed')).toHaveText('2,302 samples changed')
      expect(await page.evaluate(() => window.audioStarted)).toBe(0)
      await page.locator('.audio button').last().click()
      await expect.poll(async () => page.evaluate(() => window.audioStarted)).toBe(1)
      await button(page, 'Difference').click()
    }
  }
})

test('unseen assembly follows relocated stores, handles invalid source and preserves earlier run', async ({
  page,
}) => {
  await button(page, 'Source').click()
  const text = page.getByLabel('Assembly source')
  await text.fill('not_a_real_op x0')
  await page.keyboard.press('ArrowLeft')
  expect((await view(page)).cursor).toBe(99068)
  await button(page, 'Assemble & run').click()
  await expect(page.getByRole('alert')).toContainText(/line 1/i)
  const fixture = 'crates/engine/tests/fixtures/relocated.s'
  await text.fill(readFileSync(fixture, 'utf8'))
  await button(page, 'Assemble & run').click()
  await expect.poll(async () => (await view(page)).guest).toBe('Custom')
  await expect(byTest(page, 'investigate')).toHaveCount(0)
  await clickPixel(page, 31, 24)
  await expect(page.getByText('Pixel (31, 24)')).toBeVisible()
  const s = await view(page)
  expect(s.pc).toBe(0x4d4)
  expect(s.hash).toBe(cli('pixel', fixture, '31', '24').hash)
  expect(s.trace[0][2]).toBe(0x83c7c)
  await clickPixel(page, 97, 78)
  await expect.poll(async () => (await view(page)).pc).not.toBe(s.pc)
  expect((await view(page)).hash).toBe(cli('pixel', fixture, '97', '78').hash)
  await button(page, 'Files and runs').click()
  await page
    .getByRole('button', { name: /Eclipse ·/ })
    .first()
    .click()
  await expect(byTest(page, 'investigate')).toBeVisible()
})

test('dragging an ELF loads the exact freestanding Rust image and traps recover locally', async ({
  page,
}) => {
  const data = await page.evaluateHandle(
    (bytes) => {
      const dt = new DataTransfer()
      dt.items.add(new File([new Uint8Array(bytes)], 'prism.elf'))
      return dt
    },
    Array.from(readFileSync('guests/prism.elf')),
  )
  await page.locator('main').dispatchEvent('drop', { dataTransfer: data })
  await expect.poll(async () => (await view(page)).guest).toBe('ELF')
  expect((await view(page)).hash).toBe(cli('run', 'guests/prism.elf').hash)
  await clickPixel(page, 119, 88)
  await expect
    .poll(async () => (await view(page)).hash)
    .toBe(cli('pixel', 'guests/prism.elf', '119', '88').hash)
  await page.locator('input[type=file]').setInputFiles({
    name: 'bad.elf',
    mimeType: 'application/octet-stream',
    buffer: Buffer.from([127, 69, 76, 70]),
  })
  await expect(page.getByRole('alert')).toBeVisible()
  expect((await view(page)).guest).toBe('ELF')
  await button(page, 'Eclipse').click()
  await expect(byTest(page, 'investigate')).toBeVisible()
})

test('keyboard steps reverse exactly and transport can interrupt playback', async ({ page }) => {
  const initial = await view(page)
  await page.keyboard.press('ArrowLeft')
  await expect(cursor(page)).toHaveText('99,067')
  await page.keyboard.press('ArrowRight')
  await expect(cursor(page)).toHaveText('99,068')
  expect((await view(page)).hash).toBe(initial.hash)
  await page.keyboard.press('?')
  await expect(page.getByRole('dialog')).toBeVisible()
  await page.keyboard.press('Escape')
  await frame(page).focus()
  await page.keyboard.press('Enter')
  await expect(byTest(page, 'fork')).toBeVisible()
  await button(page, 'Reset').click()
  await button(page, 'Run').click()
  await expect.poll(async () => (await view(page)).cursor).toBeGreaterThan(initial.cursor)
  await button(page, 'Pause').click()
  await expect(button(page, 'Run')).toBeVisible()
})

test('WCAG A and AA scan of the introduction, trace and comparison', async ({ page }) => {
  for (const phase of ['opening', 'trace', 'comparison']) {
    if (phase === 'trace') await investigate(page)
    if (phase === 'comparison') {
      await byTest(page, 'fork').click()
      await expect(byTest(page, 'changed')).toBeVisible()
    }
    const result = await new AxeBuilder({ page })
      .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'])
      .analyze()
    const findings = result.violations.map((v) => ({
      rule: v.id,
      impact: v.impact,
      details: v.nodes.slice(0, 4).map((n) => [n.target, n.failureSummary]),
    }))
    expect.soft(findings, phase).toEqual([])
  }
})

test.describe('small touch screen', () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, deviceScaleFactor: 3 })
  test('scaled texel and repair stay reachable at high DPR', async ({ page }) => {
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390)
    const r = (await frame(page).boundingBox())!
    await page.touchscreen.tap(r.x + (r.width * 97.5) / 160, r.y + (r.height * 78.5) / 100)
    await expect(byTest(page, 'fork')).toBeVisible()
    expect((await view(page)).selection).toMatchObject({ x: 97, y: 78 })
    await byTest(page, 'fork').tap()
    await expect(byTest(page, 'changed')).toHaveText('247 pixels changed')
    await button(page, 'Difference').tap()
    await expect(button(page, 'Difference')).toHaveAttribute('aria-pressed', 'true')
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390)
  })
})

test('a peer that halts before drawing leaves an unmatched output', async ({ page }, info) => {
  const source = info.outputPath('halt.s')
  const file = info.outputPath('halt.json')
  writeFileSync(
    source,
    ['bnez s1, exit', 'lui t0, 0x80', 'li t1, 1', 'sw t1, 0(t0)', 'exit:', 'ebreak'].join('\n'),
  )
  const result = cli('compare', source, '--at', '0', '--reg', 'x9', '--value', '1', '--save', file)
  expect(result.compare.divergence.unmatched_output_event).toBe(4)
  await page.locator('input[type=file]').setInputFiles(file)
  await expect(page.locator('.event-readout')).toContainText('Unmatched output')
  await expect(page.locator('.event-readout')).toContainText('Original #4')
  await expect(page.getByText('Unmatched frame markers')).toBeVisible()
})

test('short phone returns to the compared frame after a scroll to the fork button', async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 568 })
  await investigate(page)
  await byTest(page, 'fork').click()
  await expect(byTest(page, 'changed')).toHaveText('247 pixels changed')
  await expect(frame(page)).toBeInViewport({ ratio: 0.99 })
})
