//! Compare the persistent recorder with a deliberately simple model. Each
//! model branch copies a flat recipe and reconstructs state from reset using
//! plain CPU execution. Run the full matrix with `cargo test --release --locked
//! -p engine --test branch_model -- --nocapture`. The debug matrix is smaller.
use engine::{
    asm::assemble,
    cpu::{Cpu, FB, FRAME, INPUT, SAMPLE, Status},
    history::{Edit, History, MAX_EVENTS},
};
use serde_json::json;
use std::collections::HashMap;

fn next(seed: &mut u32) -> u32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed
}

// The guest uses an LCG to select aligned destinations inside the first 64
// pixels. Overlapping byte and halfword writes exercise lane provenance.
// Changes to INPUT perturb both texture and presentation frequency.
const SOURCE: &str = "
_start:
 li x5,0x80000
 li x6,0xff000
 li x7,0xff008
 li x8,0xff004
 li x9,123
 li x10,1664525
 li x11,1013904223
spin:
 lw x12,0(x8)
 add x9,x9,x12
 mul x9,x9,x10
 add x9,x9,x11
 andi x13,x9,252
 add x13,x5,x13
 sw x9,0(x13)
 sb x9,0(x13)
 sh x12,2(x13)
 lw x14,0(x13)
 sw x14,0(x7)
 andi x15,x9,3
 bnez x15,spin
 sw x14,0(x6)
 j spin";

// Every row records its origin and an optional external action.
type Recipe = Vec<(u32, Option<Edit>)>;

#[derive(Default)]
struct Observations {
    frames: Vec<(usize, u32, Vec<u8>)>,
    samples: Vec<(usize, i16)>,
    flow: Vec<(usize, u32)>,
}

fn fresh(start: &Cpu, path: &[(u32, Option<Edit>)], h: &History) -> Observations {
    let mut obs = Observations::default();
    let mut c = start.clone();
    let mut regs = [None; 32];
    let mut mem = HashMap::new();
    let mut retired = 0u64;
    for (i, &(uid, edit)) in path.iter().enumerate() {
        let id = i + 1;
        let e = h.event(id).unwrap();
        assert_eq!(e.uid, uid);
        assert_eq!(e.edit, edit);
        let mut wrote = None;
        match edit {
            Some(Edit::Reg(r, v)) => {
                regs[r as usize] = Some(id);
                c.regs[r as usize] = v;
            }
            Some(Edit::Input(v)) => wrote = Some((INPUT, 4, v)),
            Some(Edit::Mem(a, n, v)) => wrote = Some((a, n, v)),
            None => {
                let fx = c.step();
                retired += 1;
                assert_eq!(fx, e.effect);
                if let Some(r) = fx.rd {
                    regs[r as usize] = Some(id);
                }
                if let Some(m) = fx.mem.filter(|m| m.write) {
                    wrote = Some((m.addr, m.size, m.after));
                }
                obs.flow.push((id, fx.next_pc));
            }
        }
        if let Some((a, n, v)) = wrote {
            let p = a as usize;
            if edit.is_some() {
                c.ram[p..p + n as usize].copy_from_slice(&v.to_le_bytes()[..n as usize]);
            }
            for d in a..a + n as u32 {
                mem.insert(d, id);
            }
            if a == SAMPLE {
                obs.samples.push((id, v as i16));
            }
            if a == FRAME {
                obs.frames
                    .push((id, v, c.ram[FB as usize..FB as usize + 256].to_vec()));
            }
        }
    }
    assert!(c == h.cpu);
    assert_eq!(retired, h.retired());
    for r in 0..32 {
        assert_eq!(h.reg_writer(r), regs[r as usize]);
    }
    for a in (FB..FB + 256).chain(FRAME..FRAME + 12) {
        assert_eq!(h.writer(a), mem.get(&a).copied());
    }
    obs
}

