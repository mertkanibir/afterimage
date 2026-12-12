//! Run the human-readable case matrix plus focused boundary checks.
use engine::{
    asm,
    cpu::{Cpu, RAM_SIZE, Status, Trap, disasm},
};
use std::collections::BTreeSet;

fn word(c: &Cpu, addr: usize) -> u32 {
    u32::from_le_bytes(c.ram[addr..addr + 4].try_into().unwrap())
}
fn instruction(src: &str) -> Cpu {
    Cpu {
        ram: asm::assemble(src).unwrap().ram,
        ..Cpu::new()
    }
}

#[test]
fn executable_matrix() {
    let mut mnemonics = BTreeSet::new();
    for line in include_str!("../../../docs/isa-cases.tsv").lines().skip(1) {
        let fields: Vec<_> = line.split('\t').collect();
        let hex = |i: usize| u32::from_str_radix(fields[i], 16).unwrap();
        let src = fields[0];
        let mnemonic = src.split_whitespace().next().unwrap();
        assert!(mnemonics.insert(mnemonic), "duplicate {mnemonic}");
        let mut c = instruction(src);
        assert_eq!(word(&c, 0), hex(1), "{src} LLVM encoding");
        assert_eq!(
            disasm(0x100, hex(1)).split_whitespace().next().unwrap(),
            mnemonic,
            "{src} decoder"
        );
        c.pc = 0x100;
        c.ram[0x100..0x104].copy_from_slice(&hex(1).to_le_bytes());
        c.ram[0x400..0x404].copy_from_slice(&0x800180ffu32.to_le_bytes());
        c.regs[5] = 0xc0ffee;
        c.regs[6] = hex(2);
        c.regs[7] = hex(3);
        let before = c.regs;
        let e = c.step();
        let mut expected = before;
        expected[5] = hex(4);
        assert_eq!(c.regs, expected, "{src} register file");
        assert_eq!(c.pc, hex(5), "{src} pc");
        assert_eq!(word(&c, 0x400), hex(6), "{src} memory");
        assert_eq!(format!("{:?}", c.status), fields[7], "{src} status");
        assert_eq!(e.rs1, src.contains("x6").then_some(6), "{src} rs1");
        assert_eq!(e.rs2, src.contains("x7").then_some(7), "{src} rs2");
        assert_eq!(e.rd, src.contains("x5").then_some(5), "{src} rd");
        if e.rd.is_some() {
            assert_eq!(e.before, before[5]);
            assert_eq!(e.after, hex(4));
        }
    }
    assert_eq!(mnemonics.len(), 48);
}

#[test]
fn signed_unsigned_high_halves_division_and_remainder() {
    let operands = [
        0,
        1,
        2,
        31,
        32,
        33,
        0x7fff_ffff,
        0x8000_0000,
        0x8000_0001,
        0xffff_fffe,
        u32::MAX,
    ];
    for op in [
        "mul", "mulh", "mulhsu", "mulhu", "div", "divu", "rem", "remu", "sll", "srl", "sra",
    ] {
        let mut cpu = instruction(&format!("{op} x5, x6, x7"));
        for a in operands {
            for b in operands {
                let x = i128::from(a as i32);
                let y = i128::from(b as i32);
                let expected = match op {
                    "mul" => (x * y) as u32,
                    "mulh" => ((x * y) >> 32) as u32,
                    "mulhsu" => ((x * i128::from(b)) >> 32) as u32,
                    "mulhu" => ((i128::from(a) * i128::from(b)) >> 32) as u32,
                    "div" | "divu" if b == 0 => u32::MAX,
                    "rem" | "remu" if b == 0 => a,
                    "div" => (x / y) as u32,
                    "divu" => a / b,
                    "rem" => (x % y) as u32,
                    "remu" => a % b,
                    "sll" => a << (b & 31),
                    "srl" => a >> (b & 31),
                    "sra" => (x >> (b & 31)) as u32,
                    _ => unreachable!(),
                };
                cpu.pc = 0;
                cpu.regs[6] = a;
                cpu.regs[7] = b;
                assert_eq!(cpu.step().after, expected, "{op}({a:#x},{b:#x})");
            }
        }
    }
}

