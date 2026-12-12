//! Headless access to the same Session API used by the WebAssembly worker.
mod args;
mod files;

use args::{Args, number};
use engine::{
    asm,
    cpu::RAM_SIZE,
    history::{Edit, MAX_EVENTS},
    session::{Command, Guest, Point, Program, Session, WIDTH},
};
use serde_json::{Value, json};
use std::{
    env,
    io::{self, Write},
    process::ExitCode,
    time::Instant,
};

type Result<T> = std::result::Result<T, String>;
const USAGE: &str = r#"Afterimage · reversible RV32IM

  afterimage assemble GUEST --out memory.bin
  afterimage run GUEST [--frames N | --steps N] [--at CURSOR]
  afterimage pixel GUEST X Y [--at CURSOR]
  afterimage sample GUEST INDEX [--at CURSOR]
  afterimage trace GUEST EVENT
  afterimage previous GUEST ADDRESS [--at CURSOR]
  afterimage compare GUEST [--at CURSOR] [EDIT] [--name NAME] [--no-run]
  afterimage replay FILE [--branch ID] [--against ID] [--at CURSOR] [EDIT]
  afterimage bench GUEST [--iterations N]

GUEST is eclipse, orbit, signal, a local assembly file or a static ELF32.
EDIT is --reg xN --value N, --mem ADDR --size 1|2|4 --value N, or --input N.
With no explicit edit, compare applies the bundled investigation's suggestion.
The default horizon is one marker. --steps and --frames count from reset.
Use --break PC or --watch ADDRESS on run or replay. Replay also accepts
--reverse, --steps N and one of --pixel X,Y, --sample INDEX, --event ID or --previous ADDR.

--json emits a compact machine-readable result. --full includes raw windows.
--rgba FILE exports live pixels. --reference FILE exports pinned pixels.
--mask FILE and --peer-rgba FILE export the comparison. --ram FILE exports RAM.
--pcm FILE exports live signed 16-bit little-endian samples. --save FILE exports a replay.
Integers may be decimal or 0x-prefixed. Pixels and samples are zero-based.
See docs/cli.md for reproducible examples and cursor semantics."#;

fn assemble(guest: &str, mut args: Args) -> Result<Value> {
    let out = args
        .take("--out")
        .ok_or("Specify a destination with --out")?;
    args.done()?;
    let p = files::program(guest)?;
    if p.guest == Guest::ELF {
        return Err("Expected assembly source".into());
    }
    let image = asm::assemble(p.text())?;
    let result = json!({"operation":"assemble","bytes":image.ram.len(),"entry":image.entry,
        "symbols":image.symbols,"lines":image.lines,"out":out});
    files::write_all(guest, vec![(out, image.ram)])?;
    Ok(result)
}

fn benchmark(guest: &str, mut args: Args) -> Result<Value> {
    let iterations = args.num("--iterations")?.unwrap_or(12);
    args.done()?;
    if !(1..=1000).contains(&iterations) {
        return Err("Choose 1–1000 iterations".into());
    }
    let p = files::program(guest)?;
    let mut warmup = Session::new(p.clone())?;
    warmup.advance_to_marker();
    let hash = warmup.history.hash();
    let retired = warmup.history.retired();
    let mut result = json!({"operation":"bench","guest":guest,"iterations":iterations,"warmup":1,
        "image":warmup.image_id(),"hash":hash,"retiredPerIteration":retired,
        "eventsPerIteration":warmup.history.cursor(),"markersPerIteration":warmup.marker_count(),
        "status":format!("{:?}",warmup.history.cpu.status),"memory":warmup.history.memory_stats()});
    drop(warmup);
    let mut samples = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        let mut s = Session::new(p.clone())?;
        let start = Instant::now();
        s.advance_to_marker();
        samples.push(start.elapsed().as_nanos() as u64);
        if s.history.hash() != hash {
            return Err("Guest diverged from the benchmark warmup".into());
        }
    }
    let ns = samples.iter().sum::<u64>();
    let total = retired * iterations as u64;
    result["retired"] = json!(total);
    result["nanoseconds"] = json!(ns);
    result["million_instructions_per_second"] = json!(total as f64 * 1e3 / ns.max(1) as f64);
    result["samplesNs"] = json!(samples);
    samples.sort_unstable();
    result["medianNs"] = json!(samples[(iterations - 1) / 2]);
    result["p95Ns"] = json!(samples[(iterations * 95).div_ceil(100) - 1]);
    Ok(result)
}

