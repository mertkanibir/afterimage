import { useState, useRef, useEffect } from 'react'
import {
  ChevronsLeft,
  ChevronsRight,
  StepBack,
  StepForward,
  Play,
  Pause,
  RotateCcw,
  ZoomIn,
  ZoomOut,
  Flag,
  ArrowRight,
} from 'lucide-react'
import { IconButton } from './parts'
import { Tracks } from './Tracks'
import { clamp, hex, integer, number, pointer } from './format'
import type { Workbench } from './workbench'

export function Timeline({ s, go, step, play, running, fail, breaks, watch }: Workbench) {
  const [zoom, setZoom] = useState(1)
  const [manual, setManual] = useState<string | null>(null)
  const [drag, setDrag] = useState<number | null>(null)
  const [tip, setTip] = useState<number | null>(null)
  const anchor = useRef<number>(0)
  const current = s.branches.find((b) => b.id === s.branch)!
  const peer = s.branches.find((b) => b.id === s.compare?.branch)
  const fork = s.compare?.divergence.shared ?? (current.parent != null ? current.fork : null)
  const span = Math.max(1, Math.ceil((s.len - s.start) / zoom))
  const left =
    drag == null
      ? clamp(s.cursor - Math.round(span / 2), s.start, Math.max(s.start, s.len - span))
      : anchor.current
  const ratio = (event: number) => (event - left) / span
  const percent = (event: number) => ratio(event) * 100 + '%'
  const target = (e: React.PointerEvent<HTMLDivElement>) =>
    Math.min(s.len, Math.round(pointer(e, e.currentTarget).x * span + left))
  const scheduled = useRef<number | undefined>(undefined)
  const pending = useRef(0)
  const seek = (cursor: number) => void go({ op: 'seek', cursor, sync: !!s.compare })
  const stopDrag = () => {
    if (scheduled.current != null) cancelAnimationFrame(scheduled.current)
    scheduled.current = undefined
    setDrag(null)
    setTip(null)
  }
  const glide = (cursor: number) => {
    setDrag(cursor)
    pending.current = cursor
    if (scheduled.current != null) return
    scheduled.current = requestAnimationFrame(() => {
      scheduled.current = undefined
      seek(pending.current)
    })
  }
  useEffect(() => {
    setZoom(1)
    return () => {
      if (scheduled.current != null) cancelAnimationFrame(scheduled.current)
    }
  }, [s.image])
  const primary = peer && peer.id < s.branch ? peer : current
  const secondary = primary === peer ? current : peer

  return (
    <section className="timeline" aria-label="Timeline">
      <div className="transport">
        <div className="controls">
          <IconButton
            label="Reset"
            title="Restore the original frame (R)"
            onClick={() => void go({ op: 'reset' })}
          >
            <RotateCcw />
          </IconButton>
          <span className="pipe" />
          <IconButton
            label="Reverse continue"
            disabled={s.cursor <= s.start}
            onClick={() => step(true, false)}
          >
            <ChevronsLeft />
          </IconButton>
          <IconButton label="Step backward" disabled={s.cursor <= s.start} onClick={() => step(true)}>
            <StepBack />
          </IconButton>
          <IconButton label={running ? 'Pause' : 'Run'} className="run" onClick={play}>
            {running ? <Pause /> : <Play />}
          </IconButton>
          <IconButton label="Step forward" onClick={() => step()}>
            <StepForward />
          </IconButton>
          <IconButton label="Continue" onClick={() => step(false, false)}>
            <ChevronsRight />
          </IconButton>
        </div>
        <div className="event-jump">
          <span>Event</span>
          {manual == null ? (
            <button data-testid="cursor" title="Seek to event" onClick={() => setManual('' + s.cursor)}>
              {number(drag ?? s.cursor)}
            </button>
          ) : (
            <form
              onSubmit={(e) => {
                e.preventDefault()
                try {
                  const cursor = integer(manual, s.len)
                  seek(cursor)
                  setManual(null)
                } catch (e) {
                  fail(e)
                }
              }}
            >
              <input
                aria-label="Event number"
                autoFocus
                value={manual}
                onChange={(e) => setManual(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Escape') setManual(null)
                }}
              />
              <button>
                <ArrowRight />
              </button>
            </form>
          )}
          <span className="total">/ {number(s.len)}</span>
        </div>
        <span
          className="state-info"
          title={number(s.retired) + ' instructions retired · retained from event ' + s.start}
        >
          PC <b>{hex(s.pc)}</b>
        </span>
        <span className="status" role="status">
          <i />
          {running
            ? 'Running'
            : s.limit
              ? 'History limit'
              : s.status === 'Running'
                ? 'Paused'
                : s.status}
        </span>
        <div className="spacer" />
        <div className="zoom">
          <IconButton
            label="Zoom out"
            disabled={zoom === 1}
            onClick={() => setZoom((z) => Math.max(z / 2, 1))}
          >
            <ZoomOut />
          </IconButton>
          <button title="Fit timeline" onClick={() => setZoom(1)}>
            {zoom}×
          </button>
          <IconButton label="Zoom in" disabled={span < 10} onClick={() => setZoom((z) => z * 2)}>
            <ZoomIn />
          </IconButton>
        </div>
      </div>
      <div className="timeline-frame">
        <div
          className={'track' + (fork != null ? ' branched' : '')}
          tabIndex={0}
          role="slider"
          aria-label="Seek execution"
          aria-valuemin={s.start}
          aria-valuemax={s.len}
          aria-valuenow={s.cursor}
          onKeyDown={(e) => {
            if (!['ArrowUp', 'ArrowDown', 'PageUp', 'PageDown'].includes(e.key)) return
            e.preventDefault()
            e.stopPropagation()
            const increment = e.key.startsWith('Page') ? Math.max(1, Math.floor(span / 10)) : 1
            seek(clamp(s.cursor + (e.key.endsWith('Up') ? increment : -increment), s.start, s.len))
          }}
          onPointerDown={(e) => {
            anchor.current = left
            e.currentTarget.setPointerCapture(e.pointerId)
            glide(target(e))
          }}
          onPointerMove={(e) => {
            if (e.currentTarget.hasPointerCapture(e.pointerId)) glide(target(e))
            else setTip(target(e))
          }}
          onPointerLeave={() => setTip(null)}
          onPointerCancel={stopDrag}
          onPointerUp={(e) => {
            if (e.currentTarget.hasPointerCapture(e.pointerId)) {
              stopDrag()
              seek(target(e))
            }
          }}
        >
          <div className="ticks">
            {Array.from({ length: 9 }, (_, i) => (
              <span key={i} style={{ left: i * 12.5 + '%' }}>
                {number(Math.min(s.len, left + Math.round((span * i) / 8)))}
              </span>
            ))}
          </div>
          <div className="history">
            <Tracks s={s} left={left} span={span} />
          </div>
          {fork != null && ratio(fork) >= 0 && ratio(fork) < 1 && (
            <span className="fork-ring" style={{ left: percent(fork) }} />
          )}
          <span className="playhead" style={{ left: percent(drag ?? s.cursor) }} />
          {tip != null && drag == null && (
            <span className="tip" style={{ left: clamp(ratio(tip), 0.04, 0.96) * 100 + '%' }}>
              #{number(tip)}
            </span>
          )}
        </div>
      </div>
      <footer className="timeline-legend">
        <span className="cyan">
          <i />
          {fork != null && !peer ? s.branches.find((b) => b.id === current.parent)?.name : primary.name}
        </span>
        {fork != null && (
          <span className="amber">
            <i />
            {secondary?.name ?? current.name} · from #{number(fork)}
          </span>
        )}
        <span className="legend-item">
          <Flag />
          {s.markers.length} frame{s.markers.length !== 1 ? 's' : ''}
        </span>
        <span className="legend-item">
          <em />
          Memory writes
        </span>
        {!!breaks.length && (
          <span className="amber">
            {breaks.length} breakpoint{breaks.length !== 1 ? 's' : ''}
          </span>
        )}
        {watch != null && <span>Watching {hex(watch)}</span>}
        <span className="spacer" />
        {s.limit && <span className="amber">Recording limit reached</span>}
        <span>{number(s.retired)} instructions retired</span>
      </footer>
    </section>
  )
}
