// Exercise the public workbench as a user. These checks deliberately avoid
// observing the worker so a React-only navigation bug cannot hide behind it.
import { expect, test, type Page } from '@playwright/test'

const button = (p: Page, name: string) => p.getByRole('button', { name, exact: true })
const cursor = (p: Page) => p.getByTestId('cursor')
const eventRows = (p: Page, label: string) => p.locator('.event-row').filter({ hasText: label })
async function startTrace(p: Page) {
  await p.getByTestId('investigate').click()
  await expect(p.getByTestId('fork')).toBeVisible()
}
async function choose(p: Page, name: string) {
  await button(p, name).click()
  await expect(button(p, name)).toHaveAttribute('aria-pressed', 'true')
}
async function openPixel(p: Page, x: number, y: number) {
  const r = (await p.getByTestId('frame').boundingBox())!
  await p.mouse.click(r.x + (r.width * (x + 0.5)) / 160, r.y + (r.height * (y + 0.5)) / 100)
}
test.beforeEach(async ({ page }) => {
  await page.goto('./')
  await expect(page.getByTestId('investigate')).toBeVisible()
})

test('source and disassembly navigation preserve draft and live inspection reads pre-store bytes', async ({
  page,
}) => {
  await startTrace(page)
  await page.getByTestId('trace-event').nth(1).click()
  await expect(page.locator('.evidence')).toContainText('0x00021F38')
  await page.locator('.evidence .line button').last().click()
  const editor = page.getByLabel('Assembly source')
  await expect(editor).toBeVisible()
  await expect(page.locator('.source-map')).toContainText('L25')
  await page.locator('.source-map').click()
  await expect(page.locator('.asm-focus')).toContainText('lw')
  await button(page, 'Source').click()
  const draft = (await editor.inputValue()) + '\n# draft'
  await editor.fill(draft)
  await button(page, 'Trace').click()
  await button(page, 'Source').click()
  await expect(editor).toHaveValue(draft)
  await button(page, 'Trace').click()
  await button(page, 'Live').click()
  await openPixel(page, 97, 78)
  await expect(page.getByText(/No store has written/)).toBeVisible()
})

test('trace a register producer, fork manually, inspect differing operands and retain a third outcome', async ({
  page,
}) => {
  await startTrace(page)
  await button(page, 'State').click()
  await page.locator('.reg-grid button').nth(9).click()
  await page.getByRole('button', { name: /Trace last write/ }).click()
  await expect(cursor(page)).toHaveText('76,047')
  await expect(page.getByTestId('trace-event').first()).toContainText('Set x9 to 4')
  await page.getByTestId('trace-event').first().click()
  await page.getByRole('button', { name: /Edit x9 after/ }).click()
  await page.getByLabel('New value').fill('0')
  await button(page, 'Fork & run').click()
  await expect(page.getByTestId('changed')).toHaveText('247 pixels changed')
  await eventRows(page, 'Different result').click()
  await expect(page.locator('.event-readout')).toHaveCount(2)
  await expect(page.locator('.event-readout').first()).toContainText('49 + 4')
  await expect(page.locator('.event-readout').last()).toContainText('49 + 0')
  await eventRows(page, 'First changed frame').click()
  await expect(page.getByTestId('changed')).toHaveText('247 pixels changed')
  await button(page, 'Edit again').click()
  await page.getByTestId('fix-value').fill('1')
  await page.getByTestId('fork').click()
  await expect(page.locator('.comparison')).toBeVisible()
  await button(page, 'Branches').click()
  await expect(page.locator('.branch-row')).toHaveCount(3)
  await button(page, 'Rename Fork 2').click()
  await page.getByLabel('Branch name').fill('Alternate')
  await button(page, 'Save name').click()
  await expect(page.locator('.branch-row').last()).toContainText('Alternate')
})

