//! QEMU-style functional hardware emulator for Thyme.
//!
//! Includes a memory-mapped bus, RAM, serial console, a 2D+3D virtual GPU
//! with Z-buffered triangle rasterization, and a functional RISC-V (RV32I) CPU.

pub mod asm;
pub mod gpu;
pub mod riscv;

pub use gpu::{ThymeGpu, GPU_CMD_CLEAR, GPU_CMD_PRESENT, GPU_CMD_RECT_2D, GPU_CMD_TRI_3D};
pub use riscv::RiscV32;

/// A memory-mapped hardware device on a Thyme bus.
pub trait Device {
    fn name(&self) -> &str;
    fn read_u8(&mut self, offset: u32) -> u8;
    fn write_u8(&mut self, offset: u32, val: u8);

    fn read_u16(&mut self, offset: u32) -> u16 {
        let lo = self.read_u8(offset) as u16;
        let hi = self.read_u8(offset.wrapping_add(1)) as u16;
        lo | (hi << 8)
    }

    fn write_u16(&mut self, offset: u32, val: u16) {
        self.write_u8(offset, (val & 0xFF) as u8);
        self.write_u8(offset.wrapping_add(1), ((val >> 8) & 0xFF) as u8);
    }

    fn read_u32(&mut self, offset: u32) -> u32 {
        let b0 = self.read_u8(offset) as u32;
        let b1 = self.read_u8(offset.wrapping_add(1)) as u32;
        let b2 = self.read_u8(offset.wrapping_add(2)) as u32;
        let b3 = self.read_u8(offset.wrapping_add(3)) as u32;
        b0 | (b1 << 8) | (b2 << 16) | (b3 << 24)
    }

    fn write_u32(&mut self, offset: u32, val: u32) {
        self.write_u8(offset, (val & 0xFF) as u8);
        self.write_u8(offset.wrapping_add(1), ((val >> 8) & 0xFF) as u8);
        self.write_u8(offset.wrapping_add(2), ((val >> 16) & 0xFF) as u8);
        self.write_u8(offset.wrapping_add(3), ((val >> 24) & 0xFF) as u8);
    }
}

/// Simple byte-addressed RAM device.
pub struct Ram {
    data: Vec<u8>,
}

impl Ram {
    pub fn new(size_bytes: usize) -> Self {
        Self { data: vec![0; size_bytes] }
    }

    pub fn load_bytes(&mut self, offset: usize, bytes: &[u8]) {
        let end = offset + bytes.len();
        assert!(end <= self.data.len(), "RAM image exceeds capacity");
        self.data[offset..end].copy_from_slice(bytes);
    }

    pub fn load_words(&mut self, offset: usize, words: &[u32]) {
        for (i, &w) in words.iter().enumerate() {
            let addr = offset + i * 4;
            let bytes = w.to_le_bytes();
            self.data[addr..addr + 4].copy_from_slice(&bytes);
        }
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }
}

impl Device for Ram {
    fn name(&self) -> &str { "Ram" }

    fn read_u8(&mut self, offset: u32) -> u8 {
        self.data.get(offset as usize).copied().unwrap_or(0)
    }

    fn write_u8(&mut self, offset: u32, val: u8) {
        if let Some(slot) = self.data.get_mut(offset as usize) {
            *slot = val;
        }
    }

    fn read_u32(&mut self, offset: u32) -> u32 {
        let i = offset as usize;
        if i + 4 <= self.data.len() {
            u32::from_le_bytes([self.data[i], self.data[i + 1], self.data[i + 2], self.data[i + 3]])
        } else {
            0
        }
    }

    fn write_u32(&mut self, offset: u32, val: u32) {
        let i = offset as usize;
        if i + 4 <= self.data.len() {
            self.data[i..i + 4].copy_from_slice(&val.to_le_bytes());
        }
    }
}

/// Simple MMIO serial console device (TX at offset 0).
pub struct SerialOut {
    pub output: String,
    pub echo_stdout: bool,
}

impl SerialOut {
    pub fn new(echo_stdout: bool) -> Self {
        Self { output: String::new(), echo_stdout }
    }
}

impl Device for SerialOut {
    fn name(&self) -> &str { "SerialOut" }

    fn read_u8(&mut self, _offset: u32) -> u8 { 0 }

    fn write_u8(&mut self, offset: u32, val: u8) {
        if offset == 0 {
            let ch = val as char;
            self.output.push(ch);
            if self.echo_stdout {
                print!("{ch}");
            }
        }
    }
}

pub const RAM_BASE: u32 = 0x0000_0000;
pub const RAM_END: u32 = 0x00FF_FFFF;
pub const SERIAL_BASE: u32 = 0x1000_0000;
pub const SERIAL_END: u32 = 0x1000_00FF;
pub const GPU_BASE: u32 = 0x2000_0000;
pub const GPU_END: u32 = 0x200F_FFFF;

/// Unified memory bus trait used by CPUs (decouples CPU core from board layout).
pub trait Bus {
    fn read_u8(&mut self, addr: u32) -> u8;
    fn read_u16(&mut self, addr: u32) -> u16;
    fn read_u32(&mut self, addr: u32) -> u32;
    fn write_u8(&mut self, addr: u32, val: u8);
    fn write_u16(&mut self, addr: u32, val: u16);
    fn write_u32(&mut self, addr: u32, val: u32);
}

/// Pre-wired reference motherboard: `RiscV32` + 16 MiB `Ram` + `SerialOut` + 2D/3D `ThymeGpu`.
pub struct LaptopBoard {
    pub cpu: RiscV32,
    pub ram: Ram,
    pub serial: SerialOut,
    pub gpu: ThymeGpu,
}

