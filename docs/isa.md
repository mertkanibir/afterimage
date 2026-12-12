# The machine and its inputs

Afterimage runs one little-endian RV32IM hart with 32 registers, a 32-bit program counter and 1 MiB of byte-addressed memory. The [decoder and interpreter](../crates/engine/src/cpu.rs) serve the native CLI and the WebAssembly worker. There is no operating system, guest clock, filesystem, network or interrupt source.

## Write the first pixel

Paste this into the source editor, assemble it, then select the top-left pixel. The debugger will land at cursor 3, just before event 4. The two instructions for `li` point to the same source line.

```asm
.text
_start:
    lui t0, 0x80
    li t1, 0xffe2e678
    sw t1, 0(t0)
    lui t2, 0xff
    sw zero, 0(t2)
    ebreak
```

The word `0xffe2e678` becomes the bytes `78 e6 e2 ff`, in increasing address order. The second store writes zero over zero. Its **occurrence** presents the frame, even though no bits change. A further step halts.

## Board contract

| Address | Role |
| --- | --- |
| `0x00000` | Default assembler text origin. A session starts at `_start`, the lowest emitted instruction if absent, or the ELF entry point. |
| `0x20000` | Default assembler data origin. Data, read-only data and BSS share this location counter. |
| `0x7fff0` | Initial session stack pointer `x2`, 16-byte aligned. Reserve space below it for a downward-growing stack. The raw `Cpu::new()` constructor initializes every register to zero. |
| `0x80000..=0x8f9ff` | 160 × 100 RGBA8888, row-major from the upper left, 640 bytes per row. Pixel `(x,y)` occupies four bytes starting at `0x80000 + 4*(160*y + x)`. |
| `0xff000` | Presentation register. Store a frame number here to mark a completed frame. Matching uses the order of markers. |
| `0xff004` | Input word. The host records an external input as an ordered edit at an explicit event boundary. |
| `0xff008` | Audio output. A store records the low 16 bits of its written value as a signed sample. Signal uses 8,000 samples per second. |
| `0xfffff` | Last accessible byte. |

These are [memory-backed registers](../crates/engine/src/session.rs). A write whose starting address equals the presentation or sample register emits an output. Use `sw` for portable guest code. A narrow store records the bytes it wrote, and a write starting at a higher byte changes RAM only. Reads observe RAM without consuming input. The map describes conventions on flat memory. There is no MMU, permission checking or stack guard. The guest may write its own code, and the next fetch sees the new bytes. Source mappings still identify the original image.

## Instruction coverage

The [48-row executable matrix](isa-cases.tsv) stores an LLVM encoding, input registers, expected result, PC, memory and status per mnemonic. [The test](../crates/engine/tests/isa.rs) places each instruction at `0x100` with `x5 = 0x00c0ffee` and the word at `0x400 = 0x800180ff`. It checks every register and the decoder's operand metadata. Additional tests exercise traps, explicit overflow, x0, same-value writes, sign extension and 1,331 combinations of multiply, divide, remainder and shift operands.

| Group | Mnemonics | Behavior |
| --- | --- | --- |
| U and J | `lui auipc jal jalr` | Link is PC + 4. JALR clears bit zero before checking word alignment. |
| Branches | `beq bne blt bge bltu bgeu` | Signed and unsigned comparisons. Only a taken branch checks its target's alignment. |
| Loads | `lb lbu lh lhu lw` | Sign or zero extension follows the opcode. A load to x0 still performs memory checks and records its read. |
| Stores | `sb sh sw` | Low 8, 16 or 32 bits, with raw before and after bytes. |
| Immediate ALU | `addi slti sltiu xori ori andi slli srli srai` | Signed 12-bit immediates except shift counts, which must fit five bits. |
| Register ALU | `add sub sll slt sltu xor srl sra or and` | Arithmetic wraps modulo 2³². Shifts use the low five bits of the second register. |
| Multiply | `mul mulh mulhsu mulhu` | Low product or high half of signed × signed, signed × unsigned or unsigned × unsigned. |
| Division | `div divu rem remu` | Signed division truncates toward zero. Division by zero yields all ones and the original dividend as remainder. INT_MIN divided by −1 yields INT_MIN and a zero remainder. |
| Ordering | `fence` | The hart commits in order. Normal fences, `fence.tso` and reserved fence modes are conservatively ordered. The reserved register fields do not create dependencies. |
| Environment | `ecall ebreak` | Both advance PC by four and enter the board's halted state. Each counts as one successful guest instruction here. No syscall, semihosting or privilege transition follows. |

