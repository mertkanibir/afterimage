//! Check the public inspector against a separate chronological scan of stores.
//! Run with cargo run --release --locked -p engine --example pixel_audit.
use engine::{
    cpu::FB,
    history::Edit,
    session::{Guest, Point, Program, Session},
};

const WIDTH: usize = 160;
const PIXELS: usize = WIDTH * 100;
const BYTES: usize = PIXELS * 4;

fn audit(s: &mut Session) {
    let mut expected = vec![0; BYTES];
    let mut image = vec![0u8; BYTES];
    let end = s.history.cursor();
    let hash = s.history.hash();
    for event in 1..=end {
        let effect = s.history.event(event).unwrap().effect;
        if let Some(mem) = effect
            .mem
            .filter(|m| m.write && m.addr >= FB && m.addr < FB + BYTES as u32)
        {
            let off = (mem.addr - FB) as usize;
            for byte in 0..mem.size as usize {
                assert_eq!(image[off + byte], mem.before.to_le_bytes()[byte]);
                expected[off + byte] = event;
                image[off + byte] = mem.after.to_le_bytes()[byte];
            }
        }
    }
    assert_eq!(image, s.frame());
    for (off, id) in expected.iter().enumerate() {
        assert!(*id > 0);
        assert_eq!(s.history.writer(FB + off as u32), Some(*id));
    }
    // A coprime stride visits every texel once in nonsequential order.
    // The permutation also makes consecutive queries cross checkpoints.
    for k in 0..PIXELS {
        let i = (k * 7919) % PIXELS;
        let id = *expected[i * 4..i * 4 + 4].iter().max().unwrap();
        s.inspect(
            Point {
                x: i % WIDTH,
                y: i / WIDTH,
                sample: None,
            },
            None,
        )
        .unwrap();
        assert_eq!(s.history.cursor(), id - 1);
        let store = s.history.event(id).unwrap().effect;
        assert_eq!(s.history.cpu.pc, store.pc);
        assert_eq!(store.mem.unwrap().addr, FB + 4 * i as u32);
        assert_eq!(
            store.mem.unwrap().before.to_le_bytes(),
            s.frame()[4 * i..4 * i + 4]
        );
        assert!(s.history.step());
        assert_eq!(image[i * 4..i * 4 + 4], s.frame()[4 * i..4 * i + 4]);
    }
    s.seek(end, false).unwrap();
    assert_eq!(s.history.hash(), hash);
    println!("Verified 16,000 pre-store jumps, 64,000 producers and full restore for {hash}.");
}

fn main() {
    for (g, cut) in [(Guest::Eclipse, 76048), (Guest::Orbit, 76174)] {
        let mut s = Session::boot(Program::bundled(g)).unwrap();
        audit(&mut s);
        s.fork(cut, Edit::Reg(9, 0), None, true).unwrap();
        audit(&mut s);
    }
}
