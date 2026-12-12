// Original 160x100 indexed scenery. Run once with Node to regenerate the
// horizontal spans consumed by the two guest decoders. No output frames.
import { readFileSync, writeFileSync } from 'node:fs'

const check = process.argv.includes('--check')
function emit(path, data) {
  if (!check) return writeFileSync(path, data)
  if (!readFileSync(path).equals(Buffer.from(data))) {
    throw new Error(path + ' does not match the generated artwork. Review changes before regenerating.')
  }
}
const WIDTH = 160,
  HEIGHT = 100
const tiles = new Uint8Array(WIDTH * HEIGHT)
let seed = 131071
function random() {
  seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0
  return seed / 4294967296
}
const { floor, round, abs, hypot, min, max, sin, cos, atan2 } = Math
function dot(x, y, c) {
  x = round(x)
  y = round(y)
  if (x >= 0 && x < WIDTH && y >= 0 && y < HEIGHT) tiles[y * WIDTH + x] = c
}
function bar(x, y, w, h, c) {
  for (let i = 0; i < w; i++) for (let j = 0; j < h; j++) dot(x + i, y + j, c)
}
function line(x, y, u, v, c) {
  const n = hypot(x - u, y - v)
  for (let i = 0; i <= n; i += 0.45) dot(x + ((u - x) * i) / n, y + ((v - y) * i) / n, c)
}
function stars(count, high) {
  for (let i = 0; i < count; i++) {
    const x = random() * 160,
      y = random() * high
    if (i % 27 === 0) {
      bar(x - 1, y, 3, 1, 26)
      bar(x, y - 1, 1, 3, 26)
      dot(x, y, 17)
    } else dot(x, y, [27, 26, 25, 9, 5][i % 5])
  }
}
function encode(name) {
  const out = []
  for (let i = 0; i < tiles.length;) {
    let n = 1
    while (n < 255 && tiles[i + n] === tiles[i]) n++
    out.push(n, tiles[i])
    i += n
  }
  out.push(0, 0)
  emit('guests/' + name + '.rle', Uint8Array.from(out))
  console.log(name, out.length, 'bytes')
}
const palette = [
  '060c18',
  '091327',
  '0e1c33',
  '102744',
  '163752',
  '20506a',
  '32728a',
  '5297a2', // 0
  '77b4b4',
  'aacbbd',
  'e0d5ad',
  'f1b77b',
  'e99159',
  'ee7439',
  'ff9442',
  'ffc36d', // 8
  'ffeda7',
  'fffbe8',
  '251b2c',
  '503047',
  '944351',
  'd16549',
  'fca857',
  'ffde80', // 16
  '102639',
  '284e62',
  '5b9eae',
  '96e0db',
  'd7f4df',
  '277582',
  '163e53',
  '0e2839', // 24
  '090f1c',
  '172639',
  '28344a',
  '37445d',
  '54546c',
  '746376',
  'ad7d7b',
  'e59774', // 32
  '091929',
  '0d2439',
  '13334a',
  '19465b',
  '276078',
  '448c99',
  '76b2af',
  'bae0c8', // 40
  'b15d52',
  'ef8d51',
  'ffbf60',
  'fff2ad',
  'bf136a',
  'f10b90',
  'ff2ca2',
  'ff84ce',
]
const C = 97,
  T = 29
for (let y = 0; y < 66; y++)
  for (let x = 0; x < 160; x++) {
    const d = hypot(x - C, y - T),
      a = atan2(y - T, x - C)
    let c = min(11, floor((y + 3 + sin(x * 0.13) + random() * 1.8) / 5.1))
    if (d < 46 && c > 3) c += 1
    if (d < 34 && c >= 5) c += 1
    if (d < 28 && c >= 6) c += 1
    if (d < 25 && c >= 7) c += 1
    if (c > 11) c = 11
    if (y > 54) c = 12
    dot(x, y, c)
  }
