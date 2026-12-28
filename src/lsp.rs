//! 实验性 LSP 服务器（stdio）：诊断、格式化、hover、文档符号、补全。
//!
//! 范围是有意收窄的：全量同步（不做增量编辑）、不做跳转/重命名/语义高亮、
//! 不依赖第三方 crate（自带最小 JSON 解析/序列化与 Content-Length 分帧）。
//! 诊断复用核心语言与 Luck App 的检查器，格式化复用 `render_program` 与
//! `app::format_app_source`，因此 IDE 与 CLI 的行为是同一份实现。

use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};

use crate::ast;

// ─── 最小 JSON ────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Num(n) => Some(*n),
            _ => None,
        }
    }
    pub fn as_arr(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(a) => Some(a.as_slice()),
            _ => None,
        }
    }
    pub fn is_null(&self) -> bool {
        matches!(self, Json::Null)
    }
}

fn obj(pairs: Vec<(&str, Json)>) -> Json {
    Json::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn jstr(s: &str) -> Json {
    Json::Str(s.to_string())
}

fn jint(n: usize) -> Json {
    Json::Num(n as f64)
}

pub fn to_json_string(v: &Json) -> String {
    let mut out = String::new();
    write_json(v, &mut out);
    out
}

fn write_json(v: &Json, out: &mut String) {
    match v {
        Json::Null => out.push_str("null"),
        Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Json::Num(n) => {
            if n.fract() == 0.0 && n.abs() < 1e15 {
                out.push_str(&format!("{}", *n as i64));
            } else {
                out.push_str(&format!("{}", n));
            }
        }
        Json::Str(s) => {
            out.push('"');
            out.push_str(&crate::json_escape(s));
            out.push('"');
        }
        Json::Arr(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json(item, out);
            }
            out.push(']');
        }
        Json::Obj(pairs) => {
            out.push('{');
            for (i, (k, val)) in pairs.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push('"');
                out.push_str(&crate::json_escape(k));
                out.push_str("\":");
                write_json(val, out);
            }
            out.push('}');
        }
    }
}

