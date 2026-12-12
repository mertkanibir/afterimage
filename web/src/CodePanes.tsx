import { RAM_SIZE } from './board'
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { ChevronRight, Crosshair, Download, Undo2 } from 'lucide-react'
import { download, hex, integer } from './format'
import { Code, IconButton } from './parts'
import type { Instruction } from './protocol'
import type { Workbench } from './workbench'

interface PaneProps {
  app: Workbench
  target: Instruction | undefined
  follow: (instruction: Instruction | undefined) => void
}

export function Assembly({ app, target, follow }: PaneProps) {
  const { s, breaks, setBreaks, setTab, go, fail } = app
  const selected = useRef<HTMLDivElement>(null)
  const scroll = useRef<HTMLDivElement>(null)
  const focus = target ?? s.instructions.find((ins) => ins.pc === (s.disassemblyPc ?? s.pc))
  const [address, setAddress] = useState(hex(s.disassemblyPc ?? s.pc))
  useEffect(() => setAddress(hex(s.disassemblyPc ?? s.pc)), [s.pc, s.disassemblyPc])
  function jump(pc: number | null) {
    follow(undefined)
    void go({ op: 'disassemble', pc })
  }
  useLayoutEffect(() => {
    const box = scroll.current
    const row = selected.current
    // Scroll just this pane. scrollIntoView on mobile would also move the transport.
    if (box && row)
      box.scrollTop +=
        row.getBoundingClientRect().top -
        box.getBoundingClientRect().top -
        (box.clientHeight - row.offsetHeight) / 2
  }, [focus?.pc])
  function toggle(address: number) {
    setBreaks(breaks.includes(address) ? breaks.filter((v) => v !== address) : [...breaks, address])
  }
  return (
    <>
      <div className="pane-head">
        <button className="pc-jump" title="Follow current PC" onClick={() => jump(null)}>
          <Crosshair />
          PC <b>{hex(s.pc)}</b>
        </button>
        <form
          className="go-pc"
          onSubmit={(e) => {
            e.preventDefault()
            try {
              jump(integer(address, RAM_SIZE - 1))
            } catch (err) {
              fail(err)
            }
          }}
        >
          <input
            aria-label="Disassembly address"
            value={address}
            onChange={(e) => setAddress(e.target.value)}
          />
          <IconButton type="submit" label="Disassemble address">
            <ChevronRight />
          </IconButton>
        </form>
        <span>
          {breaks.length} breakpoint{breaks.length !== 1 ? 's' : ''}
        </span>
      </div>
      <div className="scroll assembly" ref={scroll}>
        {s.instructions.map((ins) => (
          <div key={ins.pc}>
            {ins.symbol && <div className="symbol">{ins.symbol}</div>}
            <div
              ref={ins.pc === focus?.pc ? selected : undefined}
              className={
                'asm-row' +
                (ins.pc === s.pc ? ' selected' : '') +
                (ins.pc === focus?.pc && ins.pc !== s.pc ? ' targeted' : '')
              }
            >
              <button
                aria-pressed={breaks.includes(ins.pc)}
                aria-label={'Breakpoint ' + hex(ins.pc, 5)}
                title={'Toggle breakpoint at ' + hex(ins.pc)}
                onClick={() => toggle(ins.pc)}
              >
                <i />
                {ins.pc === s.pc && <ChevronRight />}
                {hex(ins.pc, 5)}
              </button>
              <button
                className="word-link"
                title={hex(ins.word) + '  ' + ins.source}
                onClick={() => follow(ins)}
              >
                <Code asm={ins.asm} />
              </button>
              {ins.line && (
                <button
                  title={ins.source}
                  aria-label={'L' + ins.line + ' source at ' + hex(ins.pc)}
                  onClick={() => {
                    follow(ins)
                    setTab('Source')
                  }}
                >
                  L{ins.line}
                </button>
              )}
            </div>
          </div>
        ))}
      </div>
      {focus && (
        <div className="asm-focus">
          <div className="line">
            <code>{hex(focus.pc)}</code>
            <span className="muted">{hex(focus.word)}</span>
            <span className="spacer" />
            {focus.line && (
              <button
                className="link"
                onClick={() => {
                  follow(focus)
                  setTab('Source')
                }}
              >
                Line {focus.line}
                <ChevronRight />
              </button>
            )}
            {!!breaks.length && <button onClick={() => setBreaks([])}>Clear breaks</button>}
          </div>
          <pre>{focus.source.trim() || focus.asm}</pre>
        </div>
      )}
    </>
  )
}

