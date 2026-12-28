//! Recursive-descent parser for Thyme.

use std::fmt;
use thyme_ast::*;
use thyme_lexer::{tokenize, Token, TokenKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
    pub span: Span,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}:{}] parse error: {}", self.span.line, self.span.col, self.message)
    }
}

impl std::error::Error for ParseError {}

pub fn parse(source: &str) -> Result<Program, String> {
    let tokens = tokenize(source).map_err(|e| e.to_string())?;
    let mut parser = Parser { tokens, pos: 0 };
    parser.parse_program().map_err(|e| e.to_string())
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        self.tokens.get(self.pos).unwrap_or_else(|| self.tokens.last().unwrap())
    }

    fn peek_kind(&self) -> &TokenKind {
        &self.peek().kind
    }

    fn peek_ahead(&self, offset: usize) -> Option<&TokenKind> {
        self.tokens.get(self.pos + offset).map(|t| &t.kind)
    }

    fn span(&self) -> Span {
        let s = self.peek().span;
        Span::new(s.line, s.col)
    }

    fn advance(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.pos < self.tokens.len() - 1 {
            self.pos += 1;
        }
        tok
    }

    fn eat(&mut self, expected: &TokenKind) -> bool {
        if self.peek_kind() == expected {
            self.advance();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, expected: TokenKind, label: &str) -> Result<Token, ParseError> {
        if *self.peek_kind() == expected {
            Ok(self.advance())
        } else {
            Err(ParseError {
                message: format!("expected {label}, got {:?}", self.peek_kind()),
                span: self.span(),
            })
        }
    }

    fn expect_ident(&mut self, label: &str) -> Result<String, ParseError> {
        let tok = self.advance();
        if let Some(name) = contextual_ident(tok.kind.clone()) {
            Ok(name)
        } else {
            Err(ParseError {
                message: format!("expected {label}, got {:?}", tok.kind),
                span: Span::new(tok.span.line, tok.span.col),
            })
        }
    }

    fn skip_newlines(&mut self) {
        while self.eat(&TokenKind::Newline) {}
    }

    fn parse_program(&mut self) -> Result<Program, ParseError> {
        let mut items = Vec::new();
        self.skip_newlines();
        while !matches!(self.peek_kind(), TokenKind::Eof) {
            let attrs = self.parse_attributes()?;
            let item = match self.peek_kind() {
                TokenKind::Fn => Item::Fn(self.parse_fn(attrs)?),
                TokenKind::Extern => Item::ExternVar(self.parse_extern_var(attrs)?),
                TokenKind::Cpu => Item::Cpu(self.parse_hw(TokenKind::Cpu)?),
                TokenKind::Gpu => Item::Gpu(self.parse_hw(TokenKind::Gpu)?),
                TokenKind::Device => Item::Device(self.parse_hw(TokenKind::Device)?),
                TokenKind::Board => Item::Board(self.parse_board()?),
                other => {
                    return Err(ParseError {
                        message: format!("unexpected top-level token {other:?}"),
                        span: self.span(),
                    });
                }
            };
            items.push(item);
            self.skip_newlines();
        }
        Ok(Program { items })
    }

    fn parse_attributes(&mut self) -> Result<Vec<Attribute>, ParseError> {
        let mut attrs = Vec::new();
        while self.eat(&TokenKind::At) {
            let span = self.span();
            let name = self.expect_ident("attribute name")?;
            let mut args = Vec::new();
            if self.eat(&TokenKind::LParen) {
                while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
                    args.push(self.parse_expr()?);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(TokenKind::RParen, "')'")?;
            }
            self.skip_newlines();
            attrs.push(Attribute { name, args, span });
        }
        Ok(attrs)
    }

    fn parse_extern_var(&mut self, attrs: Vec<Attribute>) -> Result<ExternVarDef, ParseError> {
        let span = self.span();
        self.expect(TokenKind::Extern, "'extern'")?;
        self.expect(TokenKind::Var, "'var'")?;
        let name = self.expect_ident("variable name")?;
        self.expect(TokenKind::Colon, "':'")?;
        let ty = self.parse_type()?;
        self.eat(&TokenKind::Newline);
        Ok(ExternVarDef { attrs, name, ty, span })
    }

    fn parse_fn(&mut self, attrs: Vec<Attribute>) -> Result<FnDef, ParseError> {
        let span = self.span();
        self.expect(TokenKind::Fn, "'fn'")?;
        let name = self.expect_ident("function name")?;
        let params = self.parse_params()?;
        let ret_ty = if self.eat(&TokenKind::Arrow) {
            Some(self.parse_type()?)
        } else {
            None
        };
        self.expect(TokenKind::Colon, "':'")?;
        let body = self.parse_block()?;
        Ok(FnDef { attrs, name, params, ret_ty, body, span })
    }

    fn parse_params(&mut self) -> Result<Vec<Param>, ParseError> {
        self.expect(TokenKind::LParen, "'('")?;
        let mut params = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
            let span = self.span();
            let name = self.expect_ident("parameter name")?;
            let ty = if self.eat(&TokenKind::Colon) {
                Some(self.parse_type()?)
            } else {
                None
            };
            params.push(Param { name, ty, span });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(TokenKind::RParen, "')'")?;
        Ok(params)
    }

    fn parse_hw(&mut self, kw: TokenKind) -> Result<HwDef, ParseError> {
        let span = self.span();
        self.expect(kw, "hardware keyword")?;
        let name = self.expect_ident("hardware block name")?;
        self.expect(TokenKind::Colon, "':'")?;
        self.expect(TokenKind::Newline, "newline")?;
        self.expect(TokenKind::Indent, "indented block")?;

        let mut members = Vec::new();
        self.skip_newlines();
        while !matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
            let mspan = self.span();
            match self.peek_kind() {
                TokenKind::Reg => {
                    self.advance();
                    let rname = self.expect_ident("register name")?;
                    let ty = if self.eat(&TokenKind::Colon) { Some(self.parse_type()?) } else { None };
                    let init = if self.eat(&TokenKind::Eq) { Some(self.parse_expr()?) } else { None };
                    self.eat(&TokenKind::Newline);
                    members.push(HwMember::Reg { name: rname, ty, init, span: mspan });
                }
                TokenKind::Mem => {
                    self.advance();
                    let mname = self.expect_ident("memory name")?;
                    self.expect(TokenKind::Colon, "':'")?;
                    let ty = self.parse_type()?;
                    self.eat(&TokenKind::Newline);
                    members.push(HwMember::Mem { name: mname, ty, span: mspan });
                }
                TokenKind::Bus => {
                    self.advance();
                    let bname = self.expect_ident("bus name")?;
                    self.expect(TokenKind::Colon, "':'")?;
                    let ty = self.parse_type()?;
                    self.eat(&TokenKind::Newline);
                    members.push(HwMember::Bus { name: bname, ty, span: mspan });
                }
                TokenKind::Step => {
                    self.advance();
                    let params = self.parse_params()?;
                    self.expect(TokenKind::Colon, "':'")?;
                    let body = self.parse_block()?;
                    members.push(HwMember::Step { params, body, span: mspan });
                }
                TokenKind::On => {
                    self.advance();
                    let event = self.expect_ident("'read' or 'write'")?;
                    let params = self.parse_params()?;
                    self.expect(TokenKind::Colon, "':'")?;
                    let body = self.parse_block()?;
                    match event.as_str() {
                        "read" => members.push(HwMember::OnRead { params, body, span: mspan }),
                        "write" => members.push(HwMember::OnWrite { params, body, span: mspan }),
                        other => {
                            return Err(ParseError {
                                message: format!("unknown 'on' event '{other}' (expected 'read' or 'write')"),
                                span: mspan,
                            });
                        }
                    }
                }
                TokenKind::Fn => {
                    members.push(HwMember::Method(self.parse_fn(Vec::new())?));
                }
                TokenKind::Pass => {
                    self.advance();
                    self.eat(&TokenKind::Newline);
                }
                other => {
                    return Err(ParseError {
                        message: format!("unexpected token {other:?} inside hardware block"),
                        span: mspan,
                    });
                }
            }
            self.skip_newlines();
        }
        self.expect(TokenKind::Dedent, "dedent")?;
        Ok(HwDef { name, members, span })
    }

    fn parse_board(&mut self) -> Result<BoardDef, ParseError> {
        let span = self.span();
        self.expect(TokenKind::Board, "'board'")?;
        let name = self.expect_ident("board name")?;
        self.expect(TokenKind::Colon, "':'")?;
        self.expect(TokenKind::Newline, "newline")?;
        self.expect(TokenKind::Indent, "indented block")?;

        let mut fields = Vec::new();
        let mut maps = Vec::new();
        self.skip_newlines();
        while !matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
            let fspan = self.span();
            if self.eat(&TokenKind::Map) {
                let target_bus = self.parse_expr()?;
                self.expect(TokenKind::Colon, "':'")?;
                self.expect(TokenKind::Newline, "newline")?;
                self.expect(TokenKind::Indent, "indented map block")?;
                let mut entries = Vec::new();
                self.skip_newlines();
                while !matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
                    let espan = self.span();
                    let start = self.parse_bitwise()?;
                    self.expect(TokenKind::DotDot, "'..'")?;
                    let end = self.parse_bitwise()?;
                    self.expect(TokenKind::FatArrow, "'=>'")?;
                    let device = self.expect_ident("device name")?;
                    self.eat(&TokenKind::Newline);
                    entries.push(MapEntry { start, end, device, span: espan });
                    self.skip_newlines();
                }
                self.expect(TokenKind::Dedent, "dedent")?;
                maps.push(MemoryMap { target_bus, entries, span: fspan });
            } else {
                let fname = self.expect_ident("component name")?;
                self.expect(TokenKind::Colon, "':'")?;
                let ty = self.parse_type()?;
                let args = if self.eat(&TokenKind::LParen) {
                    self.parse_args()?
                } else {
                    Vec::new()
                };
                self.eat(&TokenKind::Newline);
                fields.push(BoardField { name: fname, ty, args, span: fspan });
            }
            self.skip_newlines();
        }
        self.expect(TokenKind::Dedent, "dedent")?;
        Ok(BoardDef { name, fields, maps, span })
    }

    fn parse_type(&mut self) -> Result<Type, ParseError> {
        if self.eat(&TokenKind::LBracket) {
            let elem = self.parse_type()?;
            self.expect(TokenKind::Semicolon, "';'")?;
            let len = self.parse_expr()?;
            self.expect(TokenKind::RBracket, "']'")?;
            Ok(Type::Array { elem: Box::new(elem), len: Box::new(len) })
        } else {
            Ok(Type::Named(self.expect_ident("type name")?))
        }
    }

    fn parse_block(&mut self) -> Result<Vec<Stmt>, ParseError> {
        if !matches!(self.peek_kind(), TokenKind::Newline) {
            // Single-line suite (e.g., `0x01 => self.x = 1`)
            let stmt = self.parse_stmt()?;
            return Ok(vec![stmt]);
        }
        self.expect(TokenKind::Newline, "newline")?;
        self.expect(TokenKind::Indent, "indented block")?;
        let mut stmts = Vec::new();
        self.skip_newlines();
        while !matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
            stmts.push(self.parse_stmt()?);
            self.skip_newlines();
        }
        self.expect(TokenKind::Dedent, "dedent")?;
        Ok(stmts)
    }

    fn parse_stmt(&mut self) -> Result<Stmt, ParseError> {
        let span = self.span();
        match self.peek_kind() {
            TokenKind::Let | TokenKind::Var => {
                let mutable = matches!(self.advance().kind, TokenKind::Var);
                let name = self.expect_ident("variable name")?;
                let ty = if self.eat(&TokenKind::Colon) { Some(self.parse_type()?) } else { None };
                self.expect(TokenKind::Eq, "'='")?;
                let value = self.parse_expr()?;
                self.eat(&TokenKind::Newline);
                Ok(Stmt::Let { mutable, name, ty, value, span })
            }
            TokenKind::Return => {
                self.advance();
                let value = if matches!(self.peek_kind(), TokenKind::Newline | TokenKind::Dedent | TokenKind::Eof) {
                    None
                } else {
                    Some(self.parse_expr()?)
                };
                self.eat(&TokenKind::Newline);
                Ok(Stmt::Return { value, span })
            }
            TokenKind::Pass => {
                self.advance();
                self.eat(&TokenKind::Newline);
                Ok(Stmt::Pass(span))
            }
            TokenKind::If => {
                self.advance();
                let cond = self.parse_expr()?;
                self.expect(TokenKind::Colon, "':'")?;
                let then_body = self.parse_block()?;
                let mut elifs = Vec::new();
                while self.eat(&TokenKind::Elif) {
                    let econd = self.parse_expr()?;
                    self.expect(TokenKind::Colon, "':'")?;
                    let ebody = self.parse_block()?;
                    elifs.push((econd, ebody));
                }
                let else_body = if self.eat(&TokenKind::Else) {
                    self.expect(TokenKind::Colon, "':'")?;
                    Some(self.parse_block()?)
                } else {
                    None
                };
                Ok(Stmt::If { cond, then_body, elifs, else_body, span })
            }
            TokenKind::While => {
                self.advance();
                let cond = self.parse_expr()?;
                self.expect(TokenKind::Colon, "':'")?;
                let body = self.parse_block()?;
                Ok(Stmt::While { cond, body, span })
            }
            TokenKind::For => {
                self.advance();
                let var = self.expect_ident("loop variable")?;
                self.expect(TokenKind::In, "'in'")?;
                let iter = self.parse_expr()?;
                self.expect(TokenKind::Colon, "':'")?;
                let body = self.parse_block()?;
                Ok(Stmt::For { var, iter, body, span })
            }
            TokenKind::Match => {
                self.advance();
                let subject = self.parse_expr()?;
                self.expect(TokenKind::Colon, "':'")?;
                self.expect(TokenKind::Newline, "newline")?;
                self.expect(TokenKind::Indent, "indented match block")?;
                let mut arms = Vec::new();
                self.skip_newlines();
                while !matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
                    let aspan = self.span();
                    let pattern = self.parse_expr()?;
                    self.expect(TokenKind::FatArrow, "'=>'")?;
                    let body = self.parse_block()?;
                    arms.push(MatchArm { pattern, body, span: aspan });
                    self.skip_newlines();
                }
                self.expect(TokenKind::Dedent, "dedent")?;
                Ok(Stmt::Match { subject, arms, span })
            }
            _ => {
                let expr = self.parse_expr()?;
                let assign_op = match self.peek_kind() {
                    TokenKind::Eq => Some(AssignOp::Assign),
                    TokenKind::PlusEq => Some(AssignOp::AddAssign),
                    TokenKind::MinusEq => Some(AssignOp::SubAssign),
                    TokenKind::StarEq => Some(AssignOp::MulAssign),
                    TokenKind::AmpEq => Some(AssignOp::BitAndAssign),
                    TokenKind::PipeEq => Some(AssignOp::BitOrAssign),
                    TokenKind::CaretEq => Some(AssignOp::BitXorAssign),
                    _ => None,
                };
                if let Some(op) = assign_op {
                    self.advance();
                    let value = self.parse_expr()?;
                    self.eat(&TokenKind::Newline);
                    Ok(Stmt::Assign { target: expr, op, value, span })
                } else {
                    self.eat(&TokenKind::Newline);
                    Ok(Stmt::Expr { expr, span })
                }
            }
        }
    }

    fn parse_args(&mut self) -> Result<Vec<Arg>, ParseError> {
        let mut args = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
            let name = if matches!(self.peek_kind(), TokenKind::Ident(_))
                && matches!(self.peek_ahead(1), Some(TokenKind::Eq))
            {
                let n = self.expect_ident("argument name")?;
                self.advance(); // '='
                Some(n)
            } else {
                None
            };
            let value = self.parse_expr()?;
            args.push(Arg { name, value });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(TokenKind::RParen, "')'")?;
        Ok(args)
    }

    fn parse_expr(&mut self) -> Result<Expr, ParseError> {
        self.parse_range()
    }

    fn parse_range(&mut self) -> Result<Expr, ParseError> {
        let left = self.parse_or()?;
        if self.eat(&TokenKind::DotDot) {
            let right = self.parse_or()?;
            Ok(Expr::Binary { left: Box::new(left), op: BinOp::Range, right: Box::new(right) })
        } else {
            Ok(left)
        }
    }

    fn parse_or(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_and()?;
        while self.eat(&TokenKind::Or) {
            let right = self.parse_and()?;
            expr = Expr::Binary { left: Box::new(expr), op: BinOp::Or, right: Box::new(right) };
        }
        Ok(expr)
    }

    fn parse_and(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_cmp()?;
        while self.eat(&TokenKind::And) {
            let right = self.parse_cmp()?;
            expr = Expr::Binary { left: Box::new(expr), op: BinOp::And, right: Box::new(right) };
        }
        Ok(expr)
    }

    fn parse_cmp(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_bitwise()?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::EqEq => BinOp::Eq,
                TokenKind::BangEq => BinOp::Ne,
                TokenKind::Lt => BinOp::Lt,
                TokenKind::Le => BinOp::Le,
                TokenKind::Gt => BinOp::Gt,
                TokenKind::Ge => BinOp::Ge,
                _ => break,
            };
            self.advance();
            let right = self.parse_bitwise()?;
            expr = Expr::Binary { left: Box::new(expr), op, right: Box::new(right) };
        }
        Ok(expr)
    }

    fn parse_bitwise(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_shift()?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::Pipe => BinOp::BitOr,
                TokenKind::Caret => BinOp::BitXor,
                TokenKind::Amp => BinOp::BitAnd,
                _ => break,
            };
            self.advance();
            let right = self.parse_shift()?;
            expr = Expr::Binary { left: Box::new(expr), op, right: Box::new(right) };
        }
        Ok(expr)
    }

    fn parse_shift(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_add()?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::Shl => BinOp::Shl,
                TokenKind::Shr => BinOp::Shr,
                _ => break,
            };
            self.advance();
            let right = self.parse_add()?;
            expr = Expr::Binary { left: Box::new(expr), op, right: Box::new(right) };
        }
        Ok(expr)
    }

    fn parse_add(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_mul()?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::Plus => BinOp::Add,
                TokenKind::Minus => BinOp::Sub,
                _ => break,
            };
            self.advance();
            let right = self.parse_mul()?;
            expr = Expr::Binary { left: Box::new(expr), op, right: Box::new(right) };
        }
        Ok(expr)
    }

    fn parse_mul(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_unary()?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::Star => BinOp::Mul,
                TokenKind::Slash => BinOp::Div,
                TokenKind::Percent => BinOp::Mod,
                _ => break,
            };
            self.advance();
            let right = self.parse_unary()?;
            expr = Expr::Binary { left: Box::new(expr), op, right: Box::new(right) };
        }
        Ok(expr)
    }

    fn parse_unary(&mut self) -> Result<Expr, ParseError> {
        match self.peek_kind() {
            TokenKind::Minus => {
                self.advance();
                Ok(Expr::Unary { op: UnOp::Neg, expr: Box::new(self.parse_unary()?) })
            }
            TokenKind::Not => {
                self.advance();
                Ok(Expr::Unary { op: UnOp::Not, expr: Box::new(self.parse_unary()?) })
            }
            TokenKind::Tilde => {
                self.advance();
                Ok(Expr::Unary { op: UnOp::BitNot, expr: Box::new(self.parse_unary()?) })
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_primary()?;
        loop {
            if self.eat(&TokenKind::Dot) {
                let name = self.expect_ident("field or method name")?;
                expr = Expr::Field { expr: Box::new(expr), name };
            } else if self.eat(&TokenKind::LParen) {
                let args = self.parse_args()?;
                expr = Expr::Call { callee: Box::new(expr), args };
            } else if self.eat(&TokenKind::LBracket) {
                let first = self.parse_expr()?;
                if self.eat(&TokenKind::Colon) {
                    let lo = self.parse_expr()?;
                    self.expect(TokenKind::RBracket, "']'")?;
                    expr = Expr::BitSlice {
                        expr: Box::new(expr),
                        hi: Box::new(first),
                        lo: Box::new(lo),
                    };
                } else {
                    self.expect(TokenKind::RBracket, "']'")?;
                    expr = Expr::Index { expr: Box::new(expr), index: Box::new(first) };
                }
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, ParseError> {
        let tok = self.advance();
        match tok.kind {
            TokenKind::Int(v) => Ok(Expr::Int(v)),
            TokenKind::Float(v) => Ok(Expr::Float(v)),
            TokenKind::Str(s) => Ok(Expr::Str(s)),
            TokenKind::True => Ok(Expr::Bool(true)),
            TokenKind::False => Ok(Expr::Bool(false)),
            TokenKind::Ident(name) if name == "_" => Ok(Expr::Wildcard),
            other => {
                if let Some(name) = contextual_ident(other.clone()) {
                    return Ok(Expr::Ident(name));
                }
                match other {
            TokenKind::LParen => {
                let inner = self.parse_expr()?;
                self.expect(TokenKind::RParen, "')'")?;
                Ok(inner)
            }
            TokenKind::LBracket => {
                if self.eat(&TokenKind::RBracket) {
                    return Ok(Expr::Array(Vec::new()));
                }
                let first = self.parse_expr()?;
                if self.eat(&TokenKind::Semicolon) {
                    let count = self.parse_expr()?;
                    self.expect(TokenKind::RBracket, "']'")?;
                    return Ok(Expr::ArrayRepeat { value: Box::new(first), count: Box::new(count) });
                }
                let mut elems = vec![first];
                while self.eat(&TokenKind::Comma) {
                    if matches!(self.peek_kind(), TokenKind::RBracket) {
                        break;
                    }
                    elems.push(self.parse_expr()?);
                }
                self.expect(TokenKind::RBracket, "']'")?;
                Ok(Expr::Array(elems))
            }
            other => Err(ParseError {
                message: format!("expected expression, got {other:?}"),
                span: Span::new(tok.span.line, tok.span.col),
            }),
                }
            }
        }
    }
}

fn contextual_ident(kind: TokenKind) -> Option<String> {
    match kind {
        TokenKind::Ident(name) => Some(name),
        TokenKind::Cpu => Some("cpu".into()),
        TokenKind::Gpu => Some("gpu".into()),
        TokenKind::Device => Some("device".into()),
        TokenKind::Board => Some("board".into()),
        TokenKind::Bus => Some("bus".into()),
        TokenKind::Reg => Some("reg".into()),
        TokenKind::Mem => Some("mem".into()),
        TokenKind::Map => Some("map".into()),
        TokenKind::Step => Some("step".into()),
        TokenKind::On => Some("on".into()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_riscv_pc_definition() {
        let src = r#"
cpu RiscV32:
    reg pc: u32 = 0
    reg x: [u32; 32] = [0; 32]
    bus mem: MemoryBus

    step(self):
        let instr = self.mem.read_u32(self.pc)
        let opcode = instr[6:0]
        match opcode:
            0x13 => self.pc += 4
            _    => self.pc += 4

board LaptopBoard:
    cpu: RiscV32
    ram: Ram(size = 16MiB)
    gpu: ThymeGPU

    map cpu.mem:
        0x0000_0000 .. 0x00FF_FFFF => ram
        0x2000_0000 .. 0x200F_FFFF => gpu
"#;
        let prog = parse(src).expect("should parse cleanly");
        assert_eq!(prog.items.len(), 2);
    }
}
