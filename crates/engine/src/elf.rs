//! Local, freestanding ELF32 loader. No relocation, dynamic linking, file
//! resolution or system calls. Every byte range is checked before slicing.
use crate::{
    Image,
    cpu::{FRAME, RAM_SIZE},
};
use std::collections::BTreeMap;

const HEADER: usize = 52;
const PHDR: usize = 32;
const SHDR: usize = 40;
const SYM: usize = 16;
const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_SYMBOLS: usize = 32_768;
type Result<T> = std::result::Result<T, String>;

/// These helpers only operate on previously checked fixed-size structures.
fn u16_at(data: &[u8], i: usize) -> usize {
    u16::from_le_bytes([data[i], data[i + 1]]) as usize
}
fn u32_at(data: &[u8], i: usize) -> usize {
    u32::from_le_bytes(data[i..i + 4].try_into().unwrap()) as usize
}
fn range(data: &[u8], start: usize, n: usize) -> Result<&[u8]> {
    let end = start.checked_add(n).ok_or("ELF offset overflow")?;
    data.get(start..end)
        .ok_or_else(|| "truncated ELF byte range".into())
}
fn section_bytes<'a>(data: &'a [u8], section: &[u8]) -> Result<&'a [u8]> {
    range(data, u32_at(section, 16), u32_at(section, 20))
}

fn read_symbols(data: &[u8]) -> Result<BTreeMap<String, u32>> {
    let mut names = BTreeMap::new();
    let off = u32_at(data, 32);
    let count = u16_at(data, 48);
    let shstr = u16_at(data, 50);
    if off == 0 && count == 0 && shstr == 0 {
        return Ok(names);
    }
    if off < HEADER || count == 0 || count > 4096 || u16_at(data, 46) != SHDR {
        return Err("unsupported ELF section table".into());
    }
    let table = range(data, off, count * SHDR)?.as_chunks::<SHDR>().0;
    if shstr != 0
        && table
            .get(shstr)
            .is_none_or(|section| u32_at(section, 4) != 3)
    {
        return Err("bad section name table index".into());
    }
    let mut remaining = MAX_SYMBOLS;
    for sh in table {
        // NULL and NOBITS have no payload. All other nonempty sections
        // must refer to a complete byte range, including optional debug data.
        let kind = u32_at(sh, 4);
        if !matches!(kind, 0 | 8) && u32_at(sh, 20) != 0 {
            section_bytes(data, sh)?;
        }
        if !matches!(kind, 2 | 11) {
            continue;
        }
        let named = table
            .get(u32_at(sh, 24))
            .ok_or("bad symbol string table index")?;
        if u32_at(named, 4) != 3 {
            return Err("symbols must link to a string table".into());
        }
        let strings = section_bytes(data, named)?;
        let bytes = section_bytes(data, sh)?;
        if u32_at(sh, 36) != SYM || !bytes.len().is_multiple_of(SYM) {
            return Err("invalid ELF symbol size".into());
        }
        remaining = remaining
            .checked_sub(bytes.len() / SYM)
            .ok_or("too many ELF symbols")?;
        for sym in bytes.as_chunks::<SYM>().0 {
            let index = u16_at(sym, 14);
            let value = u32_at(sym, 4);
            if index == 0 || value >= RAM_SIZE || !matches!(sym[12] & 15, 0..=2) {
                continue;
            }
            if index != 0xfff1 && index >= count {
                return Err("bad symbol section index".into());
            }
            let raw = strings
                .get(u32_at(sym, 0)..)
                .ok_or("bad symbol name offset")?;
            let Some(end) = raw.iter().take(257).position(|&b| b == 0) else {
                if raw.len() > 256 {
                    continue;
                }
                return Err("unterminated symbol name".into());
            };
            let Ok(name) = std::str::from_utf8(&raw[..end]) else {
                continue;
            };
            // Ignore internal mapping labels and non-displayable names.
            if name.is_empty() || name.starts_with('$') || name.chars().any(char::is_control) {
                continue;
            }
            if sym[12] >> 4 == 0 {
                names.entry(name.to_string()).or_insert(value as u32);
            } else {
                names.insert(name.to_string(), value as u32);
            }
        }
    }
    Ok(names)
}