struct JParser<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> JParser<'a> {
    fn ws(&mut self) {
        while self.i < self.b.len() && (self.b[self.i] as char).is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }
    fn value(&mut self) -> Result<Json, String> {
        self.ws();
        match self.peek() {
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b't') => self.lit("true", Json::Bool(true)),
            Some(b'f') => self.lit("false", Json::Bool(false)),
            Some(b'n') => self.lit("null", Json::Null),
            Some(_) => self.number(),
            None => Err("unexpected end of json".to_string()),
        }
    }
    fn lit(&mut self, text: &str, val: Json) -> Result<Json, String> {
        if self.b[self.i..].starts_with(text.as_bytes()) {
            self.i += text.len();
            Ok(val)
        } else {
            Err(format!("invalid json literal at byte {}", self.i))
        }
    }
    fn number(&mut self) -> Result<Json, String> {
        let start = self.i;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.' | b'e' | b'E') {
                self.i += 1;
            } else {
                break;
            }
        }
        std::str::from_utf8(&self.b[start..self.i])
            .ok()
            .and_then(|t| t.parse::<f64>().ok())
            .map(Json::Num)
            .ok_or_else(|| format!("invalid json number at byte {start}"))
    }
    fn string(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err(format!("expected string at byte {}", self.i));
        }
        self.i += 1;
        let mut out = String::new();
        loop {
            let c = self.peek().ok_or("unterminated json string")?;
            self.i += 1;
            match c {
                b'"' => return Ok(out),
                b'\\' => {
                    let e = self.peek().ok_or("unterminated json escape")?;
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hex = self
                                .b
                                .get(self.i..self.i + 4)
                                .ok_or("truncated \\u escape")?;
                            let hex = std::str::from_utf8(hex).map_err(|_| "bad \\u escape")?;
                            let code = u32::from_str_radix(hex, 16).map_err(|_| "bad \\u hex")?;
                            self.i += 4;
                            // 代理对：高代理后紧跟 \uXXXX 低代理时合成一个字符。
                            if (0xD800..0xDC00).contains(&code) {
                                if self.b.get(self.i..self.i + 2) == Some(b"\\u") {
                                    let lo_hex = self
                                        .b
                                        .get(self.i + 2..self.i + 6)
                                        .ok_or("truncated surrogate")?;
                                    let lo_hex =
                                        std::str::from_utf8(lo_hex).map_err(|_| "bad surrogate")?;
                                    let lo = u32::from_str_radix(lo_hex, 16)
                                        .map_err(|_| "bad surrogate hex")?;
                                    self.i += 6;
                                    let cp = 0x10000 + ((code - 0xD800) << 10) + (lo - 0xDC00);
                                    out.push(char::from_u32(cp).unwrap_or('\u{fffd}'));
                                } else {
                                    out.push('\u{fffd}');
                                }
                            } else {
                                out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                            }
                        }
                        other => out.push(other as char),
                    }
                }
                other => {
                    // 多字节 UTF-8：按字节长度补齐后整体解码。
                    let len = utf8_len(other);
                    let start = self.i - 1;
                    let end = (start + len).min(self.b.len());
                    self.i = end;
                    let text = std::str::from_utf8(&self.b[start..end]).map_err(|_| "bad utf8")?;
                    out.push_str(text);
                }
            }
        }
    }
    fn array(&mut self) -> Result<Json, String> {
        self.i += 1; // '['
        let mut items = Vec::new();
        loop {
            self.ws();
            if self.peek() == Some(b']') {
                self.i += 1;
                return Ok(Json::Arr(items));
            }
            items.push(self.value()?);
            self.ws();
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                }
                Some(b']') => {
                    self.i += 1;
                    return Ok(Json::Arr(items));
                }
                _ => return Err(format!("expected , or ] at byte {}", self.i)),
            }
        }
    }
    fn object(&mut self) -> Result<Json, String> {
        self.i += 1; // '{'
        let mut pairs = Vec::new();
        loop {
            self.ws();
            if self.peek() == Some(b'}') {
                self.i += 1;
                return Ok(Json::Obj(pairs));
            }
            let key = self.string()?;
            self.ws();
            if self.peek() != Some(b':') {
                return Err(format!("expected : at byte {}", self.i));
            }
            self.i += 1;
            let val = self.value()?;
            pairs.push((key, val));
            self.ws();
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                }
                Some(b'}') => {
                    self.i += 1;
                    return Ok(Json::Obj(pairs));
                }
                _ => return Err(format!("expected , or }} at byte {}", self.i)),
            }
        }
    }
}

fn utf8_len(first: u8) -> usize {
    if first < 0x80 {
        1
    } else if first >> 5 == 0b110 {
        2
    } else if first >> 4 == 0b1110 {
        3
    } else if first >> 3 == 0b11110 {
        4
    } else {
        1
    }
}

pub fn parse_json(text: &str) -> Result<Json, String> {
    let mut p = JParser { b: text.as_bytes(), i: 0 };
    let v = p.value()?;
    p.ws();
    if p.i != p.b.len() {
        return Err(format!("trailing json bytes at {}", p.i));
    }
    Ok(v)
}

// ─── 文本定位 ─────────────────────────────────────────────────────────────

fn line_starts(src: &str) -> Vec<usize> {
    let mut starts = vec![0usize];
    for (i, b) in src.bytes().enumerate() {
        if b == b'\n' {
            starts.push(i + 1);
        }
    }
    starts
}

fn byte_to_pos(src: &str, off: usize) -> (usize, usize) {
    let starts = line_starts(src);
    let off = off.min(src.len());
    let mut line = 0usize;
    for (i, s) in starts.iter().enumerate() {
        if *s <= off {
            line = i;
        } else {
            break;
        }
    }
    let col = src[starts[line]..off].chars().count();
    (line, col)
}

fn pos_to_byte(src: &str, line: usize, ch: usize) -> usize {
    let starts = line_starts(src);
    let Some(&start) = starts.get(line) else {
        return src.len();
    };
    let rest = &src[start..];
    let mut seen = 0usize;
    for (i, c) in rest.char_indices() {
        if seen == ch {
            return start + i;
        }
        if c == '\n' {
            return start + i;
        }
        seen += 1;
    }
    src.len()
}

