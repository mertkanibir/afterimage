//! Adversarial debugger review with a guest written independently of the lessons.
//! The nonzero input takes an extra loop before producing each subsequent frame.
use engine::{
    asm::assemble,
    cpu::{FB, FRAME, INPUT, RAM_SIZE, Status},
    history::{Edit, MAX_BRANCHES, MAX_EVENTS},
    session::{Command, Point, Program, Session},
};
use serde_json::json;

const TICKS: &str = r#"
_start:
    li t0, 0x80000
    li t1, 0xff000
    li t2, 0xff008
    li t3, 0xff004
    li s0, 1
    li s1, 5
tick:
    lw s2, 0(t3)
choose:
    beqz s2, emit
    li t5, 3
spin:
    addi t5, t5, -1
    bnez t5, spin
emit:
    add t4, s0, s2
pixel:
    sw t4, 0(t0)
    sw t4, 0(t2)
    sw s0, 0(t1)
    addi s0, s0, 1
    bltu s0, s1, tick
    ebreak
"#;
fn ticks() -> Session {
    Session::boot(Program::assembly(TICKS.to_string())).unwrap()
}
fn marker(s: &Session, branch: usize, number: usize) -> usize {
    (1..=s.history.len_on(branch))
        .filter(|&id| {
            s.history
                .event_on(branch, id)
                .unwrap()
                .effect
                .mem
                .is_some_and(|m| m.write && m.addr == FRAME)
        })
        .nth(number - 1)
        .unwrap()
}
fn point(x: usize) -> Point {
    Point {
        x,
        y: 0,
        sample: None,
    }
}

#[test]
fn unequal_loops_match_by_marker_and_replay_interleaved_uids() {
    let mut s = ticks();
    let shared = s.history.cursor();
    s.advance_to_marker();
    s.advance_to_marker();
    let alt = s.fork(shared, Edit::Input(2), None, true).unwrap();
    assert_eq!(s.marker_count(), 3);
    assert_eq!(s.samples(), [1, 4, 5]);
    let second = marker(&s, alt, 2);
    let original_second = marker(&s, 0, 2);
    assert_ne!(second, original_second);
    assert_eq!(s.history.writer(INPUT), Some(shared + 1));
    let view = s.view().unwrap();
    let c = &view.data["compare"];
    assert_eq!(c["matched"], true);
    assert_eq!(c["changed"], 1);
    assert_eq!(c["samples"], json!([1, 2, 3]));
    let d = &c["divergence"];
    assert_eq!(d["shared"], shared);
    assert_eq!(d["edit"], shared + 1);
    assert_eq!(d["control_pc"], assemble(TICKS).unwrap().symbols["choose"]);
    assert_eq!(d["result_pc"], assemble(TICKS).unwrap().symbols["tick"]);
    assert_eq!(d["frame"], 2);
    assert_eq!(d["frame_event_a"], original_second);
    assert_eq!(d["frame_event_b"], second);
    assert_eq!(d["sample"], 2);
    assert_eq!(d["output"], second - 2);
    s.seek(second, true).unwrap();
    assert_eq!(s.branches[0].cursor, original_second);
    assert_eq!(s.samples(), [1, 4]);
    assert_eq!(s.view().unwrap().data["compare"]["samples"], json!([1, 2]));
    s.seek(marker(&s, alt, 3), true).unwrap();

    // Extending the parent after the child was recorded changes chronological
    // allocation order during replay. Dynamic IDs and writer edges must survive.
    s.execute(Command::Switch { branch: 0 }).unwrap();
    s.advance_to_marker();
    assert_eq!(s.marker_count(), 4);
    s.execute(Command::Switch { branch: alt }).unwrap();
    s.execute(Command::Compare { branch: Some(0) }).unwrap();
    let file = s.export().unwrap();
    let mut restored = Session::import(&file).unwrap();
    for branch in [0, alt] {
        assert_eq!(restored.history.len_on(branch), s.history.len_on(branch));
        for id in 1..=s.history.len_on(branch) {
            let before = s.history.event_on(branch, id).unwrap();
            let after = restored.history.event_on(branch, id).unwrap();
            assert_eq!(before.uid, after.uid);
            assert_eq!(before.effect, after.effect);
        }
    }
    assert_eq!(restored.view().unwrap().data, s.view().unwrap().data);
}

