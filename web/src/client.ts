import type { Command, State } from './protocol'

let serial = 0
type Request = {
  resolve: (s: State) => void
  reject: (e: Error) => void
  op: Command['op']
  owner: Worker
}
const waiting = new Map<number, Request>()
let machine: Worker | undefined
let replacement: Worker | undefined

function retire(worker: Worker, reason: string) {
  worker.terminate()
  for (const [i, r] of waiting)
    if (r.owner === worker) {
      waiting.delete(i)
      r.reject(new Error(reason))
    }
  if (worker === replacement) replacement = undefined
  if (worker === machine) machine = undefined
}

function create() {
  const worker = new Worker(new URL('./worker.ts', import.meta.url), { type: 'module' })
  worker.postMessage({ url: new URL(import.meta.env.BASE_URL + 'engine.wasm', document.baseURI).href })
  worker.onmessage = ({ data: { id, state, error } }) => {
    const request = waiting.get(id)
    if (!request) return
    waiting.delete(id)
    if (error) {
      if (replacement === worker) retire(worker, 'Load cancelled')
      request.reject(new Error(error))
      return
    }
    if (replacement === worker) {
      if (machine) retire(machine, 'Superseded machine cancelled')
      machine = worker
      replacement = undefined
    }
    request.resolve(state)
  }
  worker.onerror = (e) => retire(worker, e.message || 'Machine worker stopped')
  return worker
}

export function cancel() {
  if (replacement) retire(replacement, 'Load cancelled')
  machine?.postMessage({ cancel: true })
}

export function send(command: Command): Promise<State> {
  const id = ++serial
  // Untrusted files are decoded and verified in a disposable worker. A failed
  // or cancelled load leaves the current session and its branches intact.
  if (command.op === 'load' || command.op === 'import') {
    if (replacement) retire(replacement, 'Load cancelled')
    replacement = create()
  } else if (replacement) {
    retire(replacement, 'Load cancelled')
  }
  const owner = replacement ?? machine
  if (!owner) return Promise.reject(new Error('Open a guest program first.'))
  if (command.op === 'seek') {
    for (const [i, request] of waiting)
      if (request.op === 'seek') {
        waiting.delete(i)
        request.reject(new Error('Seek cancelled'))
      }
  }
  return new Promise((resolve, reject) => {
    waiting.set(id, { resolve, reject, op: command.op, owner })
    owner.postMessage({ id, command })
  })
}

// Compact URL tuples carry only bundled program names, edits, cursors and hashes.
// Decoding reconstructs a normal file for the same Rust validation path.
const bundled = ['Eclipse', 'Orbit', 'Signal']
export function link(replay: string): string {
  const r = JSON.parse(replay)
  const index = bundled.indexOf(r.program.guest)
  if (index < 0) throw new Error('Use Files → Export replay for local source and ELF guests.')
  const parts = [
    r.version,
    index,
    r.image,
    r.branches.map((b: Record<string, unknown>) => [
      b.name,
      b.parent,
      b.fork,
      b.edit,
      b.cursor,
      b.len,
      b.reference,
    ]),
    r.hashes,
    r.active,
    r.compare,
    r.selection,
    r.focus,
    r.memory,
  ]
  const token = btoa(String.fromCharCode(...new TextEncoder().encode(JSON.stringify(parts))))
    .replaceAll('+', '-')
    .replaceAll('/', '_')
    .replace(/=+$/, '')
  if (token.length > 16000)
    throw new Error('This case is too large for a link. Use Files → Export replay.')
  return location.href.split('#')[0] + '#case=' + token
}
export function fromHash(): Command | null {
  if (!location.hash.startsWith('#case=')) return null
  const token = location.hash.slice(6)
  if (token.length > 16000) throw new Error('Replay link exceeds the size limit.')
  try {
    const bytes = Uint8Array.from(atob(token.replaceAll('-', '+').replaceAll('_', '/')), (s) =>
      s.charCodeAt(0),
    )
    const [version, index, image, rows, hashes, active, compare, selection, focus, memory] = JSON.parse(
      new TextDecoder().decode(bytes),
    )
    if (!Number.isInteger(index) || !bundled[index]) throw new Error()
    const branches = rows.map(
      ([name, parent, fork, edit, cursor, len, reference]: unknown[], id: number) => ({
        id,
        name,
        parent,
        fork,
        edit,
        cursor,
        len,
        reference,
      }),
    )
    const replay = JSON.stringify({
      version,
      program: { guest: bundled[index] },
      image,
      branches,
      hashes,
      active,
      compare,
      selection,
      focus,
      memory,
    })
    return { op: 'import', replay }
  } catch {
    throw new Error('Invalid Afterimage replay link.')
  }
}
