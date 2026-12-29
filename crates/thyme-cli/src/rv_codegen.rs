//! Minimal Thyme -> RISC-V (RV32I) bare-metal compiler for `@entry` OS kernels.
//!
//! Compiles `@mmio(...) extern var` declarations, `os_print("...")`, `let`/`var`,
//! simple `+`/`-` integer expressions, MMIO stores (`SB` for `u8`, `SW` for `u32`),
//! and `halt()` directly into executable RV32I machine code.

use std::collections::HashMap;
use thyme_ast::*;
use thyme_emu::asm::{addi, ecall, lui, sb, sw};
use thyme_emu::SERIAL_BASE;

struct MmioVar {
    addr: u32,
    is_byte: bool,
}

/// Compiles a Thyme function (e.g. `kmain`) from `program` into RV32I machine-code words.
pub fn compile_fn_to_rv32i(program: &Program, fn_name: &str) -> Result<Vec<u32>, String> {
    let mut mmio: HashMap<String, MmioVar> = HashMap::new();
    let mut target: Option<&FnDef> = None;

    for item in &program.items {
        match item {
            Item::ExternVar(ev) => {
                if let Some(attr) = ev.attrs.iter().find(|a| a.name == "mmio") {
                    if let Some(Expr::Int(addr)) = attr.args.first() {
                        let is_byte = matches!(&ev.ty, Type::Named(t) if t == "u8" || t == "i8");
                        mmio.insert(ev.name.clone(), MmioVar { addr: *addr as u32, is_byte });
                    } else {
                        return Err(format!("@mmio on '{}' expects an integer address", ev.name));
                    }
                }
            }
            Item::Fn(f) if f.name == fn_name => {
                target = Some(f);
            }
            _ => {}
        }
    }

    let func = target.ok_or_else(|| format!("entry function '{fn_name}' not found"))?;
    let mut c = Compiler {
        code: Vec::new(),
        mmio,
        locals: HashMap::new(),
        next_reg: 5, // x5..x27 available for user locals (x1..x4 reserved as scratch)
    };
    c.compile_block(&func.body)?;
    c.code.push(ecall());
    Ok(c.code)
}

struct Compiler {
    code: Vec<u32>,
    mmio: HashMap<String, MmioVar>,
    locals: HashMap<String, u32>,
    next_reg: u32,
}

impl Compiler {
    fn emit_li(&mut self, rd: u32, val: u32) {
        let hi = val.wrapping_add(0x800) & 0xFFFF_F000;
        let lo = (val as i32) - (hi as i32);
        if hi == 0 {
            self.code.push(addi(rd, 0, lo));
        } else {
            self.code.push(lui(rd, hi));
            if lo != 0 {
                self.code.push(addi(rd, rd, lo));
            }
        }
    }

    fn alloc_reg(&mut self, name: &str) -> Result<u32, String> {
        if let Some(&r) = self.locals.get(name) {
            return Ok(r);
        }
        if self.next_reg > 27 {
            return Err("out of RV32I registers for local variables".into());
        }
        let r = self.next_reg;
        self.next_reg += 1;
        self.locals.insert(name.to_string(), r);
        Ok(r)
    }

    fn compile_block(&mut self, stmts: &[Stmt]) -> Result<(), String> {
        for stmt in stmts {
            self.compile_stmt(stmt)?;
        }
        Ok(())
    }

    fn compile_stmt(&mut self, stmt: &Stmt) -> Result<(), String> {
        match stmt {
            Stmt::Pass(_) => Ok(()),
            Stmt::Let { name, value, .. } => {
                let dst = self.alloc_reg(name)?;
                self.eval_into(value, dst)
            }
            Stmt::Assign { target, op, value, .. } => {
                if *op != AssignOp::Assign {
                    return Err("only '=' assignment is supported in RV32I kernel codegen v0.1".into());
                }
                match target {
                    Expr::Ident(name) => {
                        if let Some(m) = self.mmio.get(name) {
                            let addr = m.addr;
                            let is_byte = m.is_byte;
                            // Scratch: x1 = base address, x2 = value
                            self.eval_into(value, 2)?;
                            self.emit_li(1, addr);
                            if is_byte {
                                self.code.push(sb(1, 2, 0));
                            } else {
                                self.code.push(sw(1, 2, 0));
                            }
                            Ok(())
                        } else {
                            let dst = *self
                                .locals
                                .get(name)
                                .ok_or_else(|| format!("undefined variable '{name}' in RV32I kernel"))?;
                            self.eval_into(value, dst)
                        }
                    }
                    _ => Err("unsupported assignment target in RV32I kernel".into()),
                }
            }
            Stmt::Expr { expr, .. } => match expr {
                Expr::Call { callee, args } => {
                    if let Expr::Ident(name) = callee.as_ref() {
                        match name.as_str() {
                            "os_print" => {
                                let Some(arg) = args.first() else {
                                    return Err("os_print() expects a string literal".into());
                                };
                                let Expr::Str(s) = &arg.value else {
                                    return Err("os_print() expects a string literal in v0.1".into());
                                };
                                self.emit_li(1, SERIAL_BASE);
                                for b in s.bytes() {
                                    self.code.push(addi(2, 0, b as i32));
                                    self.code.push(sb(1, 2, 0));
                                }
                                Ok(())
                            }
                            "halt" => {
                                self.code.push(ecall());
                                Ok(())
                            }
                            other => Err(format!("unsupported kernel call '{other}()' in RV32I codegen v0.1")),
                        }
                    } else {
                        Err("unsupported call expression in RV32I kernel".into())
                    }
                }
                _ => Err("unsupported expression statement in RV32I kernel".into()),
            },
            Stmt::Return { .. } => {
                self.code.push(ecall());
                Ok(())
            }
            other => Err(format!("unsupported statement in RV32I kernel codegen v0.1: {other:?}")),
        }
    }

