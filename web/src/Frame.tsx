import { FB } from './board'
import { useEffect, useLayoutEffect, useRef, useState, useMemo } from 'react'
import {
  ArrowRight,
  ChevronDown,
  ChevronsLeftRight,
  Crosshair,
  GitBranch,
  Image,
  Pin,
  Square,
  Volume2,
  Waves,
} from 'lucide-react'
import { W, H, color, hex, number, pointer, pixel, clamp, offset, type Point } from './format'
import type { Workbench } from './workbench'
import type { State } from './protocol'

const total = (s: State) => Math.max(1, s.samples.length, s.compare?.samples.length ?? 0)
const sampleAt = (s: State, x: number) => Math.round(x * (total(s) - 1))
function plot(
  canvas: HTMLCanvasElement,
  samples: number[],
  count: number,
  ink: string,
  overlay: boolean,
  difference?: number[],
  sharedPeak?: number,
) {
  const ctx = canvas.getContext('2d')!
  const { width: w, height: h } = canvas
  if (!overlay) {
    ctx.fillStyle = '#101518'
    ctx.fillRect(0, 0, w, h)
    ctx.lineWidth = 1
    for (let i = 1; i < 16; i++) {
      ctx.fillStyle = i === 8 ? '#46535a' : '#243037'
      ctx.fillRect((w * i) / 16, 0, 1, h)
      ctx.fillRect(0, (h * i) / 16, w, 1)
    }
  }
  ctx.strokeStyle = ink
  ctx.lineWidth = 2
  ctx.lineJoin = 'round'
  ctx.beginPath()
  const values = difference
    ? new Array(count).fill(0).map((_, i) => ((samples[i] ?? 0) - (difference[i] ?? 0)) / 2)
    : samples
  let peak = sharedPeak ?? 1
  if (!sharedPeak) for (const value of values) peak = Math.max(peak, Math.abs(value))
  if (values.length === 1) {
    ctx.fillStyle = ink
    ctx.fillRect(0, h * (0.5 - (0.39 * values[0]) / peak) - 2, 5, 5)
  }
  values.forEach((value, i) =>
    ctx.lineTo((i * w) / Math.max(1, count - 1), h * (0.5 - (0.39 * value) / peak)),
  )
  ctx.stroke()
}

function Audio({
  sources,
  fail,
}: {
  sources: { label: string; values: number[] }[]
  fail: (e: unknown) => void
}) {
  const active = useRef<AudioContext | null>(null)
  const [playing, setPlaying] = useState(-1)
  useEffect(
    () => () => {
      if (active.current) void active.current.close()
    },
    [],
  )
  function play(i: number) {
    if (active.current) {
      void active.current.close()
      active.current = null
      setPlaying(-1)
      if (playing === i) return
    }
    if (!window.AudioContext)
      throw new Error(
        'This browser does not provide audio playback. Recorded samples are still available to inspect.',
      )
    const context = (active.current = new AudioContext())
    const values = sources[i].values
    const audio = context.createBuffer(1, values.length, 8000)
    const data = audio.getChannelData(0)
    values.forEach((v, j) => (data[j] = clamp(v / 32768, -1, 1) * 0.45))
    const player = context.createBufferSource()
    player.buffer = audio
    player.connect(context.destination)
    player.onended = () => {
      if (active.current === context) {
        active.current = null
        setPlaying(-1)
        void context.close()
      }
    }
    player.start()
    setPlaying(i)
  }
  return (
    <div className="audio">
      {sources.map(({ label, values }, i) => (
        <button
          key={i}
          onClick={() => {
            try {
              play(i)
            } catch (error) {
              fail(error)
            }
          }}
          disabled={!values.length}
          title={playing === i ? 'Stop' : 'Play ' + label}
          aria-label={(playing === i ? 'Stop ' : 'Play ') + label}
        >
          {playing === i ? <Square /> : <Volume2 />}
          {label}
        </button>
      ))}
    </div>
  )
}