#[test]
fn early_halt_does_not_fabricate_an_output_or_a_match() {
    let mut s = ticks();
    let first = s.history.cursor();
    s.advance_to_marker();
    s.advance_to_marker();
    let alt = s.fork(first, Edit::Reg(9, 2), None, true).unwrap();
    assert_eq!(s.history.cpu.status, Status::Halted);
    assert_eq!(s.marker_count(), 1);
    let cmp = &s.view().unwrap().data["compare"];
    assert_eq!(cmp["matched"], false);
    assert_eq!(cmp["divergence"]["unmatched_output_branch"], 0);
    assert_eq!(
        cmp["divergence"]["unmatched_output_event"],
        marker(&s, 0, 2) - 2
    );
    assert!(cmp["divergence"]["frame"].is_null());
    assert!(cmp["divergence"]["sample"].is_null());
    s.execute(Command::Switch { branch: 0 }).unwrap();
    s.execute(Command::Compare { branch: Some(alt) }).unwrap();
    s.run(None, false, vec![], None, true).unwrap();
    while !s.quantum(2).unwrap() {}
    assert_eq!(s.marker_count(), 4);
    assert_eq!(s.branches[alt].cursor, s.branches[alt].len);
    assert_eq!(s.view().unwrap().data["compare"]["matched"], false);
}

#[test]
fn inspect_mixed_live_bytes_and_unchanged_values() {
    let mut s = ticks();
    let painted = s.history.writer(FB).unwrap();
    let parent = s.history.cursor();
    s.fork(parent, Edit::Mem(FB + 1, 1, 0), None, false)
        .unwrap();
    let same = s.history.cursor();
    s.fork(same, Edit::Mem(FB + 2, 2, 0x127f), None, false)
        .unwrap();
    let colored = s.history.cursor();
    s.inspect(point(0), None).unwrap();
    assert_eq!(s.history.cursor(), colored - 1);
    let v = s.view().unwrap();
    assert_eq!(
        v.data["selection"]["writers"],
        json!([colored, same, painted])
    );
    assert_eq!(v.data["compare"]["writers"], json!([same, painted]));
    assert_eq!(&v.reference()[..4], &[1, 0, 0x7f, 0x12]);
    assert_eq!(&v.frame()[..4], &[1, 0, 0, 0]);
    assert_eq!(s.history.writer(FB + 2), Some(painted));
    s.execute(Command::Previous { addr: FB + 1 }).unwrap();
    assert_eq!(s.history.cursor(), same - 1);
    assert_eq!(s.history.writer(FB + 1), Some(painted));
    s.inspect(point(1), None).unwrap();
    let v = s.view().unwrap();
    assert_eq!(v.data["selection"]["writers"], json!([]));
    assert_eq!(v.data["trace"], json!([]));
}

#[test]
fn watch_and_break_in_both_directions_observe_atomic_events() {
    let mut s = ticks();
    let pc = assemble(TICKS).unwrap().symbols["pixel"];
    s.run(None, false, vec![pc], None, false).unwrap();
    while !s.quantum(1).unwrap() {}
    assert_eq!(s.history.cpu.pc, pc);
    let before = s.history.cursor();
    s.run(None, false, vec![], Some(FB + 3), false).unwrap();
    assert!(s.quantum(8).unwrap());
    assert_eq!(s.history.cursor(), before + 1);
    assert_eq!(s.history.writer(FB + 3), Some(before + 1));
    assert_eq!(s.frame()[0], 2);
    s.run(None, true, vec![], Some(FB + 2), false).unwrap();
    assert!(s.quantum(8).unwrap());
    assert_eq!(s.history.cursor(), before);
    assert_eq!(s.frame()[0], 1);
    s.advance_to_marker();
    s.run(None, true, vec![pc], None, false).unwrap();
    while !s.quantum(2).unwrap() {}
    assert_eq!(s.history.cpu.pc, pc);
    assert_eq!(s.history.cursor(), before);
}

