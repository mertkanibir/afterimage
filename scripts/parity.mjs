// Run after npm run build and cargo build --locked --release -p afterimage.
// Exercise the shipped Wasm ABI directly, independent of the worker and UI.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync as read, rmSync, writeFileSync as write } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const { instance } = await WebAssembly.instantiate(read('web/dist/engine.wasm'), {})
const machine = instance.exports
const planeSize = 160 * 100 * 4
const ramSize = 1024 * 1024
const seed = 0x3271a5c3
let randomState = seed
function random(limit) {
  randomState ^= randomState << 13
  randomState ^= randomState >>> 17
  randomState ^= randomState << 5
  return (randomState >>> 0) % limit
}

function send(message) {
  const request = Buffer.from(JSON.stringify(message))
  const pointer = machine.reserve(request.length)
  assert(pointer, 'Wasm request rejected')
  new Uint8Array(machine.memory.buffer, pointer, request.length).set(request)
  let address = machine.dispatch(0)
  for (let i = 0; !address && i < 4096; ++i) address = machine.dispatch(1)
  assert(address, 'Wasm command did not finish')
  // A dispatch can grow memory and detach every previous typed view.
  const buffer = machine.memory.buffer
  const length = new DataView(buffer).getUint32(address, true)
  const state = JSON.parse(Buffer.from(buffer, address + 4, length).toString())
  assert(!state.error, state.error)
  const planes = []
  for (let i = 0; i < (state.compare ? 4 : 2); i++) {
    const offset = address + 4 + length + i * planeSize
    planes.push(Buffer.from(new Uint8Array(buffer, offset, planeSize)))
  }
  return { state, planes }
}

// Compute the machine FNV-1a checksum independently from CLI register and RAM
// dumps. Two exact 32-bit limbs avoid 1M BigInt allocations per snapshot.
// The 64-bit multiplier is 2^40 + 435. These guests all run or halt cleanly.
function checksum(state, ram) {
  assert(['Running', 'Halted'].includes(state.status))
  const words = Buffer.alloc(33 * 4)
  words.writeUInt32LE(state.pc)
  state.regs.forEach((v, i) => words.writeUInt32LE(v, (i + 1) * 4))
  const retired = Buffer.alloc(8)
  retired.writeBigUInt64LE(BigInt(state.retired))
  let hi = 0xcbf29ce4,
    lo = 0x84222325
  for (const input of [words, ram, retired, Buffer.from(JSON.stringify(state.status))]) {
    for (let i = 0; i < input.length; i++) {
      const x = (lo ^ input[i]) >>> 0
      const product = x * 435
      hi = (hi * 435 + x * 256 + Math.floor(product / 0x100000000)) >>> 0
      lo = product >>> 0
    }
  }
  return [hi, lo].map((v) => v.toString(16).padStart(8, '0')).join('')
}

const dir = mkdtempSync(join(tmpdir(), 'afterimage-parity-'))
const path = (name) => join(dir, name)
const stats = { snapshots: 0, randomSeeks: 0, planes: 0, windows: 0, crossImports: 0 }
function check(message, args) {
  const { state, planes } = send(message)
  const label = state.guest + ' ' + message.op + ' #' + state.cursor
  const flags = ['--rgba', '--reference', '--peer-rgba', '--mask'].slice(0, planes.length)
  const command = [...args, '--full', '--ram', path('ram'), '--save', path('native.json')]
  flags.forEach((flag, i) => command.push(flag, path('plane' + i)))
  const native = JSON.parse(
    execFileSync('target/release/afterimage', command, {
      encoding: 'utf8',
      maxBuffer: 32 * 1024 * 1024,
    }),
  )
  if (native.compare) {
    // These are CLI-only summaries. The underlying data is compared below.
    delete native.compare.changedSamples
    delete native.compare.changedRegisters
  }
  for (const key of Object.keys(state)) {
    assert.deepEqual(native[key], state[key], label + ' ' + key)
  }
  const ram = read(path('ram'))
  assert.equal(ram.length, ramSize)
  assert.equal(checksum(native, ram), state.hash, label + ' recomputed hash')
  assert(planes[0].equals(ram.subarray(0x80000, 0x80000 + planeSize)), label + ' framebuffer in RAM')
  planes.forEach((plane, i) => {
    assert(read(path('plane' + i)).equals(plane), label + ' ' + flags[i])
    stats.planes++
  })
  const replay = send({ op: 'export' }).state.replay
  assert.equal(replay, read(path('native.json'), 'utf8'), label + ' replay bytes')
  // Cover code, a random pixel area, devices and an arbitrary RAM location.
  // Restore the original unaligned address because it is part of the replay.
  for (const addr of [state.pc, 0x80000 + random(planeSize), 0xff000, random(ramSize)]) {
    const window = send({ op: 'memory', addr }).state.memory
    const start = Math.min(addr & ~7, ramSize - 192)
    assert.equal(window.addr, start)
    assert(
      ram.subarray(start, start + 192).equals(Buffer.from(window.bytes)),
      label + ' RAM at ' + start,
    )
    stats.windows++
  }
  send({ op: 'memory', addr: JSON.parse(replay).memory })
  stats.snapshots++
  return state
}

