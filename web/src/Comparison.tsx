import { FB, FRAME_BYTES } from './board'
import { useState } from 'react'
import { ChevronRight, GitBranch, GitFork, Undo2 } from 'lucide-react'
import { W, hex, number } from './format'
import { Code } from './parts'
import type { Trace } from './protocol'
import type { Workbench } from './workbench'

interface Pair {
  label: string
  active: number | null
  other: number | null
  pc?: number | null
}

function EventReadout({
  event,
  name,
  original,
}: {
  event: Trace | null
  name: string
  original: boolean
}) {
  if (!event)
    return (
      <div className="event-readout">
        <b>{name}</b> Initial state
      </div>
    )
  const address = event.mem?.addr
  const pixel =
    address != null && address >= FB && address < FB + FRAME_BYTES ? (address - FB) >>> 2 : null
  return (
    <div className="event-readout">
      <div className="line">
        <b className={original ? 'cyan' : 'amber'}>
          {name} #{number(event.id)}
        </b>
        <span className="spacer" />
        <Code asm={event.asm} />
      </div>
      <div>
        {pixel == null ? '' : 'Pixel (' + (pixel % W) + ', ' + Math.floor(pixel / W) + ') · '}
        {event.explanation}
      </div>
    </div>
  )
}

export function Comparison({ app }: { app: Workbench }) {
  const { s, go, setBranches, setTab, mode } = app
  const comp = s.compare!
  const d = comp.divergence
  const other = s.branches.find((b) => b.id === comp.branch)!
  const active = s.branches.find((b) => b.id === s.branch)!
  const changed = s.regs.filter((v, i) => v !== comp.regs[i]).length
  const [detail, setDetail] = useState<Pair | null>(null)
  const pairs: Pair[] = [
    { label: 'Last shared state', active: d.shared, other: d.shared },
    {
      label: 'First edit',
      active: d.edit ?? (d.edit_a != null ? d.shared : null),
      other: d.edit_a ?? (d.edit != null ? d.shared : null),
    },
    { label: 'Different result', active: d.result, other: d.result_a, pc: d.result_pc },
    { label: 'Control flow', active: d.control, other: d.control_a, pc: d.control_pc },
    {
      label: d.unmatched_output_event == null ? 'Changed output' : 'Paired output change',
      active: d.output,
      other: d.output_a,
    },
  ]
  const signal = app.signal
  const child = active.id > other.id ? active : other
  const edit = child.edit
  const register = edit && 'Reg' in edit ? edit.Reg : null
  const guided =
    register &&
    s.hint &&
    s.hint.reg === register[0] &&
    child.fork === s.hint.cursor &&
    child.parent === 0
  const editText = guided
    ? 'x' + register![0] + ' ' + s.hint!.was + ' → ' + register![1]
    : register
      ? 'x' + register[0] + ' ← ' + register[1]
      : edit && 'Mem' in edit
        ? hex(edit.Mem[0])
        : edit && 'Input' in edit
          ? 'input ' + edit.Input
          : null
  if (signal && d.sample != null)
    pairs.push({ label: 'First sample difference', active: d.sample_event_b, other: d.sample_event_a })
  if (!signal && d.frame != null)
    pairs.push({
      label: 'First changed frame · ' + d.frame,
      active: d.frame_event_b,
      other: d.frame_event_a,
    })
  const frameIndex = s.markers.indexOf(s.cursor)
  const common = Math.min(s.markers.length, comp.markers?.length ?? 0) - 1
  const back = common >= 0 && (s.cursor !== s.markers[common] || comp.cursor !== comp.markers[common])
  const inspectAnother = () => {
    const h = s.hint!
    void go(
      signal
        ? { op: 'sample', index: h.sample, branch: 0 }
        : { op: 'inspect', x: h.x, y: h.y, branch: 0 },
    )
  }
  function show(pair: Pair) {
    if (pair.active == null || pair.other == null) return
    if (detail?.label === pair.label && s.cursor === pair.active && comp.cursor === pair.other) {
      setDetail(null)
      return
    }
    void go({ op: 'seek', cursor: pair.active, peer: pair.other }).then((next) => {
      if (next) setDetail(pair)
    })
  }
  const lesson =
    guided &&
    register &&
    s.hint &&
    comp.matched &&
    Math.min(active.id, other.id) === 0 &&
    frameIndex >= 0 &&
    register[1] === s.hint.value
      ? s.guest === 'Eclipse'
        ? 'The palette offset changed from ' + s.hint.was + ' to ' + s.hint.value + '. Drag to compare.'
        : s.guest === 'Orbit'
          ? 'A threshold of ' +
            s.hint.value +
            ' skips the burn at tick ' +
            s.hint.was +
            '. Compare the paths.'
          : 'The sequence now includes all ' + s.hint.value + ' notes. Listen to each recording.'
      : null
  const text = signal
    ? 'Compare the recorded waveforms, or listen to each branch.'
    : mode === 'Difference'
      ? 'Amber marks every pixel whose RGBA bytes differ.'
      : mode === 'Active'
        ? 'Showing the active branch. Select any pixel to see both writers.'
        : 'Drag the divider or select a pixel to compare both writes.'
  return (
    <div className="comparison">
      <div className="overline">
        <GitBranch /> Branch comparison
      </div>
      <h2>
        {signal
          ? d.sample == null
            ? 'No sample changed'
            : 'First change at sample ' + number(d.sample - 1)
          : number(comp.changed) + (comp.changed === 1 ? ' pixel' : ' pixels') + ' changed'}
      </h2>
      <p>{mode === 'Split' && lesson ? lesson : text}</p>
      <div className="compare-legend">
        {[other, active]
          .sort((a, b) => a.id - b.id)
          .map((b) => (
            <button
              key={b.id}
              className={b.id === child.id ? 'amber' : 'cyan'}
              title={b.id === s.branch ? 'Manage branches' : 'Switch to ' + b.name}
              onClick={() =>
                b.id === s.branch ? setBranches() : void go({ op: 'switch', branch: b.id })
              }
            >
              <GitBranch />
              <span>{b.name}</span>
              <span>#{number(b.id === s.branch ? s.cursor : comp.cursor)}</span>
            </button>
          ))}
      </div>
      <div className="section-title">
        Divergence
        <span className={comp.matched ? '' : 'amber'}>
          {comp.matched
            ? frameIndex >= 0
              ? 'Frame ' + (frameIndex + 1) + ' matched'
              : 'Shared prefix'
            : 'Unmatched frame markers'}
        </span>
      </div>
      {pairs.map((pair) => {
        const open =
          detail?.label === pair.label && pair.active === s.cursor && pair.other === comp.cursor
        // A missing edit on one side refers to that side's unchanged fork state.
        const id = pair.label === 'First edit' ? (d.edit ?? d.edit_a) : pair.active
        return (
          <div key={pair.label}>
            <button
              className="event-row"
              aria-expanded={open}
              disabled={pair.active == null || pair.other == null || pair.active > s.len}
              onClick={() => show(pair)}
            >
              <span>{pair.label}</span>
              {pair.pc != null && <code>{hex(pair.pc)}</code>}
              {pair.label === 'First edit' && editText && child.fork + 1 === id && (
                <code className="edit-label">{editText}</code>
              )}
              <b>{id != null ? '#' + number(id) : 'None'}</b>
              <ChevronRight className={open ? 'rotated' : ''} />
            </button>
            {open && (
              <div className="event-pair">
                {[
                  { branch: active, event: s.last },
                  { branch: other, event: comp.last },
                ]
                  .sort((a, b) => a.branch.id - b.branch.id)
                  .map(({ branch, event }) => (
                    <EventReadout
                      key={branch.id}
                      event={event}
                      name={branch.name}
                      original={branch.id !== child.id}
                    />
                  ))}
              </div>
            )}
          </div>
        )
      })}
      {d.unmatched_output_event != null && (
        <div className="event-pair">
          <div className="event-readout">
            <b className="amber">Unmatched output</b> ·{' '}
            {d.unmatched_output_branch === s.branch ? active.name : other.name} #
            {number(d.unmatched_output_event)}
            <div>The other branch has no corresponding recorded output.</div>
          </div>
        </div>
      )}
      <button className="event-row" onClick={() => setTab('State')}>
        <span>Register differences</span>
        <b>{changed}</b>
        <ChevronRight />
      </button>
      <div className="compare-actions">
        {back ? (
          <button
            className="link"
            onClick={() =>
              void go({ op: 'seek', cursor: s.markers[common], peer: comp.markers[common] })
            }
          >
            <Undo2 />
            Frame {common + 1}
          </button>
        ) : (
          s.hint &&
          (s.branch === 0 || other.id === 0) && (
            <button className="amber" onClick={inspectAnother}>
              <GitFork />
              Edit again
            </button>
          )
        )}
        <button onClick={setBranches}>Branches</button>
        <button onClick={() => void go({ op: 'compare', branch: null })}>Exit comparison</button>
      </div>
    </div>
  )
}
