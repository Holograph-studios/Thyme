# Thyme Language Specification (Draft v0.2)

**Thyme** is a simple, approachable, Python-like programming language implemented in **Rust** so both hobbyists and hardware newcomers/companies can design their own virtual PCs, laptops, GPUs, and operating systems — without drowning in boilerplate.

It unifies three layers in one readable language:
1. **Virtual Hardware (Functional-level, QEMU-style)** — RISC-V CPUs, 2D/3D GPUs, RAM, displays, buses, and motherboards.
2. **Operating Systems & Bare-Metal Code** — kernels, bootloaders, interrupt handlers, and MMIO drivers.
3. **General-Purpose Software** — scripts, tools, assemblers, visualizers, and "random stuff."

---

## 1. Core Design Decisions

| Decision | Choice | Rationale |
| :--- | :--- | :--- |
| **Compiler / Runtime** | **Rust** (zero external deps in core) | Safe, fast, portable; compiles instantly everywhere. |
| **Simulation Model** | **Functional-level (QEMU-style)** | Fast instruction- & device-level execution to boot OSes and drive real-looking 2D/3D VMs. |
| **Syntax** | **Python-like (indentation-scoped)** | Simple enough for newcomers and companies new to hardware to design PCs/laptops quickly. |
| **Typing** | **Static with type inference** | Feels light like Python while catching bit-width and memory-map bugs at compile time. |
| **Flagship Demo CPU** | **RISC-V (`RV32I`)** | Open, industry-standard ISA used in real hardware ecosystems. |
| **Flagship Virtual GPU** | **2D + 3D Command-Queue GPU** | Supports 2D framebuffer/blits *and* 3D vertex/triangle rasterization with depth buffer so VMs can show what real hardware looks like. |

---

## 2. Example: A Complete RISC-V PC in Thyme

```thyme
# RISC-V RV32I processor (functional-level)
cpu RiscV32:
    reg pc: u32 = 0
    reg x: [u32; 32] = [0; 32]
    reg halted: bool = false
    bus mem: MemoryBus

    step(self):
        if self.halted:
            return
        let instr = self.mem.read_u32(self.pc)
        let opcode = instr[6:0]
        let rd = instr[11:7]
        let funct3 = instr[14:12]
        let rs1 = instr[19:15]
        let rs2 = instr[24:20]
        self.pc += 4
        # ... RV32I decode & execute (x[0] hardwired to 0) ...

# 2D + 3D virtual GPU
gpu ThymeGPU:
    mem vram: [u32; 320 * 200]       # RGBA 2D framebuffer
    mem depth: [f32; 320 * 200]      # 3D Z-buffer
    reg width: u32 = 320
    reg height: u32 = 200

    on write(addr, val):
        # Write pixels or push 2D/3D commands (CLEAR, DRAW_RECT, DRAW_TRI, PRESENT)
        self.handle_cmd(addr, val)

# Motherboard wiring CPU + RAM + Serial + 2D/3D GPU
board LaptopBoard:
    cpu: RiscV32
    ram: Ram(size = 16MiB)
    serial: SerialOut
    gpu: ThymeGPU

    map cpu.mem:
        0x0000_0000 .. 0x00FF_FFFF => ram
        0x1000_0000 .. 0x1000_00FF => serial
        0x2000_0000 .. 0x200F_FFFF => gpu
```

### Memory Map (Default `LaptopBoard`)

| Address Range | Device | Purpose |
| :--- | :--- | :--- |
| `0x0000_0000 .. 0x00FF_FFFF` | `Ram` (16 MiB) | Kernel, firmware, stack, heap |
| `0x1000_0000 .. 0x1000_00FF` | `SerialOut` | Console TX (`+0x00`) |
| `0x2000_0000 .. 0x2000_00FF` | `ThymeGPU` Regs | Resolution, command submit (`CLEAR`, `RECT_2D`, `TRI_3D`, `PRESENT`), status |
| `0x2000_0100 .. 0x200F_FFFF` | `ThymeGPU` VRAM | Direct 32-bit RGBA framebuffer writes |

### `ThymeGPU` MMIO Command Interface (for OS & Drivers)

Simple enough that a 20-line OS driver can draw 2D UI and 3D scenes:

| Offset | Name | Description |
| :--- | :--- | :--- |
| `0x00` | `WIDTH` | Framebuffer width (default 320) |
| `0x04` | `HEIGHT` | Framebuffer height (default 200) |
| `0x08` | `CMD` | Write `1` = Clear, `2` = Draw 2D Rect, `3` = Draw 3D Triangle, `4` = Present frame |
| `0x0C` | `COLOR` | Packed `0xAARRGGBB` color |
| `0x10..0x1C` | `R0..R3` | 2D rect `(x, y, w, h)` |
| `0x20..0x40` | `V0..V2` | 3D triangle vertices `(x, y, z)` in screen-space fixed/float encoding (with depth buffer & flat/vertex shading) |
| `0x44` | `C0..C2` | Per-vertex colors for 3D triangle (offsets `0x44`, `0x48`, `0x4C`) |

---

## 3. Rust Workspace Layout

```text
Thyme/
├── Cargo.toml
├── SPEC.md
├── crates/
│   ├── thyme-ast/      # AST types for general, OS, and hardware constructs
│   ├── thyme-lexer/    # Indentation-sensitive Python-like lexer
│   ├── thyme-parser/   # Recursive-descent parser (fn, cpu, gpu, device, board, map, match, bit-slice)
│   ├── thyme-emu/      # Functional emulator: MemoryBus, Ram, SerialOut, RiscV32, ThymeGPU (2D+3D), Board
│   └── thyme-cli/      # CLI: `thyme check`, `thyme lex`, `thyme parse`, `thyme demo`
└── examples/
    ├── hello.thyme     # Simple Tier 3 program
    └── riscv_pc.thyme  # Complete RISC-V + 2D/3D GPU LaptopBoard definition
```

---

## 4. Roadmap

- **M1 (Built now):** Cargo workspace, Python-like lexer/AST/parser with `cpu`/`gpu`/`device`/`board`/`map`/bit-slicing, functional **RV32I RISC-V CPU**, **RAM**, **SerialOut**, **2D+3D ThymeGPU** (software rasterizer + Z-buffer + PPM output), and a running demo booting a tiny RV32I program that prints to serial AND renders both a 2D UI frame and a 3D shaded triangle/scene!
- **M2:** Static type checker with inference & bit-width verification (`u1`..`u128`), memory-map overlap diagnostics, and unified Thyme IR.
- **M3:** Bytecode VM & direct execution of Thyme scripts and device `on write` / `step` handlers.
- **M4:** Thyme → RV32I bare-metal compiler so you can write your OS kernel in Thyme syntax and boot it on your own `LaptopBoard`.
- **M5:** Live window backend, hardware-accelerated GPU backend, and TCG-style JIT for running full OSes at native speed.