#[test]
fn limits_reject_bad_commands_without_partially_applying_edits() {
    let mut s = ticks();
    let initial = s.history.hash();
    for bad in [
        Command::Inspect {
            live: false,
            x: 160,
            y: 0,
            branch: None,
        },
        Command::Inspect {
            live: false,
            x: 0,
            y: 100,
            branch: None,
        },
        Command::Sample {
            index: 1,
            branch: None,
        },
        Command::Trace { id: 0 },
        Command::Switch { branch: 9 },
        Command::Memory {
            addr: RAM_SIZE as u32,
        },
        Command::Seek {
            peer: None,
            cursor: usize::MAX,
            sync: false,
        },
        Command::Compare { branch: Some(0) },
        Command::Rename {
            branch: 0,
            name: "\n".into(),
        },
    ] {
        assert!(s.execute(bad).is_err());
    }
    assert!(
        s.run(Some(MAX_EVENTS + 1), false, vec![], None, false)
            .is_err()
    );
    assert!(s.run(None, false, vec![0; 4097], None, false).is_err());
    assert!(s.run(None, false, vec![], Some(u32::MAX), false).is_err());
    assert!(s.fork(0, Edit::Reg(0, 1), None, false).is_err());
    assert!(s.fork(0, Edit::Mem(3, 4, 1), None, false).is_err());
    assert_eq!(s.branches.len(), 1);
    assert_eq!(s.history.hash(), initial);
    for id in 1..MAX_BRANCHES {
        let pos = s.history.cursor();
        assert_eq!(
            s.fork(pos, Edit::Reg(9, id as u32), None, false).unwrap(),
            id
        );
    }
    let before = s.history.hash();
    assert!(s.fork(0, Edit::Input(4), None, false).is_err());
    assert_eq!(s.history.hash(), before);
    s.seek(0, false).unwrap();
    assert_eq!(s.history.reg_writer(9), None);
    s.seek(s.history.len(), false).unwrap();
    assert_eq!(s.history.hash(), before);
}

#[test]
fn bounded_loop_can_be_interrupted_and_rewound_at_capacity() {
    let mut s = Session::new(Program::assembly("_start: j _start".into())).unwrap();
    s.run(None, false, vec![], None, false).unwrap();
    assert!(!s.quantum(93).unwrap());
    s.pause();
    assert!(s.quantum(64).unwrap());
    assert_eq!(s.history.cursor(), 93);
    s.run(None, false, vec![], None, false).unwrap();
    while !s.quantum(8192).unwrap() {}
    assert_eq!(s.history.len(), MAX_EVENTS);
    assert!(!s.history.step());
    assert_eq!(s.view().unwrap().data["limit"], true);
    s.seek(0, false).unwrap();
    s.seek(MAX_EVENTS, false).unwrap();
    assert_eq!(s.history.retired(), MAX_EVENTS as u64);
}

#[test]
fn explicit_pair_exposes_the_different_pcs_after_a_control_split() {
    let mut s = ticks();
    let first = s.history.cursor();
    s.advance_to_marker();
    let alt = s.fork(first, Edit::Input(2), None, true).unwrap();
    let d = s.history.divergence(0, alt);
    let (a, b) = (
        d["control_a"].as_u64().unwrap() as usize,
        d["control"].as_u64().unwrap() as usize,
    );
    assert_ne!(a, b);
    let pos = s.history.cursor();
    assert!(
        s.execute(Command::Seek {
            cursor: 0,
            sync: true,
            peer: Some(usize::MAX)
        })
        .is_err()
    );
    assert_eq!(s.history.cursor(), pos);
    s.execute(Command::Seek {
        cursor: b,
        sync: true,
        peer: Some(a),
    })
    .unwrap();
    let v = s.view().unwrap();
    let cmp = &v.data["compare"];
    assert_eq!(s.history.branch(), alt);
    assert_eq!(v.data["cursor"], b);
    assert_eq!(cmp["cursor"], a);
    assert_eq!(cmp["matched"], false);
    assert_ne!(cmp["pc"], v.data["pc"]);
    assert_eq!(cmp["pc"], assemble(TICKS).unwrap().symbols["emit"]);
    assert_eq!(v.data["pc"], d["control_pc"].as_u64().unwrap() + 4);
    s.execute(Command::Seek {
        cursor: marker(&s, alt, 2),
        sync: false,
        peer: Some(marker(&s, 0, 2)),
    })
    .unwrap();
    assert_eq!(s.view().unwrap().data["compare"]["matched"], true);
}