const lineHeight = 21
const gutterPadding = 10
const maxLines = 120
export function Source({ app, target, follow }: PaneProps) {
  const { s, go, tab, setTab } = app
  const active = target ?? s.instructions.find((i) => i.pc === (s.disassemblyPc ?? s.pc))
  const [text, setText] = useState(s.source)
  const [top, setTop] = useState(0)
  const [line, setLine] = useState(active?.line ?? 1)
  const area = useRef<HTMLTextAreaElement>(null)
  const dirty = text !== s.source
  const lines = useMemo(() => text.split('\n'), [text])
  const lineMap = useMemo(() => {
    const map = new Map<number, Instruction>()
    for (const ins of s.instructions)
      if (ins.line && (!map.has(ins.line) || ins.pc === active?.pc)) map.set(ins.line, ins)
    return map
  }, [active?.pc, s.instructions])
  const mapped = dirty ? null : lineMap.get(line)
  async function showLine(n: number) {
    const ins = lineMap.get(n)
    if (ins) follow(ins)
    else if (!(await go({ op: 'source', line: n }))) return
    setTab('Assembly')
  }
  // The textarea is native. Only the visible part of the numbered gutter is
  // materialized, including for a file containing hundreds of thousands of lines.
  const firstLine = Math.max(0, Math.floor(top / lineHeight) - 4)
  const visible = lines.slice(firstLine, firstLine + maxLines)

  useLayoutEffect(() => {
    const el = area.current
    if (!el || tab !== 'Source' || !active?.line || dirty) return
    const start = lines.slice(0, active.line - 1).reduce((n, l) => n + l.length + 1, 0)
    el.setSelectionRange(start, start + (lines[active.line - 1]?.length ?? 0))
    const center = () => {
      el.scrollTop = Math.max(0, (active.line! - 1) * lineHeight - el.clientHeight / 2)
      setTop(el.scrollTop)
    }
    center()
    setLine(active.line)
    const observer = new ResizeObserver(center)
    observer.observe(el)
    return () => observer.disconnect()
  }, [active?.pc, dirty, tab])
  if (!s.source)
    return tab === 'Source' ? (
      <p className="scroll">
        This binary has no embedded source. Open Assembly for symbols and machine code.
      </p>
    ) : null
  return (
    <>
      <div className="pane-head">
        <span>
          {s.guest}.s {dirty ? '· edited' : ''}
        </span>
        <span className="spacer" />
        {!dirty ? (
          <button
            className="source-map"
            title="Jump to disassembly"
            onClick={() => void showLine(line)}
          >
            L{line}
            {mapped && ' · ' + hex(mapped.pc)}
            <ChevronRight />
          </button>
        ) : (
          <span>Line {line}</span>
        )}
        <IconButton
          label="Download assembly"
          onClick={() => download(text, s.guest.toLowerCase() + '.s', 'text/plain')}
        >
          <Download />
        </IconButton>
      </div>
      <div className="editor">
        <div aria-label="Source lines">
          <div style={{ transform: 'translateY(' + (firstLine * lineHeight - top) + 'px)' }}>
            {visible.map((_, i) => {
              const n = firstLine + i + 1
              const ins = dirty ? null : lineMap.get(n)
              return !dirty ? (
                <button
                  key={n}
                  className={n === line ? 'active' : ''}
                  onClick={() => void showLine(n)}
                  title={ins ? hex(ins.pc) + ' · ' + ins.asm : 'Find instruction'}
                  aria-label={'Disassemble line ' + n}
                >
                  {n}
                </button>
              ) : (
                <span key={n} className={n === line ? 'active' : ''}>
                  {n}
                </span>
              )
            })}
          </div>
        </div>
        <div className="editing-area">
          <i
            aria-hidden
            style={{ top: gutterPadding + (line - 1) * lineHeight - top, height: lineHeight }}
          />
          <textarea
            ref={area}
            value={text}
            onChange={(e) => setText(e.target.value)}
            spellCheck={false}
            autoCapitalize="off"
            autoCorrect="off"
            wrap="off"
            aria-label="Assembly source"
            onSelect={(e) => {
              const el = e.currentTarget
              setLine(el.value.slice(0, el.selectionStart).split('\n').length)
            }}
            onScroll={(e) => setTop(e.currentTarget.scrollTop)}
          />
        </div>
      </div>
      <div className="pane-head">
        <button disabled={!dirty} onClick={() => setText(s.source)}>
          <Undo2 />
          Revert
        </button>
        <button
          className="primary"
          onClick={() => void go({ op: 'load', guest: 'Custom', source: text })}
        >
          Assemble &amp; run
        </button>
      </div>
    </>
  )
}
