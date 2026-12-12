//! Durable files carry programs and edits, never trusted snapshots or effects.
use super::*;
use crate::history::{MAX_BRANCHES, MAX_TOTAL};

/// Keep replay binaries separate from the worker command shape. A JSON byte
/// array could exceed the replay cap for a valid 2 MiB image. Hex always fits,
/// and replay data is never interpreted as a filename.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PortableProgram {
    guest: Guest,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    elf_hex: Option<String>,
}

impl From<&Program> for PortableProgram {
    fn from(p: &Program) -> Self {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let elf_hex = p.bytes.as_ref().map(|bytes| {
            let mut out = String::with_capacity(2 * bytes.len());
            for &b in bytes {
                out.push(HEX[(b >> 4) as usize] as char);
                out.push(HEX[(b & 15) as usize] as char);
            }
            out
        });
        Self {
            guest: p.guest.clone(),
            source: p.source.clone(),
            elf_hex,
        }
    }
}
impl TryFrom<PortableProgram> for Program {
    type Error = String;
    fn try_from(p: PortableProgram) -> Result<Self, Self::Error> {
        let bytes = if let Some(hex) = p.elf_hex {
            if p.guest != Guest::ELF || hex.len() > 2 * MAX_ELF || !hex.len().is_multiple_of(2) {
                return Err("Invalid ELF replay length or guest".into());
            }
            let nibble = |b: u8| match b {
                b'0'..=b'9' => Ok(b - b'0'),
                b'a'..=b'f' => Ok(b - b'a' + 10),
                b'A'..=b'F' => Ok(b - b'A' + 10),
                _ => Err("Invalid ELF replay digit"),
            };
            let mut bytes = Vec::with_capacity(hex.len() / 2);
            for &[a, b] in hex.as_bytes().as_chunks::<2>().0 {
                bytes.push((nibble(a)? << 4) | nibble(b)?);
            }
            Some(bytes)
        } else {
            None
        };
        Ok(Self {
            guest: p.guest,
            source: p.source,
            bytes,
        })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Replay {
    version: u8,
    program: PortableProgram,
    image: String,
    branches: Vec<Branch>,
    /// [parked state, complete future]. A user may inspect a cursor before
    /// the edit that defines their branch, so the two checks are distinct.
    hashes: Vec<[String; 2]>,
    active: usize,
    compare: Option<usize>,
    selection: Option<Point>,
    focus: Option<usize>,
    memory: u32,
}
impl Session {
    fn replay_hashes(&mut self) -> Result<[String; 2], String> {
        let parked = self.history.cursor();
        let cursor_hash = self.history.hash();
        if parked == self.history.len() {
            return Ok([cursor_hash.clone(), cursor_hash]);
        }
        self.history.seek(self.history.len())?;
        let tip_hash = self.history.hash();
        self.history.seek(parked)?;
        Ok([cursor_hash, tip_hash])
    }

    pub fn export(&mut self) -> Result<String, String> {
        let active = self.history.branch();
        let mut hashes = vec![];
        for id in 0..self.branches.len() {
            self.use_branch(id)?;
            hashes.push(self.replay_hashes()?)
        }
        self.use_branch(active)?;
        let data = Replay {
            version: 1,
            program: PortableProgram::from(&self.program),
            image: self.image.clone(),
            branches: self.branches.clone(),
            hashes,
            active,
            compare: self.compare,
            selection: self.selection,
            focus: self.focus,
            memory: self.memory,
        };
        let text = serde_json::to_string(&data).map_err(|e| e.to_string())?;
        if text.len() > MAX_REPLAY {
            return Err("Replay exceeds 6 MiB".into());
        }
        Ok(text)
    }
    pub fn import(text: &str) -> Result<Self, String> {
        if text.len() > MAX_REPLAY {
            return Err("Replay exceeds 6 MiB".into());
        }
        let r: Replay = serde_json::from_str(text).map_err(|e| format!("Invalid replay: {e}"))?;
        let count = r.branches.len();
        if r.version != 1
            || count == 0
            || count > MAX_BRANCHES
            || r.hashes.len() != count
            || r.active >= count
            || r.compare.is_some_and(|id| id == r.active || id >= count)
            || r.memory >= RAM_SIZE as u32
        {
            return Err("Invalid replay version, branch count, or selection".into());
        }
        let mut cost = 0;
        for (id, b) in r.branches.iter().enumerate() {
            Self::check_name(&b.name)?;
            if b.id != id
                || b.len > MAX_EVENTS
                || b.cursor > b.len
                || b.reference > b.len
                || b.fork > b.len
            {
                return Err("Invalid replay cursor or execution bound".into());
            }
            match (b.parent, b.edit) {
                (None, None) if id == 0 && b.fork == 0 => {}
                (Some(p), Some(_)) if p < id && b.fork <= r.branches[p].len && b.fork < b.len => {}
                _ => return Err("Invalid branch ancestry".into()),
            }
            cost += b.len - b.fork;
            if cost > MAX_TOTAL {
                return Err("Replay exceeds event budget".into());
            }
        }
        if let Some(p) = r.selection {
            p.validate()?
        }
        let mut s = Self::new(r.program.try_into()?)?;
        if s.image != r.image {
            return Err("Guest image checksum differs".into());
        }
        for (id, b) in r.branches.into_iter().enumerate() {
            if let (Some(parent), Some(edit)) = (b.parent, b.edit) {
                s.use_branch(parent)?;
                s.child(b.fork, edit, b.name.clone())?;
            }
            while s.history.len() < b.len {
                if !s.tick() {
                    return Err("Replay requests events beyond halt or capacity".into());
                }
            }
            s.history.seek(b.cursor)?;
            if s.replay_hashes()? != r.hashes[id] {
                return Err(format!("State checksum mismatch on branch {id}"));
            }
            s.branches[id] = b;
        }
        s.use_branch(r.active)?;
        if r.focus.is_some_and(|n| n == 0 || n > s.history.len()) {
            return Err("Invalid replay focus".into());
        }
        if let Some(index) = r.selection.and_then(|p| p.sample)
            && s.outputs[r.active]
                .samples
                .get(index)
                .is_none_or(|(id, _)| *id > s.branches[r.active].reference)
        {
            return Err("Invalid sample selection".into());
        }
        s.selection = r.selection;
        s.focus = r.focus;
        s.compare = r.compare;
        s.memory = r.memory;
        s.hint = s.find_hint();
        Ok(s)
    }
}