stars(136, 39)
// High cirrus streaks, stepped tails
for (let i = 0; i < 24; i++) {
  const x = random() * 160,
    y = 24 + random() * 28
  const c = y < 34 ? 5 : y < 43 ? 8 : 10
  let w = floor(random() * 19)
  bar(x, y, w, 1, c)
  if (w > 10) bar(x + 4, y - 1, w / 2, 1, c)
}
for (const [x, y] of [
  [6, 22],
  [58, 13],
  [129, 9],
]) {
  line(x, y, x + 10, y - 4, 6)
  line(x, y, x + 4, y - 1.5, 9)
  dot(x, y, 17)
}
// Fire-dark corona and a pearl of light on its rim.
for (let y = 0; y < 56; y++)
  for (let x = 60; x < 135; x++) {
    let dx = x - C,
      dy = y - T,
      d = hypot(dx, dy),
      a = atan2(dy, dx)
    let rays = sin(13 * a) * 0.6 + cos(23 * a) * 0.8 + cos(41 * a) * 0.65 + random() * 0.7
    if (d < 21 + rays * 1.7) dot(x, y, 11)
    if (d < 19.8 + rays) dot(x, y, 14)
    if (d < 18.75 + rays * 0.42) dot(x, y, 15)
    if (d < 17.9 + rays * 0.23) dot(x, y, 16)
    if (d < 17.3) dot(x, y, 17)
    if (d < 15.9) dot(x, y, 18)
    if (d < 15.4) dot(x, y, 0)
    if (d < 14.2) dot(x, y, 1)
  }
for (let i = -4; i <= 9; i++) {
  dot(C + 14 + i, T - 10, abs(i) < 4 ? 17 : 16)
  if (i > -4 && i < 6) dot(C + 14, T - 10 - i, 17)
}
bar(110, 18, 3, 3, 17)
dot(115, 16, 17)
dot(116, 15, 17)
// Distant mountains with faces catching the last sunlight.
function ridge(points, base, shade, highlight, grain = 1.4) {
  for (let i = 1; i < points.length; i++) {
    const [a, b] = points[i - 1],
      [u, v] = points[i]
    for (let x = a; x < u; x++) {
      const y = round(b + ((v - b) * (x - a)) / (u - a) + random() * grain)
      bar(x, y, 1, 66 - y, base)
      if ((v - b) * (x - C) > 0) {
        const n = round(random() * 4) + 1
        bar(x, y, 1, n, shade)
        if (n > 2 && random() > 0.28) dot(x, y, highlight)
      }
    }
  }
}
ridge(
  [
    [0, 39],
    [16, 46],
    [32, 41],
    [42, 47],
    [51, 43],
    [69, 53],
    [78, 49],
    [89, 55],
    [101, 52],
    [113, 55],
    [131, 42],
    [142, 49],
    [153, 41],
    [160, 44],
  ],
  36,
  37,
  39,
)
ridge(
  [
    [0, 48],
    [18, 51],
    [37, 45],
    [59, 55],
    [68, 51],
    [84, 59],
    [95, 57],
    [102, 60],
    [112, 56],
    [117, 57],
    [129, 48],
    [134, 52],
    [146, 39],
    [153, 46],
    [160, 43],
  ],
  34,
  35,
  38,
)
ridge(
  [
    [0, 40],
    [26, 53],
    [40, 51],
    [62, 60],
    [71, 59],
    [88, 64],
    [110, 63],
    [124, 58],
    [136, 54],
    [143, 55],
    [160, 46],
  ],
  24,
  30,
  6,
)
for (let x = 0; x < 160; x++)
  if (x < 75 || x > 120) {
    let y = x < 75 ? 61 + x / 21 : 64 - (x - 120) / 4
    bar(x, y - random() * 3, 1, 9, 31)
  }
