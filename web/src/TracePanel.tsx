import { FB, FRAME, SAMPLE } from './board'
import { useLayoutEffect, useRef, useState } from 'react'
import { ArrowRight, ChevronRight, CircleDot, GitFork, ScanSearch, Undo2 } from 'lucide-react'
import { color, hex, number, offset, word } from './format'
import { Code, Lens } from './parts'
import { Comparison } from './Comparison'
import type { Trace } from './protocol'
import type { Workbench } from './workbench'

function TraceDetails({ t, app, follow }: { t: Trace; app: Workbench; follow: (id: number) => void }) {
  const { go, setTab, openEdit } = app
  const jump = (tab: 'Assembly' | 'Source') =>
    void go({ op: 'trace', id: t.id }).then((r) => r && setTab(tab))
  return (
    <div className="evidence">
      <div className="line">
        <button title="Jump to instruction" onClick={() => jump('Assembly')}>
          {hex(t.pc)}
        </button>
        <span className="muted">{hex(t.word)}</span>
        <span className="spacer" />
        {t.line && (
          <button className="link" title={t.source} onClick={() => jump('Source')}>
            Line {t.line}
          </button>
        )}
      </div>
      {t.source && <pre title={t.source}>{t.source.trim()}</pre>}
      <div className="line operand-list">
        {t.rs1 != null && (
          <span>
            x{t.rs1} = {hex(t.v1)}
          </span>
        )}
        {t.rs2 != null && (
          <span>
            x{t.rs2} = {hex(t.v2)}
          </span>
        )}
      </div>
      {t.mem ? (
        <div>
          {hex(t.mem.addr)} · {t.mem.size} B · {hex(t.mem.before)}{' '}
          {t.mem.write && '→ ' + hex(t.mem.after)}
        </div>
      ) : t.rd != null ? (
        <div>
          x{t.rd} · {hex(t.before)} → {hex(t.after)}
        </div>
      ) : (
        <div>next PC {hex(t.nextPc)}</div>
      )}
      {!t.mem?.write && t.mem && !t.deps.some((d) => d.label === 'loaded bytes') && (
        <p>Loaded bytes from the initial image.</p>
      )}
      <div className="dependency-list">
        {t.deps.map((dep, i) => (
          <button key={i} disabled={!dep.id} onClick={() => follow(dep.id)}>
            {dep.label === 'control' ? 'control context' : dep.label}{' '}
            {dep.id ? '#' + number(dep.id) : 'initial'}
            <ChevronRight />
          </button>
        ))}
        {!!t.rd && (
          <button className="edit-output" onClick={() => openEdit('register', t.rd!, t.id, t.after)}>
            <GitFork />
            Edit x{t.rd} after #{number(t.id)}
          </button>
        )}
      </div>
      {t.deps.some((d) => d.label === 'control') && (
        <p className="control-note">
          Control context shows the preceding branch. It need not have caused this result.
        </p>
      )}
    </div>
  )
}

function Fix({ app }: { app: Workbench }) {
  const { s, go, fail } = app
  const hint = s.hint!
  const [value, setValue] = useState('' + hint.value)
  const label =
    s.guest === 'Eclipse' ? 'Palette offset' : s.guest === 'Orbit' ? 'Burn threshold' : 'Loop length'
  return (
    <form
      className="fix"
      onSubmit={(e) => {
        e.preventDefault()
        try {
          const n = word(value)
          void go({ op: 'fork', cursor: hint.cursor, edit: { reg: hint.reg, value: n } })
        } catch (e) {
          fail(e)
        }
      }}
    >
      <div className="fix-heading">
        <span>{label} · suggested edit</span>
        <button
          type="button"
          title="Inspect the instruction that sets this register"
          onClick={() => void go({ op: 'trace', id: hint.cursor })}
        >
          after #{number(hint.cursor)}
        </button>
      </div>
      <div className="fix-action">
        <label>
          <code>
            x{hint.reg} <span>{hint.was}</span>
          </code>
          <ArrowRight />
          <input
            data-testid="fix-value"
            aria-label="New register value"
            autoComplete="off"
            value={value}
            onChange={(e) => setValue(e.target.value)}
          />
        </label>
        <button data-testid="fork" className="primary fork" type="submit">
          <GitFork />
          Fork &amp; fix
        </button>
      </div>
    </form>
  )
}

