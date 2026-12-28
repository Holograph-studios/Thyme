//! Indentation-sensitive Python-like lexer for Thyme.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    // Literals & identifiers
    Int(u128),
    Float(f64),
    Str(String),
    Ident(String),

    // Keywords
    Fn,
    Cpu,
    Gpu,
    Device,
    Board,
    Bus,
    Reg,
    Mem,
    Map,
    Step,
    On,
    Let,
    Var,
    Extern,
    If,
    Elif,
    Else,
    While,
    For,
    In,
    Match,
    Return,
    Pass,
    True,
    False,
    And,
    Or,
    Not,

    // Punctuation & Operators
    Colon,
    Semicolon,
    Comma,
    Dot,
    DotDot,
    At,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Arrow,    // ->
    FatArrow, // =>
    Eq,       // =
    EqEq,     // ==
    BangEq,   // !=
    Lt,       // <
    Le,       // <=
    Gt,       // >
    Ge,       // >=
    Shl,      // <<
    Shr,      // >>
    Plus,     // +
    PlusEq,   // +=
    Minus,    // -
    MinusEq,  // -=
    Star,     // *
    StarEq,   // *=
    Slash,    // /
    Percent,  // %
    Amp,      // &
    AmpEq,    // &=
    Pipe,     // |
    PipeEq,   // |=
    Caret,    // ^
    CaretEq,  // ^=
    Tilde,    // ~

    // Layout
    Newline,
    Indent,
    Dedent,
    Eof,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexError {
    pub message: String,
    pub span: Span,
}

impl fmt::Display for LexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}:{}] lex error: {}", self.span.line, self.span.col, self.message)
    }
}

impl std::error::Error for LexError {}