#[test]
fn live_inspection_after_reference_click_follows_the_earlier_store() {
    let mut s = ticks();
    let first = s.history.writer(FB).unwrap();
    s.advance_to_marker();
    let second = s.history.writer(FB).unwrap();
    s.execute(Command::Inspect {
        x: 0,
        y: 0,
        branch: None,
        live: false,
    })
    .unwrap();
    assert_eq!(s.history.cursor(), second - 1);
    let v = s.view().unwrap();
    assert_eq!(v.frame()[0], 1);
    assert_eq!(v.reference()[0], 2);
    assert_eq!(v.data["selection"]["writers"], json!([second]));
    s.execute(Command::Inspect {
        x: 0,
        y: 0,
        branch: None,
        live: true,
    })
    .unwrap();
    assert_eq!(s.history.cursor(), first - 1);
    let v = s.view().unwrap();
    assert_eq!(v.data["selection"]["writers"], json!([first]));
    assert_eq!(v.reference()[0], 1);
    assert_eq!(v.frame()[0], 0);
}

#[test]
fn dense_output_indexes_match_the_raw_event_stream_at_arbitrary_cuts() {
    let mut s = Session::boot(Program::assembly(
        "_start: li t0,0xff008
         li t1,0
         li t2,6307
         li t3,0xff000
         again: sw t1,0(t0)
         addi t1,t1,1
         bltu t1,t2,again
         sw t1,0(t3)
         ebreak"
            .into(),
    ))
    .unwrap();
    assert_eq!(s.samples().len(), 6307);
    let reference = s.samples();
    let mut branches = vec![0];
    for cut in [1024, 4095, 4096, 5401] {
        s.execute(Command::Switch { branch: 0 }).unwrap();
        let id =
            (1..=s.history.len())
                .find(|&id| {
                    s.history.event(id).unwrap().effect.mem.is_some_and(|m| {
                        m.write && m.addr == engine::cpu::SAMPLE && m.after == cut - 1
                    })
                })
                .unwrap();
        let child = s
            .fork(id, Edit::Mem(engine::cpu::SAMPLE, 2, 29_000), None, false)
            .unwrap();
        branches.push(child);
        let samples = s.samples();
        assert_eq!(&samples[..cut as usize], &reference[..cut as usize]);
        assert_eq!(samples.last(), Some(&29_000));
        assert_eq!(samples.len(), cut as usize + 1);
    }
    for branch in branches {
        s.execute(Command::Switch { branch }).unwrap();
        let mut histogram = [0u32; 256];
        let mut samples = Vec::new();
        let mut markers = Vec::new();
        let len = s.history.len();
        for id in 1..=len {
            if let Some(m) = s.history.event(id).unwrap().effect.mem.filter(|m| m.write) {
                histogram[(id - 1) * 256 / len] += 1;
                if m.addr == engine::cpu::SAMPLE {
                    samples.push(m.after as i16);
                }
                if m.addr == FRAME {
                    markers.push(id);
                }
            }
        }
        let v = s.view().unwrap();
        assert_eq!(v.data["activity"], json!(histogram.as_slice()));
        assert_eq!(v.data["samples"], json!(samples));
        assert_eq!(v.data["markers"], json!(markers));
    }
}

// Both branches share presentation 1. The parent reaches 2 in five steps.
// The peer can take a long detour, loop forever (-1) or halt early (-2).
fn delayed_peer(delay: u32) -> Session {
    let src = "
    _start:
        li t0, 0xff000
        li t1, 0xff004
        li t2, 0x80000
        li s0, 1
        sw s0, 0(t0)
        lw t3, 0(t1)
        beqz t3, next
        li t4, -1
        beq t3, t4, stuck
        li t4, -2
        beq t3, t4, stopped
    wait:
        addi t3, t3, -1
        bnez t3, wait
    next:
        addi s0, s0, 1
        sw s0, 0(t2)
        sw s0, 0(t0)
        j next
    stopped:
        ebreak
    stuck:
        j stuck";
    let mut s = Session::boot(Program::assembly(src.into())).unwrap();
    let shared = s.history.cursor();
    let peer = s.fork(shared, Edit::Input(delay), None, false).unwrap();
    s.execute(Command::Switch { branch: 0 }).unwrap();
    s.execute(Command::Compare { branch: Some(peer) }).unwrap();
    s
}