fn is_app_source(src: &str) -> bool {
    let mut text = src;
    loop {
        text = text.trim_start();
        if let Some(rest) = text.strip_prefix("//") {
            text = rest.split_once('\n').map(|(_, t)| t).unwrap_or("");
        } else if let Some(rest) = text.strip_prefix('#') {
            text = rest.split_once('\n').map(|(_, t)| t).unwrap_or("");
        } else {
            break;
        }
    }
    text.starts_with("app ") || text.starts_with("app\"") || text.starts_with("app\n")
}

fn diag(range_start: (usize, usize), range_end: (usize, usize), severity: usize, message: &str) -> Json {
    obj(vec![
        (
            "range",
            obj(vec![
                ("start", obj(vec![("line", jint(range_start.0)), ("character", jint(range_start.1))])),
                ("end", obj(vec![("line", jint(range_end.0)), ("character", jint(range_end.1))])),
            ]),
        ),
        ("severity", jint(severity)),
        ("source", jstr("luck")),
        ("message", jstr(message)),
    ])
}

/// 从 `line N: ...` / `app parser at byte N: ...` 里提取定位。
fn err_position(src: &str, message: &str) -> (usize, usize) {
    if let Some(rest) = message.strip_prefix("line ") {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(line) = digits.parse::<usize>() {
            return (line.saturating_sub(1), 0);
        }
    }
    if let Some((_, rest)) = message.split_once("app parser at byte ") {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(off) = digits.parse::<usize>() {
            return byte_to_pos(src, off);
        }
    }
    (0, 0)
}

/// 诊断：把核心检查器 / app 校验器的结果转成 LSP 诊断。
pub fn diagnostics_for(src: &str) -> Vec<Json> {
    let mut out = Vec::new();
    if is_app_source(src) {
        match crate::app::parse_app(src) {
            Err(e) => {
                let pos = err_position(src, &e);
                out.push(diag(pos, pos, 1, &e));
            }
            Ok(app) => {
                if let Err(e) = crate::app::validate_app(&app) {
                    let pos = err_position(src, &e);
                    out.push(diag(pos, pos, 1, &e));
                } else if let Err(e) = crate::app::build_app_html(src) {
                    let pos = err_position(src, &e);
                    out.push(diag(pos, pos, 1, &e));
                }
            }
        }
        return out;
    }
    match crate::check_source(src) {
        Err(e) => {
            let pos = e.line.map(|l| (l.saturating_sub(1), 0)).unwrap_or((0, 0));
            out.push(diag(pos, pos, 1, &e.message));
        }
        Ok((analysis, _)) => {
            for msg in &analysis.errors {
                let pos = err_position(src, msg);
                out.push(diag(pos, pos, 1, msg));
            }
            for msg in &analysis.warnings {
                let pos = err_position(src, msg);
                out.push(diag(pos, pos, 2, msg));
            }
            for msg in &analysis.infos {
                let pos = err_position(src, msg);
                out.push(diag(pos, pos, 3, msg));
            }
        }
    }
    out
}

/// 格式化：app 文件走 app 格式化器，核心语言走 `render_program`。
pub fn format_document(src: &str) -> Option<String> {
    if is_app_source(src) {
        crate::app::format_app_source(src).ok()
    } else {
        crate::parse_source(src).ok().map(|p| ast::render_program(&p))
    }
}

// ─── builtin 文档表（hover / 补全）────────────────────────────────────────

