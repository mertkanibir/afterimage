//! cargo run --locked --release -p engine --example perf > docs/benchmarks/native.json
//! The JSON includes timing vectors, not just summary numbers.
use engine::{
    asm::assemble,
    cpu::{Cpu, FB, FRAME, Status},
    history::{DEFAULT_INTERVAL, Edit, History, MAX_EVENTS},
};
use serde_json::{Value, json};
use std::{hint::black_box, process::Command, time::Instant};

const SOURCE: &str = include_str!("../../../guests/eclipse.s");
const SEED: u32 = 0x98f5_470d;
const WARMUP: usize = 4;
const RUNS: usize = 25;
const SEEKS: usize = 512;
const PROBES: usize = 2048;
const BATCH: usize = 128;
const FORK_RUNS: usize = 8;

fn random(seed: &mut u32) -> u32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed
}

fn stats(raw: &[u64]) -> Value {
    let mut v = raw.to_owned();
    v.sort_unstable();
    let quantile = |percent: usize| v[(v.len() * percent).div_ceil(100) - 1];
    json!({
        "n": v.len(), "p50_ns": quantile(50), "p95_ns": quantile(95),
        "min_ns": v[0], "max_ns": v.last().unwrap(), "raw_ns": raw,
    })
}
fn ns(start: Instant) -> u64 {
    start.elapsed().as_nanos() as u64
}