pub fn tokenize(source: &str) -> Result<Vec<Token>, LexError> {
    let mut tokens = Vec::new();
    let mut indent_stack: Vec<usize> = vec![0];
    let mut paren_depth: usize = 0;

    let chars: Vec<char> = source.chars().collect();
    let mut i = 0;
    let mut line = 1;
    let mut col = 1;
    let mut at_line_start = true;

    while i < chars.len() {
        if at_line_start && paren_depth == 0 {
            let mut indent = 0;
            let start_col = col;
            while i < chars.len() {
                match chars[i] {
                    ' ' => {
                        indent += 1;
                        i += 1;
                        col += 1;
                    }
                    '\t' => {
                        indent += 4;
                        i += 1;
                        col += 1;
                    }
                    '\r' => {
                        i += 1;
                    }
                    _ => break,
                }
            }
            if i >= chars.len() {
                break;
            }
            if chars[i] == '\n' {
                i += 1;
                line += 1;
                col = 1;
                continue;
            }
            if chars[i] == '#' {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                    col += 1;
                }
                continue;
            }
            let current = *indent_stack.last().unwrap();
            if indent > current {
                indent_stack.push(indent);
                tokens.push(Token {
                    kind: TokenKind::Indent,
                    span: Span { line, col: start_col },
                });
            } else if indent < current {
                while let Some(&top) = indent_stack.last() {
                    if indent < top {
                        indent_stack.pop();
                        tokens.push(Token {
                            kind: TokenKind::Dedent,
                            span: Span { line, col: start_col },
                        });
                    } else {
                        break;
                    }
                }
                if *indent_stack.last().unwrap() != indent {
                    return Err(LexError {
                        message: format!("inconsistent indentation ({indent} spaces)"),
                        span: Span { line, col: start_col },
                    });
                }
            }
            at_line_start = false;
        }

        let ch = chars[i];
        let span = Span { line, col };

        match ch {
            ' ' | '\t' | '\r' => {
                i += 1;
                col += 1;
            }
            '#' => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                    col += 1;
                }
            }
            '\n' => {
                if paren_depth == 0 {
                    if !matches!(
                        tokens.last().map(|t| &t.kind),
                        None | Some(TokenKind::Newline | TokenKind::Indent)
                    ) {
                        tokens.push(Token { kind: TokenKind::Newline, span });
                    }
                    at_line_start = true;
                }
                i += 1;
                line += 1;
                col = 1;
            }
            '"' => {
                i += 1;
                col += 1;
                let mut s = String::new();
                let mut closed = false;
                while i < chars.len() {
                    let c = chars[i];
                    i += 1;
                    col += 1;
                    if c == '\\' && i < chars.len() {
                        let esc = chars[i];
                        i += 1;
                        col += 1;
                        match esc {
                            'n' => s.push('\n'),
                            'r' => s.push('\r'),
                            't' => s.push('\t'),
                            '\\' => s.push('\\'),
                            '"' => s.push('"'),
                            '0' => s.push('\0'),
                            other => s.push(other),
                        }
                    } else if c == '"' {
                        closed = true;
                        break;
                    } else {
                        if c == '\n' {
                            line += 1;
                            col = 1;
                        }
                        s.push(c);
                    }
                }
                if !closed {
                    return Err(LexError {
                        message: "unterminated string literal".into(),
                        span,
                    });
                }
                tokens.push(Token { kind: TokenKind::Str(s), span });
            }
            '0'..='9' => {
                let (kind, consumed) = lex_number(&chars[i..], span)?;
                i += consumed;
                col += consumed;
                tokens.push(Token { kind, span });
            }
            'a'..='z' | 'A'..='Z' | '_' => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                    col += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let kind = keyword_or_ident(word);
                tokens.push(Token { kind, span });
            }
            ':' => { i += 1; col += 1; tokens.push(Token { kind: TokenKind::Colon, span }); }
            ';' => { i += 1; col += 1; tokens.push(Token { kind: TokenKind::Semicolon, span }); }
            ',' => { i += 1; col += 1; tokens.push(Token { kind: TokenKind::Comma, span }); }
            '@' => { i += 1; col += 1; tokens.push(Token { kind: TokenKind::At, span }); }
            '~' => { i += 1; col += 1; tokens.push(Token { kind: TokenKind::Tilde, span }); }
            '%' => { i += 1; col += 1; tokens.push(Token { kind: TokenKind::Percent, span }); }
            '/' => { i += 1; col += 1; tokens.push(Token { kind: TokenKind::Slash, span }); }
            '(' => { paren_depth += 1; i += 1; col += 1; tokens.push(Token { kind: TokenKind::LParen, span }); }
            ')' => { paren_depth = paren_depth.saturating_sub(1); i += 1; col += 1; tokens.push(Token { kind: TokenKind::RParen, span }); }
            '[' => { paren_depth += 1; i += 1; col += 1; tokens.push(Token { kind: TokenKind::LBracket, span }); }
            ']' => { paren_depth = paren_depth.saturating_sub(1); i += 1; col += 1; tokens.push(Token { kind: TokenKind::RBracket, span }); }
            '.' => {
                if peek(&chars, i + 1) == Some('.') {
                    i += 2; col += 2;
                    tokens.push(Token { kind: TokenKind::DotDot, span });
                } else {
                    i += 1; col += 1;
                    tokens.push(Token { kind: TokenKind::Dot, span });
                }
            }
            '=' => {
                match peek(&chars, i + 1) {
                    Some('=') => { i += 2; col += 2; tokens.push(Token { kind: TokenKind::EqEq, span }); }
                    Some('>') => { i += 2; col += 2; tokens.push(Token { kind: TokenKind::FatArrow, span }); }
                    _ => { i += 1; col += 1; tokens.push(Token { kind: TokenKind::Eq, span }); }
                }
            }
            '!' => {
                if peek(&chars, i + 1) == Some('=') {
                    i += 2; col += 2;
                    tokens.push(Token { kind: TokenKind::BangEq, span });
                } else {
                    return Err(LexError { message: "unexpected '!' (use 'not' for logical negation)".into(), span });
                }
            }
            '<' => {
                match peek(&chars, i + 1) {
                    Some('=') => { i += 2; col += 2; tokens.push(Token { kind: TokenKind::Le, span }); }
                    Some('<') => { i += 2; col += 2; tokens.push(Token { kind: TokenKind::Shl, span }); }
                    _ => { i += 1; col += 1; tokens.push(Token { kind: TokenKind::Lt, span }); }
                }
            }
            '>' => {
                match peek(&chars, i + 1) {
                    Some('=') => { i += 2; col += 2; tokens.push(Token { kind: TokenKind::Ge, span }); }
                    Some('>') => { i += 2; col += 2; tokens.push(Token { kind: TokenKind::Shr, span }); }
                    _ => { i += 1; col += 1; tokens.push(Token { kind: TokenKind::Gt, span }); }
                }
            }
            '+' => {
                if peek(&chars, i + 1) == Some('=') {
                    i += 2; col += 2;
                    tokens.push(Token { kind: TokenKind::PlusEq, span });
                } else {
                    i += 1; col += 1;
                    tokens.push(Token { kind: TokenKind::Plus, span });
                }
            }
            '-' => {
                match peek(&chars, i + 1) {
                    Some('>') => { i += 2; col += 2; tokens.push(Token { kind: TokenKind::Arrow, span }); }
                    Some('=') => { i += 2; col += 2; tokens.push(Token { kind: TokenKind::MinusEq, span }); }
                    _ => { i += 1; col += 1; tokens.push(Token { kind: TokenKind::Minus, span }); }
                }
            }
            '*' => {
                if peek(&chars, i + 1) == Some('=') {
                    i += 2; col += 2;
                    tokens.push(Token { kind: TokenKind::StarEq, span });
                } else {
                    i += 1; col += 1;
                    tokens.push(Token { kind: TokenKind::Star, span });
                }
            }
            '&' => {
                if peek(&chars, i + 1) == Some('=') {
                    i += 2; col += 2;
                    tokens.push(Token { kind: TokenKind::AmpEq, span });
                } else {
                    i += 1; col += 1;
                    tokens.push(Token { kind: TokenKind::Amp, span });
                }
            }
            '|' => {
                if peek(&chars, i + 1) == Some('=') {
                    i += 2; col += 2;
                    tokens.push(Token { kind: TokenKind::PipeEq, span });
                } else {
                    i += 1; col += 1;
                    tokens.push(Token { kind: TokenKind::Pipe, span });
                }
            }
            '^' => {
                if peek(&chars, i + 1) == Some('=') {
                    i += 2; col += 2;
                    tokens.push(Token { kind: TokenKind::CaretEq, span });
                } else {
                    i += 1; col += 1;
                    tokens.push(Token { kind: TokenKind::Caret, span });
                }
            }
            other => {
                return Err(LexError {
                    message: format!("unexpected character '{other}'"),
                    span,
                });
            }
        }
    }

    if !matches!(tokens.last().map(|t| &t.kind), None | Some(TokenKind::Newline | TokenKind::Dedent)) {
        tokens.push(Token { kind: TokenKind::Newline, span: Span { line, col } });
    }
    while indent_stack.len() > 1 {
        indent_stack.pop();
        tokens.push(Token { kind: TokenKind::Dedent, span: Span { line, col } });
    }
    tokens.push(Token { kind: TokenKind::Eof, span: Span { line, col } });
    Ok(tokens)
}