fn builtin_doc(name: &str) -> Option<&'static str> {
    Some(match name {
        "hw_open" => "hw_open(profile) -> handle — 打开确定性设备模拟器（当前仅 \"gravity-field-sim\"）；需要 `luck.caps` 的 hw 能力。",
        "hw_close" => "hw_close(handle) -> 1 — 释放设备句柄；再次使用会 fail-closed 报错。",
        "hw_read" => "hw_read(handle, channel) -> value — 通道：field/raw_field/setpoint/saturated/gain/offset/fault/fault_code。",
        "hw_write" => "hw_write(handle, \"setpoint\", x) -> 1 — 写设定值；超出 [-1, 1] 安全包线即报错。",
        "hw_step" => "hw_step(handle, dt) -> field — dt 必须落在 (0, 1]，一阶确定性响应，饱和显式标记。",
        "hw_calibrate" => "hw_calibrate(handle, gain, offset) -> 1 — 设置校准增益（非零实数）与偏置。",
        "hw_inject_fault" => "hw_inject_fault(handle, kind) -> 1 — 注入 none/timeout/disconnect/bad_checksum/saturation。",
        "goal_open" => "goal_open(name, target, tolerance) -> handle — 打开持久化目标（lucky/goals/<name>.goal），需要 PERSIST 能力。",
        "goal_set" => "goal_set(handle, target, tolerance) -> 1 — 修改目标值与容差。",
        "goal_get" => "goal_get(handle, field) -> value — field：target/tolerance/status/steps。",
        "goal_step" => "goal_step(handle, value) -> status — 推进一步并返回 0（pending）/1（achieved）。",
        "goal_reset" => "goal_reset(handle) -> 1 — 清零状态与步数。",
        "goal_save" => "goal_save(handle) -> 1 — 原子写入（临时文件 + fsync + rename）。",
        "goal_exists" => "goal_exists(name) -> 0/1 — 目标文件是否存在。",
        "goal_close" => "goal_close(handle) -> 1 — 关闭目标句柄。",
        "energy_of_int" => "energy_of_int(n) -> 最小尺度几何胞腔（整数=几何能量投影）。",
        "energy_project" => "energy_project(g) -> sign * bars。",
        "energy_add" | "energy_sub" => "不相交格点并合 / 反向抵消。",
        "energy_tensor" => "张量积：能量相乘、尺度相加、相位相乘。",
        "energy_branch" => "P-NP 事件面劈分 E = E_left + E_right。",
        "energy_scale" => "边界比特成本 dim = log2(volume)。",
        "hull_state" => "hull_state(e_true, e_false) -> 能量/通量/偏差/凸包区间/标志。",
        "hull_dictionary" => "hull_dictionary(...) -> 1 bit 的五种等价读法。",
        "hull_band" => "hull_band(e, k) -> 死/中间/上半三条相位带。",
        "phase_canon" => "phase_canon(...) -> 相位规范化（相位底层）。",
        "phase_winding" | "phase_order" | "phase_quantized" | "phase_majorana" | "phase_conj" | "phase_diff"
        | "flavor_osc" => "相位底层内建（相位/扇区模型）。",
        "ui_value" => "ui_value(id) -> 输入框当前值（Luck App）。",
        "ui_clear" => "ui_clear(id) -> 清空输入框（Luck App）。",
        "navigate" => "navigate(route) -> 切换 screen（Luck App）。",
        "map_new" | "map_set" | "map_get" => "Luck App map helper。",
        "append" => "append(array, item) -> 新数组。",
        "len" => "len(x) -> 字符串/数组长度。",
        "str" => "str(x) -> 转字符串。",
        "concat" => "concat(a, b) -> 字符串拼接。",
        "split_str" | "join_str" | "range" => "字符串/数组 helper。",
        "json_parse" | "json_stringify" => "JSON 解析 / 序列化。",
        "http_get" | "http_post" => "异步 HTTP（带超时，非 2xx 报错）。",
        "storage_get" | "storage_set" => "localStorage 读写（Luck App）。",
        "read_file" => "read_file(path) -> 文本（≤ 64 MB）。",
        "write_file" => "write_file(path, text) -> 字节数（自动创建父目录）。",
        "file_exists" => "file_exists(path) -> 0/1。",
        "env" => "env(name) -> 环境变量字符串。",
        "print" => "print expr — 输出一行。",
        "assert" => "assert cond — 条件为假时以错误终止。",
        _ => return None,
    })
}