test('PC breakpoint, previous byte write and reverse watch agree', async ({ page }) => {
  await button(page, 'Assembly').click()
  const address = page.getByLabel('Disassembly address')
  await address.fill('0x50')
  await address.press('Enter')
  await expect(page.locator('.asm-focus')).toContainText('sw a1')
  await button(page, 'Breakpoint 0x00050').click()
  await expect(page.getByText('1 breakpoint').first()).toBeVisible()
  await button(page, 'Reverse continue').click()
  await expect(page.locator('.asm-row.selected')).toContainText('0x00050')
  await button(page, 'Clear breaks').click()
  await button(page, 'State').click()
  await button(page, 'Memory').click()
  await page.getByLabel('Memory address').fill('0x8C484')
  await button(page, 'Watch').click()
  await button(page, 'Previous write').click()
  await expect(cursor(page)).toHaveText('79,217')
  await expect(page.getByTestId('trace-event').first()).toContainText('sw x11')
  await button(page, 'Reset').click()
  await expect(cursor(page)).toHaveText('99,068')
  await button(page, 'Reverse continue').click()
  await expect(cursor(page)).toHaveText('79,217')
})

test('Orbit branch operands, positions and the first Signal sample pair are inspectable', async ({
  page,
}) => {
  await choose(page, 'Orbit')
  await startTrace(page)
  await page.locator('.branch-shortcut').click()
  await expect(page.locator('.evidence')).toContainText('x19 = 0x00000011')
  await page.getByTestId('fork').click()
  await expect(page.getByTestId('changed')).toHaveText('207 pixels changed')
  await eventRows(page, 'Control flow').click()
  const first = page.locator('.event-readout').first()
  const second = page.locator('.event-readout').last()
  await expect(first).toContainText('fell through')
  await expect(second).toContainText('jumped')
  await eventRows(page, 'Changed output').click()
  await expect(first).toContainText('Pixel (102, 20)')
  await expect(second).toContainText('Pixel (104, 20)')
  expect(await first.innerText()).not.toEqual(await second.innerText())
  await choose(page, 'Signal')
  await startTrace(page)
  await page.locator('.expand-path').click()
  await expect(page.getByTestId('trace-event')).toHaveCount(15)
  await page.getByTestId('fork').click()
  await expect(page.getByTestId('changed')).toHaveText('2,302 samples changed')
  await eventRows(page, 'First sample difference').click()
  await expect(page.locator('.event-readout')).toHaveCount(2)
  await expect(first).toContainText('8714')
  await expect(second).toContainText('14121')
})

test('the timeline seeks during drag, zooms and resets', async ({ page }) => {
  const track = page.getByRole('slider', { name: 'Seek execution' })
  const r = (await track.boundingBox())!
  await page.mouse.move(r.x + r.width * 0.95, r.y + 20)
  await page.mouse.down()
  await page.mouse.move(r.x + r.width * 0.1, r.y + 20, { steps: 12 })
  await expect(cursor(page)).toHaveText(/9,\d{3}/)
  await expect(track).toHaveAttribute('aria-valuenow', /^9\d{3}$/)
  await page.mouse.up()
  await button(page, 'Zoom in').click()
  await expect(page.getByText('2×')).toBeVisible()
  await button(page, 'Reset').click()
  await expect(cursor(page)).toHaveText('99,068')
})

test('the complete guided chain fits a short laptop screen', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 })
  await page.evaluate(() => document.fonts.ready)
  const fits = () =>
    page.locator('.investigation').evaluate((el) => el.scrollHeight <= el.clientHeight + 1)
  await expect.poll(fits).toBe(true)
  await startTrace(page)
  await expect.poll(fits).toBe(true)
  await expect(page.getByTestId('trace-event')).toHaveCount(6)
  await expect(page.getByTestId('fork')).toBeInViewport({ ratio: 1 })
})