// The tide. Indices 48..51 are light intensities. Their colors are chosen by the guest.
for (let y = 65; y < 100; y++) {
  const spread = (y - 65) * 0.43,
    drift = sin(y * 1.71) * 3 + sin(y * 2.9) * 2
  for (let x = 0; x < 160; x++) {
    let k = abs(x - C - drift),
      v = Math.floor(45 - (y - 65) / 10 - k / 28)
    dot(x, y, max(40, v))
  }
  for (let n = 0; n < 26; n++) {
    let x = random() * 160,
      w = 1 + random() * (1 + spread * 0.5)
    let c = tiles[y * 160 + floor(x)]
    bar(x, y, w, 1, min(47, max(40, c + round(random() * 4 - 2))))
  }
  const width = 5 + spread * 0.85 + random() * 7
  for (let n = 0; n < 9; n++) {
    const dx = (random() - 0.5) * width * 2,
      w = 1 + random() * 6,
      light = abs(dx) < width * 0.5
    let c = (light ? 15 : 12) + (random() > 0.5 ? 1 : 0)
    if (y >= 75 && y <= 83) c = 48 + (light ? 2 : 0) + (random() > 0.5 ? 1 : 0)
    if (y % 4 !== 1 || n % 3 === 0) bar(C + drift + dx - w / 2, y, w, 1, c)
  }
}
bar(90, 78, 15, 1, 51)
bar(104, 78, 7, 1, 50)
bar(76, 77, 12, 1, 49)
bar(113, 79, 12, 1, 49)
bar(118, 81, 11, 1, 48)
bar(73, 81, 21, 1, 50)
// Rocks and their reflections.
for (let x = 0; x < 65; x++) {
  const y = round(54 + x * 0.28 + random() * 2)
  let h = round(42 - x * 0.61 + random() * 3)
  bar(x, y, 1, h, 0)
  for (let i = 0; i < 12; i++) dot(x + random() * 5, y + random() * h, 1)
}
for (let i = 0; i < 36; i++) {
  const x = random() * 56,
    y = 74 + random() * 23
  if (x < 65 - (y - 74) * 1.7) bar(x, y, random() * 10, 1, i % 4 ? 2 : 4)
}
for (let x = 0; x < 60; x++) {
  const y = round(57 + max(0, x - 39) * 0.71 + random() * 2)
  bar(x, y, 1, min(11, 72 - y + random() * 3), 32)
  if (x % 5 < 3) bar(x, y + 1, 1, random() * 7, 33)
  dot(x, y, 30)
}
function pine(x, y, h) {
  bar(x, y - h, 1, h, 0)
  for (let i = 1; i < h; i++) {
    let w = (i / h) * h * 0.22 * random()
    bar(x - w, y - h + i, w * 2, 1, 0)
  }
}
for (let x = 0; x < 20; x += 2) pine(x, 59, 10 + random() * 18)
for (let x = 45; x < 58; x += 2) pine(x, 64 + (x - 46) * 0.3, 4 + random() * 11)
// Observatory: slate dome, copper ribs, slit and brass telescope.
bar(11, 52, 37, 8, 0)
bar(18, 48, 24, 10, 2)
bar(20, 48, 6, 10, 3)
bar(36, 48, 5, 11, 4)
bar(41, 49, 1, 9, 11)
bar(16, 58, 30, 2, 0)
for (let x = 20; x < 41; x += 4) {
  bar(x, 52, 2, 3, 0)
  bar(x, 52, 1, 2, x % 3 ? 15 : 8)
}
for (let y = -13; y <= 0; y++)
  for (let x = -14; x <= 14; x++) {
    let r = hypot(x, y * 1.08)
    if (r < 14)
      dot(
        30 + x,
        47 + y,
        r > 13 ? 0 : x > 10 ? 8 : x > 6 ? 6 : x > 1 ? 5 : x > -5 ? 4 : x > -10 ? 3 : 2,
      )
    if (r <= 13.2 && r > 12.4 && x > 0) dot(30 + x, 47 + y, 10)
    if (r <= 13 && abs(x - 4 + y * 0.55) < 2) dot(30 + x, 47 + y, 0)
  }
