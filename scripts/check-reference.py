#!/usr/bin/env python3
"""Cross-check the RV32IM encoder with LLVM and the interpreter with QEMU TCG.

Run after installing the optional riscv32im-unknown-none-elf Rust target and
qemu-system-riscv32. Only generated inputs run here, entirely in a temporary
directory. The standalone test suite also works without these external tools.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import re
import struct
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent.parent
QEMU = "qemu-system-riscv32"
SEEDS = [0x6261A4E3, 0x7FFFFFFF, 0xDEADBEEF]
BASE = 0x80000000
R_OPS = "add sub sll slt sltu xor srl sra or and mul mulh mulhsu mulhu div divu rem remu".split()
I_OPS = "addi slti sltiu xori ori andi slli srli srai".split()
BRANCHES = "beq bne blt bge bltu bgeu".split()
MEMORY = {"lb":1, "lbu":1, "lh":2, "lhu":2, "lw":4, "sb":1, "sh":2, "sw":4}
OPS = R_OPS + I_OPS + BRANCHES + list(MEMORY) + ["lui", "auipc", "jal", "jalr", "fence"]


def generate(seed: int, count: int) -> str:
    """xorshift32 is independent of the Python random module and its versions."""
    state = seed

    def rnd(n):
        nonlocal state
        state ^= (state << 13) & 0xFFFFFFFF
        state ^= state >> 17
        state ^= (state << 5) & 0xFFFFFFFF
        return state % n

    # x31 points at scratch RAM. x30 only holds code addresses. Ordinary
    # instructions cannot leak the machine's different physical RAM base.
    code = ["auipc x31, 0x20", "lui x1, 0x80000", "addi x2, x0, -1"]
    for op in R_OPS:
        code.extend([f"{op} x3, x1, x2", f"{op} x3, x1, x0"])
    for reg in range(1, 30):
        code.extend([f"lui x{reg}, {rnd(1 << 20)}",
                     f"addi x{reg}, x{reg}, {rnd(4096) - 2048}"])
    for i in range(count):
        op = OPS[i] if i < len(OPS) else OPS[rnd(len(OPS))]
        d, a, b = (f"x{rnd(30)}" for _ in range(3))
        if op in R_OPS:
            code.append(f"{op} {d}, {a}, {b}")
        elif op in I_OPS:
            imm = rnd(32) if op in ("slli", "srli", "srai") else rnd(4096) - 2048
            code.append(f"{op} {d}, {a}, {imm}")
        elif op in BRANCHES:
            code.extend([f"{op} {a}, {b}, 8", f"addi {d}, {d}, 1"])
        elif op in MEMORY:
            size = MEMORY[op]
            offset = rnd(128 // size) * size - 64
            code.append(f"{op} {d}, {offset}(x31)")
        elif op == "lui":
            code.append(f"lui {d}, {rnd(1 << 20)}")
        elif op == "auipc":
            code.append("auipc x30, 0x10")
        elif op == "jal":
            code.extend(["jal x30, 8", f"addi {d}, {d}, -1"])
        elif op == "jalr":
            # The odd target checks bit-zero clearing. rd == rs1 checks
            # read-before-write on an indirect jump.
            code.extend(["auipc x30, 0", "jalr x30, 13(x30)", f"addi {d}, {d}, -1"])
        else:
            code.append("fence")
    # Fold every byte of the scratch region into observable register state.
    for offset in range(-64, 64, 4):
        code.append(f"lw x10, {offset}(x31)")
    code.append("ebreak")
    return "\n".join(code) + "\n"


def llvm_assemble(source: str, directory: Path) -> bytes:
    """Use the Rust toolchain's independent LLVM assembler, no extra SDK."""
    (directory / "input.s").write_text(".option norvc\n.text\n" + source)
    (directory / "input.rs").write_text(
        '#![no_std]\ncore::arch::global_asm!(include_str!("input.s"));\n'
    )
    subprocess.run(
        ["rustc", "--target", "riscv32im-unknown-none-elf", "--crate-type", "lib",
         "--emit", "obj", "input.rs", "-o", "input.o"], cwd=directory, check=True,
    )
    # Read only the .text bytes of this locally generated ELF32 object.
    data = (directory / "input.o").read_bytes()
    offset = struct.unpack_from("<I", data, 32)[0]
    width, count, names = struct.unpack_from("<HHH", data, 46)
    sections = [struct.unpack_from("<10I", data, offset + i * width) for i in range(count)]
    def payload(s):
        return data[s[4]:s[4] + s[5]]
    strings = payload(sections[names])
    for section in sections:
        if strings[section[0]:].startswith(b".text\0"):
            return payload(section)
    raise ValueError("no .text section in LLVM output")


