//! Lightweight tree-walk interpreter for running `.thyme` programs directly via `thyme <file.thyme>`.

use crate::rv_codegen::compile_fn_to_rv32i;
use std::collections::HashMap;
use std::fmt;
use std::path::Path;
use thyme_ast::*;
use thyme_emu::asm::{addi, ecall, lui, sb, sw};
use thyme_emu::{LaptopBoard, ThymeGpu};

#[derive(Debug, Clone)]
pub enum Value {
    Unit,
    Int(i128),
    Float(f64),
    Bool(bool),
    Str(String),
    Array(Vec<Value>),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Unit => write!(f, "()"),
            Value::Int(n) => write!(f, "{n}"),
            Value::Float(x) => write!(f, "{x}"),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Str(s) => write!(f, "{s}"),
            Value::Array(items) => {
                write!(f, "[")?;
                for (i, v) in items.iter().enumerate() {
                    if i > 0 { write!(f, ", ")?; }
                    write!(f, "{v}")?;
                }
                write!(f, "]")
            }
        }
    }
}

impl Value {
    fn as_bool(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            Value::Int(n) => *n != 0,
            Value::Float(x) => *x != 0.0,
            Value::Str(s) => !s.is_empty(),
            Value::Array(a) => !a.is_empty(),
            Value::Unit => false,
        }
    }

    fn as_int(&self) -> Result<i128, String> {
        match self {
            Value::Int(n) => Ok(*n),
            Value::Bool(b) => Ok(if *b { 1 } else { 0 }),
            other => Err(format!("expected integer, got {other}")),
        }
    }
}

enum Flow {
    None,
    Return(Value),
}

pub struct Interpreter<'a> {
    program: &'a Program,
    fns: HashMap<String, &'a FnDef>,
    scopes: Vec<HashMap<String, (bool, Value)>>,
    gpu: ThymeGpu,
    board: LaptopBoard,
}

impl<'a> Interpreter<'a> {
    pub fn new(program: &'a Program) -> Self {
        let mut fns = HashMap::new();
        for item in &program.items {
            if let Item::Fn(f) = item {
                fns.insert(f.name.clone(), f);
            }
        }
        Self {
            program,
            fns,
            scopes: vec![HashMap::new()],
            gpu: ThymeGpu::new(320, 200),
            board: LaptopBoard::new(false),
        }
    }

    pub fn has_fn(&self, name: &str) -> bool {
        self.fns.contains_key(name)
    }

    pub fn call_fn(&mut self, name: &str, args: Vec<Value>) -> Result<Value, String> {
        let def = *self
            .fns
            .get(name)
            .ok_or_else(|| format!("undefined function '{name}'"))?;
        if args.len() != def.params.len() {
            return Err(format!(
                "function '{name}' expects {} arg(s), got {}",
                def.params.len(),
                args.len()
            ));
        }
        self.scopes.push(HashMap::new());
        for (p, v) in def.params.iter().zip(args.into_iter()) {
            self.set_local(p.name.clone(), true, v);
        }
        let result = match self.exec_block(&def.body)? {
            Flow::Return(v) => v,
            Flow::None => Value::Unit,
        };
        self.scopes.pop();
        Ok(result)
    }