#[derive(Default)]
struct Transport {
    steps: Option<usize>,
    frames: Option<usize>,
    reverse: bool,
    breakpoint: Option<u32>,
    watch: Option<u32>,
}
impl Transport {
    fn parse(args: &mut Args, replay: bool) -> Result<Self> {
        let t = Self {
            steps: args.num("--steps")?,
            frames: args.num("--frames")?,
            reverse: args.take("--reverse").is_some(),
            breakpoint: args.word("--break")?,
            watch: args.word("--watch")?,
        };
        if t.steps.is_some_and(|n| n > MAX_EVENTS) || t.frames.is_some_and(|n| n > MAX_EVENTS) {
            return Err(format!(
                "Step or frame count exceeds the {MAX_EVENTS} event limit"
            ));
        }
        if t.frames.is_some() && (replay || t.controlled()) {
            return Err(
                "Use --frames only on a fresh guest and without other transport options".into(),
            );
        }
        if t.reverse && !replay {
            return Err("--reverse requires a replay".into());
        }
        if t.breakpoint
            .is_some_and(|pc| pc as usize >= RAM_SIZE || pc & 3 != 0)
        {
            return Err("Breakpoint must be word-aligned in guest RAM".into());
        }
        if t.watch.is_some_and(|a| a as usize >= RAM_SIZE) {
            return Err("Watch address outside RAM".into());
        }
        Ok(t)
    }
    fn controlled(&self) -> bool {
        self.steps.is_some() || self.watch.is_some() || self.breakpoint.is_some() || self.reverse
    }
    fn load(&self, program: Program) -> Result<Session> {
        let n = self.frames.unwrap_or(1);
        if self.controlled() || n == 0 {
            return Session::new(program);
        }
        let mut s = Session::boot(program)?;
        for _ in 1..n {
            let prev = s.history.cursor();
            s.advance_to_marker();
            if prev == s.history.cursor() {
                break;
            }
        }
        Ok(s)
    }
    fn apply(self, s: &mut Session) -> Result<()> {
        if self.controlled() {
            let count = self.steps.or_else(|| {
                (self.breakpoint.is_some() || self.watch.is_some()).then_some(MAX_EVENTS)
            });
            s.execute(Command::Run {
                count,
                reverse: self.reverse,
                breakpoints: self.breakpoint.into_iter().collect(),
                watch: self.watch,
                sync: false,
            })?;
        }
        Ok(())
    }
}

fn edit(
    args: &mut Args,
    s: &Session,
    required: bool,
    at: Option<usize>,
) -> Result<Option<(usize, Edit)>> {
    let register = args.take("--reg");
    let memory = args.word("--mem")?;
    let size = args.num("--size")?;
    let value = args.word("--value")?;
    let input = args.word("--input")?;
    if size.is_some() && memory.is_none() {
        return Err("--size requires --mem".into());
    }
    let count = [register.is_some(), memory.is_some(), input.is_some()]
        .into_iter()
        .filter(|b| *b)
        .count();
    if count > 1 || (input.is_some() && value.is_some()) {
        return Err("Choose exactly one of --reg, --mem or --input with its own value".into());
    }
    if !required && count == 0 && value.is_none() {
        return Ok(None);
    }
    if let Some(n) = input {
        return Ok(Some((at.unwrap_or(0), Edit::Input(n))));
    }
    if let Some(addr) = memory {
        let width = size.unwrap_or(4);
        if !matches!(width, 1 | 2 | 4) {
            return Err("Memory width must be 1, 2 or 4 bytes".into());
        }
        return Ok(Some((
            at.unwrap_or(0),
            Edit::Mem(addr, width as u8, value.ok_or("Supply --value N")?),
        )));
    }
    let hint = s.hint.as_ref();
    let reg = if let Some(r) = register {
        let raw = r.strip_prefix('x').unwrap_or(&r);
        raw.parse::<u8>()
            .ok()
            .filter(|n| (1..=31).contains(n))
            .ok_or("Choose a writable register x1..x31")?
    } else {
        hint.map(|h| h.reg)
            .ok_or("Supply --reg xN, --mem ADDR or --input N")?
    };
    let value = value
        .or_else(|| hint.filter(|h| h.reg == reg).map(|h| h.value))
        .ok_or("Supply --value N")?;
    let pos = at
        .or_else(|| hint.filter(|h| h.reg == reg).map(|h| h.cursor))
        .ok_or("Supply --at CURSOR")?;
    Ok(Some((pos, Edit::Reg(reg, value))))
}

