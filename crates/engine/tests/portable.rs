//! Portable replay must reconstruct a timeline, including the future beyond a
//! parked inspection point. This fixture uses neither a bundle nor a hint.
use engine::{
    cpu::{FB, INPUT},
    history::{Edit, MAX_EVENTS},
    session::{Command, MAX_ELF, MAX_REPLAY, Point, Program, Session},
};
use serde_json::{Value, json};

const SOURCE: &str = "
    lui t0, 0xff
    lui t1, 0x80
    lw a0, 4(t0)
    sw a0, 0(t1)
    sw a0, 8(t0)
    sw a0, 0(t0)
    ebreak
";
const PIXEL: Point = Point {
    x: 0,
    y: 0,
    sample: None,
};

fn nested() -> Session {
    let mut s = Session::boot(Program::assembly(SOURCE.into())).unwrap();
    s.fork(2, Edit::Input(0xff334411), Some("sensor".into()), true)
        .unwrap();
    s.fork(4, Edit::Reg(10, 0xffabcdef), Some("register".into()), true)
        .unwrap();
    s.fork(
        6,
        Edit::Mem(FB + 1, 1, 0x66),
        Some("one channel".into()),
        true,
    )
    .unwrap();
    s
}

#[test]
fn inputs_mixed_edits_and_pinned_inspection_survive() {
    let mut s = nested();
    s.inspect(PIXEL, None).unwrap();
    assert_eq!(s.history.cursor(), 6);
    assert_eq!(&s.frame()[..4], &[0xef, 0xcd, 0xab, 0xff]);
    let view = s.view().unwrap();
    assert_eq!(&view.reference()[..4], &[0xef, 0x66, 0xab, 0xff]);
    let file = s.export().unwrap();
    assert_eq!(s.history.cursor(), 6);
    let mut loaded = Session::import(&file).unwrap();
    assert_eq!(loaded.export().unwrap(), file);
    assert_eq!(loaded.history.cursor(), 6);
    assert_eq!(loaded.selection, Some(PIXEL));
    assert_eq!(loaded.compare, Some(2));
    assert_eq!(loaded.view().unwrap().reference(), view.reference());
    for (id, expected) in [0u32, 0xff334411, 0xffabcdef, 0xffab66ef]
        .into_iter()
        .enumerate()
    {
        loaded.execute(Command::Switch { branch: id }).unwrap();
        assert_eq!(&loaded.frame()[..4], &expected.to_le_bytes());
        assert_eq!(loaded.history.writer(INPUT), (id != 0).then_some(3));
        assert_eq!(loaded.history.writer(FB + 1), Some(4 + id));
        assert_eq!(loaded.history.writer(FB), Some(4 + id.min(2)));
        assert_eq!(
            loaded.samples(),
            &[if id == 3 {
                0xcdef_u16 as i16
            } else {
                expected as i16
            }]
        );
    }
}

#[test]
fn parked_before_edit_still_verifies_future() {
    let mut s = nested();
    s.seek(0, false).unwrap();
    let mut data: Value = serde_json::from_str(&s.export().unwrap()).unwrap();
    assert_ne!(data["hashes"][3][0], data["hashes"][3][1]);
    data["branches"][3]["edit"]["Mem"][2] = json!(0x55);
    let error = Session::import(&data.to_string()).err().unwrap();
    assert!(error.contains("checksum mismatch on branch 3"), "{error}");
}

#[test]
fn replay_rejects_invalid_bounds_and_impossible_edits() {
    let mut s = nested();
    let data: Value = serde_json::from_str(&s.export().unwrap()).unwrap();
    for (pointer, bad) in [
        ("/version", json!(2)),
        ("/image", json!("wrong")),
        ("/hashes/0/0", json!("wrong")),
        ("/hashes/0/1", json!("wrong")),
        ("/branches/1/parent", json!(1)),
        ("/branches/1/fork", json!(99)),
        ("/branches/1/cursor", json!(100)),
        ("/branches/1/reference", json!(100)),
        ("/branches/0/len", json!(MAX_EVENTS + 1)),
        ("/branches/0/len", json!(100)),
        ("/branches/1/name", json!("\n")),
        ("/branches/2/edit/Reg/0", json!(0)),
        ("/branches/3/edit/Mem/0", json!(0x100000)),
        ("/branches/3/edit/Mem/1", json!(3)),
        ("/branches/3/edit/Mem/2", json!(256)),
        ("/memory", json!(0x100000)),
        ("/compare", json!(3)),
        ("/active", json!(4)),
        ("/selection", json!({"x":160,"y":0})),
        ("/selection", json!({"x":0,"y":0,"sample":99})),
        ("/focus", json!(0)),
        ("/focus", json!(11)),
    ] {
        let mut broken = data.clone();
        *broken.pointer_mut(pointer).unwrap() = bad;
        assert!(
            Session::import(&broken.to_string()).is_err(),
            "accepted {pointer}"
        );
    }
    assert!(Session::import(&" ".repeat(MAX_REPLAY + 1)).is_err());
}

#[test]
fn maximum_size_elf_round_trips_without_a_path_or_an_oversized_json_array() {
    let mut elf = include_bytes!("../../../guests/prism.elf").to_vec();
    // 255 would require four JSON characters per byte if serialized as numbers.
    elf.resize(MAX_ELF, 255);
    let mut s = Session::new(Program::elf(elf)).unwrap();
    let packed = s.export().unwrap();
    assert!(packed.len() < MAX_REPLAY);
    assert!(packed.contains("\"elf_hex\":\"7f454c46"));
    let loaded = Session::import(&packed).unwrap();
    assert_eq!(s.program.bytes, loaded.program.bytes);
    assert_eq!(s.image_id(), loaded.image_id());
    for replacement in ["z", "xy", "01f"] {
        let broken = packed.replacen("7f454c46", replacement, 1);
        assert!(Session::import(&broken).is_err());
    }
}