    fn set_local(&mut self, name: String, mutable: bool, val: Value) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, (mutable, val));
        }
    }

    fn get_var(&self, name: &str) -> Result<Value, String> {
        for scope in self.scopes.iter().rev() {
            if let Some((_, v)) = scope.get(name) {
                return Ok(v.clone());
            }
        }
        Err(format!("undefined variable '{name}'"))
    }

    fn assign_var(&mut self, name: &str, val: Value) -> Result<(), String> {
        for scope in self.scopes.iter_mut().rev() {
            if let Some((mutable, slot)) = scope.get_mut(name) {
                if !*mutable {
                    return Err(format!("cannot reassign immutable variable '{name}' (declare with 'var')"));
                }
                *slot = val;
                return Ok(());
            }
        }
        Err(format!("undefined variable '{name}'"))
    }

    fn exec_block(&mut self, stmts: &[Stmt]) -> Result<Flow, String> {
        for stmt in stmts {
            match self.exec_stmt(stmt)? {
                Flow::None => {}
                ret => return Ok(ret),
            }
        }
        Ok(Flow::None)
    }

    fn exec_stmt(&mut self, stmt: &Stmt) -> Result<Flow, String> {
        match stmt {
            Stmt::Pass(_) => Ok(Flow::None),
            Stmt::Let { mutable, name, value, .. } => {
                let v = self.eval_expr(value)?;
                self.set_local(name.clone(), *mutable, v);
                Ok(Flow::None)
            }
            Stmt::Assign { target, op, value, .. } => {
                let rhs = self.eval_expr(value)?;
                match target {
                    Expr::Ident(name) => {
                        let new_val = if *op == AssignOp::Assign {
                            rhs
                        } else {
                            let cur = self.get_var(name)?;
                            apply_assign_op(*op, cur, rhs)?
                        };
                        self.assign_var(name, new_val)?;
                    }
                    Expr::Index { expr, index } => {
                        if let Expr::Ident(name) = expr.as_ref() {
                            let idx = self.eval_expr(index)?.as_int()? as usize;
                            let cur = self.get_var(name)?;
                            if let Value::Array(mut arr) = cur {
                                if idx >= arr.len() {
                                    return Err(format!("index {idx} out of bounds (len {})", arr.len()));
                                }
                                let new_elem = if *op == AssignOp::Assign {
                                    rhs
                                } else {
                                    apply_assign_op(*op, arr[idx].clone(), rhs)?
                                };
                                arr[idx] = new_elem;
                                self.assign_var(name, Value::Array(arr))?;
                            } else {
                                return Err(format!("'{name}' is not an array"));
                            }
                        } else {
                            return Err("complex indexed assignment not yet supported in interpreter".into());
                        }
                    }
                    _ => return Err("unsupported assignment target in interpreter".into()),
                }
                Ok(Flow::None)
            }
            Stmt::Expr { expr, .. } => {
                self.eval_expr(expr)?;
                Ok(Flow::None)
            }
            Stmt::Return { value, .. } => {
                let v = match value {
                    Some(e) => self.eval_expr(e)?,
                    None => Value::Unit,
                };
                Ok(Flow::Return(v))
            }
            Stmt::If { cond, then_body, elifs, else_body, .. } => {
                if self.eval_expr(cond)?.as_bool() {
                    return self.exec_block(then_body);
                }
                for (ec, eb) in elifs {
                    if self.eval_expr(ec)?.as_bool() {
                        return self.exec_block(eb);
                    }
                }
                if let Some(eb) = else_body {
                    return self.exec_block(eb);
                }
                Ok(Flow::None)
            }
            Stmt::While { cond, body, .. } => {
                while self.eval_expr(cond)?.as_bool() {
                    if let Flow::Return(v) = self.exec_block(body)? {
                        return Ok(Flow::Return(v));
                    }
                }
                Ok(Flow::None)
            }
            Stmt::For { var, iter, body, .. } => {
                match iter {
                    Expr::Binary { left, op: BinOp::Range, right } => {
                        let start = self.eval_expr(left)?.as_int()?;
                        let end = self.eval_expr(right)?.as_int()?;
                        for i in start..end {
                            self.set_local(var.clone(), true, Value::Int(i));
                            if let Flow::Return(v) = self.exec_block(body)? {
                                return Ok(Flow::Return(v));
                            }
                        }
                    }
                    other => {
                        let val = self.eval_expr(other)?;
                        match val {
                            Value::Array(items) => {
                                for item in items {
                                    self.set_local(var.clone(), true, item);
                                    if let Flow::Return(v) = self.exec_block(body)? {
                                        return Ok(Flow::Return(v));
                                    }
                                }
                            }
                            _ => return Err(format!("cannot iterate over {val}")),
                        }
                    }
                }
                Ok(Flow::None)
            }
            Stmt::Match { subject, arms, .. } => {
                let subj = self.eval_expr(subject)?;
                for arm in arms {
                    let matched = match &arm.pattern {
                        Expr::Wildcard => true,
                        pat => values_equal(&subj, &self.eval_expr(pat)?),
                    };
                    if matched {
                        return self.exec_block(&arm.body);
                    }
                }
                Ok(Flow::None)
            }
        }
    }

    fn eval_expr(&mut self, expr: &Expr) -> Result<Value, String> {
        match expr {
            Expr::Int(n) => Ok(Value::Int(*n as i128)),
            Expr::Float(x) => Ok(Value::Float(*x)),
            Expr::Bool(b) => Ok(Value::Bool(*b)),
            Expr::Str(s) => Ok(Value::Str(s.clone())),
            Expr::Wildcard => Ok(Value::Unit),
            Expr::Ident(name) => self.get_var(name),
            Expr::Array(elems) => {
                let mut out = Vec::with_capacity(elems.len());
                for e in elems {
                    out.push(self.eval_expr(e)?);
                }
                Ok(Value::Array(out))
            }
            Expr::ArrayRepeat { value, count } => {
                let v = self.eval_expr(value)?;
                let n = self.eval_expr(count)?.as_int()? as usize;
                Ok(Value::Array(vec![v; n]))
            }
            Expr::Unary { op, expr } => {
                let v = self.eval_expr(expr)?;
                match op {
                    UnOp::Neg => match v {
                        Value::Int(n) => Ok(Value::Int(-n)),
                        Value::Float(x) => Ok(Value::Float(-x)),
                        other => Err(format!("cannot negate {other}")),
                    },
                    UnOp::Not => Ok(Value::Bool(!v.as_bool())),
                    UnOp::BitNot => Ok(Value::Int(!v.as_int()?)),
                }
            }
            Expr::Binary { left, op, right } => {
                if *op == BinOp::And {
                    let l = self.eval_expr(left)?;
                    return Ok(Value::Bool(l.as_bool() && self.eval_expr(right)?.as_bool()));
                }
                if *op == BinOp::Or {
                    let l = self.eval_expr(left)?;
                    return Ok(Value::Bool(l.as_bool() || self.eval_expr(right)?.as_bool()));
                }
                let l = self.eval_expr(left)?;
                let r = self.eval_expr(right)?;
                eval_binary(*op, l, r)
            }
            Expr::Index { expr, index } => {
                let arr = self.eval_expr(expr)?;
                let idx = self.eval_expr(index)?.as_int()? as usize;
                match arr {
                    Value::Array(items) => items
                        .get(idx)
                        .cloned()
                        .ok_or_else(|| format!("index {idx} out of bounds (len {})", items.len())),
                    other => Err(format!("cannot index {other}")),
                }
            }
            Expr::BitSlice { expr, hi, lo } => {
                let val = self.eval_expr(expr)?.as_int()? as u128;
                let h = self.eval_expr(hi)?.as_int()? as u32;
                let l = self.eval_expr(lo)?.as_int()? as u32;
                if h < l || h >= 128 {
                    return Err(format!("invalid bit slice [{h}:{l}]"));
                }
                let width = h - l + 1;
                let mask = if width == 128 { u128::MAX } else { (1u128 << width) - 1 };
                Ok(Value::Int(((val >> l) & mask) as i128))
            }
            Expr::Field { expr, name } => {
                Err(format!("field access '.{name}' on {:?} not yet supported in script runner", expr))
            }
            Expr::Call { callee, args } => {
                let mut vals = Vec::with_capacity(args.len());
                for a in args {
                    vals.push(self.eval_expr(&a.value)?);
                }
                if let Expr::Ident(name) = callee.as_ref() {
                    match name.as_str() {
                        "print" => {
                            let line = vals
                                .iter()
                                .map(|v| v.to_string())
                                .collect::<Vec<_>>()
                                .join(" ");
                            println!("{line}");
                            return Ok(Value::Unit);
                        }
                        "len" => {
                            return match vals.first() {
                                Some(Value::Array(a)) => Ok(Value::Int(a.len() as i128)),
                                Some(Value::Str(s)) => Ok(Value::Int(s.len() as i128)),
                                other => Err(format!("len() unsupported for {other:?}")),
                            };
                        }
                        "hex" => {
                            let n = vals.first().ok_or("hex() expects 1 argument")?.as_int()?;
                            return Ok(Value::Str(format!("0x{n:x}")));
                        }
                        "bin" => {
                            let n = vals.first().ok_or("bin() expects 1 argument")?.as_int()?;
                            return Ok(Value::Str(format!("0b{n:b}")));
                        }
                        "gpu_init" => {
                            if vals.len() != 2 {
                                return Err("gpu_init(width, height) expects 2 arguments".into());
                            }
                            let w = vals[0].as_int()? as u32;
                            let h = vals[1].as_int()? as u32;
                            if w == 0 || h == 0 {
                                return Err("gpu_init dimensions must be > 0".into());
                            }
                            self.gpu = ThymeGpu::new(w, h);
                            return Ok(Value::Unit);
                        }
                        "gpu_clear" => {
                            let c = vals.first().ok_or("gpu_clear(color) expects 1 argument")?.as_int()? as u32;
                            self.gpu.clear(c);
                            return Ok(Value::Unit);
                        }
                        "gpu_rect" => {
                            if vals.len() != 5 {
                                return Err("gpu_rect(x, y, w, h, color) expects 5 arguments".into());
                            }
                            let x = vals[0].as_int()? as u32;
                            let y = vals[1].as_int()? as u32;
                            let w = vals[2].as_int()? as u32;
                            let h = vals[3].as_int()? as u32;
                            let c = vals[4].as_int()? as u32;
                            self.gpu.draw_rect_2d(x, y, w, h, c);
                            return Ok(Value::Unit);
                        }
                        "gpu_tri3d" => {
                            if vals.len() != 12 {
                                return Err(
                                    "gpu_tri3d(x0,y0,z0, x1,y1,z1, x2,y2,z2, c0,c1,c2) expects 12 arguments".into(),
                                );
                            }
                            let v0 = [vals[0].as_int()? as i32, vals[1].as_int()? as i32, vals[2].as_int()? as i32];
                            let v1 = [vals[3].as_int()? as i32, vals[4].as_int()? as i32, vals[5].as_int()? as i32];
                            let v2 = [vals[6].as_int()? as i32, vals[7].as_int()? as i32, vals[8].as_int()? as i32];
                            let c0 = vals[9].as_int()? as u32;
                            let c1 = vals[10].as_int()? as u32;
                            let c2 = vals[11].as_int()? as u32;
                            self.gpu.draw_tri_3d(v0, v1, v2, c0, c1, c2);
                            return Ok(Value::Unit);
                        }
                        "gpu_save" => {
                            let path = match vals.first() {
                                Some(Value::Str(s)) => s.clone(),
                                _ => return Err("gpu_save(path) expects a string path".into()),
                            };
                            self.gpu
                                .save_ppm(Path::new(&path))
                                .map_err(|e| format!("gpu_save('{path}') failed: {e}"))?;
                            return Ok(Value::Unit);
                        }
                        // --- Motherboard + RISC-V CPU + OS built-ins ---
                        "board_init" => {
                            self.board = LaptopBoard::new(false);
                            return Ok(Value::Unit);
                        }
                        "board_load_u32" => {
                            if vals.len() != 2 {
                                return Err("board_load_u32(addr, word) expects 2 arguments".into());
                            }
                            let addr = vals[0].as_int()? as usize;
                            let word = vals[1].as_int()? as u32;
                            self.board.ram.load_words(addr, &[word]);
                            return Ok(Value::Unit);
                        }
                        "board_run" => {
                            let max_steps = vals.first().ok_or("board_run(max_steps) expects 1 argument")?.as_int()? as usize;
                            let steps = self.board.run(max_steps);
                            return Ok(Value::Int(steps as i128));
                        }
                        "board_serial" => {
                            return Ok(Value::Str(self.board.serial.output.clone()));
                        }
                        "board_reg" => {
                            let idx = vals.first().ok_or("board_reg(idx) expects 1 argument")?.as_int()? as usize;
                            if idx >= 32 {
                                return Err("RV32I register index must be 0..31".into());
                            }
                            return Ok(Value::Int(self.board.cpu.x[idx] as i128));
                        }
                        "board_pc" => {
                            return Ok(Value::Int(self.board.cpu.pc as i128));
                        }
                        "board_halted" => {
                            return Ok(Value::Bool(self.board.cpu.halted));
                        }
                        "board_save_gpu" => {
                            let path = match vals.first() {
                                Some(Value::Str(s)) => s.clone(),
                                _ => return Err("board_save_gpu(path) expects a string path".into()),
                            };
                            self.board
                                .gpu
                                .save_ppm(Path::new(&path))
                                .map_err(|e| format!("board_save_gpu('{path}') failed: {e}"))?;
                            return Ok(Value::Unit);
                        }
                        "board_boot_fn" => {
                            if vals.is_empty() || vals.len() > 2 {
                                return Err("board_boot_fn(fn_name, [max_steps]) expects 1 or 2 arguments".into());
                            }
                            let fn_name = match &vals[0] {
                                Value::Str(s) => s.clone(),
                                _ => return Err("board_boot_fn(fn_name) expects a string function name".into()),
                            };
                            let max_steps = if vals.len() == 2 {
                                vals[1].as_int()? as usize
                            } else {
                                100_000
                            };
                            let words = compile_fn_to_rv32i(self.program, &fn_name)?;
                            self.board = LaptopBoard::new(false);
                            self.board.ram.load_words(0, &words);
                            let steps = self.board.run(max_steps);
                            return Ok(Value::Int(steps as i128));
                        }
                        // --- RV32I assembler helpers ---
                        "rv_lui" => {
                            if vals.len() != 2 { return Err("rv_lui(rd, imm) expects 2 args".into()); }
                            return Ok(Value::Int(lui(vals[0].as_int()? as u32, vals[1].as_int()? as u32) as i128));
                        }
                        "rv_addi" => {
                            if vals.len() != 3 { return Err("rv_addi(rd, rs1, imm) expects 3 args".into()); }
                            return Ok(Value::Int(addi(vals[0].as_int()? as u32, vals[1].as_int()? as u32, vals[2].as_int()? as i32) as i128));
                        }
                        "rv_sb" => {
                            if vals.len() != 3 { return Err("rv_sb(rs1, rs2, off) expects 3 args".into()); }
                            return Ok(Value::Int(sb(vals[0].as_int()? as u32, vals[1].as_int()? as u32, vals[2].as_int()? as i32) as i128));
                        }
                        "rv_sw" => {
                            if vals.len() != 3 { return Err("rv_sw(rs1, rs2, off) expects 3 args".into()); }
                            return Ok(Value::Int(sw(vals[0].as_int()? as u32, vals[1].as_int()? as u32, vals[2].as_int()? as i32) as i128));
                        }
                        "rv_ecall" => {
                            return Ok(Value::Int(ecall() as i128));
                        }
                        _ => return self.call_fn(name, vals),
                    }
                }
                Err("unsupported call target in interpreter".into())
            }
        }
    }
}