impl LaptopBoard {
    pub fn new(echo_serial: bool) -> Self {
        Self {
            cpu: RiscV32::new(RAM_BASE),
            ram: Ram::new(16 * 1024 * 1024),
            serial: SerialOut::new(echo_serial),
            gpu: ThymeGpu::new(320, 200),
        }
    }

    pub fn run(&mut self, max_steps: usize) -> usize {
        let mut bus = LaptopBus {
            ram: &mut self.ram,
            serial: &mut self.serial,
            gpu: &mut self.gpu,
        };
        let mut steps = 0;
        while steps < max_steps && !self.cpu.halted {
            self.cpu.step(&mut bus);
            steps += 1;
        }
        steps
    }
}

struct LaptopBus<'a> {
    ram: &'a mut Ram,
    serial: &'a mut SerialOut,
    gpu: &'a mut ThymeGpu,
}

impl<'a> LaptopBus<'a> {
    fn route(&mut self, addr: u32) -> Option<(&mut dyn Device, u32)> {
        if (RAM_BASE..=RAM_END).contains(&addr) {
            Some((self.ram, addr - RAM_BASE))
        } else if (SERIAL_BASE..=SERIAL_END).contains(&addr) {
            Some((self.serial, addr - SERIAL_BASE))
        } else if (GPU_BASE..=GPU_END).contains(&addr) {
            Some((self.gpu, addr - GPU_BASE))
        } else {
            None
        }
    }
}

impl<'a> Bus for LaptopBus<'a> {
    fn read_u8(&mut self, addr: u32) -> u8 {
        self.route(addr).map_or(0, |(d, off)| d.read_u8(off))
    }
    fn read_u16(&mut self, addr: u32) -> u16 {
        self.route(addr).map_or(0, |(d, off)| d.read_u16(off))
    }
    fn read_u32(&mut self, addr: u32) -> u32 {
        self.route(addr).map_or(0, |(d, off)| d.read_u32(off))
    }
    fn write_u8(&mut self, addr: u32, val: u8) {
        if let Some((d, off)) = self.route(addr) { d.write_u8(off, val); }
    }
    fn write_u16(&mut self, addr: u32, val: u16) {
        if let Some((d, off)) = self.route(addr) { d.write_u16(off, val); }
    }
    fn write_u32(&mut self, addr: u32, val: u32) {
        if let Some((d, off)) = self.route(addr) { d.write_u32(off, val); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asm::*;

    #[test]
    fn riscv_boots_prints_serial_and_draws_2d_and_3d() {
        let mut board = LaptopBoard::new(false);

        // Tiny bare-metal RV32I program:
        // 1. Prints "Hi!" to SerialOut (0x1000_0000)
        // 2. Clears ThymeGPU to dark navy, draws a 2D UI bar, and draws a 3D RGB triangle!
        let mut prog = Vec::new();
        // x1 = SERIAL_BASE (0x1000_0000)
        prog.push(lui(1, 0x1000_0000));
        for ch in b"Hi!" {
            prog.push(addi(2, 0, *ch as i32));
            prog.push(sb(1, 2, 0));
        }

        // x3 = GPU_BASE (0x2000_0000)
        prog.push(lui(3, 0x2000_0000));

        // Helper: load 32-bit immediate into x4 and store at x3 + offset
        let mut emit_gpu_u32 = |offset: i32, val: u32| {
            let hi = val.wrapping_add(0x800) & 0xFFFF_F000;
            let lo = (val as i32) - (hi as i32);
            prog.push(lui(4, hi));
            if lo != 0 {
                prog.push(addi(4, 4, lo));
            }
            prog.push(sw(3, 4, offset));
        };

        // Clear screen to 0xFF101828
        emit_gpu_u32(0x0C, 0xFF10_1828);
        emit_gpu_u32(0x08, GPU_CMD_CLEAR);

        // Draw 2D header bar at (0, 0, 320, 24)
        emit_gpu_u32(0x0C, 0xFF2E_7D32);
        emit_gpu_u32(0x10, 0);
        emit_gpu_u32(0x14, 0);
        emit_gpu_u32(0x18, 320);
        emit_gpu_u32(0x1C, 24);
        emit_gpu_u32(0x08, GPU_CMD_RECT_2D);

        // Draw 3D shaded triangle with vertex colors
        emit_gpu_u32(0x20, 160); emit_gpu_u32(0x24, 40);  emit_gpu_u32(0x28, 10);
        emit_gpu_u32(0x2C, 70);  emit_gpu_u32(0x30, 175); emit_gpu_u32(0x34, 20);
        emit_gpu_u32(0x38, 250); emit_gpu_u32(0x3C, 175); emit_gpu_u32(0x40, 20);
        emit_gpu_u32(0x44, 0xFFFF_5555);
        emit_gpu_u32(0x48, 0xFF55_FF55);
        emit_gpu_u32(0x4C, 0xFF55_88FF);
        emit_gpu_u32(0x08, GPU_CMD_TRI_3D);

        // Present frame and halt
        emit_gpu_u32(0x08, GPU_CMD_PRESENT);
        prog.push(ecall());

        board.ram.load_words(0, &prog);
        let steps = board.run(10_000);

        assert!(board.cpu.halted, "CPU should halt on ECALL");
        assert!(steps < 200);
        assert_eq!(board.serial.output, "Hi!");
        assert_eq!(board.gpu.frames_presented, 1);
        assert_eq!(board.gpu.pixel(10, 10), 0xFF2E_7D32); // 2D header bar
        assert_ne!(board.gpu.pixel(160, 130), 0xFF10_1828); // inside 3D triangle
        assert_eq!(board.gpu.pixel(5, 195), 0xFF10_1828); // background
    }
}