enum Query {
    Pixel(usize, usize),
    Sample(usize),
    Event(usize),
    Previous(u32),
}
impl Query {
    fn parse(op: &str, args: &mut Args) -> Result<Option<Self>> {
        match op {
            "pixel" => Ok(Some(Self::Pixel(
                number(&args.next("pixel x")?)?,
                number(&args.next("pixel y")?)?,
            ))),
            "sample" => Ok(Some(Self::Sample(number(&args.next("sample index")?)?))),
            "trace" => Ok(Some(Self::Event(number(&args.next("event ID")?)?))),
            "previous" => Ok(Some(Self::Previous(
                u32::try_from(number(&args.next("address")?)?)
                    .map_err(|_| "Address exceeds 32 bits")?,
            ))),
            "replay" | "compare" => {
                if let Some(p) = args.take("--pixel") {
                    let (x, y) = p.split_once(',').ok_or("Use --pixel X,Y")?;
                    Ok(Some(Self::Pixel(number(x)?, number(y)?)))
                } else if let Some(i) = args.num("--sample")? {
                    Ok(Some(Self::Sample(i)))
                } else if let Some(addr) = args.word("--previous")? {
                    Ok(Some(Self::Previous(addr)))
                } else {
                    Ok(args.num("--event")?.map(Self::Event))
                }
            }
            _ => Ok(None),
        }
    }
    fn inspect(&self, s: &mut Session) -> Result<()> {
        match *self {
            Self::Pixel(x, y) => s.inspect(Point { x, y, sample: None }, None),
            Self::Sample(i) => s.inspect(
                Point {
                    x: 0,
                    y: 0,
                    sample: Some(i),
                },
                None,
            ),
            Self::Event(id) => s.trace(id),
            Self::Previous(addr) if addr as usize >= RAM_SIZE => Err("Address exceeds RAM".into()),
            Self::Previous(addr) => s.execute(Command::Previous { addr }),
        }
    }
}