function Graph({ app, preview }: { app: Workbench; preview: boolean }) {
  const { s, go, inspect } = app
  const { trace, selection, hint } = s
  const [expanded, setExpanded] = useState<number | null>(null)
  const [trail, setTrail] = useState<number[]>([])
  const [full, setFull] = useState(false)
  const t = trace[0]
  const branch =
    hint &&
    trace.find((node) => (node.word & 127) === 0x63 && (node.rs1 === hint.reg || node.rs2 === hint.reg))
  const root = selection?.writers[0]
  async function jump(id: number, back = false) {
    const next = await go({ op: 'trace', id })
    if (!next) return
    setTrail((items) => (back ? items.slice(0, -1) : id === root ? [] : [...items.slice(-63), t.id]))
    setExpanded(id === root ? null : (next.trace[0]?.uid ?? null))
    setFull(false)
  }
  const collapse = trace.length > 7 && !full && !preview
  return (
    <>
      <div className="section-title">
        {preview ? 'Last write' : 'Value history'}
        <span className="graph-links">
          {!preview && trail.length > 0 && (
            <button
              title="Previous dependency"
              className="writer-link"
              onClick={() => void jump(trail[trail.length - 1], true)}
            >
              <Undo2 />
              Back
            </button>
          )}
          {!preview && root ? (
            <button
              className="writer-link"
              title="Return to the writing instruction"
              onClick={() => void jump(root)}
            >
              Write #{number(root)}
            </button>
          ) : (
            <span>Event #{number(t.id)}</span>
          )}
        </span>
      </div>
      {preview && (
        <div className="source-preview">
          <span>{hex(t.pc)}</span>
          <code>{t.source.trim() || t.asm}</code>
        </div>
      )}
      {!preview && branch && branch.id !== t.id && (
        <button className="branch-shortcut" onClick={() => void jump(branch.id)}>
          <span>Jump to branch</span>
          <code>
            x{branch.rs1} = {branch.v1} · x{branch.rs2} = {branch.v2}
          </code>
          <ChevronRight />
        </button>
      )}
      <div className="trace-list">
        {trace.slice(0, preview ? 1 : trace.length).map((node, i) => {
          if (collapse && i >= 2 && i < trace.length - 2)
            return i === 2 ? (
              <button key="expand" className="expand-path" onClick={() => setFull(true)}>
                Show {trace.length - 4} intermediate events
                <ChevronRight />
              </button>
            ) : null
          const open = expanded === node.uid
          const active = s.cursor + 1 === node.id
          const edge = i > 0 && trace[i - 1]?.deps.find((dep) => dep.id === node.id)?.label
          const store =
            !preview && node.mem?.write && node.mem.addr !== SAMPLE && node.mem.addr !== FRAME
          return (
            <div key={node.uid} className={'trace-node' + (active ? ' selected' : '')}>
              <button
                data-testid="trace-event"
                aria-expanded={open}
                onClick={() => {
                  if (preview) inspect()
                  else if (!active) void jump(node.id)
                  else setExpanded(open ? null : node.uid)
                }}
                title={'#' + number(node.id) + ' · ' + hex(node.pc) + ' · ' + node.source.trim()}
              >
                <i />
                <span className="trace-value">
                  <span className="instruction">
                    <Code asm={node.asm} />
                    {edge && <small>{edge === 'control' ? 'control context' : edge}</small>}
                    <span>{node.line ? 'L' + node.line : hex(node.pc, 5)}</span>
                  </span>
                  <span className="meaning">
                    {store ? (
                      <span className="stored">
                        {hex(node.mem!.before)} → {hex(node.mem!.after)}
                      </span>
                    ) : (
                      node.explanation
                    )}
                  </span>
                </span>
                <ChevronRight className={open ? 'rotated' : ''} />
              </button>
              {open && <TraceDetails t={node} app={app} follow={jump} />}
            </div>
          )
        })}
      </div>
      {full && (
        <button className="link" onClick={() => setFull(false)}>
          Collapse intermediate events
        </button>
      )}
      {preview && t.mem && (
        <div className="memory-change">
          <span>
            Previous value <b>{hex(t.mem.before)}</b>
          </span>
          <ArrowRight />
          <span>
            Stored value <b>{hex(t.mem.after)}</b>
          </span>
        </div>
      )}
    </>
  )
}

