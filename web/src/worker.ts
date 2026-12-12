import { FRAME_BYTES } from './board'
import type { Command, State } from './protocol'
interface Engine {
  memory: WebAssembly.Memory
  reserve(n: number): number
  dispatch(mode: number): number
}
type Job = { id: number; command: Command }
const thread = self as unknown as { postMessage(data: unknown, transfer?: Transferable[]): void }
let runtime: Promise<Engine>
const load = async (url: string) => {
  const response = await fetch(url)
  if (!response.ok) throw new Error('Unable to load engine.wasm')
  const { instance } = await WebAssembly.instantiate(await response.arrayBuffer(), {})
  return instance.exports as unknown as Engine
}
let active = false
let pause = false
const queue: Job[] = []
const encoder = new TextEncoder(),
  decoder = new TextDecoder()
async function execute({ id, command }: Job) {
  const cpu = await runtime
  const request = encoder.encode(JSON.stringify(command))
  const pointer = cpu.reserve(request.length)
  if (!pointer) throw new Error('Command exceeds the 16 MiB limit')
  new Uint8Array(cpu.memory.buffer, pointer, request.length).set(request)
  let addr = cpu.dispatch(0)
  while (!addr) {
    await new Promise((resolve) => setTimeout(resolve, 0))
    addr = cpu.dispatch(pause ? 2 : 1)
  }
  const buffer = cpu.memory.buffer
  const size = new DataView(buffer).getUint32(addr, true)
  const state: State & { error?: string } = JSON.parse(
    decoder.decode(new Uint8Array(buffer, addr + 4, size)),
  )
  if (state.error) throw new Error(state.error)
  let offset = addr + 4 + size
  const transfers: Transferable[] = []
  function plane() {
    const pixels = new Uint8ClampedArray(buffer, offset, FRAME_BYTES).slice()
    offset += pixels.length
    transfers.push(pixels.buffer)
    return pixels
  }
  state.frame = plane()
  state.reference = plane()
  if (state.compare) {
    state.compare.frame = plane()
    state.compare.mask = plane()
  }
  thread.postMessage({ id, state }, transfers)
}
async function pump() {
  if (active) return
  active = true
  while (queue.length) {
    const job = queue.shift()!
    pause = false
    try {
      await execute(job)
    } catch (e) {
      thread.postMessage({ id: job.id, error: e instanceof Error ? e.message : String(e) })
    }
  }
  active = false
}
self.onmessage = ({ data }) => {
  if (data.url) {
    runtime = load(data.url)
    return
  }
  if (data.cancel) {
    pause = true
    return
  }
  if (data.command.op === 'seek' && queue.at(-1)?.command.op === 'seek') queue.pop()
  queue.push(data)
  void pump()
}