fn is_builtin_name(name: &str) -> bool {
    crate::analyzer::is_builtin(name)
        || crate::hw::is_builtin(name)
        || crate::goal::is_builtin(name)
        || crate::phase::is_builtin(name)
        || crate::energy::is_builtin(name)
        || crate::hull::is_builtin(name)
        || crate::sectors::is_builtin(name)
        || crate::pnp_math::is_builtin(name)
        || matches!(name, "print" | "assert" | "read_file" | "write_file" | "file_exists" | "env")
}

const KEYWORDS: &[&str] = &[
    "let", "set", "fn", "if", "else", "while", "for", "in", "repeat", "break", "continue", "return",
    "print", "assert", "import", "module", "use", "pub", "test", "struct", "match", "app", "state",
    "screen", "component",
];

const APP_NODES: &[&str] = &[
    "column", "row", "text", "input", "button", "list", "image", "component",
];

// ─── 文档符号与补全 ───────────────────────────────────────────────────────

fn symbol(name: &str, kind: usize, line: usize, container: Option<&str>) -> Json {
    let range = obj(vec![
        ("start", obj(vec![("line", jint(line)), ("character", jint(0))])),
        ("end", obj(vec![("line", jint(line)), ("character", jint(1))])),
    ]);
    let mut pairs = vec![
        ("name", jstr(name)),
        ("kind", jint(kind)),
        ("location", obj(vec![("range", range)])),
    ];
    if let Some(c) = container {
        pairs.push(("containerName", jstr(c)));
    }
    obj(pairs)
}

pub fn document_symbols(src: &str) -> Vec<Json> {
    let mut out = Vec::new();
    if is_app_source(src) {
        if let Ok(app) = crate::app::parse_app(src) {
            out.push(symbol(&format!("app {}", app.name), 3, 0, None));
            for (name, _) in &app.states {
                out.push(symbol(name, 13, app_item_line(src, "state", name), Some(&app.name)));
            }
            for f in &app.functions {
                out.push(symbol(
                    &format!("{}({})", f.name, f.params.join(", ")),
                    12,
                    f.line.saturating_sub(1),
                    Some(&app.name),
                ));
            }
            for c in &app.components {
                out.push(symbol(&format!("component {}", c.name), 5, app_item_line(src, "component", &c.name), Some(&app.name)));
            }
            for s in &app.screens {
                out.push(symbol(&format!("screen {}", s.name), 2, app_item_line(src, "screen", &s.name), Some(&app.name)));
            }
        }
        return out;
    }
    if let Ok(program) = crate::parse_source(src) {
        for st in &program {
            if let ast::Stmt::FnDef(f) = st {
                out.push(symbol(&f.name, 12, f.line.saturating_sub(1), None));
            }
        }
    }
    out
}

fn app_item_line(src: &str, kw: &str, name: &str) -> usize {
    let needle_bare = format!("{kw} {name}");
    let needle_q = format!("{kw} \"{name}\"");
    for (i, line) in src.lines().enumerate() {
        if line.contains(&needle_q) || line.contains(&needle_bare) {
            return i;
        }
    }
    0
}