export function Frame({
  s,
  signal,
  go,
  fail,
  setBranches,
  mode,
  setMode,
  live,
  setLive,
  inspect,
}: Workbench) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const splitStart = useRef<number | null>(null)
  const [hover, setHover] = useState<Point | null>(null)
  const [split, setSplit] = useState(0.5)
  const [sampleHover, setSampleHover] = useState<number | null>(null)
  // Use the last inspected texel for the first partition. Later drags survive seeks.
  const splitTarget = useRef((s.hint?.x ?? W / 2) / W)
  if (!s.compare)
    splitTarget.current = clamp(((s.selection?.x ?? s.hint?.x ?? W / 2) + 0.5) / W, 0.1, 0.9)
  useLayoutEffect(() => {
    if (s.compare) setSplit(splitTarget.current)
  }, [!!s.compare, s.image])
  const [keyboard, setKeyboard] = useState<Point | null>(null)
  const { selection, compare, hint } = s
  const current = s.branches.find((b) => b.id === s.branch)!
  const other = s.branches.find((b) => b.id === compare?.branch)
  const comparing = !!compare && mode !== 'Active'
  const amber = compare ? s.branch > compare.branch : !!s.branch
  const pinned = !!selection && !live
  const frame = pinned ? s.reference : s.frame
  const invite = !selection && !!hint && !compare && s.branch === 0 && s.cursor === s.len
  const pos = keyboard || selection || (invite ? hint : null)
  const xy = hover || pos
  const referenceLeft = comparing && other && other.id < current.id
  const hoverOther =
    comparing && mode === 'Split' && hover && hover.x < Math.round(W * split) === !!referenceLeft
  const under = hoverOther && compare ? compare.frame : frame
  const sample = keyboard ? keyboard.x : Math.min(total(s) - 1, selection?.sample ?? hint?.sample ?? 0)
  const [left, right] = referenceLeft ? [other, current] : [current, other]
  const changeCount = useMemo(() => {
    if (!compare || !signal) return compare?.changed ?? 0
    let n = 0
    for (let i = 0; i < total(s); i++) if (compare.samples[i] !== s.samples[i]) n++
    return n
  }, [s.samples, compare, signal])
  useLayoutEffect(() => {
    const el = canvas.current!
    if (signal) {
      const ink = amber ? '#ffc477' : '#78e6e2'
      if (compare && mode === 'Difference')
        plot(el, s.samples, total(s), '#fbc878', false, compare.samples)
      else if (compare && comparing) {
        let peak = 1
        for (const samples of [s.samples, compare.samples]) {
          for (const value of samples) peak = Math.max(peak, Math.abs(value))
        }
        plot(el, compare.samples, total(s), amber ? '#78e6e2' : '#ffc477', false, undefined, peak)
        plot(el, s.samples, total(s), ink, true, undefined, peak)
      } else plot(el, s.samples, total(s), ink, false)
    } else {
      const ctx = el.getContext('2d')!
      const draw = (bytes: Uint8ClampedArray, x = 0, width = W) =>
        ctx.putImageData(new ImageData(new Uint8ClampedArray(bytes), W, H), 0, 0, x, 0, width, H)
      if (compare && mode === 'Difference') draw(compare.mask)
      else {
        draw(frame)
        if (compare && comparing) {
          const cut = Math.round(W * split)
          if (referenceLeft) draw(compare.frame, 0, cut)
          else draw(compare.frame, cut, W - cut)
        }
      }
    }
  }, [frame, compare, mode, comparing, referenceLeft, split, signal, s.samples, s.branch, amber])
  function select(p: Point, x: number) {
    const branch =
      !signal && comparing && mode === 'Split' && p.x < Math.round(split * W) === !!referenceLeft
        ? compare!.branch
        : s.branch
    setHover(null)
    setKeyboard(null)
    void go(
      signal
        ? { op: 'sample', index: sampleAt(s, x), branch }
        : { op: 'inspect', x: p.x, y: p.y, branch, live: !comparing && (live || !selection) },
    )
  }
  const marker =
    pos &&
    (signal
      ? { left: (sample / Math.max(1, total(s) - 1)) * 100 + '%', top: '50%' }
      : { left: ((pos.x + 0.5) * 100) / W + '%', top: ((pos.y + 0.5) * 100) / H + '%' })
  return (
    <section className="viewer" aria-label="Output">
      <header className="frame-header">
        <button className={'branch-button ' + (amber ? 'amber' : 'cyan')} onClick={setBranches}>
          <GitBranch />
          <span>{current.name}</span>
          <ChevronDown />
        </button>
        {!compare && (
          <span className="series">
            {signal ? <Waves /> : <Image />}
            {signal ? number(s.samples.length) + ' samples' : W + ' × ' + H}
          </span>
        )}
        <div className="spacer" />
        {compare ? (
          <div className="segments">
            {(['Split', 'Difference', 'Active'] as const).map((m) => (
              <button key={m} aria-pressed={m === mode} onClick={() => setMode(m)}>
                {signal && m === 'Split' ? 'Overlay' : m}
              </button>
            ))}
          </div>
        ) : selection && !signal ? (
          <div className="segments">
            <button aria-pressed={pinned} onClick={() => setLive(false)}>
              <Pin />
              Reference
            </button>
            <button aria-pressed={live} onClick={() => setLive(true)}>
              Live
            </button>
          </div>
        ) : (
          <span className="frame-title">
            {signal ? 'Waveform' : 'Framebuffer'}
            <span className="dot" /> {signal ? 'PCM16 · 8 kHz' : 'RGBA8888'}
          </span>
        )}
      </header>
      <div className="mat">
        <div className="picture">
          <canvas
            data-testid="frame"
            ref={canvas}
            aria-description="Use arrow keys to select a point, then press Enter to reveal its history."
            width={signal ? 1280 : W}
            height={signal ? 800 : H}
            tabIndex={0}
            role="button"
            aria-label={signal ? 'Inspect waveform sample' : 'Inspect framebuffer pixel'}
            onPointerMove={(e) => {
              const pt = pointer(e, e.currentTarget)
              if (signal) setSampleHover(sampleAt(s, pt.x))
              else setHover(pixel(pt))
            }}
            onPointerLeave={() => {
              setHover(null)
              setSampleHover(null)
            }}
            onClick={(e) => {
              const pt = pointer(e, e.currentTarget)
              select(pixel(pt), pt.x)
            }}
            onBlur={() => setKeyboard(null)}
            onKeyDown={(e) => {
              if (!['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Enter', ' '].includes(e.key))
                return
              e.stopPropagation()
              e.preventDefault()
              const p = pos || { x: W / 2, y: H / 2 }
              if (e.key === 'Enter' || e.key === ' ')
                select({ x: p.x, y: p.y }, signal ? sample / Math.max(1, total(s) - 1) : p.x / W)
              else if (signal)
                setKeyboard({
                  x: clamp(
                    sample +
                      (e.key === 'ArrowRight'
                        ? 1
                        : e.key === 'ArrowLeft'
                          ? -1
                          : e.key === 'ArrowUp'
                            ? 256
                            : -256),
                    0,
                    total(s) - 1,
                  ),
                  y: 0,
                })
              else
                setKeyboard({
                  x: clamp(p.x + +(e.key === 'ArrowRight') - +(e.key === 'ArrowLeft'), 0, W - 1),
                  y: clamp(p.y + +(e.key === 'ArrowDown') - +(e.key === 'ArrowUp'), 0, H - 1),
                })
            }}
          />
          {marker && (pinned || invite || keyboard) && (
            <div style={marker} className={signal ? 'sample-marker' : 'crosshair'} aria-hidden />
          )}
          {marker && invite && !keyboard && (
            <div
              className={'invite ' + (hint!.x > 109 ? 'left' : '') + (hint!.y < 22 ? ' below' : '')}
              style={marker}
            >
              <button data-testid="investigate" onClick={inspect}>
                {hint!.title}
                <ArrowRight />
              </button>
            </div>
          )}
          {compare && mode === 'Split' && !signal && (
            <>
              <span className="half left cyan">{left?.name}</span>
              <span className="half right amber">{right?.name}</span>
              <div
                role="slider"
                aria-label="Split position"
                aria-valuenow={Math.round(split * 100)}
                aria-valuemin={0}
                aria-valuemax={100}
                tabIndex={0}
                style={{ left: split * 100 + '%' }}
                className="divider"
                onPointerDown={(e) => {
                  splitStart.current = e.clientX
                  e.currentTarget.setPointerCapture(e.pointerId)
                }}
                onPointerCancel={() => {
                  splitStart.current = null
                }}
                onPointerUp={(e) => {
                  if (splitStart.current != null && Math.abs(splitStart.current - e.clientX) < 3) {
                    const pt = pointer(e, canvas.current!)
                    select(pixel(pt), pt.x)
                  }
                  splitStart.current = null
                }}
                onPointerMove={(e) => {
                  if (
                    e.currentTarget.hasPointerCapture(e.pointerId) &&
                    (splitStart.current == null || Math.abs(splitStart.current - e.clientX) >= 3)
                  ) {
                    splitStart.current = null
                    setSplit(pointer(e, canvas.current!).x)
                  }
                }}
                onKeyDown={(e) => {
                  if (
                    !['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End'].includes(e.key)
                  )
                    return
                  e.preventDefault()
                  e.stopPropagation()
                  setSplit(
                    e.key === 'Home'
                      ? 0
                      : e.key === 'End'
                        ? 1
                        : clamp(
                            split + (e.key === 'ArrowRight' || e.key === 'ArrowUp' ? 0.02 : -0.02),
                            0,
                            1,
                          ),
                  )
                }}
              >
                <span>
                  <ChevronsLeftRight />
                </span>
              </div>
            </>
          )}
        </div>
      </div>
      <footer className="frame-footer">
        {signal ? (
          <Audio
            fail={fail}
            key={s.image + s.branch + s.samples.length}
            sources={[
              ...(compare ? [{ label: other!.name, values: compare.samples }] : []),
              { label: current.name, values: s.samples },
            ]}
          />
        ) : xy ? (
          <>
            <span className="swatch" style={{ background: color(under, xy, true) }} />
            <b>{color(under, xy)}</b>
            <span className="footer-coord">
              <Crosshair /> {xy.x}, {xy.y}
            </span>
            <span className="muted address">{hex(FB + offset(xy))}</span>
          </>
        ) : (
          <span className="subtle">
            <Crosshair /> Select a pixel to inspect its writer
          </span>
        )}
        {signal && s.samples.length > 0 && (
          <span className="sample-info">
            #{number(sampleHover ?? sample)} · {s.samples[sampleHover ?? sample] ?? '—'}
          </span>
        )}
        <div className="spacer" />
        {compare ? (
          <span
            data-testid="changed"
            title={compare.matched ? 'Aligned by guest marker ordinal' : 'Unmatched frame markers'}
            className="amber"
          >
            {number(changeCount)} {signal ? 'samples' : 'pixels'} changed
          </span>
        ) : (
          <span className="subtle">{pinned ? 'Pinned reference' : 'Live output'}</span>
        )}
      </footer>
    </section>
  )
}
