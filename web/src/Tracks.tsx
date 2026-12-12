import { clamp } from './format'
import type { State } from './protocol'

type Axis = { left: number; span: number }
const extent = 1200
const xOf = (id: number, axis: Axis) => ((id - axis.left) / axis.span) * extent

// A single SVG path keeps the number of DOM nodes independent of the recording
// length. Bins hold real memory writes, including stores that changed no bytes.
function histogram(
  bins: number[],
  peak: number,
  length: number,
  map: (id: number) => number,
  base: number,
  height: number,
  start = 0,
) {
  let path = ''
  for (let i = 0; i < bins.length; i++) {
    if (!bins[i]) continue
    const from = map((i / bins.length) * length)
    const to = map(((i + 0.84) / bins.length) * length)
    if (to <= start || from >= extent) continue
    const x = clamp(from, start, extent)
    const w = clamp(to, start, extent) - x
    if (w <= 0) continue
    const h = (height * bins[i]) / peak
    path +=
      'M' +
      x.toFixed(1) +
      ' ' +
      base +
      'v' +
      h.toFixed(1) +
      'h' +
      w.toFixed(1) +
      'v' +
      (-h).toFixed(1) +
      'Z'
  }
  return path
}

function marks(items: number[], map: (id: number) => number, y: number, height: number) {
  let path = ''
  let last = -Infinity
  for (const event of items) {
    const x = map(event)
    if (x < 0 || x - last < 2) continue
    if (x > extent) break
    path += 'M' + x.toFixed(1) + ' ' + y + 'v' + height
    last = x
  }
  return path
}

export function Tracks({ s, left, span }: { s: State } & Axis) {
  const { compare } = s
  const current = s.branches.find((b) => b.id === s.branch)!
  const other = s.branches.find((b) => b.id === compare?.branch)
  const shared = compare?.divergence.shared ?? (current.parent != null ? current.fork : null)
  const map = (id: number) => xOf(id, { left, span })
  const splitAt = shared == null ? Infinity : map(shared)
  const split = splitAt < extent
  const topY = split ? 20 : 26
  const bottomY = 43
  const peak = Math.max(1, ...s.activity, ...(compare?.activity ?? []))
  // The ruler belongs to the active branch. Project the other run between
  // corresponding guest frame markers. Never equate different instruction counts.
  const peerMap = (id: number) => {
    if (!other || !compare?.markers || id <= (shared ?? 0)) return map(id)
    let lo = 0,
      hi = compare.markers.length
    while (lo < hi) {
      const mid = (hi + lo) >>> 1
      if (compare.markers[mid] <= id) lo = mid + 1
      else hi = mid
    }
    const start = Math.max(shared ?? 0, lo ? compare.markers[lo - 1] : 0)
    const end = compare.markers[lo] ?? other.len
    const targetStart = Math.max(shared ?? 0, lo ? (s.markers[lo - 1] ?? s.len) : 0)
    const targetEnd = s.markers[lo] ?? s.len
    return map(
      end === start
        ? targetStart
        : targetStart + ((targetEnd - targetStart) * (id - start)) / (end - start),
    )
  }
  const first = { bins: s.activity, markers: s.markers, len: s.len, map }
  const second =
    other && compare?.activity
      ? { bins: compare.activity, markers: compare.markers, len: other.len, map: peerMap }
      : null
  const invert = other && s.branch > other.id
  const top = invert && second ? second : first
  const bottom = invert || !second ? first : second
  const x = Math.max(0, splitAt)
  // Without a comparison plane the original suffix is unknown here. Only
  // draw bins up to the shared cursor, then continue on the active track.
  const topEnd = !second && split ? x : extent
  const topMap = (id: number) => Math.min(topEnd, top.map(id))
  const r = Math.min(21, (extent - x) * 0.65)
  return (
    <svg
      viewBox="0 0 1200 52"
      preserveAspectRatio="none"
      role="img"
      aria-label={
        split
          ? 'Memory writes on two timelines. The fork follows the amber track.'
          : 'Memory writes per event interval'
      }
    >
      <path
        fill="var(--cyan)"
        opacity=".5"
        d={histogram(top.bins, peak, top.len, topMap, topY, split ? -19 : -25)}
      />
      <path className="trace-stroke" stroke="var(--cyan)" d={'M0 ' + topY + 'H' + topEnd} />
      {!split && (
        <path
          fill="var(--cyan)"
          opacity=".28"
          d={histogram(top.bins, peak, top.len, topMap, topY, 24)}
        />
      )}
      {split && (
        <>
          <path
            fill="var(--amber)"
            opacity=".54"
            d={histogram(
              bottom.bins,
              peak,
              bottom.len,
              bottom.map,
              bottomY,
              -16,
              splitAt < 0 ? 0 : x + r,
            )}
          />
          <path
            stroke="var(--amber)"
            className="trace-stroke"
            d={
              splitAt < 0
                ? 'M0 43H1200'
                : 'M' +
                  x +
                  ' ' +
                  topY +
                  ' C' +
                  (x + r * 0.42) +
                  ' ' +
                  topY +
                  ' ' +
                  (x + r * 0.53) +
                  ' ' +
                  bottomY +
                  ' ' +
                  (x + r) +
                  ' ' +
                  bottomY +
                  'H1200'
            }
          />
          {splitAt >= 0 && (
            <path stroke="var(--amber)" className="fork-point" d={'M' + x + ' ' + topY + 'h.01'} />
          )}
          <path
            className="frame-ticks"
            d={marks(
              bottom.markers.filter((id) => id > (shared ?? 0)),
              bottom.map,
              31,
              19,
            )}
          />
        </>
      )}
      <path
        className="frame-ticks"
        d={marks(
          top.markers.filter((id) => top.map(id) <= topEnd),
          top.map,
          0,
          split ? 25 : 50,
        )}
      />
      <path
        className="break-ticks"
        d={marks(
          (s.breakEvents ?? []).filter((id) => !split || (!invert && !!second) || id <= (shared ?? 0)),
          map,
          topY,
          1,
        )}
      />
      {split && (invert || !second) && (
        <path
          className="break-ticks"
          d={marks(
            (s.breakEvents ?? []).filter((id) => id > (shared ?? 0)),
            map,
            44,
            1,
          )}
        />
      )}
    </svg>
  )
}
