//! A two-pass assembler for the debugger. Instruction lengths are fixed during
//! layout. A symbolic li always uses a pair, even if its eventual value is small.
use crate::{
    Image,
    cpu::{Op, RAM_SIZE},
};
use std::collections::BTreeMap;

type Symbols = BTreeMap<String, u32>;
type Result<T> = std::result::Result<T, String>;
const ALIASES: [&str; 32] = [
    "zero", "ra", "sp", "gp", "tp", "t0", "t1", "t2", "s0", "s1", "a0", "a1", "a2", "a3", "a4",
    "a5", "a6", "a7", "s2", "s3", "s4", "s5", "s6", "s7", "s8", "s9", "s10", "s11", "t3", "t4",
    "t5", "t6",
];

fn register(s: &str) -> Result<u32> {
    if s == "fp" {
        return Ok(8);
    }
    if let Some(n) = s
        .strip_prefix('x')
        .and_then(|n| n.parse::<u32>().ok())
        .filter(|&n| n < 32)
    {
        return Ok(n);
    }
    ALIASES
        .iter()
        .position(|&x| x == s)
        .map(|n| n as u32)
        .ok_or_else(|| format!("invalid register '{s}'"))
}

fn literal(s: &str) -> Option<i64> {
    let (sign, s) = if let Some(s) = s.strip_prefix('-') {
        (-1, s)
    } else {
        (1, s.strip_prefix('+').unwrap_or(s))
    };
    if !s.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        return None;
    }
    let s = s.replace('_', "");
    let (base, body) = if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        (16, hex)
    } else if let Some(binary) = s.strip_prefix("0b") {
        (2, binary)
    } else {
        (10, s.as_str())
    };
    if body.starts_with(['+', '-']) {
        return None;
    }
    let n = i64::from_str_radix(body, base).ok()?.checked_mul(sign)?;
    (i32::MIN as i64..=u32::MAX as i64)
        .contains(&n)
        .then_some(n)
}

fn value(s: &str, symbols: &Symbols) -> Result<u32> {
    if let Some(v) = literal(s) {
        return Ok(v as u32);
    }
    let (key, delta) = match s.find(['+', '-']) {
        None => (s, 0),
        Some(i) => (
            &s[..i],
            literal(&s[i..]).ok_or_else(|| format!("invalid offset in '{s}'"))?,
        ),
    };
    let base = symbols
        .get(key)
        .ok_or_else(|| format!("unknown symbol or invalid integer '{key}'"))?;
    Ok(base.wrapping_add(delta as u32))
}

fn signed(s: &str, bits: u32, symbols: &Symbols) -> Result<u32> {
    let n = value(s, symbols)? as i32;
    let lim = 1 << (bits - 1);
    if !(-lim..lim).contains(&n) {
        return Err(format!("'{s}' does not fit a signed {bits}-bit immediate"));
    }
    Ok(n as u32 & ((1 << bits) - 1))
}

fn target(s: &str, pc: u32, bits: u32, symbols: &Symbols) -> Result<u32> {
    let dest = value(s, symbols)?;
    // Symbolic destinations are absolute, numeric immediates are byte offsets.
    let diff = if literal(s).is_some() {
        dest
    } else {
        dest.wrapping_sub(pc)
    } as i32;
    let lim = 1 << (bits - 1);
    if diff & 1 != 0 || !(-lim..lim).contains(&diff) {
        return Err(format!(
            "'{s}' is odd or out of range for {bits}-bit PC-relative offset"
        ));
    }
    Ok(diff as u32)
}

fn need(args: &[&str], n: usize) -> Result<()> {
    if args.len() == n {
        Ok(())
    } else {
        Err(format!("expected {n} operands, got {}", args.len()))
    }
}
fn address(s: &str, syms: &Symbols) -> Result<(u32, u32)> {
    let Some((off, reg)) = s.strip_suffix(')').and_then(|v| v.split_once('(')) else {
        return Err(format!("expected offset(base register), got '{s}'"));
    };
    Ok((
        register(reg)?,
        if off.is_empty() {
            0
        } else {
            signed(off, 12, syms)?
        },
    ))
}
fn small(s: &str) -> bool {
    literal(s).is_some_and(|n| (-2048..2048).contains(&(n as i32)))
}

