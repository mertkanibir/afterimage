//! Independent, scalar interpretations of the three investigations. Only the
//! production side executes RV32. The reference side uses no Session, trace,
//! fork or pixel-query logic. Inputs and palette words come from guest assets.
use engine::{
    asm,
    cpu::{Cpu, FB, FRAME, SAMPLE, Status},
};
use std::collections::BTreeMap;
const ECLIPSE: &str = include_str!("../../../guests/eclipse.s");
const ORBIT: &str = include_str!("../../../guests/orbit.s");
const SIGNAL: &str = include_str!("../../../guests/signal.s");
const LIGHT: &[u8] = include_bytes!("../../../guests/eclipse.rle");
const STARS: &[u8] = include_bytes!("../../../guests/orbit.rle");

fn start(src: &str) -> (Cpu, BTreeMap<String, u32>) {
    let program = asm::assemble(src).unwrap();
    (
        Cpu {
            pc: program.entry,
            ram: program.ram,
            ..Cpu::new()
        },
        program.symbols,
    )
}
fn palette(src: &str) -> Vec<[u8; 4]> {
    src.lines()
        .filter_map(|s| s.trim().strip_prefix(".word "))
        .flat_map(|s| s.split(','))
        .map(|s| {
            u32::from_str_radix(s.trim().strip_prefix("0x").unwrap(), 16)
                .unwrap()
                .to_le_bytes()
        })
        .collect()
}
fn expand(bytes: &[u8]) -> Vec<usize> {
    assert_eq!(bytes.len() % 2, 0);
    assert!(bytes.ends_with(&[0, 0]));
    let indices = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .take_while(|p| p[0] != 0)
        .flat_map(|&[n, i]| std::iter::repeat_n(i as usize, n as usize))
        .collect::<Vec<_>>();
    assert_eq!(indices.len(), 16000);
    indices
}
fn frame(cpu: &Cpu) -> &[[u8; 4]] {
    cpu.ram[FB as usize..FB as usize + 64_000]
        .as_chunks::<4>()
        .0
}
fn compare_pixels(cpu: &Cpu, expected: &[[u8; 4]]) {
    for (i, p) in frame(cpu).iter().enumerate() {
        assert_eq!(*p, expected[i], "pixel ({}, {})", i % 160, i / 160);
    }
}
fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |s, &b| {
        (s ^ u64::from(b)).wrapping_mul(0x100000001b3)
    })
}