#[test]
fn traps_have_no_partial_writes() {
    use Trap::*;
    for (src, a, trap) in [
        ("jal x5, 2", 0, InstructionMisaligned),
        ("jalr x5, 0(x6)", 3, InstructionMisaligned),
        ("beq x6, x6, 2", 0, InstructionMisaligned),
        ("lh x5, 0(x6)", 1, LoadMisaligned),
        ("lw x0, 0(x6)", 2, LoadMisaligned),
        ("lbu x5, 0(x6)", 0x100000, LoadAccessFault),
        ("lw x5, 0(x6)", 0xfffffffc, LoadAccessFault),
        ("sb x7, 0(x6)", 0xffffffff, StoreAccessFault),
        ("sw x7, 0(x6)", 0x100000, StoreAccessFault),
        ("sh x7, 0(x6)", 0x411, StoreMisaligned),
        ("sw x7, 0(x6)", 0x412, StoreMisaligned),
    ] {
        let mut c = instruction(src);
        c.regs[5] = 42;
        c.regs[6] = a;
        c.regs[7] = 0xf00d;
        let mut expected = c.clone();
        expected.status = Status::Trap(trap);
        let e = c.step();
        assert_eq!(e.rd, None, "{src}");
        assert_eq!(e.mem, None, "{src}");
        assert_eq!(c.regs, expected.regs, "{src}");
        assert_eq!(c.status, expected.status, "{src}");
        assert_eq!(c.pc, expected.pc, "{src}");
        assert!(c.ram == expected.ram, "{src}");
        assert_eq!(c.step().status, expected.status);
    }
    for (pc, trap) in [
        (2, InstructionMisaligned),
        (RAM_SIZE as u32, InstructionAccessFault),
        (0xfffffffc, InstructionAccessFault),
    ] {
        let mut c = Cpu { pc, ..Cpu::new() };
        assert_eq!(c.step().status, Status::Trap(trap));
        assert_eq!(c.pc, pc);
    }
}

#[test]
fn unsupported_words_are_illegal() {
    // Compressed, fence.i, invalid shift prefix, invalid funct3/funct7,
    // floating point, CSR access, SFENCE, return-from-trap, unknown.
    for w in [
        0x00000001u32,
        0x0000100f,
        0x02001013,
        0x02005013,
        0x40001013,
        0x40007033,
        0x00002063,
        0x00003003,
        0x00003023,
        0x00001067,
        0x00000053,
        0x00001073,
        0x12000073,
        0x30200073,
        0xffff_ffff,
    ] {
        let mut c = Cpu::new();
        c.ram[..4].copy_from_slice(&w.to_le_bytes());
        assert_eq!(
            c.step().status,
            Status::Trap(Trap::IllegalInstruction),
            "{w:#x}"
        );
        assert_eq!(disasm(0, w), format!(".word 0x{w:08x}"));
    }
}

#[test]
fn x0_and_same_value_stores_still_record_real_reads() {
    let mut c = instruction("addi x0,x0,1\nsw x0,64(x0)\nlw x0,64(x0)\nbne x0,x0,2");
    let e = c.step();
    assert_eq!((e.rd, e.rs1, e.rs2), (None, Some(0), None));
    assert_eq!(c.regs[0], 0);
    let m = c.step().mem.unwrap();
    assert!(m.write);
    assert_eq!((m.before, m.after), (0, 0));
    let load = c.step();
    assert_eq!(load.rd, None);
    assert!(!load.mem.unwrap().write);
    assert_eq!(c.step().next_pc, 16); // Misaligned, untaken branch cannot trap.
    assert_eq!(c.status, Status::Running);
}

#[test]
fn control_and_memory_address_wrap_is_explicit() {
    let mut c = instruction("lw x5,4(x6)\njal x7,-8");
    c.regs[6] = 0xffff_fffc;
    let initial = word(&c, 0);
    assert_eq!(c.step().after, initial);
    assert_eq!(c.step().next_pc, 0xffff_fffc);
    assert_eq!(c.regs[7], 8);
    assert_eq!(c.step().status, Status::Trap(Trap::InstructionAccessFault));
}

#[test]
fn fence_modes_ignore_reserved_registers_but_keep_their_ordering_sets() {
    for (src, bits) in [
        ("fence", 0x0ff0000fu32),
        ("fence.tso", 0x8330000f),
        ("fence rw, w", 0x0310000f),
        ("fence 0, io", 0x00c0000f),
        ("fence w, 0", 0x0100000f),
    ] {
        let mut c = instruction(src);
        assert_eq!(word(&c, 0), bits);
        assert_eq!(disasm(0, bits), src);
        let e = c.step();
        assert_eq!(e.status, Status::Running);
        assert_eq!((e.rd, e.rs1, e.rs2, e.mem), (None, None, None, None));
    }
    // A reserved fm plus nonzero rd/rs1 must act as a conservative FENCE.
    let mut c = Cpu::new();
    c.ram[..4].copy_from_slice(&0xfab0_818fu32.to_le_bytes());
    let e = c.step();
    assert_eq!(e.status, Status::Running);
    assert_eq!((e.rd, e.rs1, e.rs2), (None, None, None));
    assert!(asm::assemble("fence x, w").is_err());
    assert!(asm::assemble("fence.i").is_err());
}
