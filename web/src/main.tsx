import '@fontsource-variable/geist'
import '@fontsource-variable/geist-mono'
import { useEffect, useState, useRef } from 'react'
import { createRoot } from 'react-dom/client'
import {
  AudioLines,
  Check,
  ChevronDown,
  CircleAlert,
  Download,
  Eclipse,
  FolderOpen,
  GitBranch,
  GitFork,
  Keyboard,
  Link2,
  Orbit,
  Pencil,
  Upload,
  X,
} from 'lucide-react'
import { cancel, fromHash, link, send } from './client'
import { Frame } from './Frame'
import { Inspector } from './Inspector'
import { Timeline } from './Timeline'
import { IconButton, KeyboardHelp, Modal } from './parts'
import { download, hex, word, number } from './format'
import type { Command, State, Edit } from './protocol'
import type { Workbench, Tab, Mode } from './workbench'
import './style.css'

type Popup = 'Keyboard shortcuts' | 'Branches' | 'Files & runs' | 'Fork machine' | 'Share replay'
type Editor = {
  type: 'register' | 'memory' | 'input'
  address: number
  cursor?: number
  value?: number
}
const guests = [
  ['Eclipse', Eclipse],
  ['Orbit', Orbit],
  ['Signal', AudioLines],
] as const
const tabs: Tab[] = ['Trace', 'Assembly', 'Source', 'State']

function Branches({ s, go }: Workbench) {
  const [rename, setRename] = useState<number | null>(null)
  const [name, setName] = useState('')
  return (
    <div className="branches">
      {s.branches.map((b) => (
        <div className="branch-row" key={b.id}>
          <div>
            <GitBranch className={b.id ? 'amber' : 'cyan'} />
            {rename === b.id ? (
              <form
                onSubmit={(e) => {
                  e.preventDefault()
                  if (name.trim()) {
                    void go({ op: 'rename', branch: b.id, name: name.trim() })
                    setRename(null)
                  }
                }}
              >
                <input
                  autoFocus
                  aria-label="Branch name"
                  value={name}
                  maxLength={36}
                  onChange={(e) => setName(e.target.value)}
                />
                <IconButton label="Save name" type="submit">
                  <Check />
                </IconButton>
              </form>
            ) : (
              <>
                <b>{b.name}</b>
                <IconButton
                  label={'Rename ' + b.name}
                  onClick={() => {
                    setName(b.name)
                    setRename(b.id)
                  }}
                >
                  <Pencil />
                </IconButton>
              </>
            )}
            <span className="spacer" />
            {b.id === s.branch ? (
              <span>Active</span>
            ) : (
              <>
                <button onClick={() => void go({ op: 'switch', branch: b.id })}>Switch</button>
                <button onClick={() => void go({ op: 'compare', branch: b.id })}>Compare</button>
              </>
            )}
          </div>
          <p>
            {b.parent == null
              ? 'Root'
              : 'From ' +
                s.branches.find((v) => v.id === b.parent)?.name +
                ' at #' +
                number(b.fork)}{' '}
            · #{number(b.cursor)} of {number(b.len)}
          </p>
        </div>
      ))}
      {s.compare && (
        <button onClick={() => void go({ op: 'compare', branch: null })}>Exit comparison</button>
      )}
      <p>
        Switch to a branch’s saved output. In State, edit any writable register or byte to create
        another outcome.
      </p>
    </div>
  )
}

