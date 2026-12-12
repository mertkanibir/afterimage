// Reproducible browser capture. The only overlay is a pointer tied to actual DOM
// mouse events, since headless Chromium doesn't include the system cursor.
import { chromium } from 'playwright'
import { preview } from 'vite'
import { mkdirSync, mkdtempSync, linkSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { execFileSync } from 'node:child_process'
import assert from 'node:assert/strict'

mkdirSync('media', { recursive: true })
const temp = mkdtempSync(join(tmpdir(), 'afterimage-capture-'))
const server = await preview({
  root: 'web',
  base: '/afterimage/',
  preview: { host: '127.0.0.1', port: 4490, strictPort: true },
})
const browser = await chromium.launch()
const url = 'http://127.0.0.1:4490/afterimage/'
const fps = 24
let index = 0
try {
  const open = async (width, height, deviceScaleFactor = 1) => {
    const page = await browser.newPage({
      viewport: { width, height },
      deviceScaleFactor,
      reducedMotion: 'reduce',
    })
    await page.goto(url)
    await page.getByTestId('investigate').waitFor()
    await page.evaluate(() => document.fonts.ready)
    return page
  }
  const big = await open(1440, 900, 2)
  await big.screenshot({ path: 'media/afterimage.png' })
  await big.getByTestId('investigate').click()
  await big.getByTestId('fork').waitFor()
  await big.screenshot({ path: 'media/trace.png' })
  await big.getByTestId('fork').click()
  await big.getByTestId('changed').waitFor()
  await big.screenshot({ path: 'media/fork.png' })
  for (const [guest, expected] of [
    ['Orbit', '207 pixels changed'],
    ['Signal', '2,302 samples changed'],
  ]) {
    await big.getByRole('button', { name: guest, exact: true }).click()
    await big.getByTestId('investigate').click()
    await big.getByTestId('fork').click()
    assert.equal(await big.getByTestId('changed').innerText(), expected)
    await big.mouse.move(10, 10)
    await big.screenshot({ path: 'media/' + guest.toLowerCase() + '.png' })
  }
  await big.close()
  const small = await open(390, 844, 2)
  await small.getByTestId('investigate').click()
  await small.getByTestId('fork').waitFor()
  await small.screenshot({ path: 'media/touch.png', fullPage: true })
  await small.close()
  const social = await open(1600, 900)
  await social.screenshot({ path: 'media/social.png' })
  await social.close()
  if (!process.argv.includes('--stills')) {
    const p = await open(1440, 900)
    const get = (id) => p.getByTestId(id)
    const button = (name) => p.getByRole('button', { name, exact: true })
    const bounds = await get('frame').boundingBox()
    const target = {
      x: bounds.x + (97.5 / 160) * bounds.width,
      y: bounds.y + (78.5 / 100) * bounds.height,
    }
    const center = async (el) => {
      const b = await el.boundingBox()
      return { x: b.x + b.width * 0.5, y: b.y + b.height * 0.5 }
    }
    await p.evaluate(() => {
      const node = document.createElement('div')
      node.style.cssText =
        'position:fixed;top:0;left:0;pointer-events:none;z-index:9999;filter:drop-shadow(0 2px 2px #0009);transform:translate(-60px,-60px)'
      node.innerHTML =
        '<svg style="width:27px;height:31px" width="28" height="32" viewBox="0 0 28 32"><path fill="white" stroke="#11171a" stroke-width="1.8" stroke-linejoin="round" d="M2 2L23 19L14 20L19 29L14 31L9 21L2 27Z"/></svg>'
      document.body.append(node)
      document.addEventListener(
        'mousemove',
        (e) =>
          (node.style.transform = 'translate(' + (e.clientX - 2) + 'px,' + (e.clientY - 2) + 'px)'),
      )
      document.addEventListener('mousedown', () => (node.firstElementChild.style.scale = '.88'))
      document.addEventListener('mouseup', () => (node.firstElementChild.style.scale = '1'))
    })
    const name = (i) => join(temp, String(i).padStart(5, '0') + '.png')
    const hold = async (count = 1) => {
      const file = name(index++)
      await p.screenshot({ path: file, animations: 'disabled' })
      for (let n = 1; n < count; n++) linkSync(file, name(index++))
    }
    let from = { x: 910, y: 401 }
    const glide = async (to, count = 16) => {
      for (let i = 1; i <= count; i++) {
        const t = i / count,
          r = t * t * (3 - 2 * t)
        await p.mouse.move(from.x + (to.x - from.x) * r, from.y + (to.y - from.y) * r)
        await hold()
      }
      from = to
    }
    const click = async () => {
      await p.mouse.down()
      await hold(3)
      await p.mouse.up()
    }
    await p.mouse.move(from.x, from.y)
    await hold(25)
    await glide(target, 22)
    await click()
    await get('fork').waitFor()
    await hold(34)
    await glide(await center(get('trace-event').nth(1)), 18)
    await click()
    await p.locator('.evidence').first().waitFor()
    await hold(28)
    await glide(await center(get('fix-value')), 16)
    await click()
    await p.keyboard.press('ControlOrMeta+a')
    await p.keyboard.type('0')
    await hold(13)
    await glide(await center(get('fork')), 14)
    await click()
    await get('changed').waitFor()
    assert.match(await get('changed').innerText(), /247/)
    await hold(23)
    const splitter = p.getByRole('slider', { name: 'Split position' })
    const handle = await center(splitter)
    await glide(handle, 18)
    await p.mouse.down()
    await glide({ x: bounds.x + bounds.width * 0.86, y: handle.y }, 21)
    await hold(9)
    await glide({ x: bounds.x + bounds.width * 0.27, y: handle.y }, 35)
    await p.mouse.up()
    await hold(15)
    await glide(await center(button('Difference')), 15)
    await click()
    await hold(22)
    await glide(await center(button('Active')), 9)
    await click()
    await hold(34)
    assert(index / fps >= 12 && index / fps <= 18)
    await p.close()
    const run = (...args) =>
      execFileSync(
        'ffmpeg',
        ['-y', '-loglevel', 'error', '-framerate', String(fps), '-i', join(temp, '%05d.png'), ...args],
        { stdio: 'inherit' },
      )
    run(
      '-c:v',
      'libx264',
      '-pix_fmt',
      'yuv420p',
      '-crf',
      '16',
      '-preset',
      'medium',
      '-movflags',
      '+faststart',
      'media/demo.mp4',
    )
    run(
      '-filter_complex',
      'fps=12,scale=1088:-1:flags=lanczos,split[a][b];[a]palettegen=stats_mode=full[pal];[b][pal]paletteuse=dither=none:diff_mode=rectangle',
      '-loop',
      '0',
      'media/preview.gif',
    )
    console.log(index, 'browser frames,', index / fps, 'seconds')
  }
} finally {
  await browser.close()
  await server.close()
  rmSync(temp, { recursive: true, force: true })
}