fn export(
    op: &str,
    guest: &str,
    mut args: Args,
    s: &mut Session,
    query: Option<Query>,
    full: bool,
) -> Result<Value> {
    let rgba = args.take("--rgba");
    let reference = args.take("--reference");
    let peer = args.take("--peer-rgba");
    let mask = args.take("--mask");
    let pcm = args.take("--pcm");
    let ram = args.take("--ram");
    let save = args.take("--save");
    args.done()?;
    if let Some(ref q) = query {
        q.inspect(s)?
    }
    let mut files = Vec::new();
    let v = s.view()?;
    if let Some(path) = rgba {
        files.push((path, v.frame().to_vec()))
    }
    if let Some(path) = reference {
        files.push((path, v.reference().to_vec()))
    }
    for (path, index) in [(peer, 2), (mask, 3)] {
        if let Some(p) = path {
            let image = v
                .planes
                .get(index)
                .ok_or("--peer-rgba and --mask require two compared branches")?;
            files.push((p, image.clone()))
        }
    }
    if let Some(path) = pcm {
        files.push((
            path,
            s.samples().into_iter().flat_map(i16::to_le_bytes).collect(),
        ))
    }
    if let Some(path) = ram {
        files.push((path, s.history.cpu.ram.clone()))
    }
    if let Some(path) = save {
        files.push((path, s.export()?.into_bytes()))
    }
    files::write_all(guest, files)?;
    let mut result = v.data;
    result["operation"] = json!(op);
    if let Some(Query::Event(id)) = query {
        result["event"] = json!(id)
    } else if let Some(Query::Previous(addr)) = query {
        result["event"] = json!(s.history.cursor() + 1);
        result["address"] = json!(addr);
    }
    if let Some(point) = s.selection {
        if let Some(idx) = point.sample {
            result["value"] = result["samples"][idx].clone()
        } else {
            let offset = (point.y * WIDTH + point.x) * 4;
            result["rgba"] = json!(&v.planes[1][offset..offset + 4])
        }
    }
    result["referenceCursor"] = json!(s.branches[s.history.branch()].reference);
    result["sampleCount"] = json!(result["samples"].as_array().map_or(0, Vec::len));
    if result["compare"].is_object() {
        // The peer's registers belong to its pinned surface. Pair them with
        // the active reference, even if a pixel query has rewound the CPU.
        let parked = s.history.cursor();
        s.history.seek(s.branches[s.history.branch()].reference)?;
        let active = s.history.cpu.regs;
        s.history.seek(parked)?;
        let peer = result["compare"]["regs"].as_array().unwrap();
        let changes: Vec<_> = active
            .iter()
            .zip(peer)
            .enumerate()
            .filter(|(_, (a, b))| b.as_u64() != Some(u64::from(**a)))
            .map(|(reg, (a, b))| json!({"reg":reg,"active":a,"peer":b}))
            .collect();
        let a = result["samples"].as_array().unwrap();
        let b = result["compare"]["samples"].as_array().unwrap();
        let n = a.iter().zip(b).filter(|(x, y)| x != y).count() + a.len().abs_diff(b.len());
        result["compare"]["changedSamples"] = json!(n);
        result["compare"]["changedRegisters"] = json!(changes);
    }
    if !full {
        for key in [
            "samples",
            "instructions",
            "memory",
            "activity",
            "breakEvents",
        ] {
            result.as_object_mut().unwrap().remove(key);
        }
        if let Some(other) = result["compare"].as_object_mut() {
            other.remove("samples");
            other.remove("activity");
        }
    }
    Ok(result)
}

fn run(tokens: Vec<String>) -> Result<Value> {
    let mut args = Args::parse(tokens)?;
    args.take("--json");
    let full = args.take("--full").is_some();
    let op = args.next("command")?;
    if !matches!(
        op.as_str(),
        "assemble"
            | "bench"
            | "run"
            | "pixel"
            | "sample"
            | "trace"
            | "previous"
            | "compare"
            | "replay"
    ) {
        return Err(format!("Unknown command {op}. Run afterimage --help"));
    }
    let guest = args.next("program or replay file")?;
    if op == "assemble" {
        return assemble(&guest, args);
    }
    if op == "bench" {
        return benchmark(&guest, args);
    }
    let replay = op == "replay";
    let at = args.num("--at")?;
    let transport = Transport::parse(&mut args, replay)?;
    let query = Query::parse(&op, &mut args)?;
    let against = if replay { args.num("--against")? } else { None };
    let mut s = if replay {
        let mut s = files::replay(&guest)?;
        if let Some(branch) = args.num("--branch")? {
            s.execute(Command::Switch { branch })?
        }
        if let Some(id) = against {
            s.execute(Command::Compare { branch: Some(id) })?
        }
        s
    } else {
        transport.load(files::program(&guest)?)?
    };
    let requested = if replay || op == "compare" {
        edit(&mut args, &s, !replay, at)?
    } else {
        None
    };
    // On a fresh program, execution establishes the recorded horizon
    // before seeking. On a replay, an explicit cursor sets the start of a run.
    if replay {
        if requested.is_some() && (against.is_some() || transport.controlled()) {
            return Err(
                "Replay edits compare with their parent. Apply transport or --against separately"
                    .into(),
            );
        }
        if requested.is_none()
            && let Some(pos) = at
        {
            s.seek(pos, false)?;
        }
    }
    transport.apply(&mut s)?;
    if let Some((cursor, action)) = requested {
        let name = args.take("--name");
        let advance = args.take("--no-run").is_none();
        s.fork(cursor, action, name, advance)?;
    } else if !replay && let Some(pos) = at {
        s.seek(pos, false)?
    }
    export(&op, &guest, args, &mut s, query, full)
}

