//! Single-hart RV32IM. Decode and validate the entire effect before committing.
//! The three device registers are memory-backed. The recorder interprets stores
//! to these addresses, preserving identical writes as distinct events.
use serde::{Deserialize, Serialize};

pub const RAM_SIZE: usize = 1 << 20;
pub const FB: u32 = 0x80000;
pub const FRAME: u32 = 0xff000;
pub const INPUT: u32 = 0xff004;
pub const SAMPLE: u32 = 0xff008;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trap {
    InstructionMisaligned,
    InstructionAccessFault,
    IllegalInstruction,
    LoadMisaligned,
    LoadAccessFault,
    StoreMisaligned,
    StoreAccessFault,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    Running,
    Halted,
    Trap(Trap),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cpu {
    pub regs: [u32; 32],
    pub pc: u32,
    pub ram: Vec<u8>,
    pub status: Status,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mem {
    pub addr: u32,
    pub size: u8,
    pub write: bool,
    /// Raw, zero-extended memory bytes in little-endian order.
    pub before: u32,
    pub after: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Effect {
    pub pc: u32,
    pub word: u32,
    pub next_pc: u32,
    pub rs1: Option<u8>,
    pub rs2: Option<u8>,
    pub rd: Option<u8>,
    /// Register effect, excluding suppressed writes to x0.
    pub before: u32,
    pub after: u32,
    pub mem: Option<Mem>,
    pub status: Status,
}

// Fields fixed by the opcode. The same table drives assembly, execution
// and disassembly, so unsupported encodings never acquire a mnemonic.
macro_rules! instructions {
    ($($op:ident $name:literal $bits:literal),+ $(,)?) => {
        #[derive(Clone,Copy,Debug,Eq,PartialEq)]
        pub(crate) enum Op { $($op),+ }
        impl Op {
            fn decode(w:u32)->Option<Self>{
                let key = match w & 127 {
                    0x37|0x17|0x6f => w & 127,
                    0x33 => w & 0xfe00707f,
                    0x13 if matches!((w>>12)&7,1|5) => w & 0xfe00707f,
                    0x67|0x63|0x03|0x23|0x13 => w & 0x707f,
                    // RV32I §Memory Ordering: conservatively order all FENCE
                    // modes, including FENCE.TSO and reserved fm values. Decode
                    // funct3 so FENCE.I and other extensions remain illegal.
                    0x0f => w & 0x707f,
                    0x73 => w,
                    _ => return None
                };
                match key { $($bits => Some(Self::$op),)+ _=>None }
            }
            pub(crate) fn parse(name:&str)->Option<Self>{
                match name { $($name=> Some(Self::$op),)+ _=>None }
            }
            pub(crate) fn bits(self)->u32{ match self { $(Self::$op=>$bits),+ } }
            fn name(self)-> &'static str { match self { $(Self::$op=>$name),+ } }
        }
    };
}
instructions! {
    Lui "lui" 0x37, Auipc "auipc" 0x17, Jal "jal" 0x6f, Jalr "jalr" 0x67,
    Beq "beq" 0x63, Bne "bne" 0x1063, Blt "blt" 0x4063, Bge "bge" 0x5063,
    Bltu "bltu" 0x6063, Bgeu "bgeu" 0x7063,
    Lb "lb" 0x03, Lh "lh" 0x1003, Lw "lw" 0x2003, Lbu "lbu" 0x4003, Lhu "lhu" 0x5003,
    Sb "sb" 0x23, Sh "sh" 0x1023, Sw "sw" 0x2023,
    Addi "addi" 0x13, Slti "slti" 0x2013, Sltiu "sltiu" 0x3013, Xori "xori" 0x4013,
    Ori "ori" 0x6013, Andi "andi" 0x7013, Slli "slli" 0x1013, Srli "srli" 0x5013,
    Srai "srai" 0x40005013,
    Add "add" 0x33, Sub "sub" 0x40000033, Sll "sll" 0x1033, Slt "slt" 0x2033,
    Sltu "sltu" 0x3033, Xor "xor" 0x4033, Srl "srl" 0x5033, Sra "sra" 0x40005033,
    Or "or" 0x6033, And "and" 0x7033,
    Mul "mul" 0x02000033, Mulh "mulh" 0x02001033, Mulhsu "mulhsu" 0x02002033, Mulhu "mulhu" 0x02003033,
    Div "div" 0x02004033, Divu "divu" 0x02005033, Rem "rem" 0x02006033, Remu "remu" 0x02007033,
    Fence "fence" 0x0f, Ecall "ecall" 0x73, Ebreak "ebreak" 0x00100073
}

fn sext(value: u32, bits: u32) -> u32 {
    (((value << (32 - bits)) as i32) >> (32 - bits)) as u32
}
fn immediate(w: u32) -> u32 {
    match w & 127 {
        0x37 | 0x17 => w & 0xfffff000,
        0x23 => sext(((w >> 7) & 31) | ((w >> 25) << 5), 12),
        0x63 => sext(
            ((w >> 7) & 0x1e) | ((w >> 20) & 0x7e0) | ((w << 4) & 0x800) | ((w >> 19) & 0x1000),
            13,
        ),
        0x6f => sext(
            ((w >> 20) & 0x7fe) | ((w >> 9) & 0x800) | (w & 0xff000) | ((w >> 11) & 0x100000),
            21,
        ),
        0x13 if matches!((w >> 12) & 7, 1 | 5) => (w >> 20) & 31,
        _ => sext(w >> 20, 12),
    }
}
fn fence_set(bits: u32) -> String {
    let mut flags = String::new();
    for (mask, c) in [(8, 'i'), (4, 'o'), (2, 'r'), (1, 'w')] {
        if bits & mask != 0 {
            flags.push(c)
        }
    }
    if flags.is_empty() {
        flags.push('0');
    }
    flags
}

pub fn disasm(pc: u32, word: u32) -> String {
    let Some(op) = Op::decode(word) else {
        return format!(".word 0x{word:08x}");
    };
    let (d, a, b) = ((word >> 7) & 31, (word >> 15) & 31, (word >> 20) & 31);
    let n = op.name();
    let i = immediate(word) as i32;
    let t = pc.wrapping_add(i as u32);
    match word & 127 {
        0x37 | 0x17 => format!("{n} x{d}, 0x{:x}", word >> 12),
        0x6f => format!("{n} x{d}, 0x{t:08x}"),
        0x63 => format!("{n} x{a}, x{b}, 0x{t:08x}"),
        0x67 | 0x03 => format!("{n} x{d}, {i}(x{a})"),
        0x23 => format!("{n} x{b}, {i}(x{a})"),
        0x13 => format!("{n} x{d}, x{a}, {i}"),
        0x33 => format!("{n} x{d}, x{a}, x{b}"),
        0x0f if word >> 20 == 0x833 => "fence.tso".into(),
        0x0f if word >> 20 != 0x0ff => {
            format!("fence {}, {}", fence_set(word >> 24), fence_set(word >> 20))
        }
        _ => n.to_string(),
    }
}

impl Default for Cpu {
    fn default() -> Self {
        Self::new()
    }
}
impl Cpu {
    pub fn new() -> Self {
        Self {
            regs: [0; 32],
            pc: 0,
            ram: vec![0; RAM_SIZE],
            status: Status::Running,
        }
    }
    pub fn step(&mut self) -> Effect {
        let mut e = Effect {
            pc: self.pc,
            word: 0,
            next_pc: self.pc,
            rs1: None,
            rs2: None,
            rd: None,
            before: 0,
            after: 0,
            mem: None,
            status: self.status,
        };
        if self.status != Status::Running {
            return e;
        }
        match self.plan(&mut e) {
            Ok(()) => {
                if let Some(m) = e.mem.filter(|m| m.write) {
                    let a = m.addr as usize;
                    let n = m.size as usize;
                    self.ram[a..a + n].copy_from_slice(&m.after.to_le_bytes()[..n]);
                }
                if let Some(rd) = e.rd {
                    self.regs[rd as usize] = e.after;
                }
                self.pc = e.next_pc;
            }
            Err(trap) => {
                e.next_pc = self.pc;
                e.status = Status::Trap(trap);
                e.rd = None;
                e.mem = None;
                e.before = 0;
                e.after = 0;
            }
        }
        self.status = e.status;
        e
    }

    fn plan(&self, e: &mut Effect) -> Result<(), Trap> {
        use Op::*;
        use Trap::*;
        let pc = self.pc;
        if pc & 3 != 0 {
            return Err(InstructionMisaligned);
        }
        let p = pc as usize;
        if p > self.ram.len().saturating_sub(4) || self.ram.len() < 4 {
            return Err(InstructionAccessFault);
        }
        let w = u32::from_le_bytes(self.ram[p..p + 4].try_into().unwrap());
        e.word = w;
        let op = Op::decode(w).ok_or(IllegalInstruction)?;
        let code = w & 127;
        let r1 = ((w >> 15) & 31) as u8;
        let r2 = ((w >> 20) & 31) as u8;
        let rd = ((w >> 7) & 31) as u8;
        let (a, b) = (self.regs[r1 as usize], self.regs[r2 as usize]);
        let (x, y) = (a as i32, b as i32);
        let i = immediate(w);
        let next = pc.wrapping_add(4);
        e.next_pc = next;
        if matches!(code, 0x33 | 0x13 | 0x03 | 0x23 | 0x63 | 0x67) {
            e.rs1 = Some(r1);
        }
        if matches!(code, 0x33 | 0x23 | 0x63) {
            e.rs2 = Some(r2);
        }
        let result = match op {
            Lui => i,
            Auipc => pc.wrapping_add(i),
            Jal => {
                e.next_pc = pc.wrapping_add(i);
                next
            }
            Jalr => {
                e.next_pc = a.wrapping_add(i) & !1;
                next
            }
            Beq | Bne | Blt | Bge | Bltu | Bgeu => {
                let taken = match op {
                    Beq => a == b,
                    Bne => a != b,
                    Blt => x < y,
                    Bge => x >= y,
                    Bltu => a < b,
                    _ => a >= b,
                };
                if taken {
                    e.next_pc = pc.wrapping_add(i);
                }
                0
            }
            Lb | Lh | Lw | Lbu | Lhu | Sb | Sh | Sw => {
                let addr = a.wrapping_add(i);
                let write = code == 0x23;
                let n: usize = match op {
                    Lb | Lbu | Sb => 1,
                    Lh | Lhu | Sh => 2,
                    _ => 4,
                };
                let start = addr as usize;
                if start & (n - 1) != 0 {
                    return Err(if write {
                        StoreMisaligned
                    } else {
                        LoadMisaligned
                    });
                }
                if start > self.ram.len() || n > self.ram.len() - start {
                    return Err(if write {
                        StoreAccessFault
                    } else {
                        LoadAccessFault
                    });
                }
                let mut bytes = [0u8; 4];
                bytes[..n].copy_from_slice(&self.ram[start..start + n]);
                let before = u32::from_le_bytes(bytes);
                let after = if write {
                    b & (u32::MAX >> (32 - 8 * n))
                } else {
                    before
                };
                e.mem = Some(Mem {
                    addr,
                    size: n as u8,
                    write,
                    before,
                    after,
                });
                match op {
                    Lb => sext(before, 8),
                    Lh => sext(before, 16),
                    _ => before,
                }
            }
            Addi => a.wrapping_add(i),
            Slti => (x < i as i32) as u32,
            Sltiu => (a < i) as u32,
            Xori => a ^ i,
            Ori => a | i,
            Andi => a & i,
            Slli => a << i,
            Srli => a >> i,
            Srai => (x >> i) as u32,
            Add => a.wrapping_add(b),
            Sub => a.wrapping_sub(b),
            Sll => a.wrapping_shl(b),
            Slt => (x < y) as u32,
            Sltu => (a < b) as u32,
            Xor => a ^ b,
            Srl => a.wrapping_shr(b),
            Sra => x.wrapping_shr(b) as u32,
            Or => a | b,
            And => a & b,
            Mul => a.wrapping_mul(b),
            Mulh => ((x as i64 * y as i64) >> 32) as u32,
            Mulhsu => ((x as i64 * b as i64) >> 32) as u32,
            Mulhu => ((a as u64 * b as u64) >> 32) as u32,
            Div => {
                if y == 0 {
                    u32::MAX
                } else {
                    x.wrapping_div(y) as u32
                }
            }
            Divu => a.checked_div(b).unwrap_or(u32::MAX),
            Rem => {
                if y == 0 {
                    a
                } else {
                    x.wrapping_rem(y) as u32
                }
            }
            Remu => a.checked_rem(b).unwrap_or(a),
            Ecall | Ebreak => {
                e.status = Status::Halted;
                0
            }
            Fence => 0,
        };
        if e.next_pc & 3 != 0 {
            return Err(InstructionMisaligned);
        }
        if rd != 0 && matches!(code, 0x37 | 0x17 | 0x6f | 0x67 | 0x03 | 0x13 | 0x33) {
            e.rd = Some(rd);
            e.before = self.regs[rd as usize];
            e.after = result;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bare_machine_round_trip() {
        let mut c = Cpu::new();
        let code = [0x04002083u32, 0x00108093, 0x04102223, 0x00100073];
        for (i, w) in code.iter().enumerate() {
            c.ram[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        c.ram[64] = 41;
        assert_eq!(c.step().after, 41);
        assert_eq!(c.step().after, 42);
        assert_eq!(c.step().mem.unwrap().after, 42);
        assert_eq!(c.ram[68], 42);
        assert_eq!(c.step().status, Status::Halted);
        assert_eq!(c.pc, 16);
        assert_eq!(c.step().next_pc, 16);
    }
}