fn bounded_quantum(s: &mut Session, budget: usize) -> bool {
    let total = s.history.total();
    let active = s.history.branch();
    let finished = s.quantum(budget).unwrap();
    assert!(
        s.history.total() - total <= budget,
        "peer exceeded shared quantum"
    );
    assert_eq!(s.history.branch(), active);
    assert_eq!(s.history.cursor(), s.branches[active].cursor);
    for b in &s.branches {
        assert_eq!(b.len, s.history.len_on(b.id));
        assert!(b.reference <= b.len && b.cursor <= b.len);
    }
    finished
}

#[test]
fn pause_mid_peer_extension_is_replayable_and_independent_of_quantum_size() {
    let mut s = delayed_peer(20_000);
    let shared = s.history.cursor();
    s.run(None, false, vec![], None, true).unwrap();
    assert!(!bounded_quantum(&mut s, 0));
    assert!(!bounded_quantum(&mut s, 7));
    assert_eq!(s.history.cursor(), shared + 5);
    assert_eq!(s.branches[1].cursor, shared + 3);
    assert_eq!(s.marker_count(), 2);
    for budget in [3, 19, 1003, 1024] {
        assert!(!bounded_quantum(&mut s, budget));
        assert_eq!(s.history.cursor(), shared + 5);
    }
    s.pause();
    let paused = s.history.total();
    assert!(bounded_quantum(&mut s, 8192));
    assert_eq!(s.history.total(), paused);
    let v = s.view().unwrap();
    assert_eq!(v.data["compare"]["matched"], false);
    assert_eq!(v.data["compare"]["markers"], json!([shared]));
    let replay = s.export().unwrap();
    let mut resumed = Session::import(&replay).unwrap();
    assert_eq!(resumed.view().unwrap().data, v.data);

    // A zero-count sync finishes pairing at the current active cursor.
    resumed.run(Some(0), false, vec![], None, true).unwrap();
    let mut iterations = 0;
    while !bounded_quantum(&mut resumed, 127) {
        iterations += 1;
        assert!(iterations < 400);
        assert_eq!(resumed.history.cursor(), shared + 5);
    }
    let mut uninterrupted = delayed_peer(20_000);
    uninterrupted.run(None, false, vec![], None, true).unwrap();
    while !bounded_quantum(&mut uninterrupted, 8192) {}
    assert_eq!(resumed.export().unwrap(), uninterrupted.export().unwrap());
    assert_eq!(resumed.view().unwrap().data["compare"]["matched"], true);
    assert_eq!(resumed.branches[1].cursor, marker(&resumed, 1, 2));
    assert_eq!(resumed.history.cursor(), marker(&resumed, 0, 2));
}

#[test]
fn a_peer_without_a_future_marker_reaches_its_own_limit_only() {
    let mut s = delayed_peer(u32::MAX);
    let shared = s.history.cursor();
    s.run(None, false, vec![], None, true).unwrap();
    let mut iterations = 0;
    while !bounded_quantum(&mut s, 4096) {
        iterations += 1;
        assert!(iterations < 130);
        assert_eq!(s.history.cursor(), shared + 5);
    }
    assert!(iterations > 100);
    assert_eq!(s.branches[1].len, MAX_EVENTS);
    assert_eq!(s.branches[1].cursor, MAX_EVENTS);
    assert_eq!(s.branches[0].len, shared + 5);
    assert_eq!(s.view().unwrap().data["compare"]["matched"], false);
    let total = s.history.total();
    s.seek(shared, true).unwrap();
    assert_eq!(s.branches[1].cursor, shared);
    assert_eq!(s.history.total(), total);
    assert_eq!(s.view().unwrap().data["compare"]["matched"], true);
}

