//! Minimal RV32I instruction encoders for demos and tests.

pub fn lui(rd: u32, imm: u32) -> u32 {
    (imm & 0xFFFF_F000) | (rd << 7) | 0x37
}

pub fn addi(rd: u32, rs1: u32, imm: i32) -> u32 {
    (((imm as u32) & 0xFFF) << 20) | (rs1 << 15) | (rd << 7) | 0x13
}

pub fn sb(rs1: u32, rs2: u32, offset: i32) -> u32 {
    let off = (offset as u32) & 0xFFF;
    (((off >> 5) & 0x7F) << 25) | (rs2 << 20) | (rs1 << 15) | ((off & 0x1F) << 7) | 0x23
}

pub fn sw(rs1: u32, rs2: u32, offset: i32) -> u32 {
    let off = (offset as u32) & 0xFFF;
    (((off >> 5) & 0x7F) << 25) | (rs2 << 20) | (rs1 << 15) | (0x2 << 12) | ((off & 0x1F) << 7) | 0x23
}

pub fn ecall() -> u32 {
    0x0000_0073
}
