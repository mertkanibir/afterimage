//! Independent reconstruction against the flat CPU, including its complete producer index.
//! Raw instruction fixtures keep this suite independent of the integrated source assembler.
use engine::cpu::{Cpu, FB, FRAME, INPUT, RAM_SIZE, SAMPLE, Status, Trap};
use engine::history::{Edit, History};

fn machine(words: &[u32]) -> Cpu {
    let mut c = Cpu::new();
    for (word, dst) in words.iter().zip(c.ram.as_chunks_mut::<4>().0.iter_mut()) {
        dst.copy_from_slice(&word.to_le_bytes());
    }
    c
}
fn store(base: u32, value: u32, width: u32, offset: u32) -> u32 {
    (offset >> 5) << 25 | value << 20 | base << 15 | width << 12 | (offset & 31) << 7 | 0x23
}
fn jump(delta: i32) -> u32 {
    let d = delta as u32;
    (d & 0x100000) << 11 | (d & 0x7fe) << 20 | (d & 0x800) << 9 | (d & 0xff000) | 0x6f
}
const HALT: u32 = 0x00100073;

#[test]
fn overlap_same_value_and_self_input_survive_round_trip() {
    let mut cpu = machine(&[
        0x00108093,        // addi x1,x1,1
        0x00108093,        // addi x1,x1,1
        store(2, 1, 2, 0), // sw x1,0(x2)
        store(2, 0, 0, 1), // sb x0,1(x2), same value
        store(2, 1, 1, 2), // sh x1,2(x2)
        0x00012183,        // lw x3,0(x2)
        store(4, 3, 2, 0), // sw x3,0(x4)
        HALT,
    ]);
    cpu.regs[2] = FB;
    cpu.regs[4] = FRAME;
    let mut h = History::new(cpu.clone());
    while h.step() {}
    let end = h.cpu.clone();
    assert_eq!(h.len(), 8);
    assert_eq!(h.cpu.status, Status::Halted);
    assert_eq!(&end.ram[FB as usize..FB as usize + 4], &[2, 0, 2, 0]);
    assert_eq!(h.deps(2), vec![("lhs".to_string(), 1)]);
    assert_eq!(h.event(2).unwrap().v1, 1);
    assert_eq!(
        h.deps(6),
        vec![
            ("loaded bytes".to_string(), 3),
            ("loaded bytes".to_string(), 4),
            ("loaded bytes".to_string(), 5)
        ]
    );
    assert_eq!(h.deps(7), vec![("value".to_string(), 6)]);
    assert_eq!(h.writer(FB + 4), None);
    assert_eq!(h.writer(FB + 1), Some(4));
    assert_eq!(h.writer(FRAME + 3), Some(7));
    assert_eq!(h.writer(u32::MAX), None);
    h.seek(3).unwrap();
    for i in 0..4 {
        assert_eq!(h.writer(FB + i), Some(3));
    }
    h.seek(0).unwrap();
    assert!(h.cpu == cpu);
    assert_eq!(h.retired(), 0);
    assert_eq!(h.reg_writer(1), None);
    assert_eq!(h.writer(FRAME), None);
    assert_eq!(h.writer(FB), None);
    h.seek(8).unwrap();
    assert!(h.cpu == end);
    assert_eq!(h.writer(FB + 1), Some(4));
    assert_eq!(h.writer(FRAME + 3), Some(7));
    assert!(!h.step());
}