test('paused input and nested memory edits round-trip all four little-endian bytes', async ({
  page,
}) => {
  await button(page, 'State').click()
  await button(page, 'Input').click()
  await page.getByLabel('New value').fill('0x8070')
  await page.getByRole('checkbox').uncheck()
  await button(page, 'Fork & pause').click()
  await expect(cursor(page)).toHaveText('99,069')
  await button(page, 'State').click()
  await button(page, 'Memory').click()
  await page.getByLabel('Memory address').fill('0xFF004')
  await button(page, 'Go to address').click()
  // The first row starts at 0xff000 with a row address followed by eight bytes.
  const bytes = page.locator('.memory-row').first().locator('button')
  async function check(expected: string[]) {
    for (const [i, value] of expected.entries()) await expect(bytes.nth(5 + i)).toHaveText(value)
  }
  await check(['70', '80', '00', '00'])
  await bytes.nth(5).click()
  await page.getByRole('combobox').selectOption('4')
  await page.getByLabel('New value').fill('0xABCDEF12')
  await page.getByRole('checkbox').uncheck()
  await button(page, 'Fork & pause').click()
  await expect(cursor(page)).toHaveText('99,070')
  await button(page, 'State').click()
  await button(page, 'Memory').click()
  await check(['12', 'EF', 'CD', 'AB'])
  await button(page, 'Step backward').click()
  await expect(cursor(page)).toHaveText('99,069')
  await check(['70', '80', '00', '00'])
  await button(page, 'Step forward').click()
  await check(['12', 'EF', 'CD', 'AB'])
})

test('a local replay stays copyable without clipboard support and the mobile inspector expands', async ({
  page,
}) => {
  await page.evaluate(() => Object.defineProperty(navigator, 'clipboard', { value: undefined }))
  await button(page, 'Share').click()
  await expect(page.locator('dialog input')).toHaveValue(/^http.*\/afterimage\/#case=/)
  await button(page, 'Close').click()
  await page.setViewportSize({ width: 390, height: 844 })
  await startTrace(page)
  await button(page, 'Expand inspector').click()
  await expect(page.getByTestId('trace-event').last()).toBeInViewport()
  await page.keyboard.press('Escape')
  await expect(button(page, 'Expand inspector')).toBeVisible()
  await expect(page.getByTestId('fork')).toBeInViewport({ ratio: 1 })
})

test('a later byte write replaces only its own lane and untouched bytes stay initial', async ({
  page,
}) => {
  await button(page, 'Source').click()
  await page
    .getByLabel('Assembly source')
    .fill(
      [
        'lui t0, 0x80',
        'addi t1, zero, 21',
        'sh t1, 0(t0)',
        'addi t1, zero, 42',
        'sb t1, 1(t0)',
        'addi t1, zero, 255',
        'sb t1, 3(t0)',
        'ebreak',
      ].join('\n'),
    )
  await button(page, 'Assemble & run').click()
  await expect(page.getByLabel('Assembly source')).toBeHidden()
  await openPixel(page, 0, 0)
  const lanes = page.getByRole('region', { name: 'Byte producers' }).getByRole('button')
  await expect(lanes).toHaveCount(4)
  await expect(lanes.nth(0)).toContainText('R 0x15')
  await expect(lanes.nth(1)).toContainText('G 0x2A')
  await expect(lanes.nth(2)).toContainText('B 0x00')
  await expect(lanes.nth(2)).toContainText('Initial')
  await expect(lanes.nth(2)).toBeDisabled()
  await expect(lanes.nth(3)).toContainText('A 0xFF')
  await expect(cursor(page)).toHaveText('6')
  await lanes.nth(0).click()
  await expect(cursor(page)).toHaveText('2')
  await lanes.nth(1).click()
  await expect(cursor(page)).toHaveText('4')
  await lanes.nth(3).click()
  await expect(cursor(page)).toHaveText('6')
})

test('dismissing a broken startup link opens an inspectable default guest', async ({ page }) => {
  await page.goto('about:blank')
  await page.goto('./#case=!')
  await expect(page.getByRole('alert')).toContainText('Invalid Afterimage replay link')
  await button(page, 'Dismiss error').click()
  await startTrace(page)
  await expect(cursor(page)).toHaveText('79,217')
  expect(new URL(page.url()).hash).toBe('')
})
