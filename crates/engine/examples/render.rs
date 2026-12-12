//! Offscreen rendering without the debugger, for checking independent normal execution.
use engine::{
    asm,
    cpu::{Cpu, FB, FRAME, SAMPLE, Status},
};
use std::{
    env, fs,
    io::{self, Write},
};
fn main() -> Result<(), String> {
    let path = env::args()
        .nth(1)
        .unwrap_or_else(|| "guests/eclipse.s".into());
    let image = asm::assemble(&fs::read_to_string(path).map_err(|e| e.to_string())?)?;
    let mut cpu = Cpu {
        ram: image.ram,
        pc: image.entry,
        ..Cpu::new()
    };
    let mut samples = 0;
    for n in 1..=500_000 {
        let e = cpu.step();
        if let Some(m) = e.mem.filter(|m| m.write) {
            if m.addr == SAMPLE {
                samples += 1;
            }
            if m.addr == FRAME {
                eprintln!("frame {} at event {n}, {samples} samples", m.after);
                io::stdout()
                    .write_all(&cpu.ram[FB as usize..FB as usize + 64000])
                    .map_err(|e| e.to_string())?;
                return Ok(());
            }
        }
        if e.status != Status::Running {
            return Err(format!("{:?} at {:#x}", e.status, e.pc));
        }
    }
    Err("no frame in 500,000 steps".into())
}