pub fn completions(src: &str, word: &str) -> Vec<Json> {
    let mut items: Vec<Json> = Vec::new();
    let mut push = |label: String, kind: usize, detail: String| {
        if label.starts_with(word) {
            items.push(obj(vec![
                ("label", jstr(&label)),
                ("kind", jint(kind)),
                ("detail", jstr(&detail)),
            ]));
        }
    };
    for kw in KEYWORDS {
        push(kw.to_string(), 14, "keyword".to_string());
    }
    if is_app_source(src) {
        for node in APP_NODES {
            push(node.to_string(), 6, "app node".to_string());
        }
    }
    for name in [
        "hw_open", "hw_close", "hw_read", "hw_write", "hw_step", "hw_calibrate", "hw_inject_fault",
        "goal_open", "goal_set", "goal_get", "goal_step", "goal_reset", "goal_save", "goal_exists",
        "goal_close", "energy_of_int", "energy_project", "energy_add", "energy_sub",
        "energy_tensor", "energy_branch", "energy_scale", "hull_state", "hull_dictionary",
        "hull_band", "phase_canon", "phase_winding", "phase_order", "phase_quantized",
        "phase_majorana", "phase_conj", "phase_diff", "flavor_osc", "ui_value", "ui_clear",
        "navigate", "map_new", "map_set", "map_get", "append", "len", "str", "concat",
        "split_str", "join_str", "range", "json_parse", "json_stringify", "http_get", "http_post",
        "storage_get", "storage_set", "read_file", "write_file", "file_exists", "env",
    ] {
        push(name.to_string(), 3, "builtin".to_string());
    }
    if is_app_source(src) {
        if let Ok(app) = crate::app::parse_app(src) {
            for f in &app.functions {
                push(f.name.clone(), 12, format!("fn {}({})", f.name, f.params.join(", ")));
            }
            for (name, _) in &app.states {
                push(name.clone(), 6, "state".to_string());
            }
            for c in &app.components {
                push(c.name.clone(), 7, "component".to_string());
            }
            for s in &app.screens {
                push(s.name.clone(), 21, "screen".to_string());
            }
        }
    } else if let Ok(program) = crate::parse_source(src) {
        for st in &program {
            if let ast::Stmt::FnDef(f) = st {
                push(f.name.clone(), 12, format!("fn {}({})", f.name, f.params.join(", ")));
            }
        }
    }
    items
}

fn word_at(src: &str, line: usize, ch: usize) -> String {
    let off = pos_to_byte(src, line, ch);
    let bytes = src.as_bytes();
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut start = off.min(bytes.len());
    while start > 0 && is_word(bytes[start - 1]) {
        start -= 1;
    }
    let mut end = off.min(bytes.len());
    while end < bytes.len() && is_word(bytes[end]) {
        end += 1;
    }
    String::from_utf8_lossy(&bytes[start..end]).to_string()
}

fn hover_for(src: &str, word: &str) -> Option<String> {
    if word.is_empty() {
        return None;
    }
    if let Some(doc) = builtin_doc(word) {
        return Some(format!("**{word}** — builtin\n\n{doc}"));
    }
    if is_builtin_name(word) {
        let arity = crate::analyzer::builtin_arity(word)
            .map(|n| format!("{n} 个参数"))
            .unwrap_or_else(|| "变参".to_string());
        return Some(format!("**{word}** — builtin（{arity}）"));
    }
    // 用户声明的函数：给出签名行
    if is_app_source(src) {
        if let Ok(app) = crate::app::parse_app(src) {
            for f in &app.functions {
                if f.name == word {
                    return Some(format!("**fn {}**({}) — app 处理函数", f.name, f.params.join(", ")));
                }
            }
        }
    } else if let Ok(program) = crate::parse_source(src) {
        for st in &program {
            if let ast::Stmt::FnDef(f) = st {
                if f.name == word {
                    return Some(format!("**fn {}**({})", f.name, f.params.join(", ")));
                }
            }
        }
    }
    None
}

// ─── 服务器 ───────────────────────────────────────────────────────────────

#[derive(Default)]
pub struct Server {
    pub docs: BTreeMap<String, String>,
}

impl Server {
    pub fn new() -> Self {
        Self::default()
    }