// Emit a real instruction or a pseudo expansion. Operands are checked before
// indexing. rd, rs1, rs2 bit placement follows the six RV32 formats.
fn encode(name: &str, args: &[&str], pc: u32, syms: &Symbols) -> Result<Vec<u32>> {
    let real = |name: &str, args: &[&str]| encode(name, args, pc, syms);
    match (name, args) {
        ("fence.tso", []) => return Ok(vec![0x8330_000f]),
        ("nop", []) => return real("addi", &["zero", "zero", "0"]),
        ("ret", []) => return real("jalr", &["zero", "0(ra)"]),
        ("mv", [d, a]) => return real("addi", &[d, a, "0"]),
        ("neg", [d, a]) => return real("sub", &[d, "zero", a]),
        ("not", [d, a]) => return real("xori", &[d, a, "-1"]),
        ("seqz", [d, a]) => return real("sltiu", &[d, a, "1"]),
        ("snez", [d, a]) => return real("sltu", &[d, "zero", a]),
        ("j", [t]) => return real("jal", &["zero", t]),
        ("jal" | "call", [t]) => return real("jal", &["ra", t]),
        ("jr", [a]) => return real("jalr", &["zero", a, "0"]),
        ("jalr", [a]) => return real("jalr", &["ra", a, "0"]),
        ("beqz", [a, t]) => return real("beq", &[a, "zero", t]),
        ("bnez", [a, t]) => return real("bne", &[a, "zero", t]),
        ("bltz", [a, t]) => return real("blt", &[a, "zero", t]),
        ("bgez", [a, t]) => return real("bge", &[a, "zero", t]),
        ("bgtz", [a, t]) => return real("blt", &["zero", a, t]),
        ("blez", [a, t]) => return real("bge", &["zero", a, t]),
        ("bgt", [a, b, t]) => return real("blt", &[b, a, t]),
        ("ble", [a, b, t]) => return real("bge", &[b, a, t]),
        ("bgtu", [a, b, t]) => return real("bltu", &[b, a, t]),
        ("bleu", [a, b, t]) => return real("bgeu", &[b, a, t]),
        ("li", [d, s]) if small(s) => return real("addi", &[d, "zero", s]),
        ("li" | "la", [d, s]) => {
            let d = register(d)?;
            let v = value(s, syms)?;
            let hi = v.wrapping_add(0x800) & 0xfffff000;
            return Ok(vec![
                hi | (d << 7) | 0x37,
                (v << 20) | (d << 15) | (d << 7) | 0x13,
            ]);
        }
        _ => (),
    }
    let op = Op::parse(name)
        .ok_or_else(|| format!("unknown mnemonic or malformed pseudo-op '{name}'"))?;
    let mut w = op.bits();
    let r = register;
    match w & 127 {
        0x33 => {
            need(args, 3)?;
            w |= (r(args[0])? << 7) | (r(args[1])? << 15) | (r(args[2])? << 20);
        }
        0x13 => {
            need(args, 3)?;
            let i = if matches!(op, Op::Slli | Op::Srli | Op::Srai) {
                let n = value(args[2], syms)?;
                if n > 31 {
                    return Err("shift amount must be 0..31".to_string());
                }
                n
            } else {
                signed(args[2], 12, syms)?
            };
            w |= (r(args[0])? << 7) | (r(args[1])? << 15) | (i << 20);
        }
        0x37 | 0x17 => {
            need(args, 2)?;
            let i = value(args[1], syms)?;
            if i > 0xfffff && i < 0xfff80000 {
                return Err("upper immediate exceeds 20 bits".to_string());
            }
            w |= (r(args[0])? << 7) | (i << 12);
        }
        0x03 | 0x67 | 0x23 => {
            let (base, i) = if w == 0x67 && args.len() == 3 {
                (r(args[1])?, signed(args[2], 12, syms)?)
            } else {
                need(args, 2)?;
                address(args[1], syms)?
            };
            let x = r(args[0])?;
            w |= base << 15;
            if w & 127 == 0x23 {
                w |= (x << 20) | ((i & 31) << 7) | ((i >> 5) << 25)
            } else {
                w |= (x << 7) | (i << 20)
            }
        }
        0x63 => {
            need(args, 3)?;
            let i = target(args[2], pc, 13, syms)?;
            w |= (r(args[0])? << 15)
                | (r(args[1])? << 20)
                | ((i & 0x1e) << 7)
                | ((i & 0x7e0) << 20)
                | ((i & 0x800) >> 4)
                | ((i & 0x1000) << 19);
        }
        0x6f => {
            need(args, 2)?;
            let i = target(args[1], pc, 21, syms)?;
            w |= (r(args[0])? << 7)
                | ((i & 0x7fe) << 20)
                | ((i & 0x800) << 9)
                | (i & 0xff000)
                | ((i & 0x100000) << 11);
        }
        0x0f => {
            if args.is_empty() {
                w |= 0x0ff00000
            } else {
                need(args, 2)?;
                for (&s, shift) in args.iter().zip([24, 20]) {
                    if s == "0" {
                        continue;
                    }
                    for ch in s.chars() {
                        w |= match ch {
                            'i' => 8,
                            'o' => 4,
                            'r' => 2,
                            'w' => 1,
                            _ => return Err("fence accepts iorw flags".into()),
                        } << shift;
                    }
                }
            }
        }
        _ => need(args, 0)?,
    }
    Ok(vec![w])
}