#[test]
fn eclipse_all_pixels_and_subsequent_ripple_markers() {
    let colors = palette(ECLIPSE);
    let sky = expand(LIGHT);
    let mut first = vec![];
    for offset in [4, 0] {
        let source = ECLIPSE.replace("li s1, 4", &format!("li s1, {offset}"));
        let (mut c, _) = start(&source);
        let mut pixels = sky
            .iter()
            .map(|&i| colors[if i >= 48 { i + offset } else { i }])
            .collect::<Vec<_>>();
        let mut writes = 0;
        let mut markers = 0;
        let mut offset_writes = 0;
        for _ in 0..200_000 {
            let e = c.step();
            assert_eq!(e.status, Status::Running);
            if e.rd == Some(9) {
                offset_writes += 1;
            }
            let Some(m) = e.mem.filter(|m| m.write) else {
                continue;
            };
            if (FB..FB + 64_000).contains(&m.addr) {
                assert_eq!(m.size, 4);
                if markers == 0 {
                    assert_eq!(m.addr, FB + 4 * writes)
                }
                writes += 1;
            }
            if m.addr == FRAME {
                markers += 1;
                assert_eq!(m.after, markers);
                assert_eq!(writes, 16000 + 14 * (markers - 1));
                assert_eq!(offset_writes, 1);
                if markers == 1 {
                    first.push(frame(&c).to_vec());
                    let golden = if offset == 4 {
                        0xe220697446a937fe
                    } else {
                        0xcc5e1cec750b79b1
                    };
                    assert_eq!(checksum(frame(&c).as_flattened()), golden);
                    println!(
                        "eclipse offset={offset}, FNV-1a {:016x}",
                        checksum(frame(&c).as_flattened())
                    );
                } else {
                    for i in 0..14 {
                        let phase = (markers as usize - 1 + 14 - i) % 4;
                        pixels[78 * 160 + 102 + i] = colors[48 + phase + offset];
                    }
                }
                compare_pixels(&c, &pixels);
                if markers == 5 {
                    break;
                }
            }
        }
        assert_eq!(markers, 5);
    }
    for (i, &index) in sky.iter().enumerate() {
        assert_eq!(first[0][i] != first[1][i], index >= 48, "at {i}");
    }
    assert_eq!(sky.iter().filter(|&&v| v >= 48).count(), 247);
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Orbit {
    x: i32,
    y: i32,
    vx: i32,
    vy: i32,
}
impl Orbit {
    fn tick(&mut self, burn: bool) {
        self.vx -= self.x.div_euclid(256) + if burn { 430 } else { 0 };
        self.vy -= self.y.div_euclid(256);
        self.x += self.vx;
        self.y += self.vy;
    }
    fn screen(&self) -> (i32, i32) {
        (80 + self.x.div_euclid(256), 50 + self.y.div_euclid(256))
    }
}

#[test]
fn orbit_every_tick_and_first_control_split() {
    let colors = palette(ORBIT);
    let chart = expand(STARS);
    let mut previous = vec![];
    for threshold in [17, 0] {
        let src = ORBIT.replace("li s1, 17", &format!("li s1, {threshold}"));
        let (mut cpu, symbols) = start(&src);
        let mut pixels = chart.iter().map(|&i| colors[i]).collect::<Vec<_>>();
        let mut expected = Orbit {
            x: 13312,
            y: 0,
            vx: 0,
            vy: -550,
        };
        let mut trajectory = vec![];
        let mut split = vec![];
        let mut markers = 0;
        for _ in 0..200_000 {
            let e = cpu.step();
            assert_eq!(e.status, Status::Running);
            if e.pc == symbols["integrate"] + 4 {
                let tick = cpu.regs[19];
                assert_eq!(e.rs1, Some(19));
                assert_eq!(e.rs2, Some(9));
                assert_eq!(tick, trajectory.len() as u32 + 1);
                assert_eq!(cpu.regs[9], threshold);
                assert_eq!(e.next_pc == symbols["coast"], tick != threshold);
                if e.next_pc != symbols["coast"] {
                    split.push(tick);
                }
                expected.tick(tick == threshold);
            }
            if e.pc == symbols["next"] {
                let r = cpu.regs;
                let actual = Orbit {
                    x: r[20] as i32,
                    y: r[21] as i32,
                    vx: r[22] as i32,
                    vy: r[23] as i32,
                };
                assert_eq!(actual, expected, "tick {}", trajectory.len() + 1);
                trajectory.push(actual);
                let (x, y) = expected.screen();
                if (0..160).contains(&x) && (0..100).contains(&y) {
                    pixels[(160 * y + x) as usize] = 0xffdbeb66u32.to_le_bytes();
                }
            }
            if let Some(m) = e.mem.filter(|m| m.write && m.addr == FRAME) {
                markers += 1;
                assert_eq!(m.after, 128 * markers);
                compare_pixels(&cpu, &pixels);
                if markers == 1 {
                    let golden = if threshold == 17 {
                        0xa5bf719312fc3ff8
                    } else {
                        0xf87c4b2460e99d93
                    };
                    assert_eq!(checksum(frame(&cpu).as_flattened()), golden);
                    println!(
                        "orbit threshold={threshold}, FNV-1a {:016x}",
                        checksum(frame(&cpu).as_flattened())
                    );
                }
                if markers == 2 {
                    break;
                }
            }
        }
        assert_eq!(trajectory.len(), 256);
        assert_eq!(markers, 2);
        if threshold == 17 {
            assert_eq!(split, vec![17]);
            previous = trajectory;
        } else {
            assert!(split.is_empty());
            let first = trajectory
                .iter()
                .zip(&previous)
                .position(|(a, b)| a != b)
                .unwrap();
            assert_eq!(first, 16); // tick numbering starts at 1
            let before = previous[first].screen();
            let after = trajectory[first].screen();
            assert_eq!((before, after), ((102, 20), (104, 20)));
            println!("tick 17 pixels {before:?} -> {after:?}");
        }
    }
}

#[test]
fn signal_every_sample_four_markers_and_final_halt() {
    const PHASE_STEPS: [i32; 8] = [1802, 2703, 3604, 4286, 5406, 4286, 3604, 7209];
    let mut previous = vec![];
    for period in [7, 8] {
        let src = SIGNAL.replace("li s1, 7", &format!("li s1, {period}"));
        let (mut c, _) = start(&src);
        let mut phase = 0i32;
        let mut samples = Vec::<i16>::new();
        let mut markers = 0;
        for _ in 0..300_000 {
            let e = c.step();
            if c.status != Status::Running {
                break;
            }
            let Some(m) = e.mem.filter(|m| m.write) else {
                continue;
            };
            match m.addr {
                SAMPLE => {
                    let i = samples.len();
                    let step = PHASE_STEPS[(i / 256) % period];
                    phase = (phase + step) % 65536;
                    let folded = phase.min(65535 - phase) - 16384;
                    let gain = 256 - (i % 256) as i32;
                    let sample = (folded * gain).div_euclid(256) as i16;
                    assert_eq!(m.after as i16, sample, "sample {i}");
                    samples.push(m.after as i16);
                }
                FRAME => {
                    markers += 1;
                    assert_eq!(m.after, markers * 16);
                    assert_eq!(samples.len(), 4096 * markers as usize);
                }
                _ => panic!("unexpected output at {:#x}", m.addr),
            }
        }
        assert_eq!(c.status, Status::Halted);
        assert_eq!(markers, 4);
        assert_eq!(samples.len(), 16_384);
        let bytes = samples
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect::<Vec<_>>();
        let golden = if period == 7 {
            0x79bd685cf37bf41a
        } else {
            0xd6d4a458cc79b144
        };
        assert_eq!(checksum(&bytes), golden);
        println!("signal period={period}, FNV-1a {:016x}", checksum(&bytes));
        if period == 7 {
            previous = samples;
        } else {
            let first = previous
                .iter()
                .zip(&samples)
                .position(|(a, b)| a != b)
                .unwrap();
            assert_eq!(first, 1792);
            assert_eq!((previous[first], samples[first]), (8714, 14121));
            println!("sample {first}: {} -> {}", previous[first], samples[first]);
        }
    }
}