    /// 处理一条消息，返回需要发送的消息（响应或通知）。
    pub fn handle(&mut self, msg: &Json) -> Vec<Json> {
        let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let id = msg.get("id").cloned();
        let params = msg.get("params").cloned().unwrap_or(Json::Null);
        let respond = |result: Json| match &id {
            Some(id) => vec![obj(vec![("jsonrpc", jstr("2.0")), ("id", id.clone()), ("result", result)])],
            None => Vec::new(),
        };
        match method {
            "initialize" => respond(obj(vec![
                (
                    "capabilities",
                    obj(vec![
                        (
                            "textDocumentSync",
                            obj(vec![("openClose", Json::Bool(true)), ("change", jint(1))]),
                        ),
                        ("hoverProvider", Json::Bool(true)),
                        ("documentFormattingProvider", Json::Bool(true)),
                        ("documentSymbolProvider", Json::Bool(true)),
                        (
                            "completionProvider",
                            obj(vec![("triggerCharacters", Json::Arr(vec![jstr("_")]))]),
                        ),
                    ]),
                ),
                ("serverInfo", obj(vec![("name", jstr("luck-lsp")), ("version", jstr(crate::LUCK_VERSION))])),
            ])),
            "initialized" => vec![],
            "shutdown" => respond(Json::Null),
            "textDocument/didOpen" => {
                let Some(td) = params.get("textDocument") else {
                    return vec![];
                };
                let uri = td.get("uri").and_then(|u| u.as_str()).unwrap_or("").to_string();
                let text = td.get("text").and_then(|t| t.as_str()).unwrap_or("").to_string();
                self.docs.insert(uri.clone(), text.clone());
                vec![self.publish(&uri)]
            }
            "textDocument/didChange" => {
                let uri = params
                    .get("textDocument")
                    .and_then(|t| t.get("uri"))
                    .and_then(|u| u.as_str())
                    .unwrap_or("")
                    .to_string();
                if let Some(changes) = params.get("contentChanges").and_then(|c| c.as_arr()) {
                    if let Some(last) = changes.last() {
                        if let Some(text) = last.get("text").and_then(|t| t.as_str()) {
                            self.docs.insert(uri.clone(), text.to_string());
                        }
                    }
                }
                vec![self.publish(&uri)]
            }
            "textDocument/didClose" => {
                let uri = params
                    .get("textDocument")
                    .and_then(|t| t.get("uri"))
                    .and_then(|u| u.as_str())
                    .unwrap_or("")
                    .to_string();
                self.docs.remove(&uri);
                vec![self.publish_diags(&uri, Vec::new())]
            }
            "textDocument/formatting" => {
                let uri = params
                    .get("textDocument")
                    .and_then(|t| t.get("uri"))
                    .and_then(|u| u.as_str())
                    .unwrap_or("")
                    .to_string();
                let Some(src) = self.docs.get(&uri).cloned() else {
                    return respond(Json::Null);
                };
                let Some(formatted) = format_document(&src) else {
                    return respond(Json::Null);
                };
                if formatted == src {
                    return respond(Json::Arr(vec![]));
                }
                let (end_line, end_char) = byte_to_pos(&src, src.len());
                respond(Json::Arr(vec![obj(vec![
                    (
                        "range",
                        obj(vec![
                            ("start", obj(vec![("line", jint(0)), ("character", jint(0))])),
                            ("end", obj(vec![("line", jint(end_line)), ("character", jint(end_char))])),
                        ]),
                    ),
                    ("newText", jstr(&formatted)),
                ])]))
            }
            "textDocument/hover" => {
                let uri = params
                    .get("textDocument")
                    .and_then(|t| t.get("uri"))
                    .and_then(|u| u.as_str())
                    .unwrap_or("")
                    .to_string();
                let line = params
                    .get("position")
                    .and_then(|p| p.get("line"))
                    .and_then(|l| l.as_f64())
                    .unwrap_or(0.0) as usize;
                let ch = params
                    .get("position")
                    .and_then(|p| p.get("character"))
                    .and_then(|c| c.as_f64())
                    .unwrap_or(0.0) as usize;
                let Some(src) = self.docs.get(&uri) else {
                    return respond(Json::Null);
                };
                let word = word_at(src, line, ch);
                match hover_for(src, &word) {
                    Some(text) => respond(obj(vec![
                        (
                            "contents",
                            obj(vec![("kind", jstr("markdown")), ("value", jstr(&text))]),
                        ),
                        (
                            "range",
                            obj(vec![
                                ("start", obj(vec![("line", jint(line)), ("character", jint(ch))])),
                                ("end", obj(vec![("line", jint(line)), ("character", jint(ch + word.chars().count()))])),
                            ]),
                        ),
                    ])),
                    None => respond(Json::Null),
                }
            }
            "textDocument/documentSymbol" => {
                let uri = params
                    .get("textDocument")
                    .and_then(|t| t.get("uri"))
                    .and_then(|u| u.as_str())
                    .unwrap_or("")
                    .to_string();
                let Some(src) = self.docs.get(&uri) else {
                    return respond(Json::Arr(vec![]));
                };
                respond(Json::Arr(document_symbols(src)))
            }
            "textDocument/completion" => {
                let uri = params
                    .get("textDocument")
                    .and_then(|t| t.get("uri"))
                    .and_then(|u| u.as_str())
                    .unwrap_or("")
                    .to_string();
                let line = params
                    .get("position")
                    .and_then(|p| p.get("line"))
                    .and_then(|l| l.as_f64())
                    .unwrap_or(0.0) as usize;
                let ch = params
                    .get("position")
                    .and_then(|p| p.get("character"))
                    .and_then(|c| c.as_f64())
                    .unwrap_or(0.0) as usize;
                let Some(src) = self.docs.get(&uri) else {
                    return respond(obj(vec![("isIncomplete", Json::Bool(false)), ("items", Json::Arr(vec![]))]));
                };
                let off = pos_to_byte(src, line, ch);
                let bytes = src.as_bytes();
                let mut start = off.min(bytes.len());
                while start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_') {
                    start -= 1;
                }
                let word = String::from_utf8_lossy(&bytes[start..off.min(bytes.len())]).to_string();
                respond(obj(vec![
                    ("isIncomplete", Json::Bool(false)),
                    ("items", Json::Arr(completions(src, &word))),
                ]))
            }
            _ => match id {
                Some(id) => vec![obj(vec![
                    ("jsonrpc", jstr("2.0")),
                    ("id", id),
                    (
                        "error",
                        obj(vec![("code", Json::Num(-32601.0)), ("message", jstr(&format!("method not found: {method}")))]),
                    ),
                ])],
                None => vec![],
            },
        }
    }

    fn publish(&self, uri: &str) -> Json {
        let diags = match self.docs.get(uri) {
            Some(src) => diagnostics_for(src),
            None => Vec::new(),
        };
        self.publish_diags(uri, diags)
    }

    fn publish_diags(&self, uri: &str, diags: Vec<Json>) -> Json {
        obj(vec![
            ("jsonrpc", jstr("2.0")),
            ("method", jstr("textDocument/publishDiagnostics")),
            ("params", obj(vec![("uri", jstr(uri)), ("diagnostics", Json::Arr(diags))])),
        ])
    }
}