    fn eval_into(&mut self, expr: &Expr, rd: u32) -> Result<(), String> {
        match expr {
            Expr::Int(n) => {
                self.emit_li(rd, *n as u32);
                Ok(())
            }
            Expr::Bool(b) => {
                self.emit_li(rd, if *b { 1 } else { 0 });
                Ok(())
            }
            Expr::Unary { op: UnOp::Neg, expr } => {
                if let Expr::Int(n) = expr.as_ref() {
                    self.emit_li(rd, (-(*n as i128)) as i32 as u32);
                    Ok(())
                } else {
                    self.eval_into(expr, rd)?;
                    self.code.push(encode_r(0, 0x20, rd, 0, rd)); // SUB rd, x0, rd
                    Ok(())
                }
            }
            Expr::Ident(name) => {
                if let Some(&r) = self.locals.get(name) {
                    if r != rd {
                        self.code.push(addi(rd, r, 0));
                    }
                    Ok(())
                } else if let Some(m) = self.mmio.get(name) {
                    self.emit_li(rd, m.addr);
                    Ok(())
                } else {
                    Err(format!("undefined symbol '{name}' in RV32I kernel"))
                }
            }
            Expr::Binary { left, op, right } => {
                self.eval_into(left, 3)?;
                self.eval_into(right, 4)?;
                let instr = match op {
                    BinOp::Add => encode_r(0x0, 0x00, rd, 3, 4),
                    BinOp::Sub => encode_r(0x0, 0x20, rd, 3, 4),
                    BinOp::BitAnd => encode_r(0x7, 0x00, rd, 3, 4),
                    BinOp::BitOr => encode_r(0x6, 0x00, rd, 3, 4),
                    BinOp::BitXor => encode_r(0x4, 0x00, rd, 3, 4),
                    other => return Err(format!("unsupported op {other:?} in RV32I kernel codegen v0.1")),
                };
                self.code.push(instr);
                Ok(())
            }
            other => Err(format!("unsupported expression in RV32I kernel codegen v0.1: {other:?}")),
        }
    }
}

fn encode_r(funct3: u32, funct7: u32, rd: u32, rs1: u32, rs2: u32) -> u32 {
    (funct7 << 25) | (rs2 << 20) | (rs1 << 15) | (funct3 << 12) | (rd << 7) | 0x33
}

#[cfg(test)]
mod tests {
    use super::*;
    use thyme_emu::LaptopBoard;
    use thyme_parser::parse;

    #[test]
    fn compiles_and_boots_thyme_os_on_riscv() {
        let src = r#"
@mmio(0x2000_0008)
extern var GPU_CMD: u32
@mmio(0x2000_000C)
extern var GPU_COLOR: u32

@entry
fn kmain():
    os_print("Booted!\n")
    GPU_COLOR = 0xFF22_C55E
    GPU_CMD = 1
    GPU_CMD = 4
    halt()
"#;
        let prog = parse(src).unwrap();
        let words = compile_fn_to_rv32i(&prog, "kmain").unwrap();
        let mut board = LaptopBoard::new(false);
        board.ram.load_words(0, &words);
        let steps = board.run(10_000);
        assert!(board.cpu.halted);
        assert!(steps > 0);
        assert_eq!(board.serial.output, "Booted!\n");
        assert_eq!(board.gpu.frames_presented, 1);
        assert_eq!(board.gpu.pixel(10, 10), 0xFF22_C55E);
    }
}