fn peek(chars: &[char], idx: usize) -> Option<char> {
    chars.get(idx).copied()
}

fn lex_number(slice: &[char], span: Span) -> Result<(TokenKind, usize), LexError> {
    // Hex or binary prefix
    if slice.len() >= 2 && slice[0] == '0' && (slice[1] == 'x' || slice[1] == 'X') {
        let mut i = 2;
        let mut buf = String::new();
        while i < slice.len() && (slice[i].is_ascii_hexdigit() || slice[i] == '_') {
            if slice[i] != '_' { buf.push(slice[i]); }
            i += 1;
        }
        let val = u128::from_str_radix(&buf, 16)
            .map_err(|_| LexError { message: format!("invalid hex literal '0x{buf}'"), span })?;
        return Ok((TokenKind::Int(val), i));
    }
    if slice.len() >= 2 && slice[0] == '0' && (slice[1] == 'b' || slice[1] == 'B') {
        let mut i = 2;
        let mut buf = String::new();
        while i < slice.len() && (slice[i] == '0' || slice[i] == '1' || slice[i] == '_') {
            if slice[i] != '_' { buf.push(slice[i]); }
            i += 1;
        }
        let val = u128::from_str_radix(&buf, 2)
            .map_err(|_| LexError { message: format!("invalid binary literal '0b{buf}'"), span })?;
        return Ok((TokenKind::Int(val), i));
    }

    let mut i = 0;
    let mut buf = String::new();
    while i < slice.len() && (slice[i].is_ascii_digit() || slice[i] == '_') {
        if slice[i] != '_' { buf.push(slice[i]); }
        i += 1;
    }

    // Float literal (make sure '..' range is not consumed as decimal point)
    if i < slice.len() && slice[i] == '.' && slice.get(i + 1).copied().is_some_and(|c| c.is_ascii_digit()) {
        buf.push('.');
        i += 1;
        while i < slice.len() && (slice[i].is_ascii_digit() || slice[i] == '_') {
            if slice[i] != '_' { buf.push(slice[i]); }
            i += 1;
        }
        let val = buf.parse::<f64>()
            .map_err(|_| LexError { message: format!("invalid float literal '{buf}'"), span })?;
        return Ok((TokenKind::Float(val), i));
    }

    let mut val = buf.parse::<u128>()
        .map_err(|_| LexError { message: format!("invalid integer literal '{buf}'"), span })?;

    // Optional hardware memory-size suffixes: KiB, MiB, GiB, KB, MB, GB
    let rest: String = slice[i..].iter().take_while(|c| c.is_ascii_alphabetic()).collect();
    match rest.as_str() {
        "KiB" => { val *= 1024; i += 3; }
        "MiB" => { val *= 1024 * 1024; i += 3; }
        "GiB" => { val *= 1024 * 1024 * 1024; i += 3; }
        "KB" => { val *= 1000; i += 2; }
        "MB" => { val *= 1_000_000; i += 2; }
        "GB" => { val *= 1_000_000_000; i += 2; }
        "" => {}
        other => {
            return Err(LexError {
                message: format!("unknown numeric suffix '{other}'"),
                span,
            });
        }
    }

    Ok((TokenKind::Int(val), i))
}