fn record(c: &Cpu, count: usize, spacing: usize) -> (History, u64) {
    let mut h = History::with_interval(c.clone(), spacing);
    let start = Instant::now();
    for _ in 0..count {
        black_box(h.step());
    }
    let elapsed = ns(start);
    assert_eq!(h.cursor(), count);
    (h, elapsed)
}
fn plain(c: &Cpu, count: usize) -> (Cpu, u64) {
    let mut cpu = c.clone();
    let start = Instant::now();
    for _ in 0..count {
        black_box(cpu.step());
    }
    let elapsed = ns(start);
    (cpu, elapsed)
}
fn seek_bench(c: &Cpu, count: usize, spacing: usize) -> Value {
    let (mut h, _) = record(c, count, spacing);
    let mut seed = SEED;
    let mut times = Vec::new();
    let mut positions = Vec::new();
    for i in 0..SEEKS + 64 {
        let pos = random(&mut seed) as usize % (count + 1);
        let start = Instant::now();
        h.seek(pos).unwrap();
        let elapsed = ns(start);
        assert_eq!(h.cursor(), pos);
        black_box(h.cpu.regs);
        if i >= 64 {
            times.push(elapsed);
            positions.push(pos);
        }
    }
    let mem = h.memory_stats();
    json!({"spacing":spacing,"seek":stats(&times),"targets":positions,"memory":mem,
        "recorded_bytes_per_instruction": (mem.total_bytes - mem.live_bytes) as f64 / count as f64})
}
fn cpu_model() -> String {
    if let Ok(output) = Command::new("sysctl")
        .args(["-n", "machdep.cpu.brand_string"])
        .output()
        && output.status.success()
    {
        return String::from_utf8_lossy(&output.stdout).trim().to_string();
    }
    std::fs::read_to_string("/proc/cpuinfo")
        .unwrap_or_default()
        .lines()
        .find(|line| line.starts_with("model name"))
        .and_then(|line| line.split_once(':'))
        .map(|(_, m)| m.trim().to_string())
        .unwrap_or_default()
}
fn main() {
    let image = assemble(SOURCE).unwrap();
    let mut c = Cpu {
        ram: image.ram,
        pc: image.entry,
        ..Cpu::new()
    };
    c.regs[2] = 0x7fff0;
    let mut pristine = c.clone();
    let count = (1..=MAX_EVENTS)
        .find(|_| {
            let e = pristine.step();
            assert_eq!(pristine.status, Status::Running);
            e.mem.is_some_and(|m| m.write && m.addr == FRAME)
        })
        .expect("Eclipse must present a frame");
    let mut native = vec![];
    let mut traced = vec![];
    for i in 0..RUNS + WARMUP {
        // Alternate order to limit systematic clock and temperature bias.
        let (untimed, t1, history, t2) = if i.is_multiple_of(2) {
            let (cpu, t1) = plain(&c, count);
            let (h, t2) = record(&c, count, DEFAULT_INTERVAL);
            (cpu, t1, h, t2)
        } else {
            let (h, t2) = record(&c, count, DEFAULT_INTERVAL);
            let (cpu, t1) = plain(&c, count);
            (cpu, t1, h, t2)
        };
        assert!(untimed == pristine && history.cpu == pristine);
        if i >= WARMUP {
            native.push(t1);
            traced.push(t2);
        }
    }
    let native = stats(&native);
    let traced = stats(&traced);
    let base_ns = native["p50_ns"].as_f64().unwrap();
    let traced_ns = traced["p50_ns"].as_f64().unwrap();
    let (h, _) = record(&c, count, DEFAULT_INTERVAL);
    let state_hash = h.hash();
    let mut seed = SEED;
    let mut probes = Vec::new();
    let mut slices = Vec::new();
    let mut overhead = Vec::new();
    let mut edges = Vec::new();
    for i in 0..PROBES + 256 {
        let addresses: [u32; BATCH] =
            std::array::from_fn(|_| FB + (random(&mut seed) % 16_000) * 4);
        // Individually time one four-byte query + a short dynamic slice.
        // Time bare index reads separately in batches to exceed the timer tick.
        let start = Instant::now();
        let mut next = (0..4).filter_map(|b| h.writer(addresses[0] + b)).max();
        for _ in 0..6 {
            let Some(id) = next else {
                break;
            };
            let links = h.deps(id);
            next = links
                .iter()
                .find(|(role, _)| role != "control")
                .map(|(_, to)| *to);
            black_box(links);
        }
        let slice_ns = ns(start);
        let start = Instant::now();
        black_box(&addresses);
        let empty = ns(start);
        let start = Instant::now();
        let ids =
            addresses.map(|address| (0..4).filter_map(|b| h.writer(address + b)).max().unwrap());
        black_box(&ids);
        let elapsed = ns(start);
        let start = Instant::now();
        for &id in &ids {
            black_box(h.deps(id));
        }
        let edge_ns = ns(start);
        assert!(ids.iter().all(|&id| id > 0));
        if i >= 256 {
            probes.push(elapsed);
            slices.push(slice_ns);
            overhead.push(empty);
            edges.push(edge_ns);
        }
    }
    let mem = h.memory_stats();
    drop(h);
    let mut forks = Vec::new();
    let mut targets = Vec::new();
    let mut memory_growth = Vec::new();
    let mut retained_after_forks = None;
    let mut seed = SEED;
    for run in 0..FORK_RUNS {
        let (mut h, _) = record(&c, count, DEFAULT_INTERVAL);
        for i in 0..52 {
            let pos = random(&mut seed) as usize % count;
            h.seek(pos).unwrap();
            let start = Instant::now();
            let id = h.fork(Edit::Reg(9, 0)).unwrap();
            let elapsed = ns(start);
            black_box(id);
            targets.push(pos);
            if i >= 4 {
                forks.push(elapsed);
            }
            h.switch(0).unwrap();
        }
        let after = h.memory_stats();
        memory_growth.push(after.total_bytes - mem.total_bytes);
        if run == 0 {
            retained_after_forks = Some(after);
        }
    }
    let spacings = [512, 1024, 2048, 4096, 8192, 16384, MAX_EVENTS];
    let tradeoff = spacings.map(|s| seek_bench(&c, count, s));
    let rustc = Command::new("rustc").arg("--version").output().unwrap();
    let result = json!({
        "workload":"Eclipse through first FRAME store inclusive", "instructions": count,
        "guest_hash":state_hash, "host":cpu_model(),
        "architecture":std::env::consts::ARCH, "os":std::env::consts::OS,
        "compiler":String::from_utf8_lossy(&rustc.stdout).trim(),
        "profile":if cfg!(debug_assertions){"debug"}else{"release"},
        "clock":"std::time::Instant, integer nanoseconds",
        "seed":SEED,"default_spacing": DEFAULT_INTERVAL,
        "warmup":{"run":WARMUP,"seek":64,"pixel":256,"fork":4},
        "memory":mem,"memory_after_52_forks":retained_after_forks,
        "plain":native,"traced":traced,"time_ratio": traced_ns / base_ns,
        "plain_mips": count as f64 * 1000.0 / base_ns,
        "traced_mips": count as f64 * 1000.0 / traced_ns,
        "fork":stats(&forks),"fork_runs":FORK_RUNS,"fork_targets":targets,
        "growth_bytes_per_52_forks":memory_growth,
        "pixel_slice":stats(&slices),"timer_floor":stats(&overhead),
        "batch":BATCH, "last_pixel_writer_batch":stats(&probes),"immediate_edges_batch":stats(&edges),
        "seek_by_spacing":tradeoff,
    });
    println!("{}", serde_json::to_string(&result).unwrap());
}