#[test]
fn traps_forks_input_and_parked_siblings() {
    let mut c = machine(&[
        0x00012083, // lw x1,0(x2)
        store(3, 1, 2, 0),
        store(4, 1, 2, 0),
        store(5, 1, 2, 0),
        0xffff_ffff,
    ]);
    c.regs[2] = INPUT;
    c.regs[3] = FB;
    c.regs[4] = SAMPLE;
    c.regs[5] = FRAME;
    let mut h = History::new(c.clone());
    while h.step() {}
    assert_eq!(h.cpu.status, Status::Trap(Trap::IllegalInstruction));
    assert_eq!(h.retired(), 4);
    assert_eq!(h.len(), 5);
    let original_hash = h.hash();
    let original = h.cpu.clone();
    h.seek(0).unwrap();
    let amber = h.fork(Edit::Input(0x12345678)).unwrap();
    assert_eq!(h.cursor(), 1);
    assert_eq!(h.retired(), 0);
    assert_eq!(h.writer(INPUT + 2), Some(1));
    assert_ne!(
        h.event_on(0, 1).unwrap().uid,
        h.event_on(amber, 1).unwrap().uid
    );
    while h.step() {}
    assert_eq!(h.cpu.regs[1], 0x12345678);
    assert_eq!(h.deps(2), vec![("loaded bytes".into(), 1)]);
    let comparison = h.divergence(0, amber);
    assert_eq!(comparison["shared"], 0);
    assert_eq!(comparison["edit"], 1);
    assert_eq!(comparison["result"], 2);
    assert_eq!(comparison["frame"], 1);
    assert_eq!(comparison["sample"], 1);
    assert_eq!(comparison["different_bytes"], 4);
    assert!(comparison["control"].is_null());
    h.seek(2).unwrap();
    let blue = h.fork(Edit::Reg(1, 7)).unwrap();
    assert_eq!(h.reg_writer(1), Some(3));
    assert_eq!(h.shared(blue, amber), 2);
    assert_eq!(h.shared(0, blue), 0);
    while h.step() {}
    assert_eq!(h.cpu.ram[FB as usize], 7);
    let blue_hash = h.hash();
    h.switch(amber).unwrap();
    assert_eq!(h.cursor(), 2);
    assert_eq!(h.cpu.regs[1], 0x12345678);
    h.seek(6).unwrap();
    assert_eq!(h.cpu.ram[FB as usize], 0x78);
    h.switch(0).unwrap();
    assert_eq!(h.cursor(), 0);
    assert!(h.cpu == c);
    h.seek(h.len()).unwrap();
    assert!(h.cpu == original);
    assert_eq!(h.hash(), original_hash);
    h.switch(blue).unwrap();
    assert_eq!(h.hash(), blue_hash);
    h.seek(0).unwrap();
    assert!(h.cpu == c);
    h.seek(7).unwrap();
    assert_eq!(h.hash(), blue_hash);
}

#[test]
fn invalid_edits_are_atomic() {
    let c = machine(&[HALT]);
    let mut h = History::new(c.clone());
    for edit in [
        Edit::Mem(u32::MAX, 4, 1),
        Edit::Mem(0, 0, 0),
        Edit::Mem(0, 255, 0),
        Edit::Mem(1, 2, 1),
        Edit::Mem(2, 4, 1),
        Edit::Mem(0, 1, 256),
        Edit::Mem(0, 2, 65536),
        Edit::Reg(0, 1),
        Edit::Reg(32, 1),
    ] {
        assert!(h.fork(edit).is_err());
        assert_eq!((h.branch(), h.cursor(), h.total()), (0, 0, 0));
        assert!(h.cpu == c);
    }
    assert!(h.switch(1).is_err());
    assert!(h.seek(1).is_err());
    assert!(h.event(0).is_none());
    h.fork(Edit::Mem(0, 4, 0x00000013)).unwrap();
    assert_eq!(h.writer(3), Some(1));
    assert!(h.step());
    assert_eq!(h.cpu.status, Status::Running);
    assert_eq!(h.cpu.pc, 4);
    h.seek(0).unwrap();
    assert!(h.cpu == c);
    assert_eq!(h.writer(3), None);
}

fn random(seed: &mut u32) -> u32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed
}

