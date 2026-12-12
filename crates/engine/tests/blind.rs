//! A second palette bug, authored separately from the bundled programs. The
//! assertions use source symbols after asking the normal inspector for its answer.
use engine::{
    asm::assemble,
    cpu::{Cpu, FB, FRAME},
    history::{Edit, History},
    session::{Point, Program, Session},
};

const SOURCE: &str = include_str!("fixtures/relocated.s");
const TARGET: Point = Point {
    x: 31,
    y: 24,
    sample: None,
};
const CONTROL: Point = Point {
    x: 97,
    y: 78,
    sample: None,
};
fn addr(p: Point) -> u32 {
    FB + 4 * (p.y * 160 + p.x) as u32
}
fn follow(h: &History, event: usize, role: &str) -> usize {
    h.deps(event)
        .into_iter()
        .find(|(label, _)| label == role)
        .unwrap_or_else(|| panic!("missing {role} edge at {event}"))
        .1
}

#[test]
fn unfamiliar_program_reaches_the_correct_dynamic_writers() {
    let mut s = Session::boot(Program::assembly(SOURCE.to_owned())).unwrap();
    assert!(s.hint.is_none());
    assert_eq!(s.marker_count(), 1);
    let before = s.frame().to_vec();
    let old_tip = s.history.cursor();
    let pixel = addr(TARGET);
    let writer = s.history.writer(pixel).unwrap();
    for lane in 1..4 {
        assert_eq!(s.history.writer(pixel + lane), Some(writer));
    }
    s.inspect(TARGET, None).unwrap();
    assert_eq!(s.history.cursor() + 1, writer);

    let image = assemble(SOURCE).unwrap();
    let symbols = &image.symbols;
    let store = s.history.event(writer).unwrap().effect;
    let m = store.mem.unwrap();
    assert_eq!(store.pc, symbols["overlay"]);
    assert_eq!(s.history.cpu.pc, store.pc);
    assert_eq!(m.addr, pixel);
    assert_eq!(m.before, 0xff2b2115);
    assert_eq!(m.after, 0xff3fff9e);
    let prior = s.history.writer(pixel).unwrap();
    assert_eq!(s.history.event(prior).unwrap().effect.pc, symbols["clear"]);
    assert!(prior < writer);

    let load = follow(&s.history, writer, "value");
    let load_event = s.history.event(load).unwrap().effect;
    assert_eq!(load_event.mem.unwrap().addr, symbols["pigments"] + 12);
    assert_eq!(load_event.after, m.after);
    let address = follow(&s.history, load, "address");
    let scaled = follow(&s.history, address, "rhs");
    let index = follow(&s.history, scaled, "lhs");
    let bias = follow(&s.history, index, "rhs");
    assert_eq!(s.history.event(index).unwrap().effect.after, 3);
    assert_eq!(s.history.event(scaled).unwrap().effect.after, 12);
    let source = s.history.event(bias).unwrap().effect;
    assert_eq!(source.rd, Some(23));
    assert_eq!(source.after, 2);
    assert_eq!(source.pc, symbols["bias"]);
    assert!(
        SOURCE
            .lines()
            .nth(image.lines[&store.pc] - 1)
            .unwrap()
            .contains("sw t0, 0(a0)")
    );

    // Clicking a location in the old investigation should select a plain background store.
    s.inspect(CONTROL, None).unwrap();
    let background = s.history.cursor() + 1;
    assert_eq!(s.history.cpu.pc, symbols["clear"]);
    assert!(background < bias);
    let source = follow(&s.history, background, "value");
    assert_eq!(s.history.event(source).unwrap().effect.after, 0xff2b2115);
    assert_eq!(s.history.reg_writer(23), None);

    // The same edit path repairs all and only the fixture's pixels.
    let child = s.fork(bias, Edit::Reg(23, 0), None, true).unwrap();
    assert_eq!(s.marker_count(), 1);
    let intended =
        Session::boot(Program::assembly(SOURCE.replace("li x23, 2", "li x23, 0"))).unwrap();
    assert_eq!(intended.frame(), s.frame());
    let mut changed = 0;
    for (i, (old, new)) in before
        .as_chunks::<4>()
        .0
        .iter()
        .zip(s.frame().as_chunks::<4>().0)
        .enumerate()
    {
        let inside = (18..46).contains(&(i % 160)) && (21..29).contains(&(i / 160));
        assert_eq!(old != new, inside, "unexpected difference at pixel {i}");
        changed += usize::from(old != new);
    }
    assert_eq!(changed, 224);
    let divergence = s.history.divergence(0, child);
    assert_eq!(divergence["edit"], bias + 1);
    assert_eq!(divergence["frame"], 1);
    assert!(divergence["control"].is_null());
    println!(
        "custom program: E{writer} at PC {:#06x}, address {pixel:#07x}, producer E{bias}, {changed} changed pixels",
        store.pc
    );
    s.history.switch(0).unwrap();
    s.history.seek(old_tip).unwrap();
    assert_eq!(before, s.frame());
}

#[test]
fn relocating_the_same_source_does_not_change_its_dynamic_slice() {
    // Address, register and color changes should not require special cases.
    for (start, reg, value) in [("0x200", 25, 0xffd22111u32), ("0x9000", 31, 0xff1122ccu32)] {
        let src = SOURCE
            .replace("0x480", start)
            .replace("x23", &format!("x{reg}"))
            .replace("0xff3fff9e", &format!("{value:#x}"));
        let image = assemble(&src).unwrap();
        let mut h = History::new(Cpu {
            pc: image.entry,
            ram: image.ram,
            ..Cpu::new()
        });
        while h.step() && h.writer(FRAME).is_none() {}
        let writer = h.writer(addr(TARGET)).unwrap();
        let store = h.event(writer).unwrap().effect;
        assert_eq!(store.pc, image.symbols["overlay"]);
        assert_eq!(store.mem.unwrap().after, value);
        let mut target = writer;
        for label in ["value", "address", "rhs", "lhs", "rhs"] {
            target = follow(&h, target, label);
        }
        assert_eq!(h.event(target).unwrap().effect.rd, Some(reg));
        assert_eq!(h.event(target).unwrap().effect.pc, image.symbols["bias"]);
    }
}
