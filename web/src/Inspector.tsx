import { FB, INPUT, SAMPLE, RAM_SIZE } from './board'
import { useEffect, useState } from 'react'
import { Expand, Minimize2, Code2, Cpu, FileCode2, Pencil, ScanSearch, Search, X } from 'lucide-react'
import { aliases, hex, integer, number, offset } from './format'
import { IconButton } from './parts'
import { Investigation } from './TracePanel'
import { Assembly, Source } from './CodePanes'
import type { Instruction } from './protocol'
import type { Workbench } from './workbench'

function Machine({ s, go, watch, setWatch, openEdit, fail }: Workbench) {
  const [panel, setPanel] = useState('Registers')
  const initial = s.selection
    ? s.selection.sample != null
      ? SAMPLE
      : FB + offset(s.selection)
    : s.memory.addr
  const [addr, setAddr] = useState(hex(initial))
  function jump(address: number) {
    setAddr(hex(address))
    void go({ op: 'memory', addr: address })
  }
  function withAddr(fn: (n: number) => void) {
    try {
      fn(integer(addr, RAM_SIZE - 1))
    } catch (e) {
      fail(e)
    }
  }
  return (
    <>
      <div className="pane-head">
        <div className="segments">
          {['Registers', 'Memory', 'Stack'].map((label) => (
            <button
              key={label}
              aria-pressed={panel === label}
              onClick={() => {
                setPanel(label)
                if (label === 'Stack') jump(s.regs[2])
              }}
            >
              {label}
            </button>
          ))}
        </div>
        <button onClick={() => openEdit('input', INPUT)}>Input</button>
      </div>
      {panel === 'Registers' ? (
        <div className="scroll machine">
          <div className="machine-note">Select a register to fork at #{number(s.cursor)}.</div>
          <div className="reg-grid">
            {s.regs.map((value, i) => {
              const diff = s.compare
                ? value !== s.compare.regs[i]
                : s.last?.rd === i && s.last?.before !== value
              return (
                <button
                  key={i}
                  disabled={!i}
                  className={diff ? 'modified' : ''}
                  onClick={() => openEdit('register', i)}
                  title={
                    'x' +
                    i +
                    ' · ' +
                    aliases[i] +
                    ' = ' +
                    value +
                    (diff ? ' from ' + hex(s.compare?.regs[i] ?? s.last!.before) : '')
                  }
                >
                  <span>
                    x{i} <small>{aliases[i]}</small>
                  </span>
                  {diff && <Pencil />}
                  <b>{hex(value)}</b>
                </button>
              )
            })}
          </div>
        </div>
      ) : (
        <div className="scroll machine">
          <form
            className="address-input"
            onSubmit={(e) => {
              e.preventDefault()
              withAddr(jump)
            }}
          >
            <input aria-label="Memory address" value={addr} onChange={(e) => setAddr(e.target.value)} />
            <IconButton type="submit" label="Go to address">
              <Search />
            </IconButton>
            <button type="button" onClick={() => withAddr((addr) => void go({ op: 'previous', addr }))}>
              Previous write
            </button>
            <button type="button" onClick={() => withAddr(setWatch)}>
              Watch
            </button>
          </form>
          {watch != null && (
            <button className="link" onClick={() => setWatch(undefined)}>
              Watching {hex(watch)}
              <X />
            </button>
          )}
          <div className="machine-note">
            Select a byte to edit. The address column updates the watch target field.
          </div>
          {Array.from({ length: Math.ceil(s.memory.bytes.length / 8) }, (_, row) => {
            const start = s.memory.addr + row * 8
            const write = s.last?.mem
            return (
              <div key={start} className="memory-row">
                <button onClick={() => setAddr(hex(start))}>{hex(start, 5)}</button>
                {s.memory.bytes.slice(row * 8, row * 8 + 8).map((byte, i) => (
                  <button
                    key={i}
                    title={hex(start + i)}
                    className={
                      write?.write && start + i >= write.addr && start + i < write.addr + write.size
                        ? 'modified'
                        : ''
                    }
                    onClick={() => openEdit('memory', start + i)}
                  >
                    {hex(byte, 2).slice(2)}
                  </button>
                ))}
              </div>
            )
          })}
        </div>
      )}
    </>
  )
}
const tabs = [
  ['Trace', ScanSearch],
  ['Assembly', Code2],
  ['Source', FileCode2],
  ['State', Cpu],
] as const
export function Inspector(app: Workbench) {
  const { tab, setTab, s } = app
  const [target, follow] = useState<Instruction>()
  const [expanded, setExpanded] = useState(false)
  useEffect(() => {
    if (!expanded) return
    function escape(e: KeyboardEvent) {
      if (e.key === 'Escape' && !document.querySelector('dialog[open]')) setExpanded(false)
    }
    window.addEventListener('keydown', escape)
    return () => window.removeEventListener('keydown', escape)
  }, [expanded])
  useEffect(() => setExpanded(false), [s.image, s.branch])
  useEffect(() => {
    follow(undefined)
  }, [s.pc, s.image, s.branch, s.disassemblyPc])
  return (
    <aside className={'inspector' + (expanded ? ' expanded' : '')} aria-label="Inspector">
      <nav aria-label="Inspector views">
        {tabs.map(([label, Icon]) => (
          <button
            key={label}
            aria-pressed={tab === label}
            onClick={() => {
              follow(undefined)
              setTab(label)
            }}
          >
            <Icon />
            {label}
          </button>
        ))}
        <IconButton
          className="expand-inspector"
          label={expanded ? 'Restore inspector' : 'Expand inspector'}
          onClick={() => setExpanded(!expanded)}
        >
          {expanded ? <Minimize2 /> : <Expand />}
        </IconButton>
      </nav>
      {tab === 'Trace' && <Investigation key={s.image + '-' + s.branch} {...app} />}
      {tab === 'Assembly' && <Assembly app={app} target={target} follow={follow} />}
      <div className="source-container" hidden={tab !== 'Source'}>
        <Source key={s.image + s.source} app={app} target={target} follow={follow} />
      </div>
      {tab === 'State' && <Machine {...app} />}
    </aside>
  )
}