#[test]
fn seeded_100k_cross_checkpoint_against_fresh_execution() {
    let mut seed = 0x93e7_1142;
    let mut start = machine(&[
        0x00108093, // addi x1,x1,1
        0x02310133, // mul x2,x2,x3
        0x00410133, // add x2,x2,x4
        0x3fc17293, // andi x5,x2,1020
        0x006282b3, // add x5,x5,x6
        store(5, 2, 2, 0),
        store(5, 2, 0, 0),
        store(5, 1, 1, 2),
        0x0002a383, // lw x7,0(x5)
        store(8, 7, 2, 0),
        store(9, 7, 2, 0),
        store(10, 7, 2, 0),
        store(11, 7, 2, 0),
        jump(-52),
    ]);
    start.regs[2] = random(&mut seed);
    start.regs[3] = 1664525;
    start.regs[4] = 1013904223;
    start.regs[6] = FB;
    start.regs[8] = FRAME;
    start.regs[9] = INPUT;
    start.regs[10] = SAMPLE;
    start.regs[11] = FB + 63_996;
    let mut h = History::new(start.clone());
    for _ in 0..100_000 {
        assert!(h.step());
    }
    assert_eq!(h.retired(), 100_000);
    assert!(h.checkpoints() > 20);
    let final_hash = h.hash();
    let mut positions = vec![4096, 0, 4095, 8193, 4097, 8192, 8191, 100_000];
    positions.extend((0..32).map(|_| (random(&mut seed) % 100_001) as usize));
    for target in positions {
        h.seek(target).unwrap();
        let mut fresh = start.clone();
        let mut regs = [0usize; 32];
        let mut bytes = vec![0u32; RAM_SIZE];
        for id in 1..=target {
            let effect = fresh.step();
            if let Some(rd) = effect.rd {
                regs[rd as usize] = id;
            }
            if let Some(m) = effect.mem.filter(|m| m.write) {
                bytes[m.addr as usize..m.addr as usize + m.size as usize].fill(id as u32);
            }
        }
        assert!(fresh == h.cpu, "state mismatch at {target}");
        assert_eq!(h.retired(), target as u64);
        for (r, &id) in regs.iter().enumerate() {
            assert_eq!(
                h.reg_writer(r as u8).unwrap_or(0),
                id,
                "register x{r} at {target}"
            );
        }
        for (addr, &id) in bytes.iter().enumerate() {
            assert_eq!(
                h.writer(addr as u32).unwrap_or(0),
                id as usize,
                "byte {addr} at {target}"
            );
        }
    }
    h.seek(8192).unwrap();
    let child = h.fork(Edit::Reg(2, 7)).unwrap();
    for _ in 0..10_000 {
        assert!(h.step());
    }
    h.seek(12_870).unwrap();
    let child_hash = h.hash();
    let descendant = h.fork(Edit::Mem(FB + 2048, 4, 9)).unwrap();
    for _ in 0..20_000 {
        assert!(h.step());
    }
    let nested_hash = h.hash();
    h.switch(0).unwrap();
    h.seek(100_000).unwrap();
    assert_eq!(h.hash(), final_hash);
    h.switch(child).unwrap();
    assert_eq!(h.hash(), child_hash);
    h.switch(descendant).unwrap();
    assert_eq!(h.hash(), nested_hash);
    assert_eq!(h.writer(FB + 2048), Some(12_871));
    h.seek(12_870).unwrap();
    assert_eq!(h.hash(), child_hash);
    assert_eq!(h.writer(FB + 2048), None);
}

#[test]
fn one_sided_no_op_store_is_still_the_first_visible_difference() {
    let mut c = machine(&[store(2, 1, 2, 0), store(3, 0, 2, 0), HALT]);
    c.regs[1] = 0x77;
    c.regs[2] = FB;
    c.regs[3] = FRAME;
    let mut h = History::new(c);
    while h.step() {}
    h.seek(0).unwrap();
    let next = h.fork(Edit::Reg(1, 0)).unwrap();
    while h.step() {}
    assert_eq!(h.writer(FB), Some(2));
    let d = h.divergence(0, next);
    assert_eq!(d["output"], 2);
    assert_eq!(d["output_a"], 1);
    assert_eq!(d["frame"], 1);
    assert_eq!(d["different_bytes"], 1);
}

#[test]
fn identical_pcm_samples_ignore_the_upper_sixteen_bits() {
    let mut c = machine(&[store(2, 1, 2, 0), HALT]);
    c.regs[1] = 0xffff8000;
    c.regs[2] = SAMPLE;
    let mut h = History::new(c);
    while h.step() {}
    h.seek(0).unwrap();
    let next = h.fork(Edit::Reg(1, 0x8000)).unwrap();
    while h.step() {}
    let d = h.divergence(0, next);
    assert_eq!(d["result"], 2);
    assert!(d["sample"].is_null());
    assert!(d["output"].is_null());
}