// Each byte can have a different producer. Keep the common four-byte
// store compact and reveal the individual lanes only for mixed ownership.
function PixelLanes({ app }: { app: Workbench }) {
  const { s, go } = app
  const point = s.selection
  if (!point || point.sample != null) return null
  const sides = [{ branch: s.branch, lanes: point.lanes, frame: s.reference }]
  if (s.compare)
    sides.push({ branch: s.compare.branch, lanes: s.compare.lanes, frame: s.compare.frame })
  if (!sides.some((side) => new Set(side.lanes).size > 1)) return null
  async function jump(branch: number, id: number) {
    if (!point) return
    if (branch !== s.branch) {
      const next = await go({ op: 'inspect', x: point.x, y: point.y, branch })
      if (!next || next.cursor === id - 1) return
    }
    await go({ op: 'trace', id })
  }
  return (
    <section className="byte-producers" aria-label="Byte producers">
      {sides.map(({ branch, lanes, frame }) => (
        <div key={branch}>
          <div className="section-title">
            {s.compare ? s.branches.find((b) => b.id === branch)?.name : 'Byte producers'}
          </div>
          <div className="lanes">
            {lanes.map((id, i) => {
              const channel = 'RGBA'[i]
              const value = hex(frame[offset(point) + i], 2)
              const active = s.branch === branch && id === s.cursor + 1
              return (
                <button
                  key={channel}
                  type="button"
                  disabled={id == null}
                  title={hex(FB + offset(point) + i)}
                  aria-pressed={active}
                  onClick={() => {
                    if (id != null) void jump(branch, id)
                  }}
                >
                  <span>
                    {channel} {value}
                  </span>
                  <span>{id == null ? 'Initial' : '#' + number(id)}</span>
                </button>
              )
            })}
          </div>
        </div>
      ))}
    </section>
  )
}