function roundTrip() {
  // Import the previous native export in Wasm and vice versa.
  const replay = read(path('native.json'), 'utf8')
  write(path('wasm.json'), send({ op: 'export' }).state.replay)
  check({ op: 'import', replay }, ['replay', path('wasm.json')])
  stats.crossImports++
}

function reversible(count) {
  const before = send({ op: 'export' }).state.replay
  const start = JSON.parse(before)
  const cursor = start.branches[start.active].cursor
  for (const reverse of [true, false]) {
    write(path('start.json'), read(path('native.json')))
    const args = ['replay', path('start.json'), '--steps', String(count)]
    if (reverse) args.push('--reverse')
    const state = check({ op: 'run', reverse, count }, args)
    assert.equal(state.cursor, reverse ? cursor - count : cursor)
  }
  assert.equal(send({ op: 'export' }).state.replay, before, 'reverse and redo restored the same branch')
}

function seekMany(file, len, count) {
  assert(len + 1 >= count, 'Guest history too short for requested seek coverage')
  const cursors = new Set()
  while (cursors.size < count) cursors.add(random(len + 1))
  for (const cursor of cursors) {
    check({ op: 'seek', cursor }, ['run', file, '--at', String(cursor)])
    stats.randomSeeks++
  }
}

function bundled(guest) {
  const load = { op: 'load', guest }
  const { hint: h, len } = check(load, ['run', guest])
  seekMany(guest, len, 12)
  send({ op: 'seek', cursor: len })
  for (let frame = 2; frame <= 3; frame++) {
    const state = check({ op: 'run' }, ['run', guest, '--frames', String(frame)])
    assert.equal(state.markers.length, frame)
  }
  roundTrip()
  const fork = { op: 'fork', cursor: h.cursor, edit: { reg: h.reg, value: h.value } }
  const longer = check(fork, ['compare', guest, '--frames', '3'])
  assert.equal(longer.markers.length, 3)
  assert(longer.compare.matched)
  send(load)
  if (guest === 'Signal') check({ op: 'sample', index: h.sample }, ['sample', guest, String(h.sample)])
  else check({ op: 'inspect', x: h.x, y: h.y }, ['pixel', guest, String(h.x), String(h.y)])
  roundTrip()
  // Start both hosts with the same debugger memory window.
  send(load)
  check(fork, ['compare', guest])
  roundTrip()
  reversible(13)
}

function custom() {
  const source = `
    lui t0, 0xff
    lui t1, 0x80
    lw a0, 4(t0)
    sw a0, 0(t1)
    sw a0, 8(t0)
    sw a0, 0(t0)
    ebreak
`
  const file = path('sensor.s')
  write(file, source)
  check({ op: 'load', guest: 'Custom', source }, ['run', file])
  for (const [cursor, edit, options] of [
    [2, { input: 0x12345678 }, ['--input', '0x12345678']],
    [4, { reg: 10, value: 0xdeadbeef }, ['--reg', 'x10', '--value', '0xdeadbeef']],
    [
      6,
      { addr: 0x80002, size: 2, value: 0xbaab },
      ['--mem', '0x80002', '--size', '2', '--value', '0xbaab'],
    ],
  ]) {
    write(path('parent.json'), read(path('native.json')))
    check({ op: 'fork', cursor, edit }, [
      'replay',
      path('parent.json'),
      '--at',
      String(cursor),
      ...options,
    ])
    roundTrip()
  }
  // Cross nested edits and the halt boundary in both directions.
  write(path('start.json'), read(path('native.json')))
  const end = check({ op: 'run', count: 1 }, ['replay', path('start.json'), '--steps', '1'])
  assert.equal(end.status, 'Halted')
  assert.equal(end.samples.at(-1), 0xbeef - 0x10000)
  assert.equal(read(path('ram')).readUInt32LE(0x80000), 0xbaabbeef)
  reversible(end.cursor)
}

try {
  for (const guest of ['Eclipse', 'Orbit', 'Signal']) bundled(guest)
  custom()
  const elf = 'guests/prism.elf'
  const { len } = check({ op: 'load', guest: 'ELF', bytes: [...read(elf)] }, ['run', elf])
  seekMany(elf, len, 12)
  send({ op: 'seek', cursor: len })
  check({ op: 'inspect', x: 79, y: 49 }, ['pixel', elf, '79', '49'])
  roundTrip()
  send({ op: 'load', guest: 'ELF', bytes: [...read(elf)] })
  assert.equal(check({ op: 'run' }, ['run', elf, '--frames', '2']).status, 'Halted')
  reversible(8)
  console.log('Native / Wasm parity passed', { seed: '0x' + seed.toString(16), ...stats })
} finally {
  rmSync(dir, { recursive: true, force: true })
}