#[test]
fn partial_block_rebranch_can_diverge_before_its_parent_edit() {
    // Fork in a shared tail, rewind the child into the original block,
    // then fork before the first edit. Every branch can still append.
    let c = machine(&[0x00108093, jump(-4)]);
    let mut h = History::new(c);
    for _ in 0..427 {
        assert!(h.step());
    }
    h.seek(290).unwrap();
    let child = h.fork(Edit::Reg(1, 100_000)).unwrap();
    for _ in 0..98 {
        assert!(h.step());
    }
    h.seek(119).unwrap();
    let grandchild = h.fork(Edit::Reg(1, 200_000)).unwrap();
    assert_eq!(h.shared(0, grandchild), 119);
    assert_eq!(h.shared(child, grandchild), 119);
    assert_eq!(h.shared(0, child), 290);
    let mut fingerprints = vec![];
    for branch in [0, child, grandchild] {
        h.switch(branch).unwrap();
        h.seek(h.len()).unwrap();
        while h.len() < 1050 {
            assert!(h.step());
        }
        fingerprints.push(h.hash());
    }
    for branch in [grandchild, child, 0] {
        h.switch(branch).unwrap();
        assert_eq!(h.hash(), fingerprints[branch]);
        h.seek(118).unwrap();
        assert_eq!(h.cpu.regs[1], 59);
        h.seek(120).unwrap();
        assert_eq!(
            h.cpu.regs[1],
            if branch == grandchild { 200_000 } else { 60 }
        );
        h.seek(291).unwrap();
        assert_eq!(h.cpu.regs[1], [146, 100_000, 200_085][branch]);
    }
    assert_eq!(h.total(), 1050 + 1050 - 290 + 1050 - 119);
}

#[test]
fn dirty_page_budget_falls_back_to_deltas_without_losing_producers() {
    // Write the same zero to one word in every page. The byte values alone
    // must never be used to decide that the producer table can be shared.
    let mut cpu = machine(&[
        store(1, 0, 2, 0),
        0x40008093, // addi x1,x1,1024
        0x0020f0b3, // and x1,x1,x2
        jump(-12),
    ]);
    cpu.regs[1] = 512;
    cpu.regs[2] = (RAM_SIZE as u32) - 1;
    let original = cpu.clone();
    let mut h = History::new(cpu);
    for _ in 0..65_536 {
        assert!(h.step());
    }
    assert_eq!(h.retired(), 65_536);
    assert!(h.page_count() <= 10_240);
    assert!(h.checkpoints() < 17);
    for target in [60_001, 8188, 42_990, 0, 65_536] {
        h.seek(target).unwrap();
        let mut cpu = original.clone();
        let mut expected = [None; 1024];
        for i in 1..=target {
            if let Some(m) = cpu.step().mem {
                expected[m.addr as usize / 1024] = Some(i);
            }
        }
        assert!(h.cpu == cpu);
        for (page, id) in expected.into_iter().enumerate() {
            assert_eq!(h.writer((page * 1024 + 512) as u32), id);
            assert_eq!(h.writer((page * 1024 + 516) as u32), None);
        }
    }
}

#[test]
fn global_limit_keeps_every_recorded_cursor_reachable() {
    use engine::history::{MAX_EVENTS, MAX_TOTAL};
    let mut h = History::new(machine(&[jump(0)]));
    for r in 0..3 {
        if r > 0 {
            h.seek(0).unwrap();
            assert_eq!(h.fork(Edit::Reg(1, r)).unwrap(), r as usize);
        }
        while h.step() {}
        assert_eq!(h.len(), MAX_EVENTS);
        assert_eq!(h.cpu.regs[1], r);
    }
    assert_eq!(h.total(), MAX_TOTAL);
    h.seek(0).unwrap();
    assert!(h.fork(Edit::Reg(1, 4)).is_err());
    assert!(h.step());
    assert_eq!(h.cpu.regs[1], 2);
    for branch in 0..3 {
        h.switch(branch).unwrap();
        h.seek(MAX_EVENTS).unwrap();
        assert_eq!(h.cpu.regs[1], branch as u32);
        h.seek(0).unwrap();
        assert_eq!(h.cpu.regs[1], 0);
    }
}

