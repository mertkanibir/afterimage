//! Separate instruction alignment from guest presentation. A changed pixel can
//! be overwritten again before the next marker. The two facts get separate IDs.
use super::{Event, History, PAGE};
use crate::cpu::{Effect, FB, FRAME, SAMPLE};
use serde_json::{Value, json};

const FRAME_LEN: usize = 160 * 100 * 4;
const FB_END: u32 = FB + FRAME_LEN as u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Output {
    /// Each occupied slot encodes an absolute address and the new byte.
    /// Addresses in the framebuffer are nonzero, so zero marks unused lanes.
    Pixels([u32; 4]),
    Pcm(i16),
    Boundary,
}

impl Event {
    fn output(&self) -> Option<Output> {
        let m = self.store()?;
        match m.addr {
            SAMPLE => return Some(Output::Pcm(m.after as i16)),
            FRAME => return Some(Output::Boundary),
            FB..FB_END if m.before != m.after => (),
            _ => return None,
        }
        let mut lanes = [0; 4];
        let mut n = 0;
        for i in 0..m.size as u32 {
            let value = (m.after >> (8 * i)) & 255;
            if value != (m.before >> (8 * i)) & 255 {
                lanes[n] = ((m.addr + i) << 8) | value;
                n += 1;
            }
        }
        Some(Output::Pixels(lanes))
    }

    fn visible(&self) -> Option<Output> {
        self.output().filter(|o| *o != Output::Boundary)
    }
}

#[derive(Clone, Copy)]
struct Pair {
    a: usize,
    b: usize,
}

#[derive(Default)]
struct Alignment {
    result: Option<Pair>,
    control: Option<Pair>,
    output: Option<Pair>,
    unmatched: Option<(usize, usize)>,
}

struct FrameChange {
    ordinal: usize,
    ids: Pair,
    values: (u32, u32),
    different_bytes: usize,
}