#[test]
fn shared_prefix_and_unavailable_markers_never_force_a_seek_to_execute() {
    let mut s = delayed_peer(u32::MAX - 1);
    let shared = s.history.cursor();
    s.run(None, false, vec![], None, true).unwrap();
    while !bounded_quantum(&mut s, 1) {}
    let stopped = s.branches[1].cursor;
    assert_eq!(
        s.history.event_on(1, stopped).unwrap().effect.status,
        Status::Halted
    );
    assert_eq!(s.view().unwrap().data["compare"]["matched"], false);
    let total = s.history.total();
    for pos in [0, shared - 1, shared] {
        s.seek(pos, true).unwrap();
        assert_eq!(s.branches[1].cursor, pos);
        assert_eq!(s.view().unwrap().data["compare"]["matched"], true);
    }
    s.seek(shared + 5, true).unwrap();
    assert_eq!(s.branches[1].cursor, stopped);
    assert_eq!(s.history.total(), total);
    s.run(Some(0), false, vec![], None, true).unwrap();
    assert!(bounded_quantum(&mut s, 1));
    assert_eq!(s.history.total(), total);
}

#[test]
fn unfinished_partial_step_extends_only_the_needed_peer_offset() {
    let mut s = delayed_peer(2000);
    let shared = s.history.cursor();
    s.run(Some(3), false, vec![], None, true).unwrap();
    assert!(!bounded_quantum(&mut s, 3));
    assert_eq!(s.history.cursor(), shared + 3);
    assert!(!bounded_quantum(&mut s, 1));
    assert!(bounded_quantum(&mut s, 1));
    assert_eq!(s.history.cursor(), shared + 3);
    assert_eq!(s.branches[1].cursor, shared + 3);
    assert_eq!(s.branches[1].len, shared + 3);
    assert_eq!(s.view().unwrap().data["compare"]["matched"], false);
    s.run(None, false, vec![], None, true).unwrap();
    assert!(!bounded_quantum(&mut s, 9));
    let total = s.history.total();
    // A user seek supersedes the in-progress synchronization.
    s.execute(Command::Seek {
        cursor: shared,
        sync: true,
        peer: None,
    })
    .unwrap();
    assert!(bounded_quantum(&mut s, 100));
    assert_eq!(s.history.total(), total);
    assert_eq!(s.branches[1].cursor, shared);
}

#[test]
fn multi_marker_sync_and_reverse_produce_the_same_cursors_for_every_budget() {
    let mut replay = None;
    for budget in [1, 2, 7, 43, 8192] {
        let mut s = delayed_peer(31);
        s.run(Some(13), false, vec![], None, true).unwrap();
        while !bounded_quantum(&mut s, budget) {}
        assert_eq!(s.marker_count(), 4);
        assert_eq!(s.branches[1].cursor, marker(&s, 1, 4));
        let total = s.history.total();
        s.run(Some(3), true, vec![], None, true).unwrap();
        while !bounded_quantum(&mut s, budget) {}
        assert_eq!(s.marker_count(), 3);
        assert_eq!(s.branches[1].cursor, marker(&s, 1, 3) + 1);
        s.run(None, true, vec![], None, true).unwrap();
        while !bounded_quantum(&mut s, budget) {}
        assert_eq!(s.history.cursor(), marker(&s, 0, 3));
        assert_eq!(s.branches[1].cursor, marker(&s, 1, 3));
        assert_eq!(s.history.total(), total);
        let state = s.export().unwrap();
        if let Some(expected) = &replay {
            assert_eq!(&state, expected);
        }
        replay = Some(state);
    }
}

#[test]
fn original_can_be_the_sync_peer_after_switching_the_active_branch() {
    let mut s = delayed_peer(127);
    s.execute(Command::Switch { branch: 1 }).unwrap();
    s.execute(Command::Compare { branch: Some(0) }).unwrap();
    s.run(None, false, vec![], None, true).unwrap();
    while !bounded_quantum(&mut s, 3) {}
    assert_eq!(s.history.branch(), 1);
    assert_eq!(s.history.cursor(), marker(&s, 1, 2));
    assert_eq!(s.branches[0].cursor, marker(&s, 0, 2));
    assert_eq!(s.view().unwrap().data["compare"]["matched"], true);
}