def qemu_states(binary: bytes, directory: Path):
    """Log CPU state before each instruction, using one-instruction TCG blocks."""
    # The final EBREAK is a host-specific stop. Replace only that instruction
    # with a write of 0x5555 to the virt board's SiFive test device.
    shutdown = struct.pack("<4I", 0x00100FB7, 0x00005F37, 0x555F0F13, 0x01EFA023)
    (directory / "program.bin").write_bytes(binary[:-4] + shutdown)
    subprocess.run(
        [QEMU, "-machine", "virt", "-cpu", "rv32", "-m", "32M", "-nographic",
         "-bios", "none", "-device",
         "loader,file=program.bin,addr=0x80000000,cpu-num=0,force-raw=on",
         "-serial", "none", "-monitor", "none", "-accel", "tcg,one-insn-per-tb=on",
         "-d", "cpu,nochain", "-D", "trace.log"],
        cwd=directory, check=True, timeout=20,
    )
    pc_pattern = re.compile(r"^\s*pc\s+([\da-fA-F]+)\s*$")
    reg_pattern = re.compile(r"x(\d+)/\w+\s+([\da-fA-F]+)")
    with (directory / "trace.log").open() as trace:
        for line in trace:
            if line.startswith(" pc "):
                pc = int(pc_pattern.match(line).group(1), 16) - BASE
                regs = []
            elif line.startswith(" x"):
                for index, value in reg_pattern.findall(line):
                    if len(regs) != int(index):
                        raise ValueError("unrecognized QEMU register order")
                    reg = int(value, 16)
                    if int(index) in (30, 31) and reg:
                        reg = (reg - BASE) & 0xFFFFFFFF
                    regs.append(reg)
                if len(regs) == 32:
                    yield [pc, regs]


def run(seed: int, count: int, directory: Path):
    source = generate(seed, count)
    raw = subprocess.check_output(
        ["cargo", "run", "--quiet", "--locked", "-p", "engine", "--example", "reference"],
        input=source.encode(), cwd=ROOT,
    )
    words, *states = [json.loads(line) for line in raw.splitlines()]
    binary = bytes(words)
    llvm = llvm_assemble(source, directory)
    if llvm != binary:
        i = next((i for i, (a, b) in enumerate(zip(llvm, binary)) if a != b),
                 min(len(llvm), len(binary))) // 4
        raise AssertionError(f"{seed:#x} encoding mismatch at instruction {i}, "
                             f"LLVM {llvm[4*i:4*i+4].hex()} vs engine {binary[4*i:4*i+4].hex()}")
    # QEMU may log the initial reset state twice and can log one more TB
    # after the SiFive device signals shutdown. Compare through the exact
    # pre-EBREAK boundary. No generated jump goes back to the reset PC.
    actual = []
    for state in qemu_states(llvm, directory):
        if len(actual) == 1 and state[0] == 0 and state == actual[0]:
            continue
        actual.append(state)
        if state[0] == len(llvm) - 4:
            break
    if len(actual) != len(states):
        raise AssertionError(f"state count mismatch {len(actual)} vs {len(states)}")
    for i, (guest, reference) in enumerate(zip(states, actual)):
        if guest != reference:
            raise AssertionError(f"{seed:#x}, event {i}: engine {guest} vs QEMU {reference}")
    return {
        "seed": f"0x{seed:08x}", "sha256": hashlib.sha256(llvm).hexdigest(),
        "encoded_words": len(binary) // 4, "compared_states": len(states),
        "compared_executions": len(states) - 1, "mismatches": 0,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, help="write machine-readable results to this file")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="afterimage-reference-") as temp:
        result = {
            "qemu": subprocess.check_output([QEMU, "--version"], text=True).splitlines()[0],
            "compiler": subprocess.check_output(["rustc", "--version"], text=True).strip(),
            "llvm": subprocess.check_output(["rustc", "-Vv"], text=True).splitlines()[-1],
            "generator": "xorshift32", "generated_operations_per_seed": 2048,
            "operations": OPS, "compared": "PC and all 32 GPRs at each instruction boundary",
            "excluded": ["ECALL/EBREAK semantics", "exceptions and privileged state",
                         "device semantics", "unaligned memory accesses"],
            "runs": [run(seed, 2048, Path(temp)) for seed in SEEDS],
        }
    output = json.dumps(result, indent=2) + "\n"
    print(output, end="")
    if args.out:
        args.out.write_text(output)


if __name__ == "__main__":
    main()