#[test]
fn random_fork_graph() {
    let (branches, restores) = if cfg!(debug_assertions) {
        (8, 32)
    } else {
        (64, 512)
    };
    for (seed, spacing) in [
        (0x35a617f9u32, 256),
        (0x5f12842b, 4096),
        (0xdd330a22, 16384),
    ] {
        let mut r = seed;
        let image = assemble(SOURCE).unwrap();
        let start = Cpu {
            pc: image.entry,
            ram: image.ram,
            ..Cpu::new()
        };
        let mut h = History::with_interval(start.clone(), spacing);
        let mut paths: Vec<Recipe> = vec![];
        let mut checks = vec![];
        for b in 0..branches {
            // The cut may predate the edit that created this branch's parent.
            let mut path = vec![];
            if b > 0 {
                let parent = next(&mut r) as usize % b;
                let cut = next(&mut r) as usize % (paths[parent].len() + 1);
                h.switch(parent).unwrap();
                h.seek(cut).unwrap();
                path.extend_from_slice(&paths[parent][..cut]);
                let x = next(&mut r);
                let y = next(&mut r);
                let edit = match next(&mut r) % 6 {
                    0 => Edit::Input(x),
                    1 => Edit::Reg(9, x),
                    2 => Edit::Reg(10, x | 1),
                    3 => Edit::Mem(FB + y % 256, 1, x % 256),
                    4 => Edit::Mem(FB + (y % 128) * 2, 2, x % 65536),
                    _ => Edit::Mem(FB + (y % 64) * 4, 4, x),
                };
                assert_eq!(h.fork(edit).unwrap(), b);
                path.push(((b * MAX_EVENTS + cut + 1) as u32, Some(edit)));
            }
            for _ in 0..(1024 + next(&mut r) % 3072) {
                assert!(h.step());
                assert_eq!(h.cpu.status, Status::Running);
                path.push(((b * MAX_EVENTS + path.len() + 1) as u32, None));
            }
            checks.push(fresh(&start, &path, &h));
            paths.push(path);
        }
        for _ in 0..restores {
            let b = next(&mut r) as usize % paths.len();
            let cut = next(&mut r) as usize % (paths[b].len() + 1);
            h.switch(b).unwrap();
            h.seek(cut).unwrap();
            fresh(&start, &paths[b][..cut], &h);
        }
        // Compare every ordered pair, including both directions and itself.
        for a in 0..branches {
            for b in 0..branches {
                let expected = paths[a]
                    .iter()
                    .zip(&paths[b])
                    .take_while(|(x, y)| x == y)
                    .count();
                let d = h.divergence(a, b);
                assert_eq!(d["shared"], expected);
                let (x, y) = (&checks[a], &checks[b]);
                let frame = x.frames.iter().zip(&y.frames).position(|(x, y)| x.2 != y.2);
                assert_eq!(d["frame"], json!(frame.map(|i| i + 1)));
                if let Some(i) = frame {
                    let f = &x.frames[i];
                    let g = &y.frames[i];
                    assert_eq!(d["frame_event_a"], f.0);
                    assert_eq!(d["frame_event_b"], g.0);
                    assert_eq!(d["marker_a"], f.1);
                    assert_eq!(d["marker_b"], g.1);
                    assert_eq!(
                        d["different_bytes"],
                        f.2.iter().zip(&g.2).filter(|(a, b)| a != b).count()
                    );
                }
                let sample = x
                    .samples
                    .iter()
                    .zip(&y.samples)
                    .position(|(x, y)| x.1 != y.1);
                assert_eq!(d["sample"], json!(sample.map(|i| i + 1)));
                if let Some(i) = sample {
                    assert_eq!(d["sample_event_a"], x.samples[i].0);
                    assert_eq!(d["sample_event_b"], y.samples[i].0);
                }
                let flow = x.flow.iter().zip(&y.flow).position(|(x, y)| x.1 != y.1);
                assert_eq!(d["control_a"], json!(flow.map(|i| x.flow[i].0)));
                assert_eq!(d["control"], json!(flow.map(|i| y.flow[i].0)));
            }
        }
        println!(
            "seed={seed:#x} spacing={spacing} {} unique events, {restores} random restores, {} ordered comparisons",
            h.total(),
            branches * branches
        );
    }
}
