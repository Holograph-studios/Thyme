//! Functional-level (QEMU-style) RISC-V RV32I CPU emulator.

use crate::Bus;

pub struct RiscV32 {
    pub pc: u32,
    pub x: [u32; 32],
    pub halted: bool,
    pub instr_count: u64,
}

impl RiscV32 {
    pub fn new(entry_pc: u32) -> Self {
        Self { pc: entry_pc, x: [0; 32], halted: false, instr_count: 0 }
    }

    pub fn set_reg(&mut self, idx: usize, val: u32) {
        if idx != 0 {
            self.x[idx] = val;
        }
    }

    /// Fetch, decode, and execute one RV32I instruction.
    pub fn step(&mut self, bus: &mut dyn Bus) {
        if self.halted {
            return;
        }
        let instr = bus.read_u32(self.pc);
        let opcode = instr & 0x7F;
        let rd = ((instr >> 7) & 0x1F) as usize;
        let funct3 = (instr >> 12) & 0x7;
        let rs1 = ((instr >> 15) & 0x1F) as usize;
        let rs2 = ((instr >> 20) & 0x1F) as usize;
        let funct7 = (instr >> 25) & 0x7F;

        let mut next_pc = self.pc.wrapping_add(4);

        match opcode {
            // LUI
            0x37 => self.set_reg(rd, instr & 0xFFFF_F000),
            // AUIPC
            0x17 => self.set_reg(rd, self.pc.wrapping_add(instr & 0xFFFF_F000)),
            // JAL
            0x6F => {
                self.set_reg(rd, next_pc);
                next_pc = self.pc.wrapping_add(imm_j(instr));
            }
            // JALR
            0x67 => {
                let target = self.x[rs1].wrapping_add(imm_i(instr)) & !1;
                self.set_reg(rd, next_pc);
                next_pc = target;
            }
            // Branches
            0x63 => {
                let a = self.x[rs1];
                let b = self.x[rs2];
                let take = match funct3 {
                    0 => a == b,                          // BEQ
                    1 => a != b,                          // BNE
                    4 => (a as i32) < (b as i32),         // BLT
                    5 => (a as i32) >= (b as i32),        // BGE
                    6 => a < b,                           // BLTU
                    7 => a >= b,                          // BGEU
                    _ => false,
                };
                if take {
                    next_pc = self.pc.wrapping_add(imm_b(instr));
                }
            }
            // Loads
            0x03 => {
                let addr = self.x[rs1].wrapping_add(imm_i(instr));
                let val = match funct3 {
                    0 => bus.read_u8(addr) as i8 as i32 as u32,    // LB
                    1 => bus.read_u16(addr) as i16 as i32 as u32,  // LH
                    2 => bus.read_u32(addr),                       // LW
                    4 => bus.read_u8(addr) as u32,                 // LBU
                    5 => bus.read_u16(addr) as u32,                // LHU
                    _ => 0,
                };
                self.set_reg(rd, val);
            }
            // Stores
            0x23 => {
                let addr = self.x[rs1].wrapping_add(imm_s(instr));
                let val = self.x[rs2];
                match funct3 {
                    0 => bus.write_u8(addr, val as u8),            // SB
                    1 => bus.write_u16(addr, val as u16),          // SH
                    2 => bus.write_u32(addr, val),                 // SW
                    _ => {}
                }
            }
            // OP-IMM
            0x13 => {
                let a = self.x[rs1];
                let imm = imm_i(instr);
                let shamt = rs2 as u32;
                let res = match funct3 {
                    0 => a.wrapping_add(imm),                                       // ADDI
                    2 => ((a as i32) < (imm as i32)) as u32,                        // SLTI
                    3 => (a < imm) as u32,                                          // SLTIU
                    4 => a ^ imm,                                                   // XORI
                    6 => a | imm,                                                   // ORI
                    7 => a & imm,                                                   // ANDI
                    1 => a << shamt,                                                // SLLI
                    5 if funct7 == 0x20 => ((a as i32) >> shamt) as u32,            // SRAI
                    5 => a >> shamt,                                                // SRLI
                    _ => 0,
                };
                self.set_reg(rd, res);
            }
            // OP
            0x33 => {
                let a = self.x[rs1];
                let b = self.x[rs2];
                let shamt = b & 0x1F;
                let res = match (funct3, funct7) {
                    (0, 0x00) => a.wrapping_add(b),                                 // ADD
                    (0, 0x20) => a.wrapping_sub(b),                                 // SUB
                    (1, 0x00) => a << shamt,                                        // SLL
                    (2, 0x00) => ((a as i32) < (b as i32)) as u32,                  // SLT
                    (3, 0x00) => (a < b) as u32,                                    // SLTU
                    (4, 0x00) => a ^ b,                                             // XOR
                    (5, 0x00) => a >> shamt,                                        // SRL
                    (5, 0x20) => ((a as i32) >> shamt) as u32,                      // SRA
                    (6, 0x00) => a | b,                                             // OR
                    (7, 0x00) => a & b,                                             // AND
                    _ => 0,
                };
                self.set_reg(rd, res);
            }
            // FENCE (no-op in functional mode)
            0x0F => {}
            // SYSTEM (ECALL / EBREAK halt)
            0x73 => {
                self.halted = true;
            }
            _ => {
                self.halted = true;
            }
        }

        self.x[0] = 0;
        self.pc = next_pc;
        self.instr_count += 1;
    }
}

fn imm_i(instr: u32) -> u32 {
    ((instr as i32) >> 20) as u32
}

fn imm_s(instr: u32) -> u32 {
    let imm = (((instr >> 25) & 0x7F) << 5) | ((instr >> 7) & 0x1F);
    (((imm as i32) << 20) >> 20) as u32
}

fn imm_b(instr: u32) -> u32 {
    let imm = (((instr >> 31) & 1) << 12)
        | (((instr >> 7) & 1) << 11)
        | (((instr >> 25) & 0x3F) << 5)
        | (((instr >> 8) & 0xF) << 1);
    (((imm as i32) << 19) >> 19) as u32
}

fn imm_j(instr: u32) -> u32 {
    let imm = (((instr >> 31) & 1) << 20)
        | (((instr >> 12) & 0xFF) << 12)
        | (((instr >> 20) & 1) << 11)
        | (((instr >> 21) & 0x3FF) << 1);
    (((imm as i32) << 11) >> 11) as u32
}
