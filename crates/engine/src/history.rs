//! Persistent execution history. Cursor k denotes the complete state after events 1..=k.
//! Branches share immutable event blocks and checkpoints. The live CPU and its producer
//! index stay flat for fast execution. Copy-on-write pages exist only at checkpoints.
use crate::cpu::{Cpu, Effect, INPUT, Mem, RAM_SIZE, Status};
use serde::{Deserialize, Serialize};
use std::rc::Rc;

mod divergence;
pub(crate) mod output_log;

pub const MAX_EVENTS: usize = 500_000;
pub const MAX_TOTAL: usize = 1_500_000;
pub const MAX_BRANCHES: usize = 64;
pub const DEFAULT_INTERVAL: usize = 4096;
const BLOCK: usize = 512;
const PAGE: usize = 1024;
const N_PAGES: usize = RAM_SIZE / PAGE;
// Stop creating extra pages under adversarial store workloads. History remains seekable
// through the nearest available checkpoint plus deltas, with a longer worst-case seek.
const PAGE_BUDGET: usize = 10_240;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Edit {
    Reg(u8, u32),
    Mem(u32, u8, u32),
    Input(u32),
}

#[derive(Clone, Copy, Debug)]
pub struct Event {
    /// Run-global identity. Operand links are branch-local cursor numbers, never PCs.
    pub uid: u32,
    pub effect: Effect,
    pub v1: u32,
    pub v2: u32,
    pub edit: Option<Edit>,
    rs1: u32,
    rs2: u32,
    prev_rd: u32,
    bytes: [u32; 4],
    control: u32,
}

impl Event {
    pub fn retired(&self) -> bool {
        self.edit.is_none() && matches!(self.effect.status, Status::Running | Status::Halted)
    }
    fn conditional(&self) -> bool {
        self.edit.is_none() && self.effect.word & 127 == 0x63 && self.retired()
    }
    fn store(&self) -> Option<Mem> {
        self.effect.mem.filter(|m| m.write)
    }
}

// Keeping value and provenance together prevents restoring a machine with stale writers.
struct Page {
    data: [u8; PAGE],
    producers: [u32; PAGE],
}

#[derive(Clone, Copy, Default)]
struct Index {
    regs: [u32; 32],
    control: u32,
    retired: u64,
}

struct Checkpoint {
    pos: usize,
    pc: u32,
    regs: [u32; 32],
    status: Status,
    index: Index,
    pages: Vec<Rc<Page>>,
}

// A fork in the middle of a block stores only its new suffix. Carrying a
// reference to the previous block fragment also lets a parent keep recording
// after its partial tail has been shared. The chain is local to one block.
struct Block {
    previous: Option<Rc<Block>>,
    start: usize,
    entries: Vec<Event>,
}

impl Block {
    fn get(&self, slot: usize) -> Option<&Event> {
        let mut node = self;
        while slot < node.start {
            node = node.previous.as_deref()?;
        }
        node.entries.get(slot - node.start)
    }
}

#[derive(Default)]
struct Branch {
    blocks: Vec<Rc<Block>>,
    checkpoints: Vec<Rc<Checkpoint>>,
    len: usize,
    parked: usize,
}

