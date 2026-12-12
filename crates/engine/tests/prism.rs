//! A compiler-generated ELF exercises the independent opcode encoder, loader,
//! symbol table, memory map and presentation mechanism together.
use engine::{
    cpu::{Cpu, FB, FRAME, Status},
    elf,
};

#[test]
fn freestanding_rust_matches_the_pattern_for_every_pixel() {
    let image = elf::load(include_bytes!("../../../guests/prism.elf")).unwrap();
    assert_eq!(image.entry, 0x1000);
    assert_eq!(image.symbols["_start"], image.entry);
    assert!(image.symbols.contains_key("draw"));
    let colors = image.symbols["COLORS"] as usize;
    let mut cpu = Cpu {
        pc: image.entry,
        ram: image.ram,
        ..Cpu::new()
    };
    let mut writes = 0;
    let mut presents = 0;
    let mut count = 0;
    while cpu.status == Status::Running && count < 500_000 {
        let e = cpu.step();
        count += 1;
        if let Some(m) = e.mem.filter(|m| m.write) {
            if (FB..FB + 64000).contains(&m.addr) {
                writes += 1;
                assert_eq!(m.size, 4);
            }
            if m.addr == FRAME {
                presents += 1;
                assert_eq!(m.after, 1);
            }
        }
    }
    assert_eq!(cpu.status, Status::Halted);
    assert_eq!(writes, 16000);
    assert_eq!(presents, 1);
    for y in 0..100_usize {
        for x in 0..160_usize {
            let u = 80 - x.min(159 - x);
            let v = 50 - y.min(99 - y);
            let index = (((u * u + v * v) / 64) ^ ((u * v) / 32)) & 15;
            let addr = FB as usize + 4 * (160 * y + x);
            let p = colors + 4 * index;
            assert_eq!(&cpu.ram[addr..addr + 4], &cpu.ram[p..p + 4], "({x},{y})");
        }
    }
    println!("prism: {count} instructions, {writes} pixel stores");
}
