//! Keep the worked example in the architecture drawing tied to actual events.
//! This reads the SVG as text. The engine never embeds the diagram.
use engine::{
    cpu::FB,
    history::Edit,
    session::{Guest, Point, Program, Session},
};

const DIAGRAM: &str = include_str!("../../../docs/architecture.svg");

fn check_branch(s: &mut Session, p: Point) {
    let reference = s.history.cursor();
    let start = 4 * (p.y * 160 + p.x);
    let pixel = &s.frame()[start..start + 4];
    assert!(DIAGRAM.contains(&format!(
        "#{:02x}{:02x}{:02x}",
        pixel[0], pixel[1], pixel[2]
    )));
    let writer = s.history.writer(FB + start as u32).unwrap();
    assert!(DIAGRAM.contains(&format!("Store {},{:03}", writer / 1000, writer % 1000)));
    assert!(DIAGRAM.contains(&format!(
        "Frame 1 · {},{:03}",
        reference / 1000,
        reference % 1000
    )));
    s.inspect(p, None).unwrap();
    assert_eq!(s.history.cursor(), writer - 1);
}

#[test]
fn architecture_figure_uses_recorded_stores_and_frame_boundaries() {
    let mut s = Session::boot(Program::bundled(Guest::Eclipse)).unwrap();
    let p = Point {
        x: 97,
        y: 78,
        sample: None,
    };
    let h = s.hint.clone().unwrap();
    assert!(DIAGRAM.contains(&format!("event {},{:03}", h.cursor / 1000, h.cursor % 1000)));
    assert!(DIAGRAM.contains(&format!("Original · x{} = {}", h.reg, h.was)));
    assert!(DIAGRAM.contains(&format!("Fork · x{} ← {}", h.reg, h.value)));
    check_branch(&mut s, p);
    s.fork(h.cursor, Edit::Reg(h.reg, h.value), None, true)
        .unwrap();
    check_branch(&mut s, p);
}
