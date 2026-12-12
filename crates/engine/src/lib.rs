//! Bare-metal RV32IM, deterministic debugger and portable sessions.
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct Image {
    pub ram: Vec<u8>,
    pub entry: u32,
    pub symbols: BTreeMap<String, u32>,
    pub lines: BTreeMap<u32, usize>,
}

pub mod asm;
pub mod cpu;
pub mod elf;
pub mod history;
pub mod session;