function EditMachine({ app, edit }: { app: Workbench; edit: Editor }) {
  const { s, go, fail } = app
  const { type, address, cursor = s.cursor } = edit
  const [run, setRun] = useState(true)
  const producer = type === 'register' ? (edit.cursor ?? s.regWriters?.[address]) : null
  const [size, setSize] = useState<1 | 2 | 4>(1)
  const value =
    type === 'register'
      ? s.regs[address]
      : type === 'input'
        ? 0
        : s.memory.bytes
            .slice(address - s.memory.addr, address - s.memory.addr + size)
            .reduce((acc, b, i) => acc + b * 2 ** (i * 8), 0)
  const [raw, setRaw] = useState('' + (edit.value ?? value))
  const [name, setName] = useState('')
  return (
    <form
      className="edit-form"
      onSubmit={(e) => {
        e.preventDefault()
        try {
          const value = word(raw, type === 'memory' ? size : 4)
          const change: Edit =
            type === 'register'
              ? { reg: address, value }
              : type === 'input'
                ? { input: value }
                : { addr: address, size, value }
          void go({ op: 'fork', cursor, edit: change, name: name.trim() || undefined, run })
        } catch (e) {
          fail(e)
        }
      }}
    >
      <p>
        Write{' '}
        {type === 'register'
          ? 'x' + address
          : type === 'input'
            ? 'to the input port at ' + hex(address)
            : hex(address)}{' '}
        after event #{number(cursor)}. The current branch is preserved.
      </p>
      {type === 'register' &&
        (producer ? (
          <button
            type="button"
            className="link"
            onClick={async () => {
              await go({ op: 'trace', id: producer })
            }}
          >
            Trace last write · #{number(producer)}
          </button>
        ) : (
          <p>Initial register value. No prior writer.</p>
        ))}
      {type === 'memory' && (
        <button
          type="button"
          className="link"
          onClick={() => void go({ op: 'previous', addr: address })}
        >
          Jump to previous write
        </button>
      )}
      {type === 'memory' && (
        <label>
          Width
          <select
            value={size}
            onChange={(e) => {
              const n = +e.target.value as 1 | 2 | 4
              setSize(n)
              const offset = address - s.memory.addr
              setRaw(
                hex(
                  s.memory.bytes
                    .slice(offset, offset + n)
                    .reduce((acc, b, i) => acc + b * 2 ** (i * 8), 0),
                  n * 2,
                ),
              )
            }}
          >
            <option value="1">Byte</option>
            <option value="2">Halfword</option>
            <option value="4">Word</option>
          </select>
        </label>
      )}
      <label>
        New value
        <input autoFocus aria-label="New value" value={raw} onChange={(e) => setRaw(e.target.value)} />
      </label>
      <label>
        Branch name
        <input
          placeholder="Auto"
          value={name}
          maxLength={36}
          onChange={(e) => setName(e.target.value)}
        />
      </label>
      <label className="checkbox-row">
        <input type="checkbox" checked={run} onChange={(e) => setRun(e.target.checked)} />
        Run to a presentation marker after editing
      </label>
      <button className="primary fork">
        <GitFork />
        {run ? 'Fork & run' : 'Fork & pause'}
      </button>
    </form>
  )
}