impl Branch {
    fn get(&self, id: usize) -> Option<&Event> {
        if id == 0 || id > self.len {
            return None;
        }
        self.blocks[(id - 1) / BLOCK].get((id - 1) % BLOCK)
    }
    fn prefix(&self, len: usize) -> Branch {
        let blocks = self.blocks[..len.div_ceil(BLOCK)].to_vec();
        let cut = self.checkpoints.partition_point(|c| c.pos <= len);
        Branch {
            blocks,
            checkpoints: self.checkpoints[..cut].to_vec(),
            len,
            parked: len,
        }
    }
    fn push(&mut self, ev: Event) {
        if self.len.is_multiple_of(BLOCK) {
            self.blocks.push(Rc::new(Block {
                previous: None,
                start: 0,
                entries: Vec::with_capacity(BLOCK),
            }));
        }
        let tail = self.blocks.last_mut().unwrap();
        if Rc::strong_count(tail) > 1 {
            *tail = Rc::new(Block {
                previous: Some(tail.clone()),
                start: self.len % BLOCK,
                entries: Vec::new(),
            });
        }
        Rc::get_mut(tail).expect("private suffix").entries.push(ev);
        self.len += 1;
    }
    fn nearest(&self, target: usize) -> Rc<Checkpoint> {
        let i = self.checkpoints.partition_point(|c| c.pos <= target);
        let prev = &self.checkpoints[i - 1];
        if let Some(next) = self.checkpoints.get(i)
            && next.pos - target < target - prev.pos
        {
            return next.clone();
        }
        prev.clone()
    }
}

pub struct History {
    /// Read-only to callers during execution. Use fork for tracked edits.
    pub cpu: Cpu,
    branches: Vec<Branch>,
    active: usize,
    pos: usize,
    index: Index,
    producers: Vec<u32>,
    pages: Vec<Rc<Page>>,
    dirty: Vec<bool>,
    interval: usize,
    allocated: usize,
    total: usize,
    snapshots: usize,
}

