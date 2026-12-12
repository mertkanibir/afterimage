//! Debugger policy. All interpretation, navigation, branching and attribution lives
//! here or below, so the CLI and worker ask precisely the same questions.
use crate::{
    Image, asm,
    cpu::{Cpu, FB, FRAME, RAM_SIZE, SAMPLE, Status},
    elf,
    history::{Edit, History, MAX_EVENTS},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod replay;
mod view;
pub use view::difference;

pub const WIDTH: usize = 160;
pub const HEIGHT: usize = 100;
pub const FRAME_BYTES: usize = WIDTH * HEIGHT * 4;
pub const MAX_SOURCE: usize = 262_144;
pub const MAX_ELF: usize = 2_097_152;
pub const MAX_REPLAY: usize = 6_291_456;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Guest {
    Eclipse,
    Orbit,
    Signal,
    Custom,
    ELF,
}
impl Guest {
    pub fn source(&self) -> Option<&'static str> {
        match self {
            Self::Eclipse => Some(include_str!("../../../guests/eclipse.s")),
            Self::Orbit => Some(include_str!("../../../guests/orbit.s")),
            Self::Signal => Some(include_str!("../../../guests/signal.s")),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Program {
    pub guest: Guest,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<Vec<u8>>,
}
impl Program {
    pub fn bundled(guest: Guest) -> Self {
        Self {
            guest,
            source: None,
            bytes: None,
        }
    }
    pub fn assembly(src: String) -> Self {
        Self {
            guest: Guest::Custom,
            source: Some(src),
            bytes: None,
        }
    }
    pub fn elf(bytes: Vec<u8>) -> Self {
        Self {
            guest: Guest::ELF,
            bytes: Some(bytes),
            source: None,
        }
    }
    pub fn text(&self) -> &str {
        self.guest
            .source()
            .or(self.source.as_deref())
            .unwrap_or_default()
    }
    fn image(&self) -> Result<Image, String> {
        match (&self.guest, &self.source, &self.bytes) {
            (Guest::ELF, None, Some(bytes)) if bytes.len() <= MAX_ELF => elf::load(bytes),
            (Guest::Custom, Some(src), None) if src.len() <= MAX_SOURCE => asm::assemble(src),
            (_, None, None) if self.guest.source().is_some() => asm::assemble(self.text()),
            _ => Err("Invalid program or size limit exceeded (256 KiB source, 2 MiB ELF)".into()),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Action {
    Register { reg: u8, value: u32 },
    Memory { addr: u32, size: u8, value: u32 },
    Input { input: u32 },
}
impl From<Action> for Edit {
    fn from(a: Action) -> Edit {
        match a {
            Action::Register { reg, value } => Self::Reg(reg, value),
            Action::Memory { addr, size, value } => Self::Mem(addr, size, value),
            Action::Input { input } => Self::Input(input),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Command {
    Load {
        #[serde(flatten)]
        program: Program,
    },
    Inspect {
        x: usize,
        y: usize,
        branch: Option<usize>,
        #[serde(default)]
        live: bool,
    },
    Breakpoints {
        pcs: Vec<u32>,
    },
    Source {
        line: usize,
    },
    Disassemble {
        pc: Option<u32>,
    },
    Sample {
        index: usize,
        branch: Option<usize>,
    },
    Trace {
        id: usize,
    },
    Seek {
        cursor: usize,
        #[serde(default)]
        sync: bool,
        peer: Option<usize>,
    },
    Run {
        count: Option<usize>,
        #[serde(default)]
        reverse: bool,
        #[serde(default)]
        breakpoints: Vec<u32>,
        watch: Option<u32>,
        #[serde(default)]
        sync: bool,
    },
    Fork {
        edit: Action,
        cursor: Option<usize>,
        name: Option<String>,
        run: Option<bool>,
    },
    Switch {
        branch: usize,
    },
    Rename {
        branch: usize,
        name: String,
    },
    Compare {
        branch: Option<usize>,
    },
    Memory {
        addr: u32,
    },
    Previous {
        addr: u32,
    },
    Import {
        replay: String,
    },
    Export,
    Reset,
    State,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Branch {
    pub id: usize,
    pub name: String,
    pub parent: Option<usize>,
    pub fork: usize,
    pub edit: Option<Edit>,
    pub cursor: usize,
    pub len: usize,
    pub reference: usize,
}

use crate::history::output_log::OutputLog;

#[derive(Default)]
struct Outputs {
    markers: OutputLog<usize>,
    samples: OutputLog<(usize, i16)>,
    writes: OutputLog<usize>,
}

impl Outputs {
    fn prefix(&self, limit: usize) -> Self {
        Self {
            markers: self.markers.prefix(|&id| id <= limit),
            samples: self.samples.prefix(|&(id, _)| id <= limit),
            writes: self.writes.prefix(|&id| id <= limit),
        }
    }

    fn histogram(&self, len: usize) -> Vec<u32> {
        let mut activity = vec![0u32; 256];
        if self.writes.len() < 4096 {
            for &id in self.writes.iter() {
                activity[(id - 1) * 256 / len] += 1;
            }
        } else {
            // Count sorted event IDs at bucket boundaries without rescanning
            // every store for each timeline refresh.
            let mut previous = 0;
            for (bucket, count) in activity.iter_mut().enumerate() {
                let end = ((bucket + 1) * len).div_ceil(256);
                let n = self.writes.partition_point(|&id| id <= end);
                *count = (n - previous) as u32;
                previous = n;
            }
        }
        activity
    }

    fn samples_at(&self, until: usize) -> Vec<i16> {
        self.samples
            .iter()
            .take_while(|(id, _)| *id <= until)
            .map(|(_, v)| *v)
            .collect()
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Hint {
    pub x: usize,
    pub y: usize,
    pub sample: usize,
    pub reg: u8,
    pub was: u32,
    pub value: u32,
    pub cursor: usize,
    pub title: String,
    pub description: String,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Point {
    pub x: usize,
    pub y: usize,
    pub sample: Option<usize>,
}
impl Point {
    fn validate(&self) -> Result<(), String> {
        if self.x >= WIDTH || self.y >= HEIGHT {
            return Err("Pixel outside the 160 × 100 surface".into());
        }
        Ok(())
    }
    fn addr(&self) -> u32 {
        FB + ((self.y * WIDTH + self.x) * 4) as u32
    }
}

/// Pixel buffers are transferred separately to keep JSON off the rendering path.
pub struct View {
    pub data: Value,
    pub planes: Vec<Vec<u8>>,
}
impl View {
    pub fn frame(&self) -> &[u8] {
        &self.planes[0]
    }
    pub fn reference(&self) -> &[u8] {
        &self.planes[1]
    }
}

pub struct Session {
    pub history: History,
    pub program: Program,
    pub branches: Vec<Branch>,
    pub hint: Option<Hint>,
    pub selection: Option<Point>,
    pub compare: Option<usize>,
    image: String,
    symbols: std::collections::BTreeMap<u32, String>,
    lines: std::collections::BTreeMap<u32, usize>,
    line_offsets: Vec<usize>,
    outputs: Vec<Outputs>,
    focus: Option<usize>,
    memory: u32,
    cached_divergence: Option<((usize, usize, usize, usize), Value)>,
    disassembly_pc: Option<u32>,
    pending: Option<Run>,
    breakpoints: Vec<u32>,
}

struct Run {
    count: usize,
    marker: bool,
    target_marker: usize,
    reverse: bool,
    breaks: Vec<u32>,
    watch: Option<u32>,
    sync: bool,
    done: usize,
    // Once the active command stops, later quanta may only extend the peer.
    active_done: bool,
}

impl Session {
    pub fn new(program: Program) -> Result<Self, String> {
        let image = program.image()?;
        let mut cpu = Cpu {
            ram: image.ram,
            pc: image.entry,
            regs: [0; 32],
            status: Status::Running,
        };
        cpu.regs[2] = 0x7fff0;
        let history = History::new(cpu);
        let image_id = history.hash();
        let line_offsets = std::iter::once(0)
            .chain(program.text().match_indices('\n').map(|(n, _)| n + 1))
            .collect();
        Ok(Session {
            history,
            program,
            image: image_id,
            lines: image.lines,
            line_offsets,
            symbols: image.symbols.into_iter().map(|(k, v)| (v, k)).collect(),
            branches: vec![Branch {
                id: 0,
                name: "Original".into(),
                parent: None,
                fork: 0,
                edit: None,
                cursor: 0,
                len: 0,
                reference: 0,
            }],
            outputs: vec![Outputs::default()],
            hint: None,
            selection: None,
            compare: None,
            focus: None,
            memory: FB,
            cached_divergence: None,
            disassembly_pc: None,
            pending: None,
            breakpoints: vec![],
        })
    }
    pub fn boot(program: Program) -> Result<Self, String> {
        let mut s = Self::new(program)?;
        s.advance_to_marker();
        s.hint = s.find_hint();
        Ok(s)
    }
    fn find_hint(&self) -> Option<Hint> {
        // Curated questions, never writer IDs. Resolve the proposed edit and
        // branch operands in the very same recording used for free exploration.
        let (mut x, mut y, sample, was, value, title, description) = match self.program.guest {
            Guest::Eclipse => (
                97,
                78,
                0,
                4,
                0,
                "Why is this pixel magenta?",
                "Follow a reflected ray from the pixel store back to its palette index.",
            ),
            Guest::Orbit => (
                0,
                0,
                0,
                17,
                0,
                "When did the paths split?",
                "A radial burn distorts the orbit. Find the threshold that triggered it.",
            ),
            Guest::Signal => (
                70,
                50,
                1792,
                7,
                8,
                "Can you hear the missing note?",
                "The eighth note never plays. Trace the first sample of the skipped accent.",
            ),
            _ => return None,
        };
        let cursor = (1..=self.history.len_on(0)).find(|&id| {
            self.history
                .event_on(0, id)
                .is_some_and(|ev| ev.effect.rd == Some(9) && ev.effect.after == was)
        })?;
        if self.program.guest == Guest::Orbit {
            let burn = (cursor + 1..=self.history.len_on(0)).find(|&id| {
                self.history.event_on(0, id).is_some_and(|ev| {
                    ev.effect.rs2 == Some(9) && ev.v1 == ev.v2 && ev.effect.word & 127 == 0x63
                })
            })?;
            let addr = (burn + 1..=self.history.len_on(0)).find_map(|id| {
                self.history
                    .event_on(0, id)?
                    .effect
                    .mem
                    .filter(|m| m.write && (FB..FB + FRAME_BYTES as u32).contains(&m.addr))
                    .map(|m| m.addr)
            })?;
            let offset = (addr - FB) as usize / 4;
            x = offset % WIDTH;
            y = offset / WIDTH;
        }
        Some(Hint {
            x,
            y,
            sample,
            reg: 9,
            was,
            value,
            cursor,
            title: title.into(),
            description: description.into(),
        })
    }
    pub fn preview_point(&self) -> Option<Point> {
        self.hint.as_ref().map(|h| Point {
            x: h.x,
            y: h.y,
            sample: (self.program.guest == Guest::Signal).then_some(h.sample),
        })
    }
    pub fn frame(&self) -> &[u8] {
        &self.history.cpu.ram[FB as usize..FB as usize + FRAME_BYTES]
    }
    pub fn samples(&self) -> Vec<i16> {
        self.outputs[self.history.branch()].samples_at(self.history.cursor())
    }
    pub fn image_id(&self) -> &str {
        &self.image
    }
    pub fn marker_count(&self) -> usize {
        self.outputs[self.history.branch()]
            .markers
            .partition_point(|&n| n <= self.history.cursor())
    }
    fn refresh(&mut self, reference: bool) {
        let branch = &mut self.branches[self.history.branch()];
        branch.cursor = self.history.cursor();
        branch.len = self.history.len();
        self.disassembly_pc = None;
        if reference {
            branch.reference = branch.cursor;
            self.selection = None;
            self.focus = None
        }
    }
    fn record_outputs(&mut self) {
        let id = self.history.cursor();
        let o = &mut self.outputs[self.history.branch()];
        if let Some(m) = self
            .history
            .event(id)
            .and_then(|e| e.effect.mem)
            .filter(|m| m.write)
        {
            o.writes.push(id);
            if m.addr == FRAME {
                o.markers.push(id)
            }
            if m.addr == SAMPLE {
                o.samples.push((id, m.after as i16))
            }
        }
    }
    fn tick(&mut self) -> bool {
        let extending = self.history.cursor() == self.history.len();
        if !self.history.step() {
            return false;
        }
        if extending {
            self.record_outputs()
        }
        true
    }
    fn at_marker(&self) -> bool {
        self.history
            .event(self.history.cursor())
            .is_some_and(|e| e.effect.mem.is_some_and(|m| m.write && m.addr == FRAME))
    }
    pub fn advance_to_marker(&mut self) {
        while self.tick() {
            if self.at_marker() {
                break;
            }
        }
        self.refresh(true)
    }
    fn use_branch(&mut self, id: usize) -> Result<(), String> {
        if id >= self.branches.len() {
            return Err("Unknown branch".into());
        }
        self.history.switch(id)?;
        self.history.seek(self.branches[id].cursor)
    }
    fn check_name(name: &str) -> Result<(), String> {
        if name.trim().is_empty() || name.chars().count() > 48 || name.chars().any(char::is_control)
        {
            Err("Branch names must be 1–48 printable characters".into())
        } else {
            Ok(())
        }
    }
    fn child(&mut self, pos: usize, edit: Edit, name: String) -> Result<usize, String> {
        Self::check_name(&name)?;
        let parent = self.history.branch();
        let old = self.history.cursor();
        self.history.seek(pos)?;
        let id = match self.history.fork(edit) {
            Ok(n) => n,
            Err(e) => {
                self.history.seek(old)?;
                return Err(e);
            }
        };
        self.outputs.push(self.outputs[parent].prefix(pos));
        self.branches.push(Branch {
            id,
            name,
            parent: Some(parent),
            fork: pos,
            edit: Some(edit),
            cursor: pos + 1,
            len: pos + 1,
            reference: pos + 1,
        });
        self.record_outputs();
        Ok(id)
    }
    pub fn fork(
        &mut self,
        pos: usize,
        edit: Edit,
        name: Option<String>,
        run: bool,
    ) -> Result<usize, String> {
        let id = self.start_fork(pos, edit, name, run)?;
        while !self.quantum(8192)? {}
        Ok(id)
    }
    fn start_fork(
        &mut self,
        pos: usize,
        edit: Edit,
        name: Option<String>,
        run: bool,
    ) -> Result<usize, String> {
        let parent = self.history.branch();
        let goal = self.branches[parent].reference;
        let ordinal = self.outputs[parent].markers.partition_point(|&p| p <= goal);
        let name = name.unwrap_or_else(|| {
            if self.branches.len() == 1 {
                "Fork".into()
            } else {
                format!("Fork {}", self.branches.len())
            }
        });
        let id = self.child(pos, edit, name)?;
        // A free seek can park the parent midway through drawing. If its
        // matching presentation already exists, compare finished outputs.
        // Never manufacture a marker for a halted or stopped branch.
        let target = ordinal.max(self.marker_count() + 1);
        let parent_view = if run {
            self.outputs[parent]
                .markers
                .get(target - 1)
                .copied()
                .unwrap_or(goal)
        } else {
            goal
        };
        self.branches[parent].cursor = parent_view;
        self.branches[parent].reference = parent_view;
        self.selection = None;
        self.focus = None;
        self.compare = Some(parent);
        self.refresh(true);
        if run {
            self.run(None, false, vec![], None, false)?;
            self.pending.as_mut().unwrap().target_marker = target;
        }
        Ok(id)
    }
    fn writers(&self, point: Point) -> Vec<usize> {
        if let Some(i) = point.sample {
            return self.outputs[self.history.branch()]
                .samples
                .get(i)
                .filter(|(id, _)| *id <= self.history.cursor())
                .map(|(id, _)| vec![*id])
                .unwrap_or_default();
        }
        let mut ids = (point.addr()..point.addr() + 4)
            .filter_map(|a| self.history.writer(a))
            .collect::<Vec<_>>();
        ids.sort_unstable_by(|a, b| b.cmp(a));
        ids.dedup();
        ids
    }
    pub fn inspect(&mut self, p: Point, branch: Option<usize>) -> Result<(), String> {
        p.validate()?;
        let active = self.history.branch();
        let target = branch.unwrap_or(active);
        let b = self.branches.get(target).ok_or("Unknown branch")?;
        let view = b.reference;
        if let Some(i) = p.sample
            && self.outputs[target]
                .samples
                .get(i)
                .is_none_or(|(id, _)| *id > view)
        {
            return Err("Sample is outside the recorded output".into());
        }
        if target != active {
            self.use_branch(target)?;
            self.compare = Some(active);
        }
        self.history.seek(view)?;
        let ids = self.writers(p);
        self.focus = ids.first().copied();
        if let Some(id) = self.focus {
            self.history.seek(id - 1)?
        }
        self.selection = Some(p);
        self.memory = if p.sample.is_some() { SAMPLE } else { p.addr() };
        self.refresh(false);
        Ok(())
    }
    pub fn trace(&mut self, id: usize) -> Result<(), String> {
        if id == 0 || id > self.history.len() {
            return Err("Unknown execution event".into());
        }
        self.history.seek(id - 1)?;
        self.focus = Some(id);
        self.refresh(false);
        Ok(())
    }
    pub fn seek(&mut self, cursor: usize, sync: bool) -> Result<(), String> {
        self.history.seek(cursor)?;
        self.pause();
        self.refresh(true);
        if sync {
            self.sync_other(None)?;
        }
        Ok(())
    }
    // Match presentation ordinals and project fractional progress only within
    // a known interval. A direct seek passes None and executes no guest code. A run
    // shares its remaining event budget with the peer. Every return restores
    // the selected branch, so pausing between quanta leaves both cursors valid.
    fn sync_other(&mut self, budget: Option<usize>) -> Result<bool, String> {
        let Some(other) = self.compare else {
            return Ok(true);
        };
        let active = self.history.branch();
        let k = self.marker_count();
        let pos = self.history.cursor();
        let shared = self.history.shared(active, other);
        if pos <= shared {
            self.use_branch(other)?;
            self.history.seek(pos)?;
            self.refresh(true);
            self.use_branch(active)?;
            return Ok(true);
        }
        let marks = &self.outputs[active].markers;
        let base = if k == 0 {
            shared
        } else {
            marks[k - 1].max(shared)
        };
        let span = marks
            .get(k)
            .copied()
            .unwrap_or(self.history.len())
            .saturating_sub(base);
        self.use_branch(other)?;
        if let Some(mut remaining) = budget {
            // Catch up to the active presentation ordinal. When stepping
            // beyond it, stop at the requested offset or next marker.
            let progress = pos - base;
            loop {
                let peer = &self.outputs[other].markers;
                let origin = peer.last().copied().unwrap_or(0).max(shared);
                if peer.len() > k || (peer.len() == k && self.history.len() >= origin + progress) {
                    break;
                }
                if self.history.cursor() != self.history.len() {
                    self.history.seek(self.history.len())?;
                }
                if remaining == 0 {
                    self.refresh(true);
                    self.use_branch(active)?;
                    return Ok(false);
                }
                if !self.tick() {
                    break;
                }
                remaining -= 1;
            }
        }
        let other_marks = &self.outputs[other].markers;
        let left = if k == 0 {
            shared
        } else {
            other_marks
                .get(k - 1)
                .copied()
                .unwrap_or(self.history.len())
                .max(shared)
        };
        let right = other_marks.get(k).copied().unwrap_or(self.history.len());
        let offset = if pos == base || span == 0 {
            0
        } else if self.outputs[active].markers.get(k).is_none() || other_marks.get(k).is_none() {
            (pos - base).min(right - left)
        } else {
            ((pos - base) as u64 * (right - left) as u64 / span as u64) as usize
        };
        self.history.seek(left + offset)?;
        self.refresh(true);
        self.use_branch(active)?;
        Ok(true)
    }
    pub fn run(
        &mut self,
        count: Option<usize>,
        reverse: bool,
        breaks: Vec<u32>,
        watch: Option<u32>,
        sync: bool,
    ) -> Result<(), String> {
        if count.is_some_and(|n| n > MAX_EVENTS)
            || breaks.len() > 4096
            || watch.is_some_and(|a| a >= RAM_SIZE as u32)
        {
            return Err("Run parameters exceed debugger limits".into());
        }
        let mut breaks = breaks;
        breaks.sort_unstable();
        breaks.dedup();
        self.pending = Some(Run {
            count: count.unwrap_or(MAX_EVENTS),
            marker: count.is_none(),
            target_marker: 0,
            reverse,
            breaks,
            watch,
            sync,
            done: 0,
            active_done: false,
        });
        Ok(())
    }
    /// Execute at most one cooperative worker quantum. A stop is always observed
    /// at an event boundary, never between a RAM write and its producer update.
    pub fn quantum(&mut self, budget: usize) -> Result<bool, String> {
        if budget == 0 {
            return Ok(self.pending.is_none());
        }
        let Some(mut r) = self.pending.take() else {
            return Ok(true);
        };
        let mut remaining = budget;
        r.active_done |= r.done >= r.count;
        while remaining > 0 && !r.active_done {
            let id = if r.reverse {
                let id = self.history.cursor();
                if id == 0 {
                    r.active_done = true;
                    break;
                }
                self.history.seek(id - 1)?;
                id
            } else {
                if !self.tick() {
                    r.active_done = true;
                    break;
                }
                self.history.cursor()
            };
            r.done += 1;
            remaining -= 1;
            let hit = r.watch.is_some_and(|a| {
                self.history
                    .event(id)
                    .and_then(|e| e.effect.mem)
                    .is_some_and(|m| m.write && a >= m.addr && a < m.addr + m.size as u32)
            });
            if hit
                || r.breaks.binary_search(&self.history.cpu.pc).is_ok()
                || (r.marker && self.at_marker() && self.marker_count() >= r.target_marker)
                || r.done >= r.count
            {
                r.active_done = true;
                break;
            }
        }
        self.refresh(true);
        let finished = r.active_done && (!r.sync || self.sync_other(Some(remaining))?);
        if !finished {
            self.pending = Some(r);
        }
        Ok(finished)
    }
    pub fn pause(&mut self) {
        self.pending = None
    }
    pub fn execute(&mut self, c: Command) -> Result<(), String> {
        self.begin(c)?;
        while !self.quantum(8192)? {}
        Ok(())
    }
    pub fn begin(&mut self, c: Command) -> Result<(), String> {
        self.pause();
        match c {
            Command::Load { program } => *self = Self::boot(program)?,
            Command::Import { replay } => *self = Self::import(&replay)?,
            Command::Inspect { x, y, branch, live } => {
                let point = Point { x, y, sample: None };
                point.validate()?;
                if live && branch.is_none_or(|b| b == self.history.branch()) {
                    self.refresh(true)
                }
                self.inspect(point, branch)?
            }
            Command::Source { line } => {
                self.disassembly_pc = Some(
                    self.lines
                        .iter()
                        .find(|(_, l)| **l == line)
                        .map(|(&pc, _)| pc)
                        .ok_or("This line does not emit an instruction")?,
                );
            }
            Command::Disassemble { pc } => {
                if pc.is_some_and(|p| p >= RAM_SIZE as u32 || p % 4 != 0) {
                    return Err("Choose a word-aligned address in RAM".into());
                }
                self.disassembly_pc = pc;
            }
            Command::Breakpoints { mut pcs } => {
                if pcs.len() > 4096 {
                    return Err("Too many breakpoints".into());
                }
                pcs.sort_unstable();
                pcs.dedup();
                self.breakpoints = pcs;
            }
            Command::Sample { index, branch } => self.inspect(
                Point {
                    x: 0,
                    y: 0,
                    sample: Some(index),
                },
                branch,
            )?,
            Command::Trace { id } => self.trace(id)?,
            Command::Seek { cursor, sync, peer } => {
                if let Some(other_pos) = peer {
                    let active = self.history.branch();
                    let other = self.compare.ok_or("Choose a comparison branch")?;
                    if other_pos > self.history.len_on(other) {
                        return Err("Comparison cursor outside recorded events".into());
                    }
                    self.seek(cursor, false)?;
                    self.use_branch(other)?;
                    self.seek(other_pos, false)?;
                    self.use_branch(active)?;
                } else {
                    self.seek(cursor, sync)?
                }
            }
            Command::Run {
                count,
                reverse,
                breakpoints,
                watch,
                sync,
            } => self.run(count, reverse, breakpoints, watch, sync)?,
            Command::Fork {
                edit,
                cursor,
                name,
                run,
            } => {
                self.start_fork(
                    cursor.unwrap_or(self.history.cursor()),
                    edit.into(),
                    name,
                    run.unwrap_or(true),
                )?;
            }
            Command::Switch { branch } => {
                self.use_branch(branch)?;
                self.history.seek(self.branches[branch].reference)?;
                self.compare = None;
                self.refresh(true)
            }
            Command::Rename { branch, name } => {
                Self::check_name(&name)?;
                self.branches.get_mut(branch).ok_or("Unknown branch")?.name = name.trim().into()
            }
            Command::Compare { branch } => {
                if let Some(id) = branch
                    && (id == self.history.branch() || id >= self.branches.len())
                {
                    return Err("Choose another branch".into());
                }
                self.compare = branch;
                self.history
                    .seek(self.branches[self.history.branch()].reference)?;
                self.refresh(true)
            }
            Command::Memory { addr } => {
                if addr >= RAM_SIZE as u32 {
                    return Err("Address exceeds memory".into());
                }
                self.memory = addr
            }
            Command::Previous { addr } => {
                let id = self
                    .history
                    .writer(addr)
                    .ok_or("No earlier write at this address")?;
                self.history.seek(id - 1)?;
                self.refresh(true);
                self.focus = Some(id);
                self.memory = addr
            }
            Command::Reset => {
                self.use_branch(0)?;
                let tip = self.outputs[0]
                    .markers
                    .last()
                    .copied()
                    .unwrap_or(self.history.len());
                self.history.seek(tip)?;
                self.compare = None;
                self.refresh(true)
            }
            Command::Export | Command::State => {}
        }
        Ok(())
    }
}