The decoder follows the [RV32I specification](https://docs.riscv.org/reference/isa/v20260120/unpriv/rv32.html) and [M extension](https://docs.riscv.org/reference/isa/v20260120/unpriv/m-st-ext.html). The execution environment defines halt and trap behavior. Unsupported opcodes, including compressed, floating-point, atomics, vector, CSR and `fence.i`, trap as illegal instructions. Architecturally valid hints may reduce to no-ops.

Fetches require a multiple of four. Halfwords and words require natural alignment. The interpreter first validates the complete effect. A misaligned or inaccessible instruction, load or store changes only the status to its specific trap, leaving PC at the fault. An aligned jump beyond RAM succeeds and the next fetch traps. History records the trap without incrementing the retired count. There is no exception vector or automatic recovery. Rewind to the last running state to change the cause.

### Reproduce the checks

```sh
cargo test --locked -p engine --test isa --test guest_math --test prism
cargo test --locked -p engine --lib
```

The optional [differential runner](../scripts/check-reference.py) needs Python 3, `qemu-system-riscv32` on PATH and the additional bare-metal Rust target. The checked-in [raw results](reference.json) name the exact tools and seeds.

```sh
rustup target add riscv32im-unknown-none-elf
python3 scripts/check-reference.py --out target/reference.json
```

Three xorshift32 seeds exercise 46 mnemonics. The recorded run compared **7,691 instruction encodings** to LLVM 23.1.5 and **7,052 register states** to QEMU 11.1.4 TCG over 7,049 executed instructions, with zero mismatches. The runner checks PC and all 32 GPRs at every boundary, then reads back every scratch word through the guest. It normalizes QEMU's `virt` RAM base of `0x80000000` for PC and the two dedicated address registers. All generated jumps go forward. A duplicate reset record is ignored only when it matches the preceding initial state exactly.

The last pre-EBREAK state is the comparison boundary. QEMU then exits via its test device. The comparison covers aligned integer execution. Afterimage's traps, device effects, ECALL and EBREAK are checked separately with local known answers. The seeded corpus gives regression evidence. It does not establish formal compliance.

## Assembly language

The [assembler](../crates/engine/src/asm.rs) first assigns addresses, then resolves labels and encodes words. It checks each emission for overlap, alignment and overflow and reports the one-based line of a failed operation. Every instruction generated by one pseudo-op shares the original line. Session input is limited to 256 KiB of UTF-8 source.

- Use one operation per line. A label ends with a colon. Identifiers accept ASCII letters, digits, underscores and periods, and cannot start with a digit. Symbols are case-sensitive. Mnemonics are case-insensitive. Comments start with `#`, `//` or `;` outside quoted strings.
- Use `x0`–`x31` or lowercase ABI aliases including `zero ra sp gp tp`, `t0`–`t6`, `a0`–`a7`, `s0`–`s11` and `fp` for `s0`. Use decimal, hexadecimal `0x` or binary `0b` integers, or a symbol with an optional offset such as `palette+16`.
- Memory syntax is `lw a0, -4(sp)` or `sw a1, (t0)`. JALR also accepts `jalr rd, rs1, imm`. Branch and JAL labels denote addresses. Numeric branch operands are signed PC-relative byte offsets. Disassembly prints the resolved absolute target. Offsets must be even and fit 13 bits for conditional branches or 21 bits for JAL.
- `li` emits ADDI for a signed 12-bit literal and otherwise emits LUI plus ADDI. `la` and symbolic `li` always emit both words. Separating layout from resolution avoids changing the size of forward references.
- Single-instruction conveniences include `nop mv neg not seqz snez j jr ret call`, single-argument `jal` and `jalr`, `beqz bnez bltz bgez bgtz blez bgt ble bgtu bleu`. `call` uses JAL's range. No linker relaxation, macros, relocation operators, automatic data alignment or arbitrary file inclusion are performed.
- `fence` defaults to `iorw, iorw`. Write subsets such as `fence rw, w`, use `0` for an empty set, or spell the TSO form `fence.tso`.

| Directive | Meaning |
| --- | --- |
| `.text .data .rodata .bss` or `.section` followed by one of these | Change location counter. |
| `.org n` | Set the active counter to an absolute RAM address. |
| `.align n`, `.p2align n` | Zero-pad to the next 2ⁿ-byte boundary. |
| `.byte .half .short .word .long` | Emit one or more integers in little-endian order. Short is 16 bits and long is 32 bits. |
| `.space n`, `.zero n` | Reserve n zero-filled bytes. |
| `.ascii`, `.asciz`, `.string` | Emit a JSON-quoted UTF-8 string. The latter two include a terminating zero. |
| `.equ name, value`, `.set name, value` | Define a constant once. Layout directives require values known in pass one. |
| `.global name`, `.globl name` | Accepted as declarations in this single translation unit. |
| `.incbin "eclipse.rle"`, `.incbin "orbit.rle"` | Emit one of two bundled byte arrays. The assembler never opens a path supplied in source. |

## A separate compiler path

[Prism](../guests/prism.rs) is a freestanding Rust guest. Its [linker script](../guests/prism.ld) puts text at `0x1000` and the palette at `0x20000`. It sets its own stack, computes a quadrant, reflects its stores and presents a frame. Drop [prism.elf](../guests/prism.elf) into the workbench or run the commands below. The checked-in 1,464-byte binary was built with rustc 1.100.1. Its SHA-256 is `6361e440bbadd7ed6a3b7132ca6fe6bd686ebd48a8f2b6b6f3c5099b23be3b96`. A different compiler may produce different bytes.

```sh
rustup target add riscv32im-unknown-none-elf
mkdir -p target
./scripts/build-prism.sh target/prism.elf
cmp guests/prism.elf target/prism.elf
cargo run --locked -p afterimage -- run target/prism.elf --json
cargo run --locked -p afterimage -- pixel target/prism.elf 79 49
```

The [ELF loader](../crates/engine/src/elf.rs) accepts static little-endian ELF32 `ET_EXEC` for `EM_RISCV` with zero [RISC-V ABI flags](https://docs.riscv.org/reference/abi/v1.0/riscv-elf-object-files.html). The session accepts at most 2 MiB per ELF. The lower-level loader separately caps input at 8 MiB. It checks up to 128 program headers and uses `p_vaddr` as a physical address. It copies each non-overlapping `PT_LOAD` segment below `0xff000` and zero-fills its memory tail. The aligned entry must point to four file-backed bytes of executable code. No dynamic loader, TLS, runtime relocations, process arguments, Linux ABI or host I/O are supplied.

A stripped file may omit section headers. With sections present, the loader checks up to 4,096 entries and 32,768 symbols. It keeps suitable defined function, object and untyped names up to 256 bytes, skipping internal mapping labels. The inspector can show symbols and disassembly. DWARF source lines are outside this loader's scope. Unsupported instructions still trap at execution.

[The integration test](../crates/engine/tests/prism.rs) verifies every pixel and the marker, then executes through the final halt. [Loader tests](../crates/engine/src/elf.rs) cover a stripped image, zero fill, truncation at every byte of the fixture, malformed program headers, overlaps, symbol bounds and invalid sections.
