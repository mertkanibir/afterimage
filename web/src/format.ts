import { W, H } from './board'
export { W, H }
export const hex = (n: number, digits = 8) =>
  '0x' + (n >>> 0).toString(16).toUpperCase().padStart(digits, '0')
export const number = (n: number) => n.toLocaleString('en-US')
export function integer(raw: string, max = 0xffffffff): number {
  const value = raw.trim()
  const n = Number(value)
  if (!/^(?:0x[0-9a-f]+|[0-9]+)$/i.test(value) || !Number.isInteger(n) || n > max) {
    throw new Error('Enter a whole number from 0 to ' + hex(max) + ' in decimal or hex.')
  }
  return n
}
export type Point = { x: number; y: number }
export const offset = (p: Point) => (p.y * W + p.x) * 4
export const color = (frame: Uint8ClampedArray, p: Point, alpha = false) => {
  const i = offset(p)
  return (
    '#' +
    Array.from(frame.subarray(i, i + (alpha ? 4 : 3)), (byte) => byte.toString(16).padStart(2, '0'))
      .join('')
      .toUpperCase()
  )
}
export function pointer(e: { clientX: number; clientY: number }, el: Element) {
  const r = el.getBoundingClientRect()
  return {
    x: clamp((e.clientX - r.left) / r.width, 0, 1),
    y: clamp((e.clientY - r.top) / r.height, 0, 1),
  }
}
export const clamp = (n: number, low: number, high: number) => Math.max(low, Math.min(n, high))
export const pixel = (pt: Point): Point => ({
  x: Math.min(W - 1, Math.floor(pt.x * W)),
  y: Math.min(H - 1, Math.floor(pt.y * H)),
})
export function download(value: string, name: string, type = 'application/json') {
  const a = document.createElement('a')
  const url = URL.createObjectURL(new Blob([value], { type }))
  a.href = url
  a.download = name
  a.click()
  setTimeout(() => URL.revokeObjectURL(url), 1000)
}
export const aliases = [
  'zero',
  'ra',
  'sp',
  'gp',
  'tp',
  't0',
  't1',
  't2',
  's0',
  's1',
  'a0',
  'a1',
  'a2',
  'a3',
  'a4',
  'a5',
  'a6',
  'a7',
  's2',
  's3',
  's4',
  's5',
  's6',
  's7',
  's8',
  's9',
  's10',
  's11',
  't3',
  't4',
  't5',
  't6',
]

// Accept signed decimal entries in their selected two's-complement width.
export function word(raw: string, size: 1 | 2 | 4 = 4) {
  const text = raw.trim()
  const modulus = 2 ** (8 * size)
  if (/^-\d+$/.test(text)) {
    const signed = Number(text)
    if (signed >= -modulus / 2) return signed === 0 ? 0 : modulus + signed
    throw new Error('The signed value is smaller than ' + -modulus / 2 + '.')
  }
  return integer(text, modulus - 1)
}