function App() {
  const [state, setState] = useState<State>()
  const [error, setError] = useState('')
  const [notice, setNotice] = useState('')
  const [tab, setTab] = useState<Tab>('Trace')
  const [mode, setMode] = useState<Mode>('Split')
  const [live, setLive] = useState(false)
  const [breaks, setBreaks] = useState<number[]>([])
  const [watch, setWatch] = useState<number>()
  const [running, setRunning] = useState(false)
  const [busy, setBusy] = useState<Command['op'] | null>(null)
  const [popup, setPopup] = useState<Popup | null>(null)
  const [editor, setEditor] = useState<Editor>()
  const [history, setHistory] = useState<Workbench['history']>([])
  const [share, setShare] = useState('')
  const [drag, setDrag] = useState(false)
  const file = useRef<HTMLInputElement>(null)
  const liveState = useRef<State | undefined>(undefined)
  const token = useRef(0)
  const playing = useRef(false)
  const runId = useRef(0)
  const fail = (error: unknown) => setError(error instanceof Error ? error.message : String(error))
  const dismissError = () => {
    setError('')
    if (!liveState.current && error) {
      if (location.hash.startsWith('#case='))
        window.history.replaceState(null, '', location.pathname + location.search)
      void go({ op: 'load', guest: 'Eclipse' })
    }
  }
  const close = () => {
    setPopup(null)
    setError('')
  }
  const stop = () => {
    if (playing.current) {
      runId.current++
      playing.current = false
      setRunning(false)
      cancel()
    }
  }
  const openPopup = (name: Popup) => {
    stop()
    setError('')
    setPopup(name)
  }
  async function go(c: Command, loop = false): Promise<State | undefined> {
    if (!loop) stop()
    const request = ++token.current
    const previous = liveState.current
    setError('')
    const delay = setTimeout(() => {
      if (request === token.current) setBusy(c.op)
    }, 140)
    try {
      if ((c.op === 'load' || c.op === 'import') && previous) {
        const replay = (await send({ op: 'export' })).replay
        if (request !== token.current) return
        if (replay)
          setHistory((items) =>
            [
              {
                title:
                  previous.guest +
                  ' · ' +
                  previous.image.slice(0, 10) +
                  ' · #' +
                  number(previous.cursor),
                replay,
              },
              ...items.filter((it) => it.replay !== replay),
            ].slice(0, 12),
          )
      }
      const next = await send(c)
      if (request !== token.current) return
      liveState.current = next
      setState(next)
      // On short phones the fork button can be below the artwork.
      if (c.op === 'fork' && next.compare && window.innerWidth <= 690 && window.scrollY > 0) {
        requestAnimationFrame(() => window.scrollTo({ top: 0, behavior: 'instant' }))
      }
      if (
        [
          'load',
          'import',
          'switch',
          'fork',
          'compare',
          'reset',
          'inspect',
          'sample',
          'trace',
          'previous',
        ].includes(c.op)
      ) {
        setLive(false)
        setTab('Trace')
        if (!['inspect', 'sample', 'trace'].includes(c.op)) setMode('Split')
      }
      if (c.op === 'load' || c.op === 'import') {
        setBreaks([])
        setWatch(undefined)
      }
      if (['load', 'import', 'switch', 'fork', 'compare', 'reset', 'trace', 'previous'].includes(c.op))
        close()
      return next
    } catch (e) {
      if (request === token.current && !String(e).match(/cancel|abort/i)) fail(e)
    } finally {
      clearTimeout(delay)
      if (request === token.current) setBusy(null)
    }
  }
  const step = (reverse = false, single = true) =>
    void go({
      op: 'run',
      count: single ? 1 : undefined,
      reverse,
      breakpoints: breaks,
      watch,
      sync: !!state?.compare,
    })
  async function play() {
    if (playing.current) {
      stop()
      return
    }
    const id = ++runId.current
    setRunning(true)
    playing.current = true
    let before = liveState.current
    if (before && before.cursor === before.len && before.status !== 'Running')
      before = await go({ op: 'seek', cursor: before.start, sync: !!before.compare }, true)
    while (playing.current && id === runId.current && before) {
      const next = await go({ op: 'run', breakpoints: breaks, watch, sync: !!before.compare }, true)
      if (
        !next ||
        next.cursor === before.cursor ||
        next.status !== 'Running' ||
        breaks.includes(next.pc) ||
        (watch != null &&
          next.last?.mem?.write &&
          watch >= next.last.mem.addr &&
          watch < next.last.mem.addr + next.last.mem.size)
      )
        break
      before = next
      await new Promise((resolve) => setTimeout(resolve, 65))
    }
    if (id === runId.current) {
      playing.current = false
      setRunning(false)
    }
  }
  function inspect() {
    const h = state?.hint
    if (h)
      void go(
        state?.guest === 'Signal'
          ? { op: 'sample', index: h.sample }
          : { op: 'inspect', x: h.x, y: h.y },
      )
  }
  async function exportReplay(copy = false) {
    stop()
    setError('')
    try {
      const replay = (await send({ op: 'export' })).replay
      if (!replay) throw new Error('Replay is unavailable.')
      if (copy) {
        const url = link(replay)
        setShare(url)
        try {
          await navigator.clipboard.writeText(url)
          setNotice('Replay link copied')
        } catch {
          openPopup('Share replay')
        }
      } else download(replay, 'afterimage-' + state?.guest.toLowerCase() + '.json')
    } catch (e) {
      fail(e)
    }
  }
  async function open(f?: File) {
    if (!f) return
    try {
      if (f.size > 8 * 1024 * 1024) throw new Error('Choose a file smaller than 8 MiB.')
      const buf = new Uint8Array(await f.arrayBuffer())
      if (/\.elf$/i.test(f.name) || (buf[0] === 127 && buf[1] === 69 && buf[2] === 76 && buf[3] === 70))
        void go({ op: 'load', guest: 'ELF', bytes: Array.from(buf) })
      else {
        const source = new TextDecoder().decode(buf)
        void go(
          /\.json$/i.test(f.name) || source.trim().startsWith('{')
            ? { op: 'import', replay: source }
            : { op: 'load', guest: 'Custom', source },
        )
      }
    } catch (e) {
      fail(e)
    }
  }
  useEffect(() => {
    const startup = () => {
      try {
        void go(fromHash() || { op: 'load', guest: 'Eclipse' })
      } catch (e) {
        fail(e)
      }
    }
    startup()
    window.addEventListener('hashchange', startup)
    return () => window.removeEventListener('hashchange', startup)
  }, [])
  useEffect(() => {
    if (!notice) return
    const id = setTimeout(() => setNotice(''), 2800)
    return () => clearTimeout(id)
  }, [notice])
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (
        e.defaultPrevented ||
        popup ||
        e.metaKey ||
        e.ctrlKey ||
        e.altKey ||
        (e.target as HTMLElement).closest('input,textarea,select,[contenteditable]')
      )
        return
      if (e.key === 'Escape') {
        stop()
        dismissError()
        return
      }
      if (!state) return
      if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') step(e.key === 'ArrowLeft', !e.shiftKey)
      else if (e.key === 'Home' || e.key === 'End')
        void go({
          op: 'seek',
          cursor: e.key === 'Home' ? state.start : state.len,
          sync: !!state.compare,
        })
      else if ((e.key === ' ' || e.key === 'Enter') && (e.target as HTMLElement).closest('button,a'))
        return
      else if (e.key === ' ') void play()
      else if (e.key === 'Enter') inspect()
      else if (e.key === 'r' || e.key === 'R') void go({ op: 'reset' })
      else if (e.key === '?') openPopup('Keyboard shortcuts')
      else if (tabs[+e.key - 1]) setTab(tabs[+e.key - 1])
      else return
      e.preventDefault()
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  })
  const app: Workbench | null = state
    ? {
        s: state,
        signal: state.guest === 'Signal' || !!state.samples.length || !!state.compare?.samples.length,
        tab,
        setTab,
        mode,
        setMode,
        live,
        setLive,
        go,
        fail,
        inspect,
        running,
        play,
        step,
        breaks,
        setBreaks: (pcs) => {
          setBreaks(pcs)
          void go({ op: 'breakpoints', pcs })
        },
        watch,
        setWatch,
        history,
        openEdit: (type, address, cursor, value) => {
          setEditor({ type, address, cursor, value })
          openPopup('Fork machine')
        },
        setBranches: () => openPopup('Branches'),
      }
    : null
  const errorBox = error && (
    <div className="error" role="alert">
      <CircleAlert />
      {error}
      <IconButton label="Dismiss error" onClick={dismissError}>
        <X />
      </IconButton>
    </div>
  )
  return (
    <main
      onDragOver={(e) => {
        e.preventDefault()
        if (e.dataTransfer.types.includes('Files')) setDrag(true)
      }}
      onDragLeave={(e) => {
        if (!(e.relatedTarget instanceof Node) || !e.currentTarget.contains(e.relatedTarget))
          setDrag(false)
      }}
      onDrop={(e) => {
        e.preventDefault()
        setDrag(false)
        void open(e.dataTransfer.files[0])
      }}
    >
      <header className="topbar">
        <h1>
          <img src={import.meta.env.BASE_URL + 'mark.svg'} alt="" />
          Afterimage
        </h1>
        <nav aria-label="Programs" className="guests">
          {guests.map(([name, Icon]) => (
            <button
              key={name}
              aria-pressed={state?.guest === name}
              onClick={() => void go({ op: 'load', guest: name })}
            >
              <Icon />
              {name}
            </button>
          ))}
        </nav>
        <div className="tools">
          {busy &&
            (busy === 'run' ? (
              <button
                className="progress"
                onClick={() => {
                  cancel()
                  stop()
                }}
              >
                Cancel
              </button>
            ) : (
              <span className="progress" role="status">
                {busy === 'fork' ? 'Replaying…' : 'Working…'}
              </span>
            ))}
          <IconButton label="Keyboard shortcuts" onClick={() => openPopup('Keyboard shortcuts')}>
            <Keyboard />
          </IconButton>
          <button aria-label="Files and runs" onClick={() => openPopup('Files & runs')}>
            <FolderOpen />
            <span>Files</span>
            <ChevronDown />
          </button>
          <button
            className="share"
            aria-label="Share"
            disabled={!state}
            onClick={() => void exportReplay(true)}
          >
            <Link2 />
            <span>Share</span>
          </button>
        </div>
      </header>
      {app ? (
        <>
          <div className="workspace">
            <Frame {...app} />
            <Inspector {...app} />
          </div>
          <Timeline {...app} />
        </>
      ) : (
        <div className="loading">
          {error ? (
            <button onClick={dismissError}>Open Eclipse</button>
          ) : (
            'Starting the RISC-V machine…'
          )}
        </div>
      )}
      <input
        hidden
        ref={file}
        type="file"
        accept=".json,.elf,.s,.asm,.bin"
        onChange={(e) => {
          void open(e.target.files?.[0])
          e.target.value = ''
        }}
      />
      {popup && (
        <Modal title={popup} close={close}>
          {popup === 'Keyboard shortcuts' && <KeyboardHelp />}
          {popup === 'Branches' && app && <Branches {...app} />}
          {popup === 'Fork machine' && app && editor && <EditMachine app={app} edit={editor} />}
          {popup === 'Files & runs' && (
            <div className="files">
              <p>
                Drop an ELF32 binary, assembly source or replay anywhere. Files stay on this device.
              </p>
              <button onClick={() => file.current?.click()}>
                <Upload />
                Open file
              </button>
              <button disabled={!state} onClick={() => void exportReplay()}>
                <Download />
                Export replay
              </button>
              {!!history.length && (
                <>
                  <div className="section-title">Recent runs</div>
                  {history.map((item, i) => (
                    <button key={i} onClick={() => void go({ op: 'import', replay: item.replay })}>
                      {item.title}
                    </button>
                  ))}
                </>
              )}
            </div>
          )}
          {popup === 'Share replay' && (
            <label className="share-fallback">
              Clipboard access unavailable. Copy this replay link.
              <input
                readOnly
                value={share}
                onFocus={(e) => e.target.select()}
                onClick={(e) => e.currentTarget.select()}
                autoFocus
              />
            </label>
          )}
          {errorBox}
        </Modal>
      )}
      {!popup && errorBox}
      {notice && (
        <div className="notice" role="status">
          <Check />
          {notice}
        </div>
      )}
      {drag && <div className="drop">Drop a guest or replay to open</div>}
    </main>
  )
}

createRoot(document.getElementById('root')!).render(<App />)
