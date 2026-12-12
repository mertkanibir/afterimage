//! End-user guarantees across component boundaries. The golden numbers here
//! are regression oracles for the published guest assets, never engine inputs.
use engine::{
    cpu::{FB, Status},
    history::Edit,
    session::{Action, Command, Guest, Point, Program, Session},
};
use serde_json::json;

fn guest(name: Guest) -> Session {
    Session::boot(Program::bundled(name)).unwrap()
}

#[test]
fn one_pixel_six_real_instructions_and_a_full_frame_counterfactual() {
    let mut s = guest(Guest::Eclipse);
    let before = s.frame().to_vec();
    assert_eq!(s.history.retired(), 99068);
    let original = s.history.hash();
    let p = Point {
        x: 97,
        y: 78,
        sample: None,
    };
    let offset = 4 * (p.x + p.y * 160);
    assert_eq!(FB + offset as u32, 0x8c484);
    assert_eq!(&before[offset..offset + 4], &[255, 132, 206, 255]);
    s.inspect(p, None).unwrap();
    assert_eq!(s.history.cursor(), 79217);
    assert_eq!(s.history.cpu.pc, 0x50);
    assert_eq!(&s.frame()[offset..offset + 4], &[0; 4]);
    let v = s.view().unwrap();
    assert_eq!(v.reference(), before);
    let trace = v.data["trace"].as_array().unwrap();
    assert_eq!(trace.len(), 6);
    for (item, (id, pc, line)) in trace.iter().zip([
        (79218, 0x50, 27),
        (79189, 0x4c, 25),
        (79188, 0x48, 24),
        (79187, 0x44, 23),
        (79186, 0x40, 21),
        (76048, 0x38, 18),
    ]) {
        assert_eq!(item["id"], id);
        assert_eq!(item["pc"], pc);
        assert_eq!(item["line"], line);
        s.trace(id).unwrap();
        assert_eq!(s.history.cpu.pc, pc);
    }
    for pair in trace.windows(2) {
        assert!(
            pair[0]["deps"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["id"] == pair[1]["id"])
        );
    }
    assert_eq!(trace[0]["mem"]["after"], 0xffce84ffu32);
    assert_eq!(trace[1]["mem"]["addr"], 0x21f38);
    assert_eq!(trace[4]["v1"], 51);
    assert_eq!(trace[4]["v2"], 4);
    assert_eq!(trace[5]["rd"], 9);
    let fork = s
        .fork(76048, Edit::Reg(9, 0), Some("Warm tide".into()), true)
        .unwrap();
    assert_eq!(fork, 1);
    let corrected = Session::boot(Program::assembly(
        Guest::Eclipse
            .source()
            .unwrap()
            .replace("li s1, 4", "li s1, 0"),
    ))
    .unwrap();
    assert_eq!(s.frame(), corrected.frame());
    assert_eq!(s.history.retired(), 99068);
    let fixed = s.history.hash();
    assert_ne!(fixed, original);
    let v = s.view().unwrap();
    let cmp = &v.data["compare"];
    assert_eq!(cmp["changed"], 247);
    assert_eq!(cmp["matched"], true);
    assert_eq!(cmp["divergence"]["shared"], 76048);
    assert_eq!(cmp["divergence"]["edit"], 76049);
    assert_eq!(cmp["divergence"]["result"], 76051);
    assert_eq!(cmp["divergence"]["control"], json!(null));
    assert_eq!(cmp["divergence"]["output"], 76055);
    assert_eq!(&v.planes[2], &before);
    assert_eq!(v.planes[3].len(), 64000);
    let mut changes = 0;
    for pixel in 0..16000 {
        let i = pixel * 4;
        let changed = before[i..i + 4] != corrected.frame()[i..i + 4];
        if changed {
            changes += 1;
            assert!((75..=83).contains(&(pixel / 160)))
        }
        assert_eq!(
            &v.planes[3][i..i + 4],
            if changed {
                &[255, 195, 100, 255]
            } else {
                &[13, 18, 22, 255]
            }
        );
    }
    assert_eq!(changes, 247);
    s.execute(Command::Switch { branch: 0 }).unwrap();
    assert_eq!(s.history.hash(), original);
    assert_eq!(s.frame(), before);
    s.fork(76048, Edit::Reg(9, 1), Some("Third outcome".into()), true)
        .unwrap();
    assert_eq!(s.branches.len(), 3);
    assert_ne!(s.history.hash(), fixed);
    let mut rebuilt = Session::import(&s.export().unwrap()).unwrap();
    assert_eq!(rebuilt.view().unwrap().data, s.view().unwrap().data);
    rebuilt.execute(Command::Switch { branch: 1 }).unwrap();
    assert_eq!(rebuilt.history.hash(), fixed);
}

#[test]
fn manual_fork_at_partial_cursor_selects_a_real_parent_marker() {
    let mut s = guest(Guest::Eclipse);
    s.seek(79217, false).unwrap();
    s.fork(76048, Edit::Reg(9, 0), None, true).unwrap();
    assert_eq!(s.branches[0].cursor, 99068);
    assert_eq!(s.branches[0].reference, 99068);
    let v = s.view().unwrap();
    assert_eq!(v.data["compare"]["changed"], 247);
    assert_eq!(v.data["compare"]["matched"], true);
    // Projection must be identity over the entire shared prefix.
    for p in [0, 1, 4095, 4096, 65000, 76048] {
        s.seek(p, true).unwrap();
        assert_eq!(s.branches[0].cursor, p);
        assert_eq!(s.view().unwrap().data["compare"]["changed"], 0);
    }
}