fn human(out: &mut impl Write, v: &Value) -> io::Result<()> {
    if v["operation"] == "bench" {
        return writeln!(
            out,
            "{} · {} runs · {} retired · {:.3} million instructions/s · median {} ns · p95 {} ns",
            v["guest"].as_str().unwrap(),
            v["iterations"],
            v["retired"],
            v["million_instructions_per_second"].as_f64().unwrap(),
            v["medianNs"],
            v["p95Ns"]
        );
    }
    if v["operation"] == "assemble" {
        return writeln!(
            out,
            "{} bytes · entry {:#010x} · {} instructions · {} symbols · {}",
            v["bytes"],
            v["entry"].as_u64().unwrap(),
            v["lines"].as_object().unwrap().len(),
            v["symbols"].as_object().unwrap().len(),
            v["out"].as_str().unwrap()
        );
    }
    writeln!(
        out,
        "{} · {} · branch {} · cursor {}/{} · {} retired · PC {:#010x}",
        v["guest"].as_str().unwrap(),
        v["status"].as_str().unwrap(),
        v["branch"],
        v["cursor"],
        v["len"],
        v["retired"],
        v["pc"].as_u64().unwrap()
    )?;
    writeln!(
        out,
        "image {}   state {}   {} samples at reference {}",
        v["image"].as_str().unwrap(),
        v["hash"].as_str().unwrap(),
        v["sampleCount"],
        v["referenceCursor"]
    )?;
    if !v["selection"].is_null() {
        writeln!(
            out,
            "selected {}   value {}",
            v["selection"],
            if v["rgba"].is_null() {
                &v["value"]
            } else {
                &v["rgba"]
            }
        )?;
    }
    if v["selection"]["writers"]
        .as_array()
        .is_some_and(Vec::is_empty)
    {
        writeln!(
            out,
            "No recorded writer. These bytes come from the initial image."
        )?;
    }
    if !v["selection"].is_null() || !v["event"].is_null() {
        for t in v["trace"].as_array().unwrap() {
            writeln!(
                out,
                "  #{:<7} {:#08x}  {:<26} {}",
                t["id"].as_u64().unwrap(),
                t["pc"].as_u64().unwrap(),
                t["asm"].as_str().unwrap(),
                t["explanation"].as_str().unwrap()
            )?;
        }
    }
    if let Some(c) = v["compare"].as_object() {
        let d = &c["divergence"];
        let event = |key: &str| {
            d[key]
                .as_u64()
                .map_or_else(|| "—".into(), |v| v.to_string())
        };
        writeln!(
            out,
            "{} pixels changed · {} samples changed · shared through {} · edit {} · first different result {} · first changed output {}",
            c["changed"],
            c["changedSamples"],
            d["shared"],
            event("edit"),
            event("result"),
            event("output")
        )?;
        if !d["control"].is_null() {
            writeln!(out, "first control change {}", d["control"])?
        }
        if !d["sample"].is_null() {
            writeln!(out, "first changed sample (1-based) {}", d["sample"])?
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let raw: Vec<_> = env::args_os().skip(1).collect();
    let machine = raw.iter().any(|s| s == "--json" || s == "--full");
    let help = raw.is_empty() || raw.iter().any(|s| s == "--help" || s == "-h");
    let result = if help {
        Ok(json!({"help":USAGE}))
    } else {
        raw.into_iter()
            .map(|s| {
                s.into_string()
                    .map_err(|_| "Arguments must be UTF-8".to_string())
            })
            .collect::<Result<Vec<_>>>()
            .and_then(run)
    };
    let mut out = io::stdout().lock();
    let result = match result {
        Ok(v) if machine => writeln!(out, "{v}"),
        Ok(_) if help => writeln!(out, "{USAGE}"),
        Ok(v) => human(&mut out, &v),
        Err(e) => {
            if machine {
                eprintln!("{}", json!({"error":e}))
            } else {
                eprintln!("afterimage: {e}")
            }
            return ExitCode::FAILURE;
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("afterimage: {e}");
            ExitCode::FAILURE
        }
    }
}