fn keyword_or_ident(word: String) -> TokenKind {
    match word.as_str() {
        "fn" => TokenKind::Fn,
        "cpu" => TokenKind::Cpu,
        "gpu" => TokenKind::Gpu,
        "device" => TokenKind::Device,
        "board" => TokenKind::Board,
        "bus" => TokenKind::Bus,
        "reg" => TokenKind::Reg,
        "mem" => TokenKind::Mem,
        "map" => TokenKind::Map,
        "step" => TokenKind::Step,
        "on" => TokenKind::On,
        "let" => TokenKind::Let,
        "var" => TokenKind::Var,
        "extern" => TokenKind::Extern,
        "if" => TokenKind::If,
        "elif" => TokenKind::Elif,
        "else" => TokenKind::Else,
        "while" => TokenKind::While,
        "for" => TokenKind::For,
        "in" => TokenKind::In,
        "match" => TokenKind::Match,
        "return" => TokenKind::Return,
        "pass" => TokenKind::Pass,
        "true" => TokenKind::True,
        "false" => TokenKind::False,
        "and" => TokenKind::And,
        "or" => TokenKind::Or,
        "not" => TokenKind::Not,
        _ => TokenKind::Ident(word),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexes_indent_hex_suffix_and_range() {
        let src = "board PC:\n    ram: Ram(size = 16MiB)\n    0x00..0xFF => ram\n";
        let toks = tokenize(src).unwrap();
        assert!(toks.iter().any(|t| matches!(t.kind, TokenKind::Board)));
        assert!(toks.iter().any(|t| matches!(t.kind, TokenKind::Indent)));
        assert!(toks.iter().any(|t| matches!(t.kind, TokenKind::Int(16_777_216))));
        assert!(toks.iter().any(|t| matches!(t.kind, TokenKind::DotDot)));
        assert!(toks.iter().any(|t| matches!(t.kind, TokenKind::FatArrow)));
        assert!(toks.iter().any(|t| matches!(t.kind, TokenKind::Dedent)));
    }
}