fn values_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Float(x), Value::Float(y)) => x == y,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::Unit, Value::Unit) => true,
        _ => false,
    }
}

fn apply_assign_op(op: AssignOp, cur: Value, rhs: Value) -> Result<Value, String> {
    match op {
        AssignOp::Assign => Ok(rhs),
        AssignOp::AddAssign => eval_binary(BinOp::Add, cur, rhs),
        AssignOp::SubAssign => eval_binary(BinOp::Sub, cur, rhs),
        AssignOp::MulAssign => eval_binary(BinOp::Mul, cur, rhs),
        AssignOp::BitAndAssign => eval_binary(BinOp::BitAnd, cur, rhs),
        AssignOp::BitOrAssign => eval_binary(BinOp::BitOr, cur, rhs),
        AssignOp::BitXorAssign => eval_binary(BinOp::BitXor, cur, rhs),
    }
}

fn eval_binary(op: BinOp, l: Value, r: Value) -> Result<Value, String> {
    match (op, l, r) {
        (BinOp::Add, Value::Str(a), Value::Str(b)) => Ok(Value::Str(format!("{a}{b}"))),
        (BinOp::Add, Value::Float(a), Value::Float(b)) => Ok(Value::Float(a + b)),
        (BinOp::Sub, Value::Float(a), Value::Float(b)) => Ok(Value::Float(a - b)),
        (BinOp::Mul, Value::Float(a), Value::Float(b)) => Ok(Value::Float(a * b)),
        (BinOp::Div, Value::Float(a), Value::Float(b)) => Ok(Value::Float(a / b)),
        (BinOp::Add, Value::Int(a), Value::Int(b)) => Ok(Value::Int(a.wrapping_add(b))),
        (BinOp::Sub, Value::Int(a), Value::Int(b)) => Ok(Value::Int(a.wrapping_sub(b))),
        (BinOp::Mul, Value::Int(a), Value::Int(b)) => Ok(Value::Int(a.wrapping_mul(b))),
        (BinOp::Div, Value::Int(a), Value::Int(b)) => {
            if b == 0 { Err("division by zero".into()) } else { Ok(Value::Int(a / b)) }
        }
        (BinOp::Mod, Value::Int(a), Value::Int(b)) => {
            if b == 0 { Err("modulo by zero".into()) } else { Ok(Value::Int(a % b)) }
        }
        (BinOp::BitAnd, Value::Int(a), Value::Int(b)) => Ok(Value::Int(a & b)),
        (BinOp::BitOr, Value::Int(a), Value::Int(b)) => Ok(Value::Int(a | b)),
        (BinOp::BitXor, Value::Int(a), Value::Int(b)) => Ok(Value::Int(a ^ b)),
        (BinOp::Shl, Value::Int(a), Value::Int(b)) => Ok(Value::Int(a << (b as u32 & 127))),
        (BinOp::Shr, Value::Int(a), Value::Int(b)) => Ok(Value::Int(a >> (b as u32 & 127))),
        (BinOp::Eq, a, b) => Ok(Value::Bool(values_equal(&a, &b))),
        (BinOp::Ne, a, b) => Ok(Value::Bool(!values_equal(&a, &b))),
        (BinOp::Lt, Value::Int(a), Value::Int(b)) => Ok(Value::Bool(a < b)),
        (BinOp::Le, Value::Int(a), Value::Int(b)) => Ok(Value::Bool(a <= b)),
        (BinOp::Gt, Value::Int(a), Value::Int(b)) => Ok(Value::Bool(a > b)),
        (BinOp::Ge, Value::Int(a), Value::Int(b)) => Ok(Value::Bool(a >= b)),
        (BinOp::Lt, Value::Float(a), Value::Float(b)) => Ok(Value::Bool(a < b)),
        (BinOp::Le, Value::Float(a), Value::Float(b)) => Ok(Value::Bool(a <= b)),
        (BinOp::Gt, Value::Float(a), Value::Float(b)) => Ok(Value::Bool(a > b)),
        (BinOp::Ge, Value::Float(a), Value::Float(b)) => Ok(Value::Bool(a >= b)),
        (op, l, r) => Err(format!("unsupported operation {op:?} on {l} and {r}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thyme_parser::parse;

    #[test]
    fn executes_bitslice_and_functions() {
        let src = r#"
fn get_opcode(instr):
    return instr[6:0]

fn main():
    let x = get_opcode(0x0000_0093)
    return x
"#;
        let prog = parse(src).unwrap();
        let mut interp = Interpreter::new(&prog);
        let res = interp.call_fn("main", vec![]).unwrap();
        assert!(matches!(res, Value::Int(0x13)));
    }
}
