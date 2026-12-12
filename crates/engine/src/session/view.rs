//! Query layer. A preview never advances the guest. Pixel inspection operates on
//! the displayed reference, even after navigating several dependencies away.
use super::*;
use crate::cpu::disasm;
use std::collections::{BTreeMap, VecDeque};

pub fn difference(a: &[u8], b: &[u8]) -> (usize, Vec<u8>) {
    let mut n = 0;
    let mut mask = Vec::with_capacity(FRAME_BYTES);
    for (x, y) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
        if x != y {
            n += 1;
            mask.extend_from_slice(&[255, 195, 100, 255])
        } else {
            mask.extend_from_slice(&[13, 18, 22, 255])
        }
    }
    (n, mask)
}

impl Session {
    fn instruction(&self, pc: u32, word: u32) -> Value {
        let line = self.lines.get(&pc);
        let text = self.program.text();
        let source = line
            .and_then(|n| self.line_offsets.get(n.saturating_sub(1)))
            .and_then(|&i| text[i..].lines().next())
            .unwrap_or_default();
        json!({"pc":pc,"word":word,"asm":disasm(pc,word),"line":line,"source":source,"symbol":self.symbols.get(&pc)})
    }
    pub fn event_json(&self, id: usize) -> Value {
        let Some(event) = self.history.event(id) else {
            return Value::Null;
        };
        let e = event.effect;
        let mut item = self.instruction(e.pc, e.word);
        let v1 = event.v1;
        let v2 = event.v2;
        let meaning = if let Some(edit) = event.edit {
            item["asm"] = json!(format!("edit {edit:?}"));
            item["source"] = json!("");
            item["line"] = Value::Null;
            match edit {
                Edit::Reg(r, v) => format!("Edited x{r} from {} to {v}.", e.before),
                Edit::Mem(a, n, v) => format!("Edited {n} B at {a:#07x} to {v:#x}."),
                Edit::Input(v) => format!("Recorded external input {v}."),
            }
        } else if let Status::Trap(t) = e.status {
            format!("Stopped before commit: {t:?}.")
        } else if let Some(m) = e.mem {
            let r = e.rs2.unwrap_or_default();
            if m.write && m.addr == SAMPLE {
                format!("Recorded x{r} as sample {}.", m.after as i16)
            } else if m.write {
                format!("Stored {:#010x} at {:#07x}.", m.after, m.addr)
            } else {
                let palette = self
                    .symbols
                    .iter()
                    .find(|(_, s)| s.as_str() == "palette")
                    .map(|(a, _)| *a);
                if let Some(base) = palette
                    && m.size == 4
                    && m.addr >= base
                    && m.addr - base < 256
                    && (m.addr - base).is_multiple_of(4)
                {
                    format!(
                        "Loaded palette entry {} at {:#07x}.",
                        (m.addr - base) / 4,
                        m.addr
                    )
                } else {
                    format!(
                        "Read {} B from {:#07x} into x{}.",
                        m.size,
                        m.addr,
                        e.rd.unwrap_or(0)
                    )
                }
            }
        } else if e.word & 127 == 0x63 {
            let outcome = if e.next_pc == e.pc.wrapping_add(4) {
                "fell through"
            } else {
                "jumped"
            };
            format!("Compared {v1} and {v2}, {outcome} to {:#06x}.", e.next_pc)
        } else if let Some(r) = e.rd {
            match e.word & 0xfe00707f {
                0x33 => format!(
                    "Added {} + {} to get {} in x{r}.",
                    v1 as i32, v2 as i32, e.after as i32
                ),
                0x1013 => format!(
                    "Shifted {v1} left by {} to get {}.",
                    (e.word >> 20) & 31,
                    e.after
                ),
                _ if e.word & 0x707f == 0x13 && e.rs1 == Some(0) => {
                    format!("Set x{r} to {}.", e.after)
                }
                _ if e.word & 0x707f == 0x13 => format!(
                    "Added {} to {} to get {}.",
                    (e.word as i32) >> 20,
                    v1 as i32,
                    e.after as i32
                ),
                0x40000033 => format!(
                    "Subtracted {} from {} to get {}.",
                    v2 as i32, v1 as i32, e.after as i32
                ),
                0x02000033 => format!(
                    "Multiplied {} by {} to get {}.",
                    v1 as i32, v2 as i32, e.after as i32
                ),
                0x40005013 => format!(
                    "Shifted {} right by {} to get {}.",
                    v1 as i32,
                    (e.word >> 20) & 31,
                    e.after as i32
                ),
                _ if e.before == e.after => format!("Wrote {:#x} to x{r} again.", e.after),
                _ => format!("x{r} changed from {:#x} to {:#x}.", e.before, e.after),
            }
        } else {
            format!("Next PC is {:#06x}.", e.next_pc)
        };
        let deps: Vec<_> = self
            .history
            .deps(id)
            .into_iter()
            .map(|(label, id)| json!({"label":label,"id":id}))
            .collect();
        let fields = json!({"id":id,"uid":event.uid,"nextPc":e.next_pc,"rs1":e.rs1,"rs2":e.rs2,"rd":e.rd,
            "v1":v1,"v2":v2,"before":e.before,"after":e.after,"mem":e.mem,"deps":deps,"explanation":meaning});
        item.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        item
    }
    /// Shortest evidenced path to an optional lesson input. When it isn't
    /// reachable, follow ordinary data-flow edges. Every edge remains expandable.
    fn guided_path(&self, root: usize) -> Vec<usize> {
        let mut queue = VecDeque::from([root]);
        let mut parents = BTreeMap::from([(root, 0)]);
        if let Some(h) = &self.hint {
            let allow_context = self.program.guest != Guest::Eclipse;
            while let Some(id) = queue.pop_front() {
                let reaches_input = self.history.event(id).is_some_and(|e| {
                    e.effect.rd == Some(h.reg)
                        && (e.edit.is_some()
                            || (id == h.cursor
                                && self
                                    .history
                                    .event_on(0, id)
                                    .is_some_and(|original| original.uid == e.uid)))
                });
                if reaches_input {
                    let mut path = vec![id];
                    let mut here = id;
                    while let Some(&parent) = parents.get(&here) {
                        if parent == 0 {
                            break;
                        }
                        path.push(parent);
                        here = parent
                    }
                    path.reverse();
                    return path;
                }
                if parents.len() > 512 {
                    break;
                }
                for (name, dep) in self.history.deps(id) {
                    // Restrict the suggested route to control immediately preceding
                    // this instruction. All chronological context remains expandable.
                    if (name == "control" && (!allow_context || dep + 1 != id))
                        || (dep < h.cursor && self.history.branch() == 0)
                    {
                        continue;
                    }
                    if let std::collections::btree_map::Entry::Vacant(entry) = parents.entry(dep) {
                        entry.insert(id);
                        queue.push_back(dep)
                    }
                }
            }
        }
        let mut path = vec![root];
        while path.len() < 8 {
            let current = *path.last().unwrap();
            let deps = self.history.deps(current);
            // For an unknown guest prefer the scaled component of an address
            // sum over its constant base, regardless of operand order.
            let next = deps
                .iter()
                .filter(|(name, _)| name != "control")
                .max_by_key(|(name, n)| {
                    let Some(event) = self.history.event(*n) else {
                        return 0;
                    };
                    let word = event.effect.word;
                    if name == "value" || name == "loaded bytes" {
                        8
                    } else if event.edit.is_some() {
                        9
                    } else if word & 0xfe00707f == 0x1013 || word & 0xfe00707f == 0x02000033 {
                        7
                    } else if event.effect.rs1 == Some(0) && word & 0x707f == 0x13 {
                        6
                    } else if name == "lhs" {
                        5
                    } else {
                        4
                    }
                });
            let Some((_, next)) = next else { break };
            path.push(*next);
        }
        path
    }
    /// In contrast to the deduplicated writer list, keep the RGBA order and
    /// preserve a missing producer for each byte of the initial image.
    fn selected_lanes(&self) -> Vec<Option<usize>> {
        let Some(point) = self.selection.filter(|p| p.sample.is_none()) else {
            return vec![];
        };
        (point.addr()..point.addr() + 4)
            .map(|a| self.history.writer(a))
            .collect()
    }

