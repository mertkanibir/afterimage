//! Machine-readable runner for scripts/check-reference.py. No debugger or UI
//! paths are involved. Emit the binary followed by every pre-instruction state.
use engine::{
    asm,
    cpu::{Cpu, Status},
};
use std::io::{self, Read, Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut source = String::new();
    io::stdin()
        .take(2 * 1024 * 1024)
        .read_to_string(&mut source)?;
    let program = asm::assemble(&source)?;
    let end = *program.lines.last_key_value().unwrap().0 as usize + 4;
    let mut out = io::BufWriter::new(io::stdout().lock());
    serde_json::to_writer(&mut out, &program.ram[..end])?;
    writeln!(out)?;
    let mut cpu = Cpu {
        pc: program.entry,
        ram: program.ram,
        ..Cpu::new()
    };
    for _ in 0..32_768 {
        serde_json::to_writer(&mut out, &(cpu.pc, cpu.regs))?;
        writeln!(out)?;
        match cpu.step().status {
            Status::Running => (),
            Status::Halted => return Ok(()),
            Status::Trap(t) => return Err(format!("{t:?} at {:#x}", cpu.pc).into()),
        }
    }
    Err("generated program exceeded instruction budget".into())
}