for (let i = 0; i < 4; i++) line(34, 43 + i, 50, 31 + i, i === 0 ? 9 : i === 1 ? 5 : 0)
line(48, 31, 51, 35, 0)
line(49, 30, 52, 34, 10)
bar(15, 47, 30, 3, 0)
bar(16, 48, 27, 1, 4)
bar(37, 48, 7, 1, 9)
bar(12, 50, 5, 2, 4)
bar(44, 52, 5, 1, 10)
bar(40, 56, 9, 1, 0)
// Copper rails, ribs, access stairs and small pools of electric light.
line(27, 36, 23, 40, 5)
line(23, 40, 21, 46, 5)
line(28, 36, 26, 41, 6)
line(26, 41, 25, 46, 6)
line(39, 40, 41, 46, 8)
bar(17, 50, 24, 1, 3)
bar(30, 49, 11, 1, 6)
bar(35, 49, 5, 1, 9)
bar(24, 56, 10, 1, 4)
bar(29, 52, 1, 3, 6)
bar(9, 54, 7, 1, 3)
bar(10, 55, 3, 1, 15)
dot(11, 56, 13)
for (let i = 0; i < 8; i++) {
  bar(38 + i * 2, 58 + i, 2, 1, 5)
  dot(39 + i * 2, 59 + i, 3)
}
bar(15, 35, 1, 18, 0)
bar(14, 39, 3, 1, 0)
dot(15, 34, 14)
for (let i = 0; i < 3; i++) {
  dot(32 + i * 4, 61 + i, 15)
  dot(31 + i * 4, 62 + i, 12)
}
for (let x = 133; x < 160; x++) {
  const y = 100 - (x - 133) * 0.8 - random() * 3
  bar(x, y, 1, 100 - y, 0)
  if (x > 150 && x % 2 === 0) pine(x, y + 4, 5 + random() * 12)
}
// Mooring lights and short reflections under the headland.
for (let i = 0; i < 14; i++) {
  const xx = 124 + i * 2
  const yy = 62 - Math.floor(i / 5)
  if (i % 3) dot(xx, yy, i % 2 ? 10 : 14)
  if (i % 4 === 2) bar(xx, 66 + (i % 3), 2, 1, 11)
}
for (let i = 0; i < 8; i++) {
  dot(19 + i * 4, 74 + (i % 3), i % 2 ? 11 : 5)
  if (i % 3 === 0) bar(20 + i * 4, 78 + (i % 4), 2, 1, 12)
}
encode('eclipse')
tiles.fill(0)
for (let y = 0; y < 100; y++)
  for (let x = 0; x < 160; x++) {
    const d = hypot(x - 80, y - 50),
      r = hypot((x - 80) * 0.64, y - 50)
    if (d < 44) dot(x, y, 1)
    if (x % 10 === 0 && y % 10 === 0) dot(x, y, 4)
    if (abs(r - 35) < 0.35 || abs(d - 23) < 0.35) dot(x, y, 4)
    if (d < 13) dot(x, y, 2)
    if (d < 10) dot(x, y, 5)
    if (d < 8) dot(x, y, 8)
    if (d < 7) dot(x, y, 15)
    if (d < 5) dot(x, y, 16)
  }
stars(168, 100)
// Small planes and a tilted gold accretion disk on the chart.
for (let t = 0; t < 6.29; t += 0.018) {
  const u = 18 * cos(t),
    v = 3.5 * sin(t)
  if (sin(t) > 0 || abs(u) > 8) dot(80 + u, 50 + v - u * 0.23, sin(t) > 0 ? 14 : 6)
}
for (let x = 0; x < 160; x += 10) {
  bar(x, 0, 1, 2, 5)
  bar(x, 98, 1, 2, 5)
}
for (let y = 0; y < 100; y += 10) {
  bar(0, y, 2, 1, 5)
  bar(158, y, 2, 1, 5)
}
encode('orbit')
const colors = palette.map((rgb) => '0xff' + rgb.match(/../g).reverse().join(''))
const words = colors
  .map((c, i) => (i % 4 === 0 ? '    .word ' + colors.slice(i, i + 4).join(', ') : ''))
  .filter(Boolean)
  .join('\n')
for (const name of ['eclipse', 'orbit']) {
  const file = 'guests/' + name + '.s'
  const source = readFileSync(file, 'utf8').split('palette:\n')[0]
  emit(file, source + 'palette:\n' + words + '\n')
}