export function Investigation(app: Workbench) {
  const { s, go, inspect, signal } = app
  const { selection, trace, hint, compare } = s
  const point = selection || hint
  const preview = !!(!selection && hint && s.branch === 0 && s.cursor === s.len)
  const focused = !!(!selection && s.focus && trace[0])
  const frame = selection ? s.reference : s.frame
  const sample = point?.sample ?? 0
  const scroll = useRef<HTMLDivElement>(null)
  const key = selection ? [selection.x, selection.y, selection.sample].join(',') : 'event'
  useLayoutEffect(() => {
    if (scroll.current && s.focus) scroll.current.scrollTop = 0
  }, [key, s.focus])
  if (compare && !selection && !focused)
    return (
      <div className="scroll">
        <Comparison app={app} />
      </div>
    )
  const guided = !!(
    selection &&
    hint &&
    !s.branch &&
    (signal
      ? selection.sample === hint.sample
      : (selection.x === hint.x && selection.y === hint.y) || trace.some((t) => t.id === hint.cursor))
  )
  return (
    <>
      <div
        ref={scroll}
        className={
          'scroll investigation' +
          (selection || focused ? ' tracing' : '') +
          (preview ? ' preview' : '')
        }
      >
        {focused ? (
          <>
            <div className="overline">Before event #{number(s.focus!)}</div>
            <h2>{hex(trace[0].pc)}</h2>
            <Graph app={app} preview={false} />
          </>
        ) : (selection || preview) && point ? (
          <>
            <div className="pixel-info">
              {signal ? (
                <div className="wave-icon">
                  <ScanSearch />
                </div>
              ) : (
                <Lens frame={frame} point={point} />
              )}
              <div>
                <div className="overline">
                  {preview
                    ? 'Inspection target'
                    : selection?.writers.includes(s.cursor + 1)
                      ? 'Before store'
                      : 'Selected ' + (signal ? 'sample' : 'pixel')}
                </div>
                <h2>
                  {signal ? 'Sample ' + number(sample) : 'Pixel (' + point.x + ', ' + point.y + ')'}
                </h2>
                {signal ? (
                  <code>{s.samples[sample]} · PCM16</code>
                ) : (
                  <div className="line">
                    <span className="swatch" style={{ background: color(frame, point, true) }} />
                    <code title={color(frame, point, true)}>
                      {color(frame, point, frame[offset(point) + 3] !== 255)}
                    </code>
                    <span className="muted">{hex(FB + offset(point))}</span>
                  </div>
                )}
              </div>
            </div>
            {preview && <p>{hint!.description}</p>}
            {selection && <PixelLanes app={app} />}
            {selection &&
              compare &&
              ![selection.lanes, compare.lanes].some((lanes) => new Set(lanes).size > 1) && (
                <div className="write-tags">
                  {selection.writers.map((id) => (
                    <button
                      key={id}
                      onClick={() => void go({ op: 'trace', id })}
                      className={id - 1 === s.cursor ? 'current' : ''}
                    >
                      {compare ? s.branches.find((b) => b.id === s.branch)?.name : 'Write'} #
                      {number(id)}
                    </button>
                  ))}
                  {compare?.writers.map((id) => (
                    <button
                      key={id}
                      onClick={async () => {
                        const next = await go(
                          signal
                            ? { op: 'sample', index: sample, branch: compare.branch }
                            : { op: 'inspect', x: point.x, y: point.y, branch: compare.branch },
                        )
                        if (next && next.cursor + 1 !== id) await go({ op: 'trace', id })
                      }}
                    >
                      {s.branches.find((b) => b.id === compare.branch)?.name} #{number(id)}
                    </button>
                  ))}
                </div>
              )}
            {compare && guided && (
              <button
                className="link"
                onClick={() => void go({ op: 'compare', branch: compare.branch })}
              >
                Back to comparison
              </button>
            )}
            {trace.length && (preview || selection?.writers.length) ? (
              <>
                <Graph app={app} preview={preview} key={key} />
                {!preview && !guided && hint && !compare && (
                  <button className="link goto" onClick={inspect}>
                    Investigate the suggested {signal ? 'sample' : 'pixel'}
                    <ArrowRight />
                  </button>
                )}
              </>
            ) : (
              <p>No store has written this location. These bytes come from the initial image.</p>
            )}
          </>
        ) : (
          <div className="now">
            <div className="overline">
              <CircleDot /> Current instruction
            </div>
            <h2>{hex(s.pc)}</h2>
            <Code asm={s.instructions.find((i) => i.pc === s.pc)?.asm || s.status} />
            <p>
              {signal
                ? 'Select a sample to inspect its history.'
                : 'Select any pixel in the framebuffer to inspect the instructions that produced it.'}
            </p>
            {s.last && (
              <>
                <div className="section-title">Previous event · #{number(s.cursor)}</div>
                <Code asm={s.last.asm} />
                <TraceDetails t={s.last} app={app} follow={(id) => void go({ op: 'trace', id })} />
              </>
            )}
          </div>
        )}
      </div>
      {preview ? (
        <div className="action-box">
          <button className="primary" onClick={inspect}>
            <ScanSearch />
            {signal ? 'Trace this sample' : 'Trace this pixel'}
            <ArrowRight />
          </button>
        </div>
      ) : guided ? (
        <Fix app={app} />
      ) : compare ? (
        <div className="action-box">
          <button onClick={() => void go({ op: 'compare', branch: compare.branch })}>
            Back to comparison
          </button>
        </div>
      ) : null}
    </>
  )
}
