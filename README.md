<p align="center">
  <img src="editors/vscode-thyme/icons/thyme.svg" alt="Thyme Logo" width="108" height="108" />
</p>

# Thyme

**Thyme** is a simple, open-source, Python-like programming language written in **Rust** for designing **virtual CPUs (RISC-V), 2D/3D GPUs, motherboards, operating systems, and general-purpose software** — all in one readable language.

It uses **QEMU-style functional-level hardware emulation**, so hobbyists and companies new to hardware can prototype PCs, laptops, and bare-metal OSes quickly without drowning in Verilog boilerplate.

## Quickstart

Download a prebuilt binary from the [**GitHub Releases**](https://github.com/Holograph-studios/Thyme/releases) page (Windows `thyme.exe`, Linux, macOS) and put it on your `PATH`, then run any Thyme file directly:

```bash
thyme examples/hello.thyme
```

Or boot the built-in **RISC-V (`RV32I`) + 2D/3D `ThymeGPU` virtual PC demo**:

```bash
thyme demo
```

Other commands:

```bash
thyme check examples/riscv_pc.thyme   # Parse & validate memory maps (no overlaps)
thyme parse examples/hello.thyme      # Inspect the AST
thyme --version
```

## What Thyme Looks Like

```thyme
# RISC-V RV32I processor + 2D/3D GPU laptop board
cpu RiscV32:
    reg pc: u32 = 0
    reg x: [u32; 32] = [0; 32]
    bus mem: MemoryBus

    step(self):
        let instr = self.mem.read_u32(self.pc)
        let opcode = instr[6:0]
        self.pc += 4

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

```thyme
# General-purpose Thyme code
fn greet(target):
    print("Welcome to Thyme!", target)

fn main():
    greet("hardware builders")
```

## Build from Source

Requires [Rust](https://rustup.rs/) (on Windows, also requires the **Windows 10/11 SDK** via Visual Studio Installer):

```bash
cargo build --release --bin thyme
```

Copy `target/release/thyme.exe` (Windows) or `target/release/thyme` (macOS/Linux) into a directory on your `PATH`, or install directly with:

```bash
cargo install --path crates/thyme-cli
```

## VS Code Syntax Highlighting

An official VS Code extension (including highlighting for fenced ```` ```thyme ```` code blocks inside Markdown) lives in [`editors/vscode-thyme/`](editors/vscode-thyme/).

Install the `.vsix` from [**GitHub Releases**](https://github.com/Holograph-studios/Thyme/releases):

```bash
code --install-extension thyme-language-0.1.1.vsix
```

## Documentation

- [Language Specification (`SPEC.md`)](SPEC.md)
- [Official Platform & Highlighting Registration Guide (`docs/ECOSYSTEM.md`)](docs/ECOSYSTEM.md)

## License

MIT — see [LICENSE](LICENSE).