struct Line<'a> {
    line: usize,
    pc: u32,
    name: String,
    args: Vec<&'a str>,
    len: usize,
}

fn ident(s: &str) -> bool {
    !s.is_empty()
        && s.chars().enumerate().all(|(i, c)| {
            c.is_ascii_alphabetic() || c == '_' || c == '.' || (i > 0 && c.is_ascii_digit())
        })
}

fn strip_comment(raw: &str) -> &str {
    let mut quoted = false;
    let mut escape = false;
    for (i, c) in raw.char_indices() {
        if escape {
            escape = false;
            continue;
        }
        if c == '\\' && quoted {
            escape = true;
        }
        if c == '"' {
            quoted = !quoted;
        }
        if !quoted && (c == '#' || c == ';' || raw[i..].starts_with("//")) {
            return raw[..i].trim();
        }
    }
    raw.trim()
}

// A closed list of bundled assets keeps native and browser imports identical.
// No path supplied by a guest ever reaches the filesystem.
fn asset(args: &[&str]) -> Result<&'static [u8]> {
    match args {
        ["\"eclipse.rle\""] => Ok(include_bytes!("../../../guests/eclipse.rle")),
        ["\"orbit.rle\""] => Ok(include_bytes!("../../../guests/orbit.rle")),
        _ => Err("only bundled assets \"eclipse.rle\" and \"orbit.rle\" are available".into()),
    }
}

fn string_bytes(name: &str, args: &[&str]) -> Result<Vec<u8>> {
    need(args, 1)?;
    let mut b = serde_json::from_str::<String>(args[0])
        .map_err(|e| format!("invalid quoted string: {e}"))?
        .into_bytes();
    if name != ".ascii" {
        b.push(0);
    }
    Ok(b)
}

fn define(symbols: &mut Symbols, name: &str, pc: u32) -> Result<()> {
    if !ident(name) {
        return Err(format!("invalid label '{name}'"));
    }
    if symbols.insert(name.to_owned(), pc).is_some() {
        return Err(format!("duplicate definition of '{name}'"));
    }
    Ok(())
}

fn width(name: &str) -> usize {
    match name {
        ".byte" => 1,
        ".half" | ".short" => 2,
        ".word" | ".long" => 4,
        _ => 0,
    }
}