impl History {
    pub fn new(cpu: Cpu) -> Self {
        Self::with_interval(cpu, DEFAULT_INTERVAL)
    }
    pub fn with_interval(cpu: Cpu, interval: usize) -> Self {
        assert_eq!(cpu.ram.len(), RAM_SIZE);
        let zero = Rc::new(Page {
            data: [0; PAGE],
            producers: [0; PAGE],
        });
        let mut h = Self {
            cpu,
            branches: vec![Branch::default()],
            active: 0,
            pos: 0,
            index: Index::default(),
            producers: vec![0; RAM_SIZE],
            pages: vec![zero; N_PAGES],
            dirty: vec![false; N_PAGES],
            interval: interval.clamp(256, MAX_EVENTS),
            allocated: 1,
            total: 0,
            snapshots: 0,
        };
        for (i, page) in h.cpu.ram.as_chunks::<PAGE>().0.iter().enumerate() {
            h.dirty[i] = page.iter().any(|&b| b != 0);
        }
        h.checkpoint();
        h
    }
    pub fn branch(&self) -> usize {
        self.active
    }
    pub fn cursor(&self) -> usize {
        self.pos
    }
    pub fn len(&self) -> usize {
        self.branches[self.active].len
    }
    pub fn len_on(&self, branch: usize) -> usize {
        self.branches.get(branch).map_or(0, |b| b.len)
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn start(&self) -> usize {
        0
    }
    pub fn retired(&self) -> u64 {
        self.index.retired
    }
    pub fn event(&self, id: usize) -> Option<&Event> {
        self.event_on(self.active, id)
    }
    pub fn event_on(&self, branch: usize, id: usize) -> Option<&Event> {
        self.branches.get(branch)?.get(id)
    }
    pub fn writer(&self, addr: u32) -> Option<usize> {
        let id = *self.producers.get(addr as usize)?;
        (id > 0).then_some(id as usize)
    }
    pub fn reg_writer(&self, reg: u8) -> Option<usize> {
        let id = *self.index.regs.get(reg as usize)?;
        (id > 0).then_some(id as usize)
    }
    pub fn total(&self) -> usize {
        self.total
    }
    pub fn checkpoints(&self) -> usize {
        self.snapshots
    }
    pub fn page_count(&self) -> usize {
        self.allocated
    }

    fn checkpoint(&mut self) {
        let count = self.dirty.iter().filter(|&&dirty| dirty).count();
        if self.allocated + count > PAGE_BUDGET {
            return;
        }
        self.allocated += count;
        for (i, dirty) in self.dirty.iter_mut().enumerate() {
            if !*dirty {
                continue;
            }
            let range = i * PAGE..(i + 1) * PAGE;
            self.pages[i] = Rc::new(Page {
                data: self.cpu.ram[range.clone()].try_into().unwrap(),
                producers: self.producers[range].try_into().unwrap(),
            });
            *dirty = false;
        }
        let cp = Checkpoint {
            pos: self.pos,
            pc: self.cpu.pc,
            regs: self.cpu.regs,
            status: self.cpu.status,
            index: self.index,
            pages: self.pages.clone(),
        };
        self.branches[self.active].checkpoints.push(Rc::new(cp));
        self.snapshots += 1;
    }
    fn restore(&mut self, cp: &Checkpoint) {
        self.pos = cp.pos;
        self.cpu.pc = cp.pc;
        self.cpu.regs = cp.regs;
        self.cpu.status = cp.status;
        self.index = cp.index;
        for (i, page) in cp.pages.iter().enumerate() {
            if self.dirty[i] || !Rc::ptr_eq(&self.pages[i], page) {
                let range = i * PAGE..(i + 1) * PAGE;
                self.cpu.ram[range.clone()].copy_from_slice(&page.data);
                self.producers[range].copy_from_slice(&page.producers);
                self.pages[i] = page.clone();
                self.dirty[i] = false;
            }
        }
    }

    fn record(&mut self, effect: Effect, regs: [u32; 32], edit: Option<Edit>) {
        let source = |reg: Option<u8>| reg.map_or(0, |r| self.index.regs[r as usize]);
        let value = |reg: Option<u8>| reg.map_or(0, |r| regs[r as usize]);
        let mut bytes = [0; 4];
        if let Some(m) = effect.mem {
            let a = m.addr as usize;
            bytes[..m.size as usize].copy_from_slice(&self.producers[a..a + m.size as usize]);
        }
        self.total += 1;
        let ev = Event {
            // Replays may rebuild whole parent branches before their children.
            // Allocation order must not change a dynamic event's identity.
            uid: (self.active * MAX_EVENTS + self.pos + 1) as u32,
            effect,
            v1: value(effect.rs1),
            v2: value(effect.rs2),
            edit,
            rs1: source(effect.rs1),
            rs2: source(effect.rs2),
            prev_rd: source(effect.rd),
            bytes,
            control: self.index.control,
        };
        self.branches[self.active].push(ev);
        self.advance(ev, edit.is_some());
        if self.pos.is_multiple_of(self.interval) {
            self.checkpoint();
        }
    }

    fn advance(&mut self, ev: Event, apply_cpu: bool) {
        self.pos += 1;
        let id = self.pos as u32;
        let e = ev.effect;
        if apply_cpu {
            self.cpu.pc = e.next_pc;
            self.cpu.status = e.status;
        }
        if let Some(rd) = e.rd.filter(|&r| r != 0) {
            if apply_cpu {
                self.cpu.regs[rd as usize] = e.after;
            }
            self.index.regs[rd as usize] = id;
        }
        if let Some(m) = ev.store() {
            let a = m.addr as usize;
            let n = m.size as usize;
            if apply_cpu {
                self.cpu.ram[a..a + n].copy_from_slice(&m.after.to_le_bytes()[..n]);
            }
            self.producers[a..a + n].fill(id);
            // Naturally aligned accesses and a page size divisible by 4 guarantee one page.
            self.dirty[a / PAGE] = true;
        }
        if ev.conditional() {
            self.index.control = id;
        }
        self.index.retired += u64::from(ev.retired());
    }
    fn undo(&mut self) {
        let ev = *self.event(self.pos).unwrap();
        self.pos -= 1;
        let e = ev.effect;
        self.cpu.pc = e.pc;
        self.cpu.status = self
            .event(self.pos)
            .map_or(self.branches[self.active].checkpoints[0].status, |v| {
                v.effect.status
            });
        if let Some(rd) = e.rd.filter(|&r| r != 0) {
            self.cpu.regs[rd as usize] = e.before;
            self.index.regs[rd as usize] = ev.prev_rd;
        }
        if let Some(m) = ev.store() {
            let a = m.addr as usize;
            let n = m.size as usize;
            self.cpu.ram[a..a + n].copy_from_slice(&m.before.to_le_bytes()[..n]);
            self.producers[a..a + n].copy_from_slice(&ev.bytes[..n]);
            self.dirty[a / PAGE] = true;
        }
        self.index.control = ev.control;
        self.index.retired -= u64::from(ev.retired());
    }
    pub fn step(&mut self) -> bool {
        if self.pos < self.len() {
            self.advance(*self.event(self.pos + 1).unwrap(), true);
            return true;
        }
        if self.cpu.status != Status::Running || self.pos >= MAX_EVENTS || self.total >= MAX_TOTAL {
            return false;
        }
        let regs = self.cpu.regs;
        let effect = self.cpu.step();
        self.record(effect, regs, None);
        true
    }
    pub fn seek(&mut self, target: usize) -> Result<(), String> {
        if target > self.len() {
            return Err("cursor outside retained history".into());
        }
        if self.pos.abs_diff(target) > 256 {
            let cp = self.branches[self.active].nearest(target);
            if cp.pos.abs_diff(target) + 256 < self.pos.abs_diff(target) {
                self.restore(&cp);
            }
        }
        self.walk(target);
        Ok(())
    }
    fn walk(&mut self, target: usize) {
        while self.pos > target {
            self.undo();
        }
        while self.pos < target {
            self.advance(*self.event(self.pos + 1).unwrap(), true);
        }
    }
    pub fn switch(&mut self, id: usize) -> Result<(), String> {
        if id == self.active {
            return Ok(());
        }
        let dest = self.branches.get(id).ok_or("unknown branch")?;
        let target = dest.parked;
        let cp = dest.nearest(target);
        self.branches[self.active].parked = self.pos;
        self.active = id;
        self.restore(&cp);
        self.walk(target);
        Ok(())
    }
    pub fn fork(&mut self, edit: Edit) -> Result<usize, String> {
        if self.branches.len() >= MAX_BRANCHES || self.total >= MAX_TOTAL || self.pos >= MAX_EVENTS
        {
            return Err("history capacity reached".into());
        }
        let mut effect = Effect {
            pc: self.cpu.pc,
            word: 0,
            next_pc: self.cpu.pc,
            rs1: None,
            rs2: None,
            rd: None,
            before: 0,
            after: 0,
            mem: None,
            status: self.cpu.status,
        };
        match edit {
            Edit::Reg(reg, value) => {
                if !(1..=31).contains(&reg) {
                    return Err("choose a writable register x1..x31".into());
                }
                effect.rd = Some(reg);
                effect.before = self.cpu.regs[reg as usize];
                effect.after = value;
            }
            Edit::Mem(_, _, _) | Edit::Input(_) => {
                let (addr, size, after) = match edit {
                    Edit::Mem(a, n, v) => (a, n, v),
                    Edit::Input(v) => (INPUT, 4, v),
                    _ => unreachable!(),
                };
                let a = addr as usize;
                let n = size as usize;
                if !matches!(n, 1 | 2 | 4) || a > RAM_SIZE - n || !a.is_multiple_of(n) {
                    return Err("invalid or unaligned memory edit".into());
                }
                if n < 4 && (after >> (8 * n)) != 0 {
                    return Err("value does not fit edit width".into());
                }
                let mut old = [0; 4];
                old[..n].copy_from_slice(&self.cpu.ram[a..a + n]);
                effect.mem = Some(Mem {
                    addr,
                    size,
                    write: true,
                    before: u32::from_le_bytes(old),
                    after,
                });
            }
        }
        let child = self.branches[self.active].prefix(self.pos);
        self.branches[self.active].parked = self.pos;
        self.active = self.branches.len();
        self.branches.push(child);
        self.record(effect, self.cpu.regs, Some(edit));
        Ok(self.active)
    }

    /// Edges describe data flow, except "control" which names the preceding executed
    /// conditional branch. It is context, not a claim of static control dependence.
    pub fn deps(&self, id: usize) -> Vec<(String, usize)> {
        let Some(ev) = self.event(id) else {
            return vec![];
        };
        if ev.edit.is_some() {
            return vec![];
        }
        let mut out = Vec::with_capacity(4);
        let mut link = |name: &str, producer: u32| {
            if producer != 0 {
                out.push((name.to_string(), producer as usize));
            }
        };
        match ev.effect.word & 127 {
            0x23 => {
                link("value", ev.rs2);
                link("address", ev.rs1);
            }
            0x03 => {
                for (lane, &producer) in ev.bytes.iter().enumerate() {
                    if !ev.bytes[..lane].contains(&producer) {
                        link("loaded bytes", producer);
                    }
                }
                link("address", ev.rs1);
            }
            0x63 => {
                link("condition lhs", ev.rs1);
                link("condition rhs", ev.rs2);
            }
            _ => {
                link("lhs", ev.rs1);
                link("rhs", ev.rs2);
            }
        }
        link("control", ev.control);
        out
    }

    /// Stable FNV-1a over the architectural machine, not over the host representation.
    /// This is a reproducibility checksum. It is not an authentication mechanism.
    pub fn hash(&self) -> String {
        let mut hash = 0xcbf29ce484222325u64;
        let mut feed = |bytes: &[u8]| {
            for &b in bytes {
                hash = (hash ^ u64::from(b)).wrapping_mul(0x100000001b3);
            }
        };
        feed(&self.cpu.pc.to_le_bytes());
        for reg in self.cpu.regs {
            feed(&reg.to_le_bytes());
        }
        feed(&self.cpu.ram);
        feed(&self.retired().to_le_bytes());
        feed(&serde_json::to_vec(&self.cpu.status).unwrap());
        format!("{hash:016x}")
    }
}

/// Allocation estimate for the recorder itself. Includes vector capacities, Rc
/// headers, and shared objects exactly once. Excludes allocator padding and metadata.
#[derive(Debug, Serialize)]
pub struct MemoryStats {
    pub event_bytes: usize,
    pub unique_events: usize,
    pub event_storage_bytes: usize,
    pub page_count: usize,
    pub checkpoint_count: usize,
    pub checkpoints_bytes: usize,
    pub live_bytes: usize,
    pub total_bytes: usize,
}

impl History {
    pub fn memory_stats(&self) -> MemoryStats {
        use std::collections::HashSet;
        use std::mem::size_of;
        let header = 2 * size_of::<usize>();
        let pointer = size_of::<usize>();
        let mut seen = HashSet::new();
        let mut event_storage = self.branches.capacity() * size_of::<Branch>();
        let mut checkpoints = self.allocated * (size_of::<Page>() + header)
            + self.snapshots * (size_of::<Checkpoint>() + header + N_PAGES * pointer);
        for branch in &self.branches {
            event_storage += branch.blocks.capacity() * pointer;
            checkpoints += branch.checkpoints.capacity() * pointer;
            for block in &branch.blocks {
                let mut cursor = Some(block);
                while let Some(part) = cursor {
                    if !seen.insert(Rc::as_ptr(part)) {
                        break;
                    }
                    event_storage +=
                        header + size_of::<Block>() + part.entries.capacity() * size_of::<Event>();
                    cursor = part.previous.as_ref();
                }
            }
        }
        let live = size_of::<Self>()
            + self.cpu.ram.capacity()
            + self.producers.capacity() * size_of::<u32>()
            + self.dirty.capacity()
            + self.pages.capacity() * pointer;
        MemoryStats {
            event_bytes: size_of::<Event>(),
            unique_events: self.total,
            event_storage_bytes: event_storage,
            page_count: self.allocated,
            checkpoint_count: self.snapshots,
            checkpoints_bytes: checkpoints,
            live_bytes: live,
            total_bytes: live + event_storage + checkpoints,
        }
    }
}