// ─── stdio 传输 ───────────────────────────────────────────────────────────

fn read_message(reader: &mut impl BufRead) -> Result<Option<String>, String> {
    let mut len: Option<usize> = None;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            if len.is_none() {
                continue;
            }
            break;
        }
        if let Some(rest) = trimmed.strip_prefix("Content-Length:") {
            len = rest.trim().parse::<usize>().ok();
        }
    }
    let len = len.unwrap_or(0);
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf).map_err(|e| e.to_string())?;
    String::from_utf8(buf)
        .map(Some)
        .map_err(|e| format!("invalid utf8 in message: {e}"))
}

pub fn write_message(out: &mut impl Write, body: &str) -> Result<(), String> {
    write!(out, "Content-Length: {}\r\n\r\n{}", body.len(), body).map_err(|e| e.to_string())?;
    out.flush().map_err(|e| e.to_string())
}

/// 驱动一个完整的 stdio 会话：读到 EOF 或收到 `exit` 为止。
pub fn serve(reader: &mut impl BufRead, out: &mut impl Write) -> Result<(), String> {
    let mut server = Server::new();
    loop {
        let Some(body) = read_message(reader)? else {
            break;
        };
        let Ok(msg) = parse_json(&body) else {
            // 不能解析的帧：跳过而不是崩溃。
            continue;
        };
        let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("").to_string();
        let responses = server.handle(&msg);
        for r in responses {
            write_message(out, &to_json_string(&r))?;
        }
        if method == "exit" {
            break;
        }
    }
    Ok(())
}

pub fn serve_stdio() -> Result<(), String> {
    let stdin = io::stdin();
    let mut reader = stdin.lock();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    serve(&mut reader, &mut out)
}