#[test]
fn an_edit_can_be_visible_even_if_the_next_store_overwrites_it() {
    let mut c = machine(&[store(1, 2, 2, 0), store(3, 2, 2, 0), HALT]);
    c.regs[1] = FB;
    c.regs[2] = 0x3456;
    c.regs[3] = FRAME;
    let mut h = History::new(c);
    while h.step() {}
    h.seek(0).unwrap();
    let edited = h.fork(Edit::Mem(FB + 1, 1, 0x34)).unwrap();
    while h.step() {}
    let d = h.divergence(0, edited);
    assert_eq!(d["output_a"], 0);
    assert_eq!(d["output"], 1);
    assert!(d["result"].is_null());
    assert!(d["frame"].is_null());
    h.switch(0).unwrap();
    h.seek(0).unwrap();
    let noop = h.fork(Edit::Mem(FB + 1, 1, 0)).unwrap();
    while h.step() {}
    let d = h.divergence(0, noop);
    assert!(d["output"].is_null());
    assert!(d["frame"].is_null());
    assert_eq!(h.shared(edited, noop), 0);
    assert_eq!(h.divergence(edited, noop)["edit_a"], 1);
    assert_eq!(h.divergence(edited, noop)["edit"], 1);
}

#[test]
fn different_paths_can_emit_the_same_visible_sequence_despite_a_noop_write() {
    let image = engine::asm::assemble(
        "
        _start: li t0,0x80000
           li t1,0xff000
           li t2,9
           beqz x1,paint
           sw zero,0(t0)
        paint:
           sb t2,0(t0)
           sw t2,0(t1)
           ebreak",
    )
    .unwrap();
    let mut h = History::new(Cpu {
        ram: image.ram,
        pc: image.entry,
        ..Cpu::new()
    });
    while h.step() {}
    h.seek(0).unwrap();
    let alt = h.fork(Edit::Reg(1, 1)).unwrap();
    while h.step() {}
    assert_eq!(h.len_on(alt), h.len_on(0) + 2);
    for (a, b) in [(0, alt), (alt, 0)] {
        let d = h.divergence(a, b);
        assert!(d["control"].is_number());
        assert!(d["output"].is_null());
        assert!(d["frame"].is_null());
        assert!(d["unmatched_output_branch"].is_null());
    }
}

#[test]
fn overlapping_store_widths_compare_actual_changed_lanes_and_initialized_pixels() {
    for (old, expect_change) in [(0u8, false), (0x74, true)] {
        let mut c = machine(&[store(1, 2, 0, 0), store(3, 0, 2, 0), HALT]);
        c.regs[1] = FB + 63_996;
        c.regs[2] = 42;
        c.regs[3] = FRAME;
        c.ram[FB as usize + 63_999] = old;
        let mut h = History::new(c);
        while h.step() {}
        h.seek(0).unwrap();
        let alt = h.fork(Edit::Mem(0, 4, store(1, 2, 2, 0))).unwrap();
        while h.step() {}
        let d = h.divergence(0, alt);
        assert_eq!(d["result"], 2);
        assert_eq!(d["output"].is_number(), expect_change);
        assert_eq!(d["frame"].is_number(), expect_change);
        if expect_change {
            assert_eq!(d["different_bytes"], 1);
        }
    }
}

#[test]
fn the_first_cut_between_siblings_does_not_pair_an_unrelated_later_edit() {
    let c = machine(&[0x00108093, jump(-4)]);
    let mut h = History::new(c);
    for _ in 0..60 {
        h.step();
    }
    h.seek(10).unwrap();
    let early = h.fork(Edit::Reg(1, 7)).unwrap();
    for _ in 0..50 {
        h.step();
    }
    h.switch(0).unwrap();
    h.seek(35).unwrap();
    let late = h.fork(Edit::Reg(1, 8)).unwrap();
    for _ in 0..25 {
        h.step();
    }
    let d = h.divergence(early, late);
    assert_eq!(d["shared"], 10);
    assert_eq!(d["edit_a"], 11);
    assert!(d["edit"].is_null());
    assert_eq!(d["result_a"], 12);
    assert_eq!(d["result"], 11);
    assert_eq!(h.shared(early, early), h.len_on(early));
    assert_eq!(h.shared(late, 0), 35);
    assert!(h.divergence(0, usize::MAX).is_null());
    assert!(h.divergence(usize::MAX, late).is_null());
}