fn layout<'a>(source: &'a str, symbols: &mut Symbols) -> Result<Vec<Line<'a>>> {
    let mut cursors = [0u32, 0x20000];
    let mut seg = 0usize;
    let mut lines = Vec::new();
    let mut occupied = vec![false; RAM_SIZE];
    for (index, raw) in source.lines().enumerate() {
        let line = index + 1;
        let mut parse = || -> Result<()> {
            let mut s = strip_comment(raw);
            while let Some((label, body)) = s.split_once(':') {
                if label.trim().contains(char::is_whitespace) {
                    break;
                }
                define(symbols, label.trim(), cursors[seg])?;
                s = body.trim_start();
            }
            if s.is_empty() {
                return Ok(());
            }
            let (name, rest) = s.split_once(char::is_whitespace).unwrap_or((s, ""));
            let name = name.to_ascii_lowercase();
            let rest = rest.trim();
            let args = if matches!(name.as_str(), ".asciz" | ".ascii" | ".string") {
                vec![rest]
            } else {
                rest.split([',', ' ', '\t'])
                    .filter(|a| !a.is_empty())
                    .collect::<Vec<_>>()
            };
            let pc = cursors[seg];
            let one = || {
                need(&args, 1)?;
                value(args[0], symbols)
            };
            let len = match name.as_str() {
                ".text" | ".data" | ".rodata" | ".bss" | ".section" => {
                    let section = if name == ".section" {
                        need(&args, 1)?;
                        args[0]
                    } else {
                        need(&args, 0)?;
                        &name
                    };
                    seg = match section {
                        ".text" => 0,
                        ".data" | ".rodata" | ".bss" => 1,
                        _ => return Err(format!("unsupported section '{section}'")),
                    };
                    return Ok(());
                }
                ".globl" | ".global" => {
                    need(&args, 1)?;
                    return Ok(());
                }
                ".equ" | ".set" => {
                    need(&args, 2)?;
                    let v = value(args[1], symbols)?;
                    define(symbols, args[0], v)?;
                    return Ok(());
                }
                ".org" => {
                    let v = one()?;
                    if v as usize >= RAM_SIZE {
                        return Err("origin outside RAM".into());
                    }
                    cursors[seg] = v;
                    return Ok(());
                }
                ".align" | ".p2align" => {
                    let pow = one()?;
                    if pow > 20 {
                        return Err("alignment exponent exceeds 20".into());
                    }
                    (pc.wrapping_neg() & ((1 << pow) - 1)) as usize
                }
                ".space" | ".zero" => one()? as usize,
                ".incbin" => asset(&args)?.len(),
                ".ascii" | ".asciz" | ".string" => string_bytes(&name, &args)?.len(),
                n if width(n) > 0 => {
                    if args.is_empty() {
                        return Err("missing data".to_string());
                    }
                    args.len() * width(n)
                }
                "li" if args.len() == 2 && !small(args[1]) => 8,
                "la" => 8,
                _ => 4,
            };
            let first = pc as usize;
            if len > RAM_SIZE - first {
                return Err("emission extends beyond RAM".into());
            }
            if !name.starts_with('.') && pc & 3 != 0 {
                return Err("instruction is not word-aligned".into());
            }
            let span = &mut occupied[first..first + len];
            if span.iter().any(|&b| b) {
                return Err("overlapping emission".into());
            }
            span.fill(true);
            cursors[seg] += len as u32;
            lines.push(Line {
                line,
                pc,
                name,
                args,
                len,
            });
            Ok(())
        };
        parse().map_err(|e| format!("line {line}: {e}"))?;
    }
    Ok(lines)
}