#[test]
fn orbit_and_signal_paths_pass_through_real_threshold_operands() {
    for (name, threshold, branch_pc, expected) in
        [(Guest::Orbit, 17, 0x84, 207), (Guest::Signal, 7, 0x78, 0)]
    {
        let mut s = guest(name.clone());
        let h = s.hint.clone().unwrap();
        s.inspect(s.preview_point().unwrap(), None).unwrap();
        let view = s.view().unwrap();
        let path = view.data["trace"].as_array().unwrap();
        let condition = path.iter().find(|e| e["pc"] == branch_pc).unwrap();
        assert_eq!(condition["v1"], threshold);
        assert_eq!(condition["v2"], threshold);
        assert_eq!(path.last().unwrap()["id"], h.cursor);
        assert!(
            path.iter()
                .any(|e| e["asm"].as_str().unwrap().starts_with("add "))
        );
        s.fork(h.cursor, Edit::Reg(h.reg, h.value), None, true)
            .unwrap();
        let view = s.view().unwrap();
        let cmp = &view.data["compare"];
        let d = &cmp["divergence"];
        assert_eq!(cmp["changed"], expected);
        assert_eq!(d["control_pc"], branch_pc);
        if name == Guest::Signal {
            assert_eq!(d["sample"], 1793);
            assert_eq!(cmp["samples"][1792], 8714);
            assert_eq!(s.samples()[1792], 14121);
        } else {
            assert_eq!(d["control"], 76529);
            let n = d["output"].as_u64().unwrap() as usize;
            let addr = s.history.event(n).unwrap().effect.mem.unwrap().addr;
            assert_eq!(addr, FB + 4 * (20 * 160 + 104));
        }
    }
}

#[test]
fn automatic_fork_can_pause_mid_run_without_losing_the_original() {
    let mut s = guest(Guest::Eclipse);
    let original = s.history.hash();
    s.begin(Command::Fork {
        edit: Action::Register { reg: 9, value: 0 },
        cursor: Some(76048),
        name: None,
        run: None,
    })
    .unwrap();
    assert!(!s.quantum(128).unwrap());
    s.pause();
    assert_eq!(s.history.cursor(), 76049 + 128);
    assert_eq!(s.history.cpu.status, Status::Running);
    assert_eq!(s.view().unwrap().data["compare"]["matched"], false);
    s.execute(Command::Switch { branch: 0 }).unwrap();
    assert_eq!(s.history.hash(), original)
}

#[test]
fn source_and_disassembly_windows_do_not_move_execution() {
    let mut s = guest(Guest::Eclipse);
    let before = s.history.hash();
    s.execute(Command::Source { line: 27 }).unwrap();
    assert_eq!(s.view().unwrap().data["disassemblyPc"], 0x50);
    assert!(s.execute(Command::Source { line: 1 }).is_err());
    assert!(s.execute(Command::Disassemble { pc: Some(3) }).is_err());
    s.execute(Command::Disassemble { pc: Some(0xffffc) })
        .unwrap();
    assert_eq!(
        s.view().unwrap().data["instructions"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()["pc"],
        0xffffc
    );
    assert_eq!(s.history.hash(), before)
}

#[test]
fn repaired_pixel_ends_at_the_edit_that_actually_fed_it() {
    let mut s = guest(Guest::Eclipse);
    s.fork(76048, Edit::Reg(9, 0), None, true).unwrap();
    s.inspect(
        Point {
            x: 97,
            y: 78,
            sample: None,
        },
        None,
    )
    .unwrap();
    let v = s.view().unwrap();
    let trace = v.data["trace"].as_array().unwrap();
    assert_eq!(trace[1]["mem"]["addr"], 0x21f28);
    assert_eq!(trace[1]["after"], 0xffadf2ffu32);
    assert_eq!(trace.last().unwrap()["id"], 76049);
    assert_eq!(trace.last().unwrap()["after"], 0);
    assert_eq!(s.history.event(76049).unwrap().edit, Some(Edit::Reg(9, 0)));
    assert_eq!(v.data["compare"]["writers"], json!([79218]));
}

#[test]
fn mixed_rgba_lanes_retain_initials_and_even_unchanged_byte_writers() {
    let p =
        Program::assembly("lui t0, 0x80\nli a0, 42\nsb a0, 0(t0)\nsb zero, 3(t0)\nebreak".into());
    let mut s = Session::boot(p).unwrap();
    let point = Point {
        x: 0,
        y: 0,
        sample: None,
    };
    s.inspect(point, None).unwrap();
    let view = s.view().unwrap();
    assert_eq!(view.data["selection"]["lanes"], json!([3, null, null, 4]));
    assert_eq!(view.data["selection"]["writers"], json!([4, 3]));
    assert_eq!(view.reference()[..4], [42, 0, 0, 0]);
    s.fork(4, Edit::Mem(FB + 2, 2, 0xff80), None, false)
        .unwrap();
    s.inspect(point, None).unwrap();
    let view = s.view().unwrap();
    assert_eq!(view.data["selection"]["lanes"], json!([3, null, 5, 5]));
    assert_eq!(view.data["compare"]["lanes"], json!([3, null, null, 4]));
}
