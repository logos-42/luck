use crate::ast::*;
use crate::fraction::Fraction;
use crate::LangError;

#[derive(Clone, Debug, PartialEq)]
enum TokKind {
    Ident(String),
    Number(String),
    String(String),
    Newline,
    Dot,
    DotDot,
    DotDotEq,
    Op(String),
    Punct(char),
    Eof,
}

#[derive(Clone, Debug)]
struct Token {
    kind: TokKind,
    line: usize,
}

fn lex(source: &str) -> Result<Vec<Token>, LangError> {
    let chars: Vec<char> = source.chars().collect();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut tokens = Vec::new();
    while i < chars.len() {
        let c = chars[i];
        if c == ' ' || c == '\t' || c == '\r' {
            i += 1;
            continue;
        }
        if c == '#' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '\n' {
            tokens.push(Token { kind: TokKind::Newline, line });
            line += 1;
            i += 1;
            continue;
        }
        if c == '"' {
            let start_line = line;
            i += 1;
            let mut out = String::new();
            let mut closed = false;
            while i < chars.len() {
                let ch = chars[i];
                if ch == '\\' && i + 1 < chars.len() {
                    let next = chars[i + 1];
                    match next {
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '0' => out.push('\0'),
                        _ => {
                            out.push('\\');
                            out.push(next);
                        }
                    }
                    i += 2;
                    continue;
                }
                if ch == '"' {
                    closed = true;
                    i += 1;
                    break;
                }
                if ch == '\n' {
                    line += 1;
                }
                out.push(ch);
                i += 1;
            }
            if !closed {
                return Err(LangError::at(start_line, "unterminated string literal"));
            }
            tokens.push(Token { kind: TokKind::String(out), line: start_line });
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            i += 1;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            tokens.push(Token { kind: TokKind::Ident(text), line });
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit()) {
            let start = i;
            if c == '.' {
                i += 1;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
            } else {
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                if i < chars.len() && chars[i] == '/' {
                    // fraction literal
                    i += 1;
                    let dstart = i;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                    if dstart == i {
                        return Err(LangError::at(line, "expected digits after '/' in number"));
                    }
                } else if i < chars.len() && chars[i] == '.' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit() {
                    i += 1;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            // Scientific notation: 1e-3, 2.5E+4
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let save = i;
                i += 1;
                if i < chars.len() && (chars[i] == '+' || chars[i] == '-') {
                    i += 1;
                }
                let estart = i;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                if estart == i {
                    i = save;
                }
            }
            // Optional imaginary suffix on numeric literal, e.g. 2i.
            if i < chars.len() && chars[i] == 'i' && (i + 1 >= chars.len() || !(chars[i + 1].is_ascii_alphanumeric() || chars[i + 1] == '_')) {
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            tokens.push(Token { kind: TokKind::Number(text), line });
            continue;
        }
        if c == '.' {
            if i + 2 < chars.len() && chars[i + 1] == '.' && chars[i + 2] == '=' {
                tokens.push(Token { kind: TokKind::DotDotEq, line });
                i += 3;
                continue;
            }
            if i + 1 < chars.len() && chars[i + 1] == '.' {
                tokens.push(Token { kind: TokKind::DotDot, line });
                i += 2;
                continue;
            }
            tokens.push(Token { kind: TokKind::Dot, line });
            i += 1;
            continue;
        }
        if "[ ] { } ( ) , :".contains(c) {
            tokens.push(Token { kind: TokKind::Punct(c), line });
            i += 1;
            continue;
        }
        // multi-char operators
        let two: String = chars[i..(i + 2).min(chars.len())].iter().collect();
        if ["==", "!=", "<=", ">=", "&&", "||", "**"].contains(&two.as_str()) {
            tokens.push(Token { kind: TokKind::Op(two), line });
            i += 2;
            continue;
        }
        if "=<>+-*/!%".contains(c) {
            tokens.push(Token { kind: TokKind::Op(c.to_string()), line });
            i += 1;
            continue;
        }
        return Err(LangError::at(line, format!("unexpected character {c:?}")));
    }
    tokens.push(Token { kind: TokKind::Eof, line });
    Ok(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, pos: 0 }
    }

    fn cur(&self) -> &Token {
        &self.tokens[self.pos]
    }

    fn advance(&mut self) -> Token {
        let tok = self.tokens[self.pos].clone();
        if !matches!(tok.kind, TokKind::Eof) {
            self.pos += 1;
        }
        tok
    }

    fn skip_newlines(&mut self) {
        while matches!(self.cur().kind, TokKind::Newline) {
            self.advance();
        }
    }

    fn is_punct(&self, c: char) -> bool {
        matches!(&self.cur().kind, TokKind::Punct(x) if *x == c)
    }

    fn is_op(&self, op: &str) -> bool {
        matches!(&self.cur().kind, TokKind::Op(x) if x == op)
    }

    fn is_ident(&self, word: &str) -> bool {
        matches!(&self.cur().kind, TokKind::Ident(x) if x == word)
    }

    fn is_dot(&self) -> bool {
        matches!(self.cur().kind, TokKind::Dot)
    }

    fn expect_punct(&mut self, c: char) -> Result<Token, LangError> {
        if self.is_punct(c) {
            Ok(self.advance())
        } else {
            Err(LangError::at(self.cur().line, format!("expected '{c}'")))
        }
    }

    fn expect_op(&mut self, op: &str) -> Result<Token, LangError> {
        if self.is_op(op) {
            Ok(self.advance())
        } else {
            Err(LangError::at(self.cur().line, format!("expected '{op}'")))
        }
    }

    fn expect_ident(&mut self) -> Result<String, LangError> {
        match self.advance().kind {
            TokKind::Ident(s) => Ok(s),
            other => Err(LangError::at(self.cur().line, format!("expected identifier, got {other:?}"))),
        }
    }

    fn expect_keyword(&mut self, word: &str) -> Result<Token, LangError> {
        if self.is_ident(word) {
            Ok(self.advance())
        } else {
            Err(LangError::at(self.cur().line, format!("expected keyword '{word}'")))
        }
    }

    fn expect_number_token(&mut self) -> Result<(String, usize), LangError> {
        let tok = self.advance();
        match tok.kind {
            TokKind::Number(s) => Ok((s, tok.line)),
            other => Err(LangError::at(tok.line, format!("expected number, got {other:?}"))),
        }
    }

    fn expect_number(&mut self) -> Result<(Fraction, usize), LangError> {
        let (s, line) = self.expect_number_token()?;
        let v = Fraction::parse(&s).map_err(|e| LangError::at(line, e))?;
        Ok((v, line))
    }

    fn parse_signed_number(&mut self) -> Result<(Fraction, usize), LangError> {
        if self.is_op("-") {
            let tok = self.advance();
            let (v, _) = self.expect_number()?;
            return Ok((-v, tok.line));
        }
        if self.is_op("+") {
            self.advance();
            return self.expect_number();
        }
        self.expect_number()
    }

    fn expect_int(&mut self) -> Result<(usize, usize), LangError> {
        let (v, line) = self.expect_number()?;
        let n = v
            .to_nonneg_integer(usize::MAX)
            .map_err(|_| LangError::at(line, "expected non-negative integer"))?;
        Ok((n, line))
    }

    fn expect_stmt_end(&mut self) -> Result<(), LangError> {
        if matches!(self.cur().kind, TokKind::Newline) {
            self.advance();
            Ok(())
        } else if matches!(self.cur().kind, TokKind::Eof) {
            Ok(())
        } else {
            Err(LangError::at(
                self.cur().line,
                format!("expected end of statement, got {:?}", self.cur().kind),
            ))
        }
    }

    fn parse_program(&mut self) -> Result<Vec<Stmt>, LangError> {
        let mut stmts = Vec::new();
        self.skip_newlines();
        while !matches!(self.cur().kind, TokKind::Eof) {
            stmts.push(self.parse_statement()?);
            self.skip_newlines();
        }
        Ok(stmts)
    }

    fn parse_block(&mut self) -> Result<Vec<Stmt>, LangError> {
        // assumes '{' already consumed
        let mut stmts = Vec::new();
        self.skip_newlines();
        while !self.is_punct('}') {
            if matches!(self.cur().kind, TokKind::Eof) {
                return Err(LangError::at(self.cur().line, "unterminated block, expected '}'"));
            }
            stmts.push(self.parse_statement()?);
            self.skip_newlines();
        }
        self.expect_punct('}')?;
        Ok(stmts)
    }

    fn parse_statement(&mut self) -> Result<Stmt, LangError> {
        let line = self.cur().line;
        let kw = match &self.cur().kind {
            TokKind::Ident(s) => s.clone(),
            _ => return Err(LangError::at(line, "expected statement keyword")),
        };
        match kw.as_str() {
            "field" => self.parse_field_decl(),
            "region" => self.parse_region_decl(),
            "snapshot" => self.parse_snapshot_decl(),
            "mu" => self.parse_mu_decl(),
            "param" => self.parse_param_decl(),
            "phase" => self.parse_phase_decl(),
            "shift" => self.parse_shift_phase(),
            "let" => self.parse_let(),
            "set" => self.parse_set(),
            "flatten" => self.parse_flatten(),
            "update" => self.parse_update(),
            "print" => self.parse_print(),
            "assert" => self.parse_assert(),
            "repeat" => self.parse_repeat(),
            "for" => self.parse_for(),
            "if" => self.parse_if(),
            "while" => self.parse_while(),
            "break" => self.parse_break(),
            "continue" => self.parse_continue(),
            "return" => self.parse_return(),
            "fn" => self.parse_fn().map(Stmt::FnDef),
            "module" => self.parse_module(),
            "import" => self.parse_import(),
            _ => Err(LangError::at(line, format!("unknown statement {kw:?}"))),
        }
    }

    fn parse_field_decl(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("field")?.line;
        let name = self.expect_ident()?;
        self.expect_op("=")?;
        self.expect_punct('[')?;
        let mut values = Vec::new();
        if !self.is_punct(']') {
            loop {
                let (v, _) = self.parse_signed_number()?;
                values.push(v);
                if self.is_punct(',') {
                    self.advance();
                    continue;
                }
                break;
            }
        }
        self.expect_punct(']')?;
        self.expect_stmt_end()?;
        Ok(Stmt::FieldDecl { name, values, line })
    }

    fn parse_region_decl(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("region")?.line;
        let name = self.expect_ident()?;
        self.expect_op("=")?;
        self.expect_punct('{')?;
        let mut indices = Vec::new();
        if !self.is_punct('}') {
            loop {
                let (start, _) = self.expect_int()?;
                if matches!(self.cur().kind, TokKind::DotDot | TokKind::DotDotEq) {
                    let inclusive = matches!(self.cur().kind, TokKind::DotDotEq);
                    self.advance();
                    let (end, end_line) = self.expect_int()?;
                    if end < start {
                        let op = if inclusive { "..=" } else { ".." };
                        return Err(LangError::at(end_line, format!("region range {start}{op}{end} runs backwards")));
                    }
                    // Region ranges are inclusive (both `..` and `..=`), matching the
                    // original prototype syntax; `for` loops use half-open `..`.
                    for i in start..=end {
                        indices.push(i);
                    }
                } else {
                    indices.push(start);
                }
                if self.is_punct(',') {
                    self.advance();
                    continue;
                }
                break;
            }
        }
        self.expect_punct('}')?;
        self.expect_stmt_end()?;
        indices.sort_unstable();
        indices.dedup();
        Ok(Stmt::RegionDecl { name, indices, line })
    }

    fn parse_snapshot_decl(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("snapshot")?.line;
        let name = self.expect_ident()?;
        self.expect_op("=")?;
        let source = self.expect_ident()?;
        self.expect_stmt_end()?;
        Ok(Stmt::SnapshotDecl { name, source, line })
    }

    fn parse_mu_decl(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("mu")?.line;
        let name = self.expect_ident()?;
        self.expect_op("=")?;
        let (value, _) = self.parse_signed_number()?;
        self.expect_stmt_end()?;
        Ok(Stmt::MuDecl { name, value, line })
    }

    fn parse_param_decl(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("param")?.line;
        let name = self.expect_ident()?;
        self.expect_op("=")?;
        let (value, _) = self.parse_signed_number()?;
        self.expect_stmt_end()?;
        Ok(Stmt::ParamDecl { name, value, line })
    }

    fn parse_phase_decl(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("phase")?.line;
        let name = self.expect_ident()?;
        self.expect_op("=")?;
        let expr = self.parse_expr()?;
        let direction = if self.is_ident("along") {
            self.advance();
            Some(self.parse_expr()?)
        } else {
            None
        };
        self.expect_stmt_end()?;
        Ok(Stmt::PhaseDecl { name, expr, direction, line })
    }

    fn parse_shift_phase(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("shift")?.line;
        let name = self.expect_ident()?;
        self.expect_keyword("by")?;
        let delta = self.parse_expr()?;
        self.expect_stmt_end()?;
        Ok(Stmt::ShiftPhase { name, delta, line })
    }

    fn parse_let(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("let")?.line;
        let name = self.expect_ident()?;
        self.expect_op("=")?;
        let expr = self.parse_expr()?;
        self.expect_stmt_end()?;
        Ok(Stmt::Let { name, expr, line })
    }

    fn parse_set(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("set")?.line;
        if self.is_ident("field") {
            self.advance();
            let name = self.expect_ident()?;
            self.expect_op("=")?;
            let expr = self.parse_expr()?;
            self.expect_stmt_end()?;
            return Ok(Stmt::SetField { name, expr, line });
        }
        let name = self.expect_ident()?;
        self.expect_op("=")?;
        let expr = self.parse_expr()?;
        self.expect_stmt_end()?;
        Ok(Stmt::Set { name, expr, line })
    }

    fn parse_flatten(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("flatten")?.line;
        let region = self.expect_ident()?;
        let mut field_name = None;
        if self.is_ident("on") {
            self.advance();
            field_name = Some(self.expect_ident()?);
        }
        self.expect_stmt_end()?;
        Ok(Stmt::Flatten { region, field_name, line })
    }

    fn parse_update(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("update")?.line;
        let mu = self.expect_ident()?;
        self.expect_keyword("using")?;
        let region = self.expect_ident()?;
        self.expect_keyword("from")?;
        let snapshot = self.expect_ident()?;
        let mut field_name = None;
        if self.is_ident("on") {
            self.advance();
            field_name = Some(self.expect_ident()?);
        }
        self.expect_stmt_end()?;
        Ok(Stmt::UpdateMu { mu, region, snapshot, field_name, line })
    }

    fn parse_print(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("print")?.line;
        let expr = self.parse_expr()?;
        self.expect_stmt_end()?;
        Ok(Stmt::Print { expr, line })
    }

    fn parse_assert(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("assert")?.line;
        if self.is_ident("field") {
            self.advance();
            let name = self.expect_ident()?;
            let op_tok = self.advance();
            let op = match op_tok.kind {
                TokKind::Op(s) if s == "==" || s == "!=" => s,
                other => return Err(LangError::at(op_tok.line, format!("field assertion only supports == or !=, got {other:?}"))),
            };
            self.expect_punct('[')?;
            let mut values = Vec::new();
            if !self.is_punct(']') {
                loop {
                    let (v, _) = self.parse_signed_number()?;
                    values.push(v);
                    if self.is_punct(',') {
                        self.advance();
                        continue;
                    }
                    break;
                }
            }
            self.expect_punct(']')?;
            self.expect_stmt_end()?;
            return Ok(Stmt::AssertField { name, op, values, line });
        }
        let cond = self.parse_bool_expr()?;
        self.expect_stmt_end()?;
        Ok(Stmt::Assert { cond, line })
    }

    fn parse_repeat(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("repeat")?.line;
        let (count, _) = self.expect_int()?;
        self.expect_punct('{')?;
        let body = self.parse_block()?;
        self.expect_stmt_end()?;
        Ok(Stmt::Repeat { count, body, line })
    }

    fn parse_if(&mut self) -> Result<Stmt, LangError> {
        let stmt = self.parse_if_core()?;
        self.expect_stmt_end()?;
        Ok(stmt)
    }

    fn parse_if_core(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("if")?.line;
        let cond = self.parse_bool_expr()?;
        self.expect_punct('{')?;
        let then_body = self.parse_block()?;
        let mut else_body = Vec::new();
        // Allow `} else {` on the same line or after newlines.
        let saved = self.pos;
        self.skip_newlines();
        if self.is_ident("else") {
            self.advance();
            if self.is_ident("if") {
                let nested = self.parse_if_core()?;
                else_body.push(nested);
            } else {
                self.expect_punct('{')?;
                else_body = self.parse_block()?;
            }
        } else {
            self.pos = saved;
        }
        Ok(Stmt::If { cond, then_body, else_body, line })
    }

    fn parse_while(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("while")?.line;
        let cond = self.parse_bool_expr()?;
        self.expect_punct('{')?;
        let body = self.parse_block()?;
        self.expect_stmt_end()?;
        Ok(Stmt::While { cond, body, line })
    }

    fn parse_for(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("for")?.line;
        let var = self.expect_ident()?;
        self.expect_keyword("in")?;
        let start = self.parse_expr()?;
        let inclusive = match self.cur().kind {
            TokKind::DotDot => {
                self.advance();
                false
            }
            TokKind::DotDotEq => {
                self.advance();
                true
            }
            _ => {
                return Err(LangError::at(
                    self.cur().line,
                    "expected '..' or '..=' in for range",
                ));
            }
        };
        let end = self.parse_expr()?;
        self.expect_punct('{')?;
        let body = self.parse_block()?;
        self.expect_stmt_end()?;
        Ok(Stmt::For { var, start, end, inclusive, body, line })
    }

    fn parse_break(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("break")?.line;
        self.expect_stmt_end()?;
        Ok(Stmt::Break { line })
    }

    fn parse_continue(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("continue")?.line;
        self.expect_stmt_end()?;
        Ok(Stmt::Continue { line })
    }

    fn parse_return(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("return")?.line;
        let expr = self.parse_expr()?;
        self.expect_stmt_end()?;
        Ok(Stmt::Return { expr, line })
    }

    fn parse_module(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("module")?.line;
        let name = self.expect_ident()?;
        while matches!(self.cur().kind, TokKind::Newline) {
            self.advance();
        }
        self.expect_punct('{')?;
        let body = self.parse_block()?;
        self.expect_stmt_end()?;
        Ok(Stmt::Module { name, body, line })
    }

    fn parse_import(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("import")?.line;
        let path = match self.cur().kind.clone() {
            TokKind::String(s) => {
                self.advance();
                s
            }
            _ => return Err(LangError::at(self.cur().line, "import expects a string path")),
        };
        self.expect_stmt_end()?;
        Ok(Stmt::Import { path, line })
    }

    fn parse_fn(&mut self) -> Result<Function, LangError> {
        let line = self.expect_keyword("fn")?.line;
        let name = self.expect_ident()?;
        self.expect_punct('(')?;
        let mut params = Vec::new();
        if !self.is_punct(')') {
            loop {
                params.push(self.expect_ident()?);
                if self.is_punct(',') {
                    self.advance();
                    continue;
                }
                break;
            }
        }
        self.expect_punct(')')?;
        self.expect_punct('{')?;
        let body = self.parse_block()?;
        self.expect_stmt_end()?;
        Ok(Function { name, params, body, line })
    }

    // ── scalar value expressions ──
    fn parse_expr(&mut self) -> Result<Expr, LangError> {
        self.parse_add_sub()
    }

    fn parse_add_sub(&mut self) -> Result<Expr, LangError> {
        let mut left = self.parse_mul_div()?;
        loop {
            let op = if self.is_op("+") {
                BinOp::Add
            } else if self.is_op("-") {
                BinOp::Sub
            } else {
                break;
            };
            let line = self.cur().line;
            self.advance();
            let right = self.parse_mul_div()?;
            left = Expr::Binary { op, left: Box::new(left), right: Box::new(right), line };
        }
        Ok(left)
    }

    fn parse_mul_div(&mut self) -> Result<Expr, LangError> {
        let mut left = self.parse_unary()?;
        loop {
            let op = if self.is_op("*") {
                BinOp::Mul
            } else if self.is_op("/") {
                BinOp::Div
            } else if self.is_op("%") {
                BinOp::Mod
            } else {
                break;
            };
            let line = self.cur().line;
            self.advance();
            let right = self.parse_unary()?;
            left = Expr::Binary { op, left: Box::new(left), right: Box::new(right), line };
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, LangError> {
        if self.is_op("-") {
            let line = self.cur().line;
            self.advance();
            let inner = self.parse_unary()?;
            return Ok(Expr::Neg(Box::new(inner), line));
        }
        if self.is_op("+") {
            self.advance();
            return self.parse_unary();
        }
        self.parse_power()
    }

    fn parse_power(&mut self) -> Result<Expr, LangError> {
        let left = self.parse_postfix()?;
        if self.is_op("**") {
            let line = self.cur().line;
            self.advance();
            let right = self.parse_unary()?;
            return Ok(Expr::Binary { op: BinOp::Pow, left: Box::new(left), right: Box::new(right), line });
        }
        Ok(left)
    }

    fn looks_like_struct_literal(&self) -> bool {
        let mut pos = self.pos;
        // current token is '{'
        let toks = &self.tokens;
        let skip_newlines = |p: &mut usize| {
            while *p < toks.len() && matches!(toks[*p].kind, TokKind::Newline) {
                *p += 1;
            }
        };
        skip_newlines(&mut pos);
        if pos >= toks.len() || !matches!(toks[pos].kind, TokKind::Punct('{')) {
            return false;
        }
        pos += 1;
        skip_newlines(&mut pos);
        if pos >= toks.len() || !matches!(&toks[pos].kind, TokKind::Ident(_)) {
            return false;
        }
        pos += 1;
        skip_newlines(&mut pos);
        pos < toks.len() && matches!(toks[pos].kind, TokKind::Punct(':'))
    }

    fn parse_postfix(&mut self) -> Result<Expr, LangError> {
        let mut expr = self.parse_primary()?;
        loop {
            if self.is_punct('[') {
                let line = self.cur().line;
                self.advance();
                let index = self.parse_expr()?;
                self.expect_punct(']')?;
                expr = Expr::Index {
                    target: Box::new(expr),
                    index: Box::new(index),
                    line,
                };
            } else if self.is_dot() {
                let line = self.cur().line;
                self.advance();
                let field = self.expect_ident()?;
                expr = Expr::FieldAccess {
                    target: Box::new(expr),
                    field,
                    line,
                };
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, LangError> {
        let tok = self.cur().clone();
        match tok.kind {
            TokKind::Number(s) => {
                self.advance();
                let v = Fraction::parse(&s).map_err(|e| LangError::at(tok.line, e))?;
                Ok(Expr::Number(v, tok.line))
            }
            TokKind::String(s) => {
                self.advance();
                Ok(Expr::String(s, tok.line))
            }
            TokKind::Punct('(') => {
                self.advance();
                let expr = self.parse_expr()?;
                self.expect_punct(')')?;
                Ok(expr)
            }
            TokKind::Punct('[') => {
                self.advance();
                let mut items = Vec::new();
                if !self.is_punct(']') {
                    loop {
                        items.push(self.parse_expr()?);
                        if self.is_punct(',') {
                            self.advance();
                            if self.is_punct(']') {
                                break;
                            }
                            continue;
                        }
                        break;
                    }
                }
                self.expect_punct(']')?;
                Ok(Expr::Array(items, tok.line))
            }
            TokKind::Ident(word) => {
                self.advance();
                match word.as_str() {
                    "field" => {
                        let name = self.expect_ident()?;
                        Ok(Expr::Field(name, tok.line))
                    }
                    "energy" => {
                        let region = self.expect_ident()?;
                        let mut field_name = None;
                        if self.is_ident("on") {
                            self.advance();
                            field_name = Some(self.expect_ident()?);
                        }
                        Ok(Expr::Energy { region, field_name, line: tok.line })
                    }
                    "mu" => {
                        let name = self.expect_ident()?;
                        Ok(Expr::Mu(name, tok.line))
                    }
                    "massfactor" => {
                        let name = self.expect_ident()?;
                        Ok(Expr::MassFactor(name, tok.line))
                    }
                    "rci" => {
                        let name = self.expect_ident()?;
                        Ok(Expr::Rci(name, tok.line))
                    }
                    "progress" => {
                        let region = self.expect_ident()?;
                        self.expect_keyword("from")?;
                        let source = self.expect_ident()?;
                        let mut field_name = None;
                        if self.is_ident("on") {
                            self.advance();
                            field_name = Some(self.expect_ident()?);
                        }
                        Ok(Expr::Progress { region, source, field_name, line: tok.line })
                    }
                    "cost" => Ok(Expr::Cost(tok.line)),
                    "steps" => Ok(Expr::Steps(tok.line)),
                    "kappa" => Ok(Expr::Kappa(tok.line)),
                    "true" => Ok(Expr::Number(Fraction::one(), tok.line)),
                    "false" => Ok(Expr::Number(Fraction::zero(), tok.line)),
                    "pi" => Ok(Expr::Number(Fraction::from_float(std::f64::consts::PI), tok.line)),
                    "tau" => Ok(Expr::Number(Fraction::from_float(std::f64::consts::TAU), tok.line)),
                    "e" => Ok(Expr::Number(Fraction::from_float(std::f64::consts::E), tok.line)),
                    _ => {
                        if self.is_punct('(') {
                            self.advance();
                            let mut args = Vec::new();
                            if !self.is_punct(')') {
                                loop {
                                    args.push(self.parse_expr()?);
                                    if self.is_punct(',') {
                                        self.advance();
                                        continue;
                                    }
                                    break;
                                }
                            }
                            self.expect_punct(')')?;
                            Ok(Expr::Call { name: word, args, line: tok.line })
                        } else if self.is_dot() {
                            self.advance();
                            let member = self.expect_ident()?;
                            if self.is_punct('(') {
                                self.advance();
                                let mut args = Vec::new();
                                if !self.is_punct(')') {
                                    loop {
                                        args.push(self.parse_expr()?);
                                        if self.is_punct(',') {
                                            self.advance();
                                            continue;
                                        }
                                        break;
                                    }
                                }
                                self.expect_punct(')')?;
                                Ok(Expr::Call {
                                    name: format!("{word}.{member}"),
                                    args,
                                    line: tok.line,
                                })
                            } else {
                                Ok(Expr::FieldAccess {
                                    target: Box::new(Expr::Var(word, tok.line)),
                                    field: member,
                                    line: tok.line,
                                })
                            }
                        } else if self.is_punct('{') && self.looks_like_struct_literal() {
                            self.advance();
                            let mut fields = Vec::new();
                            if !self.is_punct('}') {
                                loop {
                                    let key = self.expect_ident()?;
                                    self.expect_punct(':')?;
                                    let value = self.parse_expr()?;
                                    fields.push((key, value));
                                    if self.is_punct(',') {
                                        self.advance();
                                        if self.is_punct('}') {
                                            break;
                                        }
                                        continue;
                                    }
                                    break;
                                }
                            }
                            self.expect_punct('}')?;
                            Ok(Expr::Struct { name: word, fields, line: tok.line })
                        } else {
                            Ok(Expr::Var(word, tok.line))
                        }
                    }
                }
            }
            other => Err(LangError::at(tok.line, format!("expected expression, got {other:?}"))),
        }
    }

    // ── boolean expressions ──
    fn parse_bool_expr(&mut self) -> Result<BoolExpr, LangError> {
        self.parse_or()
    }

    fn parse_or(&mut self) -> Result<BoolExpr, LangError> {
        let mut left = self.parse_and()?;
        while self.is_ident("or") || self.is_op("||") {
            let line = self.cur().line;
            self.advance();
            let right = self.parse_and()?;
            left = BoolExpr::Or(Box::new(left), Box::new(right), line);
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<BoolExpr, LangError> {
        let mut left = self.parse_not()?;
        while self.is_ident("and") || self.is_op("&&") {
            let line = self.cur().line;
            self.advance();
            let right = self.parse_not()?;
            left = BoolExpr::And(Box::new(left), Box::new(right), line);
        }
        Ok(left)
    }

    fn parse_not(&mut self) -> Result<BoolExpr, LangError> {
        if self.is_ident("not") || self.is_op("!") {
            let line = self.cur().line;
            self.advance();
            let inner = self.parse_not()?;
            return Ok(BoolExpr::Not(Box::new(inner), line));
        }
        self.parse_comparison()
    }

    fn parse_comparison(&mut self) -> Result<BoolExpr, LangError> {
        // Try a parenthesized boolean expression first.
        if self.is_punct('(') {
            let saved = self.pos;
            self.advance();
            if let Ok(inner) = self.parse_bool_expr() {
                if self.is_punct(')') {
                    self.advance();
                    // If the next token continues a value expression/comparison,
                    // backtrack: this was e.g. `(1 + 2) == 3`.
                    let continues_value = self.is_op("==")
                        || self.is_op("!=")
                        || self.is_op("<")
                        || self.is_op("<=")
                        || self.is_op(">")
                        || self.is_op(">=")
                        || self.is_op("+")
                        || self.is_op("-")
                        || self.is_op("*")
                        || self.is_op("/")
                        || self.is_op("%")
                        || self.is_op("**");
                    if !continues_value {
                        return Ok(inner);
                    }
                }
            }
            self.pos = saved;
        }
        let left = self.parse_expr()?;
        let line = self.cur().line;
        let op = if self.is_op("==") {
            Some(CmpOp::Eq)
        } else if self.is_op("!=") {
            Some(CmpOp::Ne)
        } else if self.is_op("<") {
            Some(CmpOp::Lt)
        } else if self.is_op("<=") {
            Some(CmpOp::Le)
        } else if self.is_op(">") {
            Some(CmpOp::Gt)
        } else if self.is_op(">=") {
            Some(CmpOp::Ge)
        } else {
            None
        };
        if let Some(op) = op {
            self.advance();
            let right = self.parse_expr()?;
            return Ok(BoolExpr::Compare { left, op, right, line });
        }
        let line = left.line();
        Ok(BoolExpr::Truthy { expr: left, line })
    }
}

pub fn parse_source(source: &str) -> Result<Vec<Stmt>, LangError> {
    let tokens = lex(source)?;
    Parser::new(tokens).parse_program()
}