    fn compare_data(
        &mut self,
        id: usize,
        reference: &[u8],
        planes: &mut Vec<Vec<u8>>,
    ) -> Result<Value, String> {
        let active = self.history.branch();
        let pos = self.history.cursor();
        let cursor = self.branches[id].reference;
        self.history.switch(id)?;
        self.history.seek(cursor)?;
        let other = self.frame().to_vec();
        let regs = self.history.cpu.regs;
        let samples = self.outputs[id].samples_at(cursor);
        let lanes = self.selected_lanes();
        let writers = self.selection.map(|p| self.writers(p)).unwrap_or_default();
        let pc = self.history.cpu.pc;
        let last = self.event_json(cursor);
        self.history.switch(active)?;
        self.history.seek(pos)?;
        let key = (id, active, self.history.len_on(id), self.history.len());
        if self
            .cached_divergence
            .as_ref()
            .is_none_or(|(cached, _)| *cached != key)
        {
            self.cached_divergence = Some((key, self.history.divergence(id, active)))
        }
        let (changed, mask) = difference(reference, &other);
        let pos_b = self.branches[active].reference;
        let a = &self.outputs[id].markers;
        let b = &self.outputs[active].markers;
        let matched = (cursor == pos_b && cursor <= self.history.shared(id, active))
            || matches!((a.binary_search(&cursor),b.binary_search(&pos_b)),(Ok(i),Ok(j)) if i==j);
        planes.push(other);
        planes.push(mask);
        Ok(
            json!({"branch":id,"last":last,"regs":regs,"cursor":cursor,"pc":pc,"changed":changed,"samples":samples,
            "lanes":lanes,"writers":writers,"divergence":self.cached_divergence.as_ref().unwrap().1,
            "matched":matched,"markers":a,"activity":self.outputs[id].histogram(self.history.len_on(id))}),
        )
    }
    pub fn view(&mut self) -> Result<View, String> {
        let active = self.history.branch();
        let cursor = self.history.cursor();
        let reference_pos = self.branches[active].reference;
        let live = self.frame().to_vec();
        let point = self.selection.or_else(|| self.preview_point());
        self.history.seek(reference_pos)?;
        let reference = self.frame().to_vec();
        let lanes = self.selected_lanes();
        let writers = point.map(|p| self.writers(p)).unwrap_or_default();
        self.history.seek(cursor)?;
        let mut planes = vec![live];
        let compare = if let Some(id) = self.compare {
            self.compare_data(id, &reference, &mut planes)?
        } else {
            Value::Null
        };
        planes.insert(1, reference);
        let pc = self.history.cpu.pc;
        let start = self.disassembly_pc.unwrap_or(pc).saturating_sub(32 * 4) & !3;
        let reg_writers: Vec<_> = (0..32).map(|i| self.history.reg_writer(i)).collect();
        let instructions: Vec<Value> = (0..80)
            .filter_map(|i| {
                let addr = start.checked_add(i * 4)?;
                let p = addr as usize;
                if p > RAM_SIZE - 4 {
                    return None;
                }
                let word = u32::from_le_bytes(self.history.cpu.ram[p..p + 4].try_into().unwrap());
                Some(self.instruction(addr, word))
            })
            .collect();
        let a = self.memory as usize & !7;
        let addr = a.min(RAM_SIZE - 192);
        let bytes = &self.history.cpu.ram[addr..addr + 192];
        let trace: Vec<_> = self
            .focus
            .or_else(|| writers.first().copied())
            .map(|id| {
                self.guided_path(id)
                    .into_iter()
                    .map(|n| self.event_json(n))
                    .collect()
            })
            .unwrap_or_default();
        let output = &self.outputs[active];
        let len = self.history.len();
        let activity = output.histogram(len);
        let mut break_events = Vec::new();
        if !self.breakpoints.is_empty() {
            let mut bin = None;
            for id in 1..=len {
                let bucket = id * 2048 / len;
                if bin != Some(bucket)
                    && self.history.event(id).is_some_and(|e| {
                        e.edit.is_none() && self.breakpoints.binary_search(&e.effect.pc).is_ok()
                    })
                {
                    break_events.push(id - 1);
                    bin = Some(bucket)
                }
            }
        }
        let selection = self
            .selection
            .map(|p| json!({"x":p.x,"y":p.y,"sample":p.sample,"writers":writers,"lanes":lanes}));
        let status = format!("{:?}", self.history.cpu.status);
        let data = json!({
            "guest":self.program.guest,"source":self.program.text(),"image":self.image,"hash":self.history.hash(),
            "hint":self.hint,"branch":active,"branches":self.branches,"cursor":cursor,"start":self.history.start(),
            "len":len,"retired":self.history.retired(),"pc":pc,"status":status,"regs":self.history.cpu.regs,
            "samples":output.samples_at(reference_pos),"selection":selection,"trace":trace,
            "disassemblyPc":self.disassembly_pc,"regWriters":reg_writers,"focus":self.focus,
            "instructions":instructions,"memory":{"addr":addr,"bytes":bytes},"last":self.event_json(cursor),
            "breakEvents":break_events,"markers":output.markers,"activity":activity,"compare":compare,
            "limit":len>=MAX_EVENTS||self.history.total()>=crate::history::MAX_TOTAL
        });
        Ok(View { data, planes })
    }
}