/// Accepts uncompressed, soft-float, statically linked RISC-V ELF32 ET_EXEC.
/// PT_LOAD virtual addresses are physical RAM addresses in this flat machine.
pub fn load(data: &[u8]) -> Result<Image> {
    if data.len() > MAX_BYTES {
        return Err("ELF exceeds 8 MiB".into());
    }
    let h = range(data, 0, HEADER)?;
    if !h.starts_with(b"\x7fELF\x01\x01\x01") {
        return Err("expected little-endian ELF32 version 1".into());
    }
    if u16_at(h, 16) != 2 || u16_at(h, 18) != 243 || u32_at(h, 20) != 1 {
        return Err("expected a static RISC-V executable".into());
    }
    if u32_at(h, 36) != 0 {
        return Err("unsupported RISC-V ABI flags (expected RV32IM soft-float without RVC)".into());
    }
    let entry = u32_at(h, 24);
    if entry & 3 != 0 || entry >= RAM_SIZE {
        return Err("invalid ELF entry address".into());
    }
    let off = u32_at(h, 28);
    let count = u16_at(h, 44);
    if u16_at(h, 40) != HEADER || u16_at(h, 42) != PHDR || off < HEADER || count == 0 || count > 128
    {
        return Err("invalid ELF program header table".into());
    }
    let mut ram = vec![0u8; RAM_SIZE];
    let mut spans = Vec::new();
    let mut executable = false;
    for p in range(data, off, count * PHDR)?.as_chunks::<PHDR>().0 {
        match u32_at(p, 0) {
            1 => (),
            2 | 3 | 7 => {
                return Err("dynamic, interpreted and TLS executables are unsupported".into());
            }
            _ => continue,
        }
        let file = u32_at(p, 4);
        let start = u32_at(p, 8);
        let filesz = u32_at(p, 16);
        let memsz = u32_at(p, 20);
        let flags = u32_at(p, 24);
        let align = u32_at(p, 28);
        if align > 1 && (!align.is_power_of_two() || file % align != start % align) {
            return Err("invalid PT_LOAD alignment".into());
        }
        let end = start.checked_add(memsz).ok_or("PT_LOAD address overflow")?;
        if filesz > memsz || end > FRAME as usize {
            return Err("PT_LOAD exceeds its memory range or maps device space".into());
        }
        let src = range(data, file, filesz)?;
        if memsz == 0 {
            continue;
        }
        if spans.iter().any(|&(s, e)| start < e && s < end) {
            return Err("overlapping PT_LOAD segments".into());
        }
        spans.push((start, end));
        ram[start..start + filesz].copy_from_slice(src);
        // The remainder is zero from RAM allocation. Overlap was disallowed.
        if flags & 1 != 0 && entry >= start && entry + 4 <= start + filesz {
            executable = true;
        }
    }
    if !executable {
        return Err("entry must lie in file-backed executable code".into());
    }
    Ok(Image {
        ram,
        entry: entry as u32,
        symbols: read_symbols(data)?,
        lines: BTreeMap::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::{Cpu, Status};

    fn put(v: &mut [u8], off: usize, n: u32) {
        v[off..off + 4].copy_from_slice(&n.to_le_bytes());
    }
    fn fixture() -> Vec<u8> {
        let mut v = vec![0; 0x104];
        v[..7].copy_from_slice(b"\x7fELF\x01\x01\x01");
        for (off, n) in [
            (16, 2 | (243 << 16)),
            (20, 1),
            (24, 0x200),
            (28, 52),
            (40, 52 | (32 << 16)),
            (44, 1),
            (52, 1),
            (56, 0x100),
            (60, 0x200),
            (64, 0x200),
            (68, 4),
            (72, 128),
            (76, 5),
            (80, 4),
            (0x100, 0x00100073),
        ] {
            put(&mut v, off, n)
        }
        v
    }

    #[test]
    fn stripped_program_runs_and_zero_fills() {
        let i = load(&fixture()).unwrap();
        assert_eq!(i.entry, 0x200);
        assert_eq!(&i.ram[0x204..0x280], &[0; 124]);
        let mut c = Cpu {
            ram: i.ram,
            pc: i.entry,
            ..Cpu::new()
        };
        assert_eq!(c.step().status, Status::Halted);
    }

    #[test]
    fn corrupt_section_and_symbol_tables_are_rejected() {
        let elf = include_bytes!("../../../guests/prism.elf");
        let table = u32_at(elf, 32);
        let sym = (0..u16_at(elf, 48))
            .map(|i| table + i * SHDR)
            .find(|&sh| u32_at(elf, sh + 4) == 2)
            .unwrap();
        let names = table + u32_at(elf, sym + 24) * SHDR;
        let records = u32_at(elf, sym + 16);
        let global = (0..u32_at(elf, sym + 20) / SYM)
            .map(|i| records + i * SYM)
            .find(|&item| elf[item + 12] >> 4 == 1)
            .unwrap();
        for (off, n) in [
            (46, 0xffff),
            (48, 0xffff),
            (48, 0xffff0000 | u16_at(elf, 48) as u32),
            (sym + 16, u32::MAX),
            (sym + 20, 9),
            (sym + 24, 0),
            (sym + 24, u32::MAX),
            (sym + 36, 4),
            (names + 4, 1),
            (names + 16, u32::MAX),
            (names + 20, 1),
            (global, u32::MAX),
            (global + 12, 0x3fff0012),
        ] {
            let mut broken = elf.to_vec();
            put(&mut broken, off, n);
            assert!(load(&broken).is_err(), "offset {off} value {n}");
        }
        for len in 0..elf.len() {
            assert!(
                load(&elf[..len]).is_err(),
                "truncated compiler output at {len}"
            );
        }
        assert!(load(&vec![0; MAX_BYTES + 1]).is_err());
    }

    #[test]
    fn malformed_headers_and_ranges_fail_closed() {
        let v = fixture();
        for len in 0..v.len() {
            assert!(load(&v[..len]).is_err(), "length {len}");
        }
        for (off, n) in [
            (0, 0),
            (4, 0x010102),
            (16, 3 | (243 << 16)),
            (16, 2 | (62 << 16)),
            (20, 0),
            (24, 0x202),
            (24, 0x204),
            (28, u32::MAX),
            (32, u32::MAX),
            (36, 1),
            (40, 0),
            (44, 0),
            (52, 2),
            (52, 3),
            (52, 7),
            (56, u32::MAX),
            (60, u32::MAX),
            (60, FRAME),
            (68, 129),
            (72, 3),
            (76, 4),
            (80, 7),
            (80, 0x200),
        ] {
            let mut broken = v.clone();
            put(&mut broken, off, n);
            assert!(load(&broken).is_err(), "offset {off} value {n}");
        }
        let mut overlap = v.clone();
        put(&mut overlap, 44, 2);
        overlap.copy_within(52..84, 84);
        assert!(load(&overlap).unwrap_err().contains("overlap"));
    }
}