impl History {
    /// UID equality is monotone along two recorded paths. Even a same-value
    /// edit creates a new identity and descendants never rejoin the old log.
    pub fn shared(&self, a: usize, b: usize) -> usize {
        let mut lo = 0;
        let mut hi = self.len_on(a).min(self.len_on(b));
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if self.event_on(a, mid).unwrap().uid == self.event_on(b, mid).unwrap().uid {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        lo
    }

    fn align(&self, a: usize, b: usize, shared: usize) -> Alignment {
        let mut diff = Alignment::default();
        let mut pos = Pair {
            a: shared,
            b: shared,
        };
        loop {
            let left = self.event_on(a, pos.a + 1);
            let right = self.event_on(b, pos.b + 1);
            let edit_a = left.filter(|e| e.edit.is_some());
            let edit_b = right.filter(|e| e.edit.is_some());
            if edit_a.is_some() || edit_b.is_some() {
                // While one side is edited the other stays at its current
                // cursor. A direct pixel edit can be the first changed output.
                pos.a += usize::from(edit_a.is_some());
                pos.b += usize::from(edit_b.is_some());
                if diff.output.is_none()
                    && edit_a.and_then(Event::visible) != edit_b.and_then(Event::visible)
                {
                    diff.output = Some(pos);
                }
                continue;
            }
            let (Some(ea), Some(eb)) = (left, right) else {
                break;
            };
            pos.a += 1;
            pos.b += 1;
            let (x, y) = (ea.effect, eb.effect);
            let split = (x.pc, x.next_pc, x.status) != (y.pc, y.next_pc, y.status);
            let mem_result = |e: Effect| e.mem.map(|m| (m.addr, m.size, m.write, m.after));
            if diff.result.is_none()
                && (split || (x.rd, x.after, mem_result(x)) != (y.rd, y.after, mem_result(y)))
            {
                diff.result = Some(pos);
            }
            // A no-op on just one side is visible at this exact pair of
            // instructions. Dropping it before aligning would lose that fact.
            if diff.output.is_none() && ea.visible() != eb.visible() {
                diff.output = Some(pos);
            }
            if split {
                diff.control = Some(pos);
                break;
            }
        }
        if diff.output.is_some() {
            return diff;
        }

        // Different paths may execute unrelated numbers of instructions.
        // Advance through actual changes and presentation boundaries only.
        let stream = |branch: usize, cursor: usize| {
            (cursor + 1..=self.len_on(branch))
                .filter_map(move |id| self.event_on(branch, id)?.output().map(|value| (id, value)))
        };
        let mut left = stream(a, pos.a).peekable();
        let mut right = stream(b, pos.b).peekable();
        while left.peek().is_some() && right.peek().is_some() {
            let (ia, x) = left.next().unwrap();
            let (ib, y) = right.next().unwrap();
            if x != y {
                diff.output = Some(Pair { a: ia, b: ib });
                return diff;
            }
        }
        // Preserve a real unmatched tail without manufacturing an event on
        // a halted, truncated, or not-yet-executed peer.
        diff.unmatched = left
            .find(|(_, v)| *v != Output::Boundary)
            .map(|(id, _)| (a, id))
            .or_else(|| {
                right
                    .find(|(_, v)| *v != Output::Boundary)
                    .map(|(id, _)| (b, id))
            });
        diff
    }

    fn markers(&self, branch: usize, addr: u32) -> impl Iterator<Item = (usize, u32)> {
        (1..=self.len_on(branch)).filter_map(move |id| {
            let m = self.event_on(branch, id)?.store()?;
            (m.addr == addr).then_some((id, m.after))
        })
    }

    fn first_frame_change(&self, a: usize, b: usize) -> Option<FrameChange> {
        let mut matched = self
            .markers(a, FRAME)
            .zip(self.markers(b, FRAME))
            .peekable();
        matched.peek()?;
        // Replay only framebuffer writes into two local planes. A running count
        // makes marker comparison O(1), even for rapid empty presentations.
        let mut initial = vec![0u8; FRAME_LEN];
        let pages = &self.branches[a].checkpoints[0].pages;
        for (offset, page) in initial.chunks_mut(PAGE).enumerate() {
            page.copy_from_slice(&pages[FB as usize / PAGE + offset].data[..page.len()]);
        }
        let mut pixels = [initial.clone(), initial];
        let mut prev = [0, 0];
        let mut different = 0;
        for (i, ((ia, ma), (ib, mb))) in matched.enumerate() {
            for (side, branch, end) in [(0, a, ia), (1, b, ib)] {
                for id in prev[side] + 1..end {
                    let Some(m) = self.event_on(branch, id).unwrap().store() else {
                        continue;
                    };
                    if !(FB..FB_END).contains(&m.addr) {
                        continue;
                    }
                    for (j, &byte) in m.after.to_le_bytes()[..m.size as usize].iter().enumerate() {
                        let p = (m.addr - FB) as usize + j;
                        different -= usize::from(pixels[side][p] != pixels[1 - side][p]);
                        pixels[side][p] = byte;
                        different += usize::from(byte != pixels[1 - side][p]);
                    }
                }
                prev[side] = end;
            }
            if different != 0 {
                return Some(FrameChange {
                    ordinal: i + 1,
                    ids: Pair { a: ia, b: ib },
                    values: (ma, mb),
                    different_bytes: different,
                });
            }
        }
        None
    }

    /// Compare complete branch histories independently of the active inspection
    /// cursor. IDs returned in each column belong to that branch's own history.
    pub fn divergence(&self, a: usize, b: usize) -> Value {
        if a >= self.branches.len() || b >= self.branches.len() {
            return Value::Null;
        }
        let shared = self.shared(a, b);
        // If the other sibling is edited later, its later edit cannot stand in
        // for the common state on the side that did not diverge at this cut.
        let edit = |branch| self.event_on(branch, shared + 1)?.edit.map(|_| shared + 1);
        let diff = self.align(a, b, shared);
        let pc = |pair: Pair| self.event_on(b, pair.b).map(|e| e.effect.pc);
        let sample = self
            .markers(a, SAMPLE)
            .zip(self.markers(b, SAMPLE))
            .enumerate()
            .find(|(_, ((_, x), (_, y)))| *x as i16 != *y as i16)
            .map(|(i, ((ia, _), (ib, _)))| (i + 1, ia, ib));
        let frame = self.first_frame_change(a, b);
        let frame = frame.as_ref();
        json!({
            "shared": shared, "edit": edit(b), "edit_a": edit(a),
            "result": diff.result.map(|x| x.b), "result_a": diff.result.map(|x| x.a), "result_pc": diff.result.and_then(pc),
            "control": diff.control.map(|x| x.b), "control_a": diff.control.map(|x| x.a), "control_pc": diff.control.and_then(pc),
            "output": diff.output.map(|x| x.b), "output_a": diff.output.map(|x| x.a),
            "unmatched_output_branch":diff.unmatched.map(|x|x.0), "unmatched_output_event":diff.unmatched.map(|x|x.1),
            "sample": sample.map(|x| x.0), "sample_event_a": sample.map(|x| x.1), "sample_event_b": sample.map(|x| x.2),
            "frame": frame.map(|x| x.ordinal), "frame_event_a": frame.map(|x| x.ids.a), "frame_event_b": frame.map(|x| x.ids.b),
            "marker_a": frame.map(|x| x.values.0), "marker_b": frame.map(|x| x.values.1),
            "different_bytes": frame.map(|x| x.different_bytes)
        })
    }
}