/// Assemble source into a zero-initialized, directly loadable RAM image.
/// Each emitted instruction maps back to its 1-based source line.
pub fn assemble(source: &str) -> Result<Image> {
    if source.len() > 2 * 1024 * 1024 {
        return Err("source exceeds 2 MiB".into());
    }
    let mut symbols = Symbols::new();
    let lines = layout(source, &mut symbols)?;
    let mut ram = vec![0; RAM_SIZE];
    let mut mapping = BTreeMap::new();
    for Line {
        line,
        pc,
        name,
        args,
        len,
    } in lines
    {
        let mut emit = || -> Result<()> {
            let dst = &mut ram[pc as usize..pc as usize + len];
            match name.as_str() {
                ".align" | ".p2align" | ".zero" | ".space" => (),
                ".incbin" => dst.copy_from_slice(asset(&args)?),
                ".ascii" | ".asciz" | ".string" => {
                    dst.copy_from_slice(&string_bytes(&name, &args)?)
                }
                n if width(n) > 0 => {
                    let size = width(n);
                    for (s, chunk) in args.iter().zip(dst.chunks_exact_mut(size)) {
                        let v = value(s, &symbols)?;
                        if size < 4 {
                            let max = 1u32 << (8 * size);
                            if v >= max && v < u32::MAX - (max / 2 - 1) {
                                return Err(format!("'{s}' does not fit {} bits", size * 8));
                            }
                        }
                        chunk.copy_from_slice(&v.to_le_bytes()[..size]);
                    }
                }
                _ => {
                    let words = encode(&name, &args, pc, &symbols)?;
                    debug_assert_eq!(4 * words.len(), len);
                    for (i, (word, chunk)) in
                        words.iter().zip(dst.as_chunks_mut::<4>().0).enumerate()
                    {
                        chunk.copy_from_slice(&word.to_le_bytes());
                        mapping.insert(pc + 4 * i as u32, line);
                    }
                }
            }
            Ok(())
        };
        emit().map_err(|e| format!("line {line}: {name}: {e}"))?;
    }
    let first = mapping.keys().next().ok_or("no executable instructions")?;
    let entry = *symbols.get("_start").unwrap_or(first);
    if entry & 3 != 0 || entry as usize >= RAM_SIZE {
        return Err("invalid _start address".into());
    }
    Ok(Image {
        ram,
        entry,
        symbols,
        lines: mapping,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::{Cpu, Status};

    #[test]
    fn forward_addresses_and_loop() {
        let src = ".org 0x100\n_start: la t0, array\nli a0, 3\nli a1, 0\nloop: lw t2, 0(t0)\nadd a1, a1, t2\naddi a0, a0, -1\naddi t0,t0,4\nbnez a0, loop\nli t1, 0xff00_f801\nsw a1, 0(t0)\necall\n.data\narray: .word 10, 20, 12\n.zero 4";
        let image = assemble(src).unwrap();
        assert_eq!(image.entry, 0x100);
        assert_eq!(image.lines[&0x104], 2);
        assert_eq!(image.symbols["loop"], 0x110);
        let mut c = Cpu {
            ram: image.ram,
            pc: image.entry,
            ..Cpu::new()
        };
        for _ in 0..25 {
            c.step();
        }
        assert_eq!(c.status, Status::Halted);
        assert_eq!(c.regs[6], 0xff00_f801);
        assert_eq!(c.ram[0x2000c], 42);
    }

    #[test]
    fn directives_and_comments() {
        let i=assemble(".equ N, 2\n.text\nret\n.data\nmsg: .asciz \"#;://\" // comment\n.align N\na: .byte 0b101, -1\n.half -32768\n.word a+2").unwrap();
        assert_eq!(&i.ram[0x20000..0x20006], b"#;://\0");
        assert_eq!(&i.ram[0x20008..0x20010], &[5, 255, 0, 128, 10, 0, 2, 0]);
    }

    #[test]
    fn reports_bad_line_before_execution() {
        for bad in [
            "lw t1, bad",
            "mul x32,a0,a1",
            "slli a0,a0,32",
            "addi x3,x3,-2049",
            "j missing",
            "beq x1,x2,4096",
            "jal x1,3",
            "lui x1,0x100000",
            "xyz",
            "label: nop",
            ".word 0x100000000",
            ".half 65536",
            ".byte -129",
            ".align 40",
            ".zero -1",
            ".org 0x100000",
            ".incbin \"other.bin\"",
            "la x3",
            "li a0, --1",
            "li a0, 0x-1",
            "li a0, ++2",
            "li",
        ] {
            let source = format!("label: nop\n{bad}");
            let error = assemble(&source).unwrap_err();
            assert!(error.starts_with("line 2:"), "{bad} gave {error}");
        }
    }
}
