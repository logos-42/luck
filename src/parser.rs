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
        // 行注释 `//` 与可嵌套块注释 `/* ... */`（`#` 仍保留为历史注释语法）。
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            i += 2;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            let start_line = line;
            i += 2;
            let mut depth = 1usize;
            while i < chars.len() && depth > 0 {
                if chars[i] == '\n' {
                    line += 1;
                    i += 1;
                } else if chars[i] == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && i + 1 < chars.len() && chars[i + 1] == '/' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if depth > 0 {
                return Err(LangError::at(start_line, "unterminated block comment"));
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
                    // 分数/有理数字面量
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
            // 科学计数法：1e-3、2.5E+4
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
            // 数值字面量可带可选虚数后缀，例如 2i。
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
        // 多字符运算符（先匹配三字符，再匹配两字符）。
        let three: String = chars[i..(i + 3).min(chars.len())].iter().collect();
        if three == "**=" {
            tokens.push(Token { kind: TokKind::Op(three), line });
            i += 3;
            continue;
        }
        let two: String = chars[i..(i + 2).min(chars.len())].iter().collect();
        if ["==", "!=", "<=", ">=", "&&", "||", "**", "+=", "-=", "*=", "/=", "%=", "=>", "->"].contains(&two.as_str()) {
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
    match_id: usize,
    test_id: usize,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, pos: 0, match_id: 0, test_id: 0 }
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

    /// 读取点分路径（如 `m.field`、`outer.inner.member`），用于语义引用。
    fn expect_path(&mut self) -> Result<String, LangError> {
        let mut parts = vec![self.expect_ident()?];
        while self.is_dot() {
            self.advance();
            parts.push(self.expect_ident()?);
        }
        Ok(parts.join("."))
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
        } else if matches!(self.cur().kind, TokKind::Eof) || self.is_punct('}') {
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
        // 假定 { 已经被消费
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
            "pub" => self.parse_public_decl(),
            "use" => self.parse_use(),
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
            "match" => self.parse_match(),
            "test" => self.parse_test_block(),
            _ => {
                if self.looks_like_assignment() {
                    self.parse_assignment_stmt()
                } else {
                    Err(LangError::at(line, format!("unknown statement {kw:?}")))
                }
            }
        }
    }

    fn looks_like_assignment(&self) -> bool {
        let toks = &self.tokens;
        let mut p = self.pos;
        if !matches!(toks.get(p).map(|t| &t.kind), Some(TokKind::Ident(_))) {
            return false;
        }
        p += 1;
        while matches!(toks.get(p).map(|t| &t.kind), Some(TokKind::Dot)) {
            p += 1;
            if !matches!(toks.get(p).map(|t| &t.kind), Some(TokKind::Ident(_))) {
                return false;
            }
            p += 1;
        }
        matches!(
            toks.get(p).map(|t| &t.kind),
            Some(TokKind::Op(op))
                if matches!(op.as_str(), "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "**=")
        )
    }

    fn parse_public_decl(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("pub")?.line;
        let inner = self.parse_statement()?;
        match &inner {
            Stmt::FnDef(_)
            | Stmt::Let { .. }
            | Stmt::PhaseDecl { .. }
            | Stmt::MuDecl { .. }
            | Stmt::FieldDecl { .. }
            | Stmt::RegionDecl { .. }
            | Stmt::SnapshotDecl { .. }
            | Stmt::Module { .. }
            | Stmt::Use { .. } => Ok(Stmt::Export { inner: Box::new(inner), line }),
            _ => Err(LangError::at(line, "pub may only modify a module-level declaration or use")),
        }
    }

    fn parse_use(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("use")?.line;
        let mut items: Vec<UseItem> = Vec::new();
        let mut prefix: Vec<String> = Vec::new();
        self.parse_use_tree(&mut prefix, &mut items)?;
        self.expect_stmt_end()?;
        Ok(Stmt::Use { items, line })
    }

    /// 递归解析 Rust 风格的 use 树：支持嵌套分组、别名与末尾 `*` 通配。
    fn parse_use_tree(
        &mut self,
        prefix: &mut Vec<String>,
        items: &mut Vec<UseItem>,
    ) -> Result<(), LangError> {
        if self.is_op("*") {
            if prefix.is_empty() {
                return Err(LangError::at(self.cur().line, "wildcard use needs a module path"));
            }
            self.advance();
            items.push(UseItem {
                path: prefix.clone(),
                alias: None,
                glob: true,
            });
            return Ok(());
        }
        let seg = self.expect_ident()?;
        prefix.push(seg);
        if self.is_dot() {
            self.advance();
            if self.is_punct('{') {
                self.advance();
                if self.is_punct('}') {
                    return Err(LangError::at(self.cur().line, "empty use group"));
                }
                loop {
                    let mut branch = prefix.clone();
                    self.parse_use_tree(&mut branch, items)?;
                    if self.is_punct(',') {
                        self.advance();
                        if self.is_punct('}') {
                            break;
                        }
                        continue;
                    }
                    break;
                }
                self.expect_punct('}')?;
                return Ok(());
            }
            return self.parse_use_tree(prefix, items);
        }
        let alias = if self.is_ident("as") {
            self.advance();
            Some(self.expect_ident()?)
        } else {
            None
        };
        items.push(UseItem {
            path: prefix.clone(),
            alias,
            glob: false,
        });
        Ok(())
    }

    fn parse_assignment_stmt(&mut self) -> Result<Stmt, LangError> {
        let line = self.cur().line;
        let name = self.expect_path()?;
        let (op, _) = self.parse_assignment_op()?;
        let rhs = self.parse_expr()?;
        self.expect_stmt_end()?;
        let expr = wrap_compound_assignment(&name, op, rhs, line);
        Ok(Stmt::Set { name, expr, line })
    }

    fn parse_assignment_op(&mut self) -> Result<(Option<BinOp>, usize), LangError> {
        let tok = self.advance();
        let line = tok.line;
        let op = match tok.kind {
            TokKind::Op(s) => match s.as_str() {
                "=" => None,
                "+=" => Some(BinOp::Add),
                "-=" => Some(BinOp::Sub),
                "*=" => Some(BinOp::Mul),
                "/=" => Some(BinOp::Div),
                "%=" => Some(BinOp::Mod),
                "**=" => Some(BinOp::Pow),
                other => return Err(LangError::at(line, format!("expected assignment operator, got {other:?}"))),
            },
            other => return Err(LangError::at(line, format!("expected assignment operator, got {other:?}"))),
        };
        Ok((op, line))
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
                    // 区域范围两端都包含（`..` 与 `..=` 均可），与
                    // 原始原型语法一致；`for` 循环使用左闭右开 `..`。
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
        let source = self.expect_path()?;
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
        let name = self.expect_path()?;
        self.expect_keyword("by")?;
        let delta = self.parse_expr()?;
        self.expect_stmt_end()?;
        Ok(Stmt::ShiftPhase { name, delta, line })
    }

    fn parse_let(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("let")?.line;
        let name = self.expect_ident()?;
        let mut ty = None;
        if self.is_punct(':') {
            self.advance();
            ty = Some(self.parse_type_spec()?);
        }
        self.expect_op("=")?;
        let mut expr = self.parse_expr()?;
        if let Some(spec) = ty {
            // 渐进类型：静态层可证明时优化，动态值仍通过运行时断言检查。
            expr = Expr::Call {
                name: "__type_check".to_string(),
                args: vec![expr, Expr::String(spec, line)],
                line,
            };
        }
        self.expect_stmt_end()?;
        Ok(Stmt::Let { name, expr, line })
    }

    /// 解析类型标注：number/string/tensor[2,3]/phase<turns> 等。
    fn parse_type_spec(&mut self) -> Result<String, LangError> {
        let mut out = self.expect_ident()?;
        if self.is_punct('[') {
            self.advance();
            out.push('[');
            let mut first = true;
            if !self.is_punct(']') {
                loop {
                    let (d, _) = self.expect_int()?;
                    if !first { out.push(','); }
                    first = false;
                    out.push_str(&d.to_string());
                    if self.is_punct(',') {
                        self.advance();
                        continue;
                    }
                    break;
                }
            }
            self.expect_punct(']')?;
            out.push(']');
        } else if self.is_op("<") {
            self.advance();
            out.push('<');
            let param = self.expect_ident()?;
            out.push_str(&param);
            self.expect_op(">")?;
            out.push('>');
        }
        Ok(out)
    }

    fn parse_set(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("set")?.line;
        if self.is_ident("field") {
            self.advance();
            let name = self.expect_path()?;
            self.expect_op("=")?;
            let expr = self.parse_expr()?;
            self.expect_stmt_end()?;
            return Ok(Stmt::SetField { name, expr, line });
        }
        let name = self.expect_path()?;
        let (op, _) = self.parse_assignment_op()?;
        let rhs = self.parse_expr()?;
        self.expect_stmt_end()?;
        let expr = wrap_compound_assignment(&name, op, rhs, line);
        Ok(Stmt::Set { name, expr, line })
    }

    fn parse_flatten(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("flatten")?.line;
        let region = self.expect_path()?;
        let mut field_name = None;
        if self.is_ident("on") {
            self.advance();
            field_name = Some(self.expect_path()?);
        }
        self.expect_stmt_end()?;
        Ok(Stmt::Flatten { region, field_name, line })
    }

    fn parse_update(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("update")?.line;
        let mu = self.expect_path()?;
        self.expect_keyword("using")?;
        let region = self.expect_path()?;
        self.expect_keyword("from")?;
        let snapshot = self.expect_path()?;
        let mut field_name = None;
        if self.is_ident("on") {
            self.advance();
            field_name = Some(self.expect_path()?);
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
            let name = self.expect_path()?;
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
        // 允许同一行或换行后写 `} else {`。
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
        let start_or_iterable = self.parse_expr()?;
        let inclusive = match self.cur().kind {
            TokKind::DotDot => {
                self.advance();
                Some(false)
            }
            TokKind::DotDotEq => {
                self.advance();
                Some(true)
            }
            _ => None,
        };
        if let Some(inclusive) = inclusive {
            let end = self.parse_expr()?;
            self.expect_punct('{')?;
            let body = self.parse_block()?;
            self.expect_stmt_end()?;
            Ok(Stmt::For { var, start: start_or_iterable, end, inclusive, body, line })
        } else {
            self.expect_punct('{')?;
            let body = self.parse_block()?;
            self.expect_stmt_end()?;
            Ok(Stmt::ForEach { var, iterable: start_or_iterable, body, line })
        }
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
        let mut annotated: Vec<(String, String)> = Vec::new();
        if !self.is_punct(')') {
            loop {
                let pname = self.expect_ident()?;
                if self.is_punct(':') {
                    self.advance();
                    let spec = self.parse_type_spec()?;
                    annotated.push((pname.clone(), spec));
                }
                params.push(pname);
                if self.is_punct(',') {
                    self.advance();
                    continue;
                }
                break;
            }
        }
        self.expect_punct(')')?;
        let mut ret_ty = None;
        if self.is_op("->") {
            self.advance();
            ret_ty = Some(self.parse_type_spec()?);
        }
        self.expect_punct('{')?;
        let mut body = self.parse_block()?;
        self.expect_stmt_end()?;
        if !annotated.is_empty() || ret_ty.is_some() {
            let saved = body;
            body = Vec::new();
            for (p, spec) in annotated {
                let ok = Expr::Call {
                    name: "__type_ok".to_string(),
                    args: vec![Expr::Var(p, line), Expr::String(spec, line)],
                    line,
                };
                body.push(Stmt::Assert {
                    cond: BoolExpr::Compare {
                        left: ok,
                        op: CmpOp::Eq,
                        right: Expr::Number(Fraction::one(), line),
                        line,
                    },
                    line,
                });
            }
            body.extend(saved);
            if let Some(spec) = ret_ty {
                wrap_returns(&mut body, &spec, line);
            }
        }
        Ok(Function { name, params, body, line })
    }

    /// 解析 `test "name" { ... }`，生成不随普通执行运行的测试函数。
    fn parse_test_block(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("test")?.line;
        let raw_name = match self.cur().kind.clone() {
            TokKind::String(s) => { self.advance(); s }
            TokKind::Ident(s) => { self.advance(); s }
            _ => return Err(LangError::at(self.cur().line, "test expects a name")),
        };
        self.skip_newlines();
        self.expect_punct('{')?;
        let body = self.parse_block()?;
        self.expect_stmt_end()?;
        let id = self.test_id;
        self.test_id += 1;
        let safe: String = raw_name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
            .collect();
        let name = format!("__luck_test_{id}_{safe}");
        Ok(Stmt::FnDef(Function { name, params: Vec::new(), body, line }))
    }

    /// 解析并脱糖 `match` 语句：临时绑定 scrutinee 后展开为 if/else 链。
    fn parse_match(&mut self) -> Result<Stmt, LangError> {
        let line = self.expect_keyword("match")?.line;
        let subject = self.parse_expr()?;
        self.skip_newlines();
        self.expect_punct('{')?;
        self.skip_newlines();
        let mut arms: Vec<(MatchPat, Vec<Stmt>)> = Vec::new();
        while !self.is_punct('}') {
            if matches!(self.cur().kind, TokKind::Eof) {
                return Err(LangError::at(self.cur().line, "unterminated match, expected '}'"));
            }
            let pat = self.parse_match_pattern()?;
            self.expect_op("=>")?;
            self.skip_newlines();
            let body = if self.is_punct('{') {
                self.advance();
                self.parse_block()?
            } else {
                vec![self.parse_statement()?]
            };
            arms.push((pat, body));
            while self.is_punct(',') || matches!(self.cur().kind, TokKind::Newline) {
                self.advance();
            }
        }
        self.expect_punct('}')?;
        self.match_id += 1;
        let temp = format!("__match_{}", self.match_id);
        let mut next: Vec<Stmt> = Vec::new();
        for (pat, body) in arms.into_iter().rev() {
            let bindings = match_bindings(&pat, &temp, line);
            let mut then_body = bindings;
            then_body.extend(body);
            match match_condition(&pat, &temp, line) {
                None => next = then_body,
                Some(cond) => {
                    next = vec![Stmt::If {
                        cond,
                        then_body,
                        else_body: next,
                        line,
                    }];
                }
            }
        }
        let mut wrapper = vec![Stmt::Let { name: temp, expr: subject, line }];
        wrapper.extend(next);
        // 用常量真 if 提供块作用域，不把 break/continue 变成新的循环。
        Ok(Stmt::If {
            cond: BoolExpr::Compare {
                left: Expr::Number(Fraction::one(), line),
                op: CmpOp::Eq,
                right: Expr::Number(Fraction::one(), line),
                line,
            },
            then_body: wrapper,
            else_body: Vec::new(),
            line,
        })
    }

    fn parse_match_pattern(&mut self) -> Result<MatchPat, LangError> {
        if self.is_op("-") {
            let (v, _) = self.parse_signed_number()?;
            return Ok(MatchPat::Number(v));
        }
        match self.cur().kind.clone() {
            TokKind::Number(_) => {
                let (v, _) = self.parse_signed_number()?;
                Ok(MatchPat::Number(v))
            }
            TokKind::String(s) => {
                self.advance();
                Ok(MatchPat::Str(s))
            }
            TokKind::Ident(name) => {
                self.advance();
                if name == "_" {
                    return Ok(MatchPat::Wild);
                }
                if self.is_punct('(') {
                    self.advance();
                    let payload = if self.is_punct(')') {
                        self.advance();
                        None
                    } else {
                        let inner = self.expect_ident()?;
                        self.expect_punct(')')?;
                        if inner == "_" { None } else { Some(inner) }
                    };
                    return Ok(MatchPat::Variant { name, payload });
                }
                if name.chars().next().map(|c| c.is_ascii_uppercase()).unwrap_or(false) {
                    Ok(MatchPat::Variant { name, payload: None })
                } else {
                    Ok(MatchPat::Binder(name))
                }
            }
            other => Err(LangError::at(self.cur().line, format!("expected match pattern, got {other:?}"))),
        }
    }

    // ── 标量值表达式 ──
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
        // 当前记号是 {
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
            } else if self.is_punct('(') {
                let line = self.cur().line;
                let name = match expr_dotted_name(&expr) {
                    Some(name) => name,
                    None => {
                        return Err(LangError::at(
                            line,
                            "only named functions can be called; method values are not supported",
                        ));
                    }
                };
                let args = self.parse_call_args()?;
                expr = Expr::Call { name, args, line };
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn parse_call_args(&mut self) -> Result<Vec<Expr>, LangError> {
        self.expect_punct('(')?;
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
        Ok(args)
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
                        let name = self.expect_path()?;
                        Ok(Expr::Field(name, tok.line))
                    }
                    "energy" => {
                        let region = self.expect_path()?;
                        let mut field_name = None;
                        if self.is_ident("on") {
                            self.advance();
                            field_name = Some(self.expect_path()?);
                        }
                        Ok(Expr::Energy { region, field_name, line: tok.line })
                    }
                    "mu" => {
                        let name = self.expect_path()?;
                        Ok(Expr::Mu(name, tok.line))
                    }
                    "massfactor" => {
                        let name = self.expect_path()?;
                        Ok(Expr::MassFactor(name, tok.line))
                    }
                    "rci" => {
                        let name = self.expect_path()?;
                        Ok(Expr::Rci(name, tok.line))
                    }
                    "progress" => {
                        let region = self.expect_path()?;
                        self.expect_keyword("from")?;
                        let source = self.expect_path()?;
                        let mut field_name = None;
                        if self.is_ident("on") {
                            self.advance();
                            field_name = Some(self.expect_path()?);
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
                        if self.is_punct('{') && self.looks_like_struct_literal() {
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

    // ── 布尔表达式 ──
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
        // 先尝试解析带括号的布尔表达式。
        if self.is_punct('(') {
            let saved = self.pos;
            self.advance();
            if let Ok(inner) = self.parse_bool_expr() {
                if self.is_punct(')') {
                    self.advance();
                    // 若后续记号仍延续值表达式或比较，
                    // 则回溯：例如 `(1 + 2) == 3`。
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

fn expr_dotted_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Var(name, _) => Some(name.clone()),
        Expr::FieldAccess { target, field, .. } => {
            Some(format!("{}.{}", expr_dotted_name(target)?, field))
        }
        _ => None,
    }
}

fn wrap_compound_assignment(name: &str, op: Option<BinOp>, rhs: Expr, line: usize) -> Expr {
    match op {
        None => rhs,
        Some(op) => Expr::Binary {
            op,
            left: Box::new(Expr::Var(name.to_string(), line)),
            right: Box::new(rhs),
            line,
        },
    }
}

#[derive(Clone, Debug)]
enum MatchPat {
    Wild,
    Binder(String),
    Number(Fraction),
    Str(String),
    Variant { name: String, payload: Option<String> },
}

fn wrap_returns(stmts: &mut [Stmt], spec: &str, line: usize) {
    for st in stmts {
        match st {
            Stmt::Return { expr, line: rline } => {
                let old = expr.clone();
                *expr = Expr::Call {
                    name: "__type_check".to_string(),
                    args: vec![old, Expr::String(spec.to_string(), *rline)],
                    line: *rline,
                };
                let _ = line;
            }
            Stmt::If { then_body, else_body, .. } => {
                wrap_returns(then_body, spec, line);
                wrap_returns(else_body, spec, line);
            }
            Stmt::Repeat { body, .. }
            | Stmt::While { body, .. }
            | Stmt::For { body, .. }
            | Stmt::ForEach { body, .. } => wrap_returns(body, spec, line),
            Stmt::Module { body, .. } => wrap_returns(body, spec, line),
            _ => {}
        }
    }
}

fn variant_field_key(name: &str) -> String {
    match name {
        "Some" => "some".to_string(),
        "Ok" => "ok".to_string(),
        "Err" => "err".to_string(),
        other => other.to_ascii_lowercase(),
    }
}

fn match_bindings(pat: &MatchPat, temp: &str, line: usize) -> Vec<Stmt> {
    let tmp = Expr::Var(temp.to_string(), line);
    match pat {
        MatchPat::Binder(name) => vec![Stmt::Let { name: name.clone(), expr: tmp, line }],
        MatchPat::Variant { name, payload: Some(p) } => vec![Stmt::Let {
            name: p.clone(),
            expr: Expr::Call {
                name: "get".to_string(),
                args: vec![tmp, Expr::String(variant_field_key(name), line)],
                line,
            },
            line,
        }],
        _ => Vec::new(),
    }
}

fn match_condition(pat: &MatchPat, temp: &str, line: usize) -> Option<BoolExpr> {
    let subject = || Expr::Var(temp.to_string(), line);
    match pat {
        MatchPat::Wild | MatchPat::Binder(_) => None,
        MatchPat::Number(v) => Some(BoolExpr::Compare {
            left: subject(),
            op: CmpOp::Eq,
            right: Expr::Number(v.clone(), line),
            line,
        }),
        MatchPat::Str(s) => Some(BoolExpr::Compare {
            left: subject(),
            op: CmpOp::Eq,
            right: Expr::String(s.clone(), line),
            line,
        }),
        MatchPat::Variant { name, .. } => {
            let has_field = |key: &str| BoolExpr::Truthy {
                expr: Expr::Call {
                    name: "has_field".to_string(),
                    args: vec![subject(), Expr::String(key.to_string(), line)],
                    line,
                },
                line,
            };
            if name == "None" {
                let ty = BoolExpr::Compare {
                    left: Expr::Call {
                        name: "struct_name".to_string(),
                        args: vec![subject()],
                        line,
                    },
                    op: CmpOp::Eq,
                    right: Expr::String("Option".to_string(), line),
                    line,
                };
                Some(BoolExpr::And(
                    Box::new(ty),
                    Box::new(BoolExpr::Not(Box::new(has_field("some")), line)),
                    line,
                ))
            } else {
                Some(has_field(&variant_field_key(name)))
            }
        }
    }
}

pub fn parse_source(source: &str) -> Result<Vec<Stmt>, LangError> {
    let tokens = lex(source)?;
    Parser::new(tokens).parse_program()
}
