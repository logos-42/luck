use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::rc::Rc;

use crate::fraction::Fraction;
use crate::value::{PhaseValue, Tensor, Value};

fn into_num(v: Value, what: &str) -> Result<Fraction, String> {
    match v {
        Value::Number(n) => Ok(n),
        other => Err(format!("{what} requires a number, got {}", other.type_name())),
    }
}

fn as_num(v: &Value, what: &str) -> Result<Fraction, String> {
    match v {
        Value::Number(n) => Ok(n.clone()),
        other => Err(format!("{what} requires a number, got {}", other.type_name())),
    }
}

fn as_usize(v: &Value, what: &str) -> Result<usize, String> {
    as_num(v, what)?.to_nonneg_integer(usize::MAX)
}

fn numbers_from_value(v: Value, what: &str) -> Result<Vec<Fraction>, String> {
    match v {
        Value::Array(items) => Rc::unwrap_or_clone(items)
            .into_iter()
            .map(|x| into_num(x, what))
            .collect::<Result<Vec<_>, _>>(),
        Value::Tensor(t) if t.rank() == 1 => Ok(t.data),
        other => Err(format!("{what} requires a numeric array, got {}", other.type_name())),
    }
}

fn array_of_numbers(xs: Vec<Fraction>) -> Value {
    Value::array(xs.into_iter().map(Value::Number).collect())
}

pub fn value_to_field_values(v: Value) -> Result<Vec<Fraction>, String> {
    numbers_from_value(v, "set field")
}

fn elementwise_unary(v: Value, what: &str, f: &dyn Fn(Fraction) -> Result<Fraction, String>) -> Result<Value, String> {
    match v {
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in Rc::unwrap_or_clone(items) {
                out.push(match item {
                    Value::Number(n) => Value::Number(f(n)?),
                    Value::Array(_) | Value::Tensor(_) => elementwise_unary(item, what, f)?,
                    other => return Err(format!("{what} requires numeric data, got {}", other.type_name())),
                });
            }
            Ok(Value::array(out))
        }
        Value::Tensor(t) => {
            let mut data = Vec::with_capacity(t.data.len());
            for n in t.data {
                data.push(f(n)?);
            }
            Ok(Value::Tensor(Tensor::new(t.shape, data)?))
        }
        Value::Number(n) => Ok(Value::Number(f(n)?)),
        other => Err(format!("{what} requires numeric data, got {}", other.type_name())),
    }
}

pub fn neg_value(v: Value) -> Result<Value, String> {
    match v {
        Value::Number(n) => Ok(Value::Number(-n)),
        Value::Phase(mut p) => {
            p.turns = -p.turns;
            Ok(Value::Phase(p))
        }
        other => elementwise_unary(other, "negation", &|n| Ok(-n)),
    }
}

pub fn abs_value(v: Value) -> Result<Value, String> {
    match v {
        Value::Number(n) => Ok(Value::Number(n.abs())),
        other => elementwise_unary(other, "abs", &|n| Ok(n.abs())),
    }
}

fn add_phase_number(mut p: PhaseValue, n: Fraction) -> Value {
    p.turns = p.turns + n;
    Value::Phase(p)
}

pub fn add_values(a: Value, b: Value) -> Result<Value, String> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => Ok(Value::Number(x + y)),
        (Value::String(x), Value::String(y)) => Ok(Value::string(format!("{}{}", x.as_str(), y.as_str()))),
        (Value::Array(x), Value::Array(y)) => {
            let mut x = Rc::unwrap_or_clone(x);
            x.extend(y.iter().cloned());
            Ok(Value::array(x))
        }
        (Value::Phase(p), Value::Number(n)) => Ok(add_phase_number(p, n)),
        (Value::Number(n), Value::Phase(p)) => Ok(add_phase_number(p, n)),
        (Value::Phase(mut p), Value::Phase(q)) => {
            p.turns = p.turns + q.turns;
            if p.direction.is_empty() {
                p.direction = q.direction;
            } else if !q.direction.is_empty() {
                if p.direction.len() != q.direction.len() {
                    return Err("phase directions have different dimensions".to_string());
                }
                for (x, y) in p.direction.iter_mut().zip(q.direction.into_iter()) {
                    *x = x.clone() + y;
                }
            }
            Ok(Value::Phase(p))
        }
        (Value::Tensor(x), Value::Tensor(y)) if x.shape == y.shape => {
            let data = x
                .data
                .into_iter()
                .zip(y.data.into_iter())
                .map(|(a, b)| a + b)
                .collect();
            Ok(Value::Tensor(Tensor::new(x.shape, data)?))
        }
        (Value::Tensor(t), Value::Number(n)) => {
            let data = t.data.into_iter().map(|a| a + n.clone()).collect();
            Ok(Value::Tensor(Tensor::new(t.shape, data)?))
        }
        (Value::Number(n), Value::Tensor(t)) => {
            let data = t.data.into_iter().map(|a| a + n.clone()).collect();
            Ok(Value::Tensor(Tensor::new(t.shape, data)?))
        }
        (Value::Array(items), Value::Number(n)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in Rc::unwrap_or_clone(items) {
                out.push(add_values(item, Value::Number(n.clone()))?);
            }
            Ok(Value::array(out))
        }
        (Value::Number(n), Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in Rc::unwrap_or_clone(items) {
                out.push(add_values(Value::Number(n.clone()), item)?);
            }
            Ok(Value::array(out))
        }
        (x, y) => Err(format!(
            "cannot add {} and {}",
            x.type_name(),
            y.type_name()
        )),
    }
}

pub fn sub_values(a: Value, b: Value) -> Result<Value, String> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => Ok(Value::Number(x - y)),
        (Value::Phase(mut p), Value::Number(n)) => {
            p.turns = p.turns - n;
            Ok(Value::Phase(p))
        }
        (Value::Phase(mut p), Value::Phase(q)) => {
            p.turns = p.turns - q.turns;
            Ok(Value::Phase(p))
        }
        (Value::Tensor(x), Value::Tensor(y)) if x.shape == y.shape => {
            let data = x
                .data
                .into_iter()
                .zip(y.data.into_iter())
                .map(|(a, b)| a - b)
                .collect();
            Ok(Value::Tensor(Tensor::new(x.shape, data)?))
        }
        (Value::Tensor(t), Value::Number(n)) => {
            let data = t.data.into_iter().map(|a| a - n.clone()).collect();
            Ok(Value::Tensor(Tensor::new(t.shape, data)?))
        }
        (Value::Number(n), Value::Tensor(t)) => {
            let data = t.data.into_iter().map(|a| n.clone() - a).collect();
            Ok(Value::Tensor(Tensor::new(t.shape, data)?))
        }
        (Value::Array(items), Value::Number(n)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in Rc::unwrap_or_clone(items) {
                out.push(sub_values(item, Value::Number(n.clone()))?);
            }
            Ok(Value::array(out))
        }
        (x, y) => Err(format!(
            "cannot subtract {} and {}",
            x.type_name(),
            y.type_name()
        )),
    }
}

fn scale_array(items: Rc<Vec<Value>>, n: &Fraction, what: &str) -> Result<Value, String> {
    let mut out = Vec::with_capacity(items.len());
    for item in Rc::unwrap_or_clone(items) {
        out.push(match item {
            Value::Number(x) => Value::Number(x * n.clone()),
            Value::Array(_) | Value::Tensor(_) => scale_value(item, n.clone(), what)?,
            other => return Err(format!("{what} requires numeric data, got {}", other.type_name())),
        });
    }
    Ok(Value::array(out))
}

fn scale_value(v: Value, n: Fraction, what: &str) -> Result<Value, String> {
    match v {
        Value::Number(x) => Ok(Value::Number(x * n)),
        Value::Array(items) => scale_array(items, &n, what),
        Value::Tensor(t) => {
            let data = t.data.into_iter().map(|x| x * n.clone()).collect();
            Ok(Value::Tensor(Tensor::new(t.shape, data)?))
        }
        other => Err(format!("{what} requires numeric data, got {}", other.type_name())),
    }
}

pub fn mul_values(a: Value, b: Value) -> Result<Value, String> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => Ok(Value::Number(x * y)),
        (Value::Number(n), other) => scale_value(other, n, "multiplication"),
        (other, Value::Number(n)) => scale_value(other, n, "multiplication"),
        (Value::Tensor(x), Value::Tensor(y)) if x.shape == y.shape => {
            let data = x
                .data
                .into_iter()
                .zip(y.data.into_iter())
                .map(|(a, b)| a * b)
                .collect();
            Ok(Value::Tensor(Tensor::new(x.shape, data)?))
        }
        (x, y) => Err(format!(
            "cannot multiply {} and {}",
            x.type_name(),
            y.type_name()
        )),
    }
}

pub fn div_values(a: Value, b: Value) -> Result<Value, String> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => Ok(Value::Number(x.checked_div(&y)?)),
        (other, Value::Number(n)) => {
            if n.is_zero() {
                return Err("division by zero".to_string());
            }
            scale_value(other, Fraction::one().checked_div(&n)?, "division")
        }
        (x, y) => Err(format!(
            "cannot divide {} by {}",
            x.type_name(),
            y.type_name()
        )),
    }
}

pub fn mod_values(a: Value, b: Value) -> Result<Value, String> {
    let x = into_num(a, "modulo")?;
    let y = into_num(b, "modulo")?;
    if y.is_zero() {
        return Err("modulo by zero".to_string());
    }
    if !x.is_real() || !y.is_real() {
        return Err("modulo requires real operands".to_string());
    }
    let q = x.checked_div(&y)?.to_floor()?;
    Ok(Value::Number(x - q * y))
}

pub fn pow_values(a: Value, b: Value) -> Result<Value, String> {
    let x = into_num(a, "power")?;
    let y = into_num(b, "power")?;
    Ok(Value::Number(x.pow_number(&y)?))
}

pub fn order_values(a: &Value, b: &Value) -> Result<Ordering, String> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x
            .partial_cmp(y)
            .ok_or_else(|| "comparison with NaN is undefined".to_string()),
        (Value::String(x), Value::String(y)) => Ok(x.as_str().cmp(y.as_str())),
        (x, y) => Err(format!(
            "cannot order {} and {}",
            x.type_name(),
            y.type_name()
        )),
    }
}

pub fn index_value(target: Value, index: Value) -> Result<Value, String> {
    match target {
        Value::Array(items) => {
            let idx = into_num(index, "array index")?.to_nonneg_integer(usize::MAX)?;
            items
                .get(idx)
                .cloned()
                .ok_or_else(|| format!("array index {idx} out of bounds (length {})", items.len()))
        }
        Value::String(s) => {
            let idx = into_num(index, "string index")?.to_nonneg_integer(usize::MAX)?;
            s.nth_char(idx)
                .map(|c| Value::string(c.to_string()))
                .ok_or_else(|| format!("string index {idx} out of bounds (length {})", s.char_len()))
        }
        Value::Struct(_, fields) => match index {
            Value::String(key) => fields
                .get(key.as_str())
                .cloned()
                .ok_or_else(|| format!("struct has no field {key:?}")),
            other => Err(format!(
                "struct index must be a string, got {}",
                other.type_name()
            )),
        },
        Value::Tensor(t) => {
            let indices = match index {
                Value::Number(n) => vec![n.to_nonneg_integer(usize::MAX)?],
                Value::Array(items) => Rc::unwrap_or_clone(items)
                    .into_iter()
                    .map(|v| into_num(v, "tensor index")?.to_nonneg_integer(usize::MAX))
                    .collect::<Result<Vec<_>, _>>()?,
                other => {
                    return Err(format!(
                        "tensor index must be a number or index array, got {}",
                        other.type_name()
                    ))
                }
            };
            let flat = t.index(&indices)?;
            Ok(Value::Number(t.data[flat].clone()))
        }
        Value::Section { phase, normal } => match index {
            Value::String(key) => match key.as_str() {
                "phase" => Ok(Value::Phase(phase)),
                "normal" => Ok(array_of_numbers(normal)),
                "turns" => Ok(Value::Number(phase.turns)),
                other => Err(format!("section has no field {other:?}")),
            },
            other => Err(format!(
                "section index must be a string, got {}",
                other.type_name()
            )),
        },
        Value::Phase(p) => match index {
            Value::String(key) => match key.as_str() {
                "turns" => Ok(Value::Number(p.turns)),
                "direction" => Ok(array_of_numbers(p.direction)),
                "amplitude" => Ok(Value::Number(p.amplitude)),
                other => Err(format!("phase has no field {other:?}")),
            },
            Value::Number(n) => {
                let idx = n.to_nonneg_integer(usize::MAX)?;
                p.direction
                    .get(idx)
                    .cloned()
                    .map(Value::Number)
                    .ok_or_else(|| format!("phase direction index {idx} out of bounds"))
            }
            other => Err(format!(
                "phase index must be a string or number, got {}",
                other.type_name()
            )),
        },
        other => Err(format!("cannot index {}", other.type_name())),
    }
}

fn expect_args(args: &[Value], n: usize, name: &str) -> Result<(), String> {
    if args.len() != n {
        Err(format!("builtin {name} expects {n} argument(s), got {}", args.len()))
    } else {
        Ok(())
    }
}

fn phase_from_value(v: Value, what: &str) -> Result<PhaseValue, String> {
    v.as_phase().map_err(|e| format!("{what}: {e}"))
}

fn complex_sum_phases(phases: Vec<PhaseValue>, weights: Vec<f64>, normals: Option<Vec<Vec<Fraction>>>) -> Result<PhaseValue, String> {
    if phases.is_empty() {
        return Err("combine requires at least one phase/section".to_string());
    }
    let mut re = 0.0f64;
    let mut im = 0.0f64;
    let mut out_dir: Vec<Fraction> = Vec::new();
    let mut dir_set = false;
    for (idx, p) in phases.iter().enumerate() {
        let angle = p.turns.to_f64() * std::f64::consts::TAU;
        let amp = p.amplitude.to_f64() * weights.get(idx).copied().unwrap_or(1.0);
        re += amp * angle.cos();
        im += amp * angle.sin();
        if let Some(normals) = &normals {
            let n = &normals[idx];
            if out_dir.len() < n.len() {
                out_dir.resize(n.len(), Fraction::zero());
            }
            for (slot, val) in out_dir.iter_mut().zip(n.iter()) {
                *slot = slot.clone() + val.clone() * Fraction::from_float(weights.get(idx).copied().unwrap_or(1.0));
            }
        } else if !p.direction.is_empty() && !dir_set {
            out_dir = p.direction.clone();
            dir_set = true;
        }
    }
    let turns = Fraction::from_float(im.atan2(re) / std::f64::consts::TAU);
    let amplitude = Fraction::from_float((re * re + im * im).sqrt());
    Ok(PhaseValue {
        turns,
        direction: out_dir,
        amplitude,
    })
}

/// 扫描原语实现：ASCII 串走字节索引快路径（char 索引 == 字节索引），
/// 非 ASCII 回退到 char 向量。
fn scan_run(text: &crate::value::StrData, start: usize, charset: &str, want_in: bool) -> usize {
    if text.is_ascii() {
        let bytes = text.as_str().as_bytes();
        let mut mask = [false; 256];
        for b in charset.bytes() {
            mask[b as usize] = true;
        }
        let mut j = start.min(bytes.len());
        while j < bytes.len() && mask[bytes[j] as usize] == want_in {
            j += 1;
        }
        j
    } else {
        text.scan_chars(start, charset, want_in)
    }
}

/// 词法字符分类（供 char_class / char_class_at 使用）：
/// 0=空白/分隔(空格\t\n\r;) 1=标识符首字符(字母/_/数字续接另判) 2=数字 3=引号
/// 4=斜杠 5=井号 6=其他
pub(crate) fn char_class_of(c: char) -> i128 {
    let o = c as u32;
    if o == 32 || o == 9 || o == 10 || o == 13 || o == 59 {
        0
    } else if (97..=122).contains(&o) || (65..=90).contains(&o) || o == 95 {
        1
    } else if (48..=57).contains(&o) {
        2
    } else if o == 34 {
        3
    } else if o == 47 {
        4
    } else if o == 35 {
        5
    } else {
        6
    }
}

fn str_char_at(text: &crate::value::StrData, idx: usize) -> Option<char> {
    if text.is_ascii() {
        text.as_str().as_bytes().get(idx).map(|b| *b as char)
    } else {
        text.nth_char(idx)
    }
}

fn str_class_at(text: &crate::value::StrData, idx: usize) -> i128 {
    str_char_at(text, idx).map(char_class_of).unwrap_or(0)
}

/// 边界表式词法投影：一次调用返回 `[next_index, token_text]`（空白/注释在内部跳过；
/// 无 token 时 `token_text` 为空串且 next = 字符长度）。语义与 luckc 的 tokenize 逐字节一致：
/// 空白(空格\t\n\r;)跳过、# 与 // 到行尾注释、字符串保留转义原样（含两端引号）、
/// 数字/标识符取扫描跨度、双字符比较符 <= >= == !=、其余单字符。
fn lex_next_token(text: &crate::value::StrData, start: usize) -> (usize, String, i128) {
    let n = text.char_len_fast();
    let mut i = start.min(n);
    loop {
        if i >= n {
            return (n, String::new(), 23);
        }
        let cl = str_class_at(text, i);
        if cl == 0 {
            i = scan_run(text, i, " \t\n\r;", true);
        } else if cl == 5 {
            i = scan_run(text, i, "\n", false);
        } else if cl == 4 {
            if i + 1 < n && str_class_at(text, i + 1) == 4 {
                i = scan_run(text, i, "\n", false);
            } else {
                return (i + 1, "/".to_string(), 12);
            }
        } else {
            break;
        }
    }
    let cl = str_class_at(text, i);
    if cl == 1 {
        let j = scan_run(
            text,
            i,
            "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_",
            true,
        );
        return (j, text.slice_chars(i, j), 0);
    }
    if cl == 2 {
        let j = scan_run(text, i, "0123456789", true);
        return (j, text.slice_chars(i, j), 1);
    }
    if cl == 3 {
        let mut t = String::from("\"");
        let mut j = i + 1;
        while j < n {
            let k = scan_run(text, j, "\"\\", false);
            t.push_str(&text.slice_chars(j, k));
            if k >= n {
                j = k;
                break;
            }
            if str_char_at(text, k) == Some('\\') && k + 1 < n {
                t.push_str(&text.slice_chars(k, k + 2));
                j = k + 2;
            } else {
                j = k;
                break;
            }
        }
        t.push('"');
        return (j + 1, t, 2);
    }
    let c1 = str_char_at(text, i).map(|c| c.to_string()).unwrap_or_default();
    if i + 1 < n {
        let c2 = str_char_at(text, i + 1).map(|c| c.to_string()).unwrap_or_default();
        let two = format!("{c1}{c2}");
        let two_kind = match two.as_str() {
            "==" => Some(3),
            "!=" => Some(4),
            "<=" => Some(6),
            ">=" => Some(8),
            _ => None,
        };
        if let Some(kd) = two_kind {
            return (i + 2, two, kd);
        }
    }
    let kd = match c1.as_str() {
        "<" => 5,
        ">" => 7,
        "+" => 9,
        "-" => 10,
        "*" => 11,
        "/" => 12,
        "%" => 13,
        "(" => 14,
        ")" => 15,
        "[" => 16,
        "]" => 17,
        "{" => 18,
        "}" => 19,
        "," => 20,
        "." => 21,
        "=" => 22,
        _ => 23,
    };
    (i + 1, c1, kd)
}

fn lex_piece_tokens(piece: &str) -> Option<Vec<(String, i128)>> {
    let sd = crate::value::StrData::new(piece.to_string());
    let n = sd.char_len_fast();
    // 安全检查：块内不得有跨行未闭合字符串（否则回退到整源顺序词法）
    let mut i = 0usize;
    while i < n {
        let cl = str_class_at(&sd, i);
        if cl == 0 {
            i = scan_run(&sd, i, " \t\n\r;", true);
        } else if cl == 5 {
            i = scan_run(&sd, i, "\n", false);
        } else if cl == 4 {
            if i + 1 < n && str_class_at(&sd, i + 1) == 4 {
                i = scan_run(&sd, i, "\n", false);
            } else {
                i += 1;
            }
        } else if cl == 3 {
            let mut j = i + 1;
            let mut closed = false;
            while j < n {
                let k = scan_run(&sd, j, "\"\\", false);
                if k >= n {
                    j = k;
                    break;
                }
                if str_char_at(&sd, k) == Some('\\') && k + 1 < n {
                    j = k + 2;
                } else {
                    closed = true;
                    j = k;
                    break;
                }
            }
            if !closed {
                return None;
            }
            i = j + 1;
        } else if cl == 1 {
            i = scan_run(
                &sd,
                i,
                "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_",
                true,
            );
        } else if cl == 2 {
            i = scan_run(&sd, i, "0123456789", true);
        } else {
            i += 1;
        }
    }
    let mut out: Vec<(String, i128)> = Vec::new();
    let mut j = 0usize;
    while j < n {
        let (next, tok, kd) = lex_next_token(&sd, j);
        if next <= j {
            break;
        }
        j = next;
        if !tok.is_empty() {
            out.push((tok, kd));
        }
    }
    Some(out)
}

fn build_tokenize_values(tok_texts: &[String], kinds_i: &[i128]) -> (Vec<Value>, Vec<Value>, Vec<Value>) {
    let toks: Vec<Value> = tok_texts.iter().map(|t| Value::string(t.clone())).collect();
    let kinds: Vec<Value> = kinds_i
        .iter()
        .map(|k| Value::Number(Fraction::from_i128(*k)))
        .collect();
    let mut ends: Vec<i128> = vec![-1; tok_texts.len()];
    let mut stack: Vec<usize> = Vec::new();
    for (idx, t) in tok_texts.iter().enumerate() {
        if t == "{" {
            stack.push(idx);
        } else if t == "}" {
            if let Some(open) = stack.pop() {
                ends[open] = idx as i128;
            }
        }
    }
    let braces: Vec<Value> = ends
        .into_iter()
        .map(|x| Value::Number(Fraction::from_i128(x)))
        .collect();
    (toks, kinds, braces)
}

fn split_newline_ranges(s: &str, threads: usize) -> Vec<(usize, usize)> {
    let bytes = s.as_bytes();
    let mut cuts: Vec<usize> = vec![0];
    for (i, b) in bytes.iter().enumerate() {
        if *b == b'\n' {
            cuts.push(i + 1);
        }
    }
    if *cuts.last().unwrap() != s.len() {
        cuts.push(s.len());
    }
    let total = s.len();
    let mut bounds: Vec<(usize, usize)> = Vec::new();
    let mut start = 0usize;
    let mut idx = 0usize;
    for part in 1..threads {
        let target = total * part / threads;
        while idx < cuts.len() && cuts[idx] < target {
            idx += 1;
        }
        let cut = if idx < cuts.len() { cuts[idx] } else { total };
        if cut > start && cut < total {
            bounds.push((start, cut));
            start = cut;
        }
    }
    if start < total {
        bounds.push((start, total));
    }
    bounds
}

fn tokenize_all_values_parallel(
    text: &crate::value::StrData,
    threads: usize,
) -> Option<(Vec<Value>, Vec<Value>, Vec<Value>)> {
    let s = text.as_str();
    let bounds = split_newline_ranges(s, threads);
    if bounds.len() < 2 {
        return None;
    }
    let pieces: Vec<String> = bounds.iter().map(|&(a, b)| s[a..b].to_string()).collect();
    let mut results: Vec<Option<Vec<(String, i128)>>> = Vec::with_capacity(pieces.len());
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for piece in pieces {
            handles.push(scope.spawn(move || lex_piece_tokens(&piece)));
        }
        for h in handles {
            results.push(h.join().ok().flatten());
        }
    });
    if results.iter().any(|r| r.is_none()) {
        return None;
    }
    let mut tok_texts: Vec<String> = Vec::new();
    let mut kinds_i: Vec<i128> = Vec::new();
    for part in results.into_iter().flatten() {
        for (t, k) in part {
            tok_texts.push(t);
            kinds_i.push(k);
        }
    }
    Some(build_tokenize_values(&tok_texts, &kinds_i))
}

fn tokenize_all_values(text: &crate::value::StrData) -> (Vec<Value>, Vec<Value>, Vec<Value>) {
    if text.as_str().len() >= 4096 {
        let threads = std::thread::available_parallelism()
            .map(|x| x.get())
            .unwrap_or(1)
            .min(4);
        if threads >= 2 {
            if let Some(res) = tokenize_all_values_parallel(text, threads) {
                return res;
            }
        }
    }
    tokenize_all_values_seq(text)
}

fn tokenize_all_values_seq(text: &crate::value::StrData) -> (Vec<Value>, Vec<Value>, Vec<Value>) {
    let n = text.char_len_fast();
    let mut toks: Vec<Value> = Vec::new();
    let mut kinds: Vec<Value> = Vec::new();
    let mut ends: Vec<i128> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut i = 0usize;
    while i < n {
        let (next, tok, kd) = lex_next_token(text, i);
        if next <= i {
            break;
        }
        i = next;
        if !tok.is_empty() {
            let idx = toks.len();
            if tok == "{" {
                stack.push(idx);
            } else if tok == "}" {
                if let Some(open) = stack.pop() {
                    ends[open] = idx as i128;
                }
            }
            ends.push(-1);
            toks.push(Value::string(tok));
            kinds.push(Value::Number(Fraction::from_i128(kd)));
        }
    }
    let braces: Vec<Value> = ends
        .into_iter()
        .map(|x| Value::Number(Fraction::from_i128(x)))
        .collect();
    (toks, kinds, braces)
}

fn fnv_hex(text: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    let mut h2: u64 = 0x84222325cbf29ce4;
    for b in text.as_bytes().iter().rev() {
        h2 ^= *b as u64;
        h2 = h2.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}{h2:016x}")
}



fn sip_round_ops(v: &mut [u64; 4]) {
    v[0] = v[0].wrapping_add(v[1]); v[1] = v[1].rotate_left(13); v[1] ^= v[0]; v[0] = v[0].rotate_left(32);
    v[2] = v[2].wrapping_add(v[3]); v[3] = v[3].rotate_left(16); v[3] ^= v[2];
    v[0] = v[0].wrapping_add(v[3]); v[3] = v[3].rotate_left(21); v[3] ^= v[0];
    v[2] = v[2].wrapping_add(v[1]); v[1] = v[1].rotate_left(17); v[1] ^= v[2]; v[2] = v[2].rotate_left(32);
}
fn sip24_ops(key: &[u8; 16], msg: &[u8]) -> u64 {
    let mut k0b = [0u8; 8]; k0b.copy_from_slice(&key[0..8]);
    let mut k1b = [0u8; 8]; k1b.copy_from_slice(&key[8..16]);
    let k0 = u64::from_le_bytes(k0b);
    let k1 = u64::from_le_bytes(k1b);
    let mut v: [u64; 4] = [
        0x736f6d6570736575u64 ^ k0, 0x646f72616e646f6d ^ k1,
        0x6c7967656e657261 ^ k0, 0x7465646279746573 ^ k1,
    ];
    let mut i = 0usize;
    while i + 8 <= msg.len() {
        let mut mb = [0u8; 8]; mb.copy_from_slice(&msg[i..i + 8]);
        let m = u64::from_le_bytes(mb);
        v[3] ^= m; sip_round_ops(&mut v); sip_round_ops(&mut v); v[0] ^= m;
        i += 8;
    }
    let mut tail = [0u8; 8];
    tail[..msg.len() - i].copy_from_slice(&msg[i..]);
    let mut b = ((msg.len() as u64) & 0xff) << 56;
    b |= u64::from_le_bytes(tail);
    v[3] ^= b; sip_round_ops(&mut v); sip_round_ops(&mut v); v[0] ^= b;
    v[2] ^= 0xff; sip_round_ops(&mut v); sip_round_ops(&mut v); sip_round_ops(&mut v); sip_round_ops(&mut v);
    v[0] ^ v[1] ^ v[2] ^ v[3]
}
fn cache_ckey_ops() -> [u8; 32] {
    static K: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
    *K.get_or_init(|| {
        let p = "lucky/.cache_key";
        if let Ok(s) = std::fs::read_to_string(p) {
            let t = s.trim();
            if t.len() == 64 {
                let mut k = [0u8; 32];
                let mut ok = true;
                for i in 0..32 {
                    match u8::from_str_radix(&t[i * 2..i * 2 + 2], 16) { Ok(v) => k[i] = v, Err(_) => { ok = false; break; } }
                }
                if ok { return k; }
            }
        }
        let _ = std::fs::create_dir_all("lucky");
        let _ = std::fs::set_permissions("lucky", std::os::unix::fs::PermissionsExt::from_mode(0o700));
        let mut k = [0u8; 32];
        {
            use std::io::Read;
            if let Ok(mut f) = std::fs::File::open("/dev/urandom") { let _ = f.read_exact(&mut k); }
        }
        if k.iter().all(|x| *x == 0) {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
            let p2 = std::process::id() as u64;
            for i in 0..32 { k[i] = ((t.wrapping_mul(i as u64 + 1) ^ p2.rotate_left((i % 64) as u32)) >> ((i % 8) * 8)) as u8; }
        }
        let hex: String = k.iter().map(|b| format!("{:02x}", b)).collect();
        let tmp = format!("lucky/.cache_key.tmp.{}", std::process::id());
        {
            use std::io::Write;
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            if let Ok(mut f) = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp) {
                let _ = f.write_all(hex.as_bytes());
            }
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        let _ = std::fs::rename(&tmp, p);
        let _ = std::fs::set_permissions(p, std::os::unix::fs::PermissionsExt::from_mode(0o600));
        k
    })
}
fn cache_mac_ops(body: &str) -> String {
    let k = cache_ckey_ops();
    let mut a = [0u8; 16]; a.copy_from_slice(&k[0..16]);
    let mut b = [0u8; 16]; b.copy_from_slice(&k[16..32]);
    format!("{:016x}{:016x}", sip24_ops(&a, body.as_bytes()), sip24_ops(&b, body.as_bytes()))
}
fn cache_pack(body: &str) -> String {
    format!(";LUCK3 {} {}\n{}", body.len(), cache_mac_ops(body), body)
}
fn cache_unpack(raw: &str) -> String {
    let rest = match raw.strip_prefix(";LUCK3 ") { Some(r) => r, None => return String::new() };
    let nl = match rest.find('\n') { Some(i) => i, None => return String::new() };
    let hdr = &rest[..nl];
    let body = &rest[nl + 1..];
    let mut it = hdr.split_whitespace();
    let len: usize = match it.next().and_then(|x| x.parse().ok()) { Some(v) => v, None => return String::new() };
    let hash = match it.next() { Some(h) => h, None => return String::new() };
    if body.len() != len || cache_mac_ops(body) != hash { return String::new(); }
    body.to_string()
}
fn cache_write(path: &str, body: &str) -> bool {
    let _ = std::fs::create_dir_all("lucky");
    let packed = cache_pack(body);
    let tmp = format!("{path}.tmp.{}", std::process::id());
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        match std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp) {
            Ok(mut f) => { if f.write_all(packed.as_bytes()).is_err() { let _ = std::fs::remove_file(&tmp); return false; } }
            Err(_) => { let _ = std::fs::remove_file(&tmp); return false; }
        }
    }
    if std::fs::rename(&tmp, path).is_err() { let _ = std::fs::remove_file(&tmp); return false; }
    true
}
pub fn cli_cache_read(key: &str) -> String {
    let path = format!("lucky/cli_v1_{}.lasm", fnv_hex(key));
    cache_read(&path)
}

pub fn cli_cache_write(key: &str, body: &str) -> bool {
    let path = format!("lucky/cli_v1_{}.lasm", fnv_hex(key));
    cache_write(&path, body)
}

fn cache_read(path: &str) -> String {
    std::fs::read_to_string(path).map(|r| cache_unpack(&r)).unwrap_or_default()
}
fn fn_key_for(toks: &[Value], start: usize, end: usize, sig: &str) -> String {
    let mut buf = String::new();
    buf.push_str(sig);
    buf.push('\u{1f}');
    let e = end.min(toks.len());
    let s0 = start.min(e);
    for idx in s0..e {
        if let Value::String(t) = &toks[idx] {
            buf.push_str(t.as_str());
        }
        buf.push('\u{1e}');
    }
    format!("fnv1:{}", fnv_hex(&buf))
}

pub fn call_builtin(name: &str, args: Vec<Value>) -> Result<Value, String> {
    if crate::hw::is_builtin(name) {
        return crate::hw::call(name, args);
    }
    if crate::goal::is_builtin(name) {
        return crate::goal::call(name, args);
    }
    if crate::phase::is_builtin(name) {
        return crate::phase::call(name, args);
    }
    if crate::sectors::is_builtin(name) {
        return crate::sectors::call(name, args);
    }
    if crate::pnp_math::is_builtin(name) {
        return crate::pnp_math::call(name, args);
    }
    if crate::energy::is_builtin(name) {
        return crate::energy::call(name, args);
    }
    if crate::hull::is_builtin(name) {
        return crate::hull::call(name, args);
    }
    match name {
        // 渐进类型运行时检查：静态可证明时由类型层消去，否则在此动态回退。
        "__type_check" | "__type_ok" => {
            expect_args(&args, 2, name)?;
            let spec = match &args[1] {
                Value::String(s) => s.as_str().to_string(),
                other => return Err(format!("{name} type spec must be a string, got {}", other.type_name())),
            };
            let ok = value_matches_type(&args[0], &spec)?;
            if name == "__type_ok" {
                Ok(Value::bool(ok))
            } else if ok {
                Ok(args[0].clone())
            } else {
                Err(format!(
                    "type annotation failed: expected {spec}, got {}",
                    args[0].type_name()
                ))
            }
        }
        // Option / Result 代数数据类型（用带标签结构体实现）。
        "struct_name" => {
            expect_args(&args, 1, name)?;
            match &args[0] {
                Value::Struct(n, _) => Ok(Value::string(n.clone())),
                other => Err(format!("struct_name requires a struct, got {}", other.type_name())),
            }
        }
        "some" => {
            expect_args(&args, 1, name)?;
            let mut f = BTreeMap::new();
            f.insert("some".to_string(), args[0].clone());
            Ok(Value::Struct("Option".to_string(), f))
        }
        "none" => {
            expect_args(&args, 0, name)?;
            Ok(Value::Struct("Option".to_string(), BTreeMap::new()))
        }
        "ok" => {
            expect_args(&args, 1, name)?;
            let mut f = BTreeMap::new();
            f.insert("ok".to_string(), args[0].clone());
            Ok(Value::Struct("Result".to_string(), f))
        }
        "err" => {
            expect_args(&args, 1, name)?;
            let mut f = BTreeMap::new();
            f.insert("err".to_string(), args[0].clone());
            Ok(Value::Struct("Result".to_string(), f))
        }
        // 纯函数确定性并行归约：分块并行求部分和，再按原顺序串行合并。
        "parallel_sum" => {
            expect_args(&args, 1, name)?;
            let items = match &args[0] {
                Value::Array(a) => a.clone(),
                other => return Err(format!("parallel_sum requires an array, got {}", other.type_name())),
            };
            Ok(Value::Number(parallel_sum_values(&items)?))
        }
        // 文件 I/O 与进程环境（自举编译器需要读源文件、写产物）
        "read_file" => {
            expect_args(&args, 1, name)?;
            let path = match &args[0] {
                Value::String(s) => s.as_str(),
                other => {
                    return Err(format!(
                        "read_file requires a string path, got {}",
                        other.type_name()
                    ))
                }
            };
            const MAX_READ_BYTES: u64 = 64 * 1024 * 1024;
            if let Ok(meta) = std::fs::metadata(path) {
                if meta.len() > MAX_READ_BYTES {
                    return Err(format!(
                        "read_file: {path:?} is {} bytes, limit is {MAX_READ_BYTES}",
                        meta.len()
                    ));
                }
            }
            let text = std::fs::read_to_string(path)
                .map_err(|e| format!("read_file {path:?}: {e}"))?;
            Ok(Value::string(text))
        }
        "write_file" => {
            expect_args(&args, 2, name)?;
            let path = match &args[0] {
                Value::String(s) => s.as_str(),
                other => {
                    return Err(format!(
                        "write_file requires a string path, got {}",
                        other.type_name()
                    ))
                }
            };
            let text = match &args[1] {
                Value::String(s) => s.as_str(),
                other => {
                    return Err(format!(
                        "write_file requires string content, got {}",
                        other.type_name()
                    ))
                }
            };
            if let Some(parent) = std::path::Path::new(path).parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| format!("write_file {path:?}: {e}"))?;
                }
            }
            std::fs::write(path, text).map_err(|e| format!("write_file {path:?}: {e}"))?;
            Ok(Value::Number(Fraction::from_i128(text.len() as i128)))
        }
        "file_exists" => {
            expect_args(&args, 1, name)?;
            let path = match &args[0] {
                Value::String(s) => s.as_str(),
                other => {
                    return Err(format!(
                        "file_exists requires a string path, got {}",
                        other.type_name()
                    ))
                }
            };
            Ok(Value::bool(std::path::Path::new(path).exists()))
        }
        "env" => {
            expect_args(&args, 1, name)?;
            let key = match &args[0] {
                Value::String(s) => s.as_str(),
                other => {
                    return Err(format!(
                        "env requires a string name, got {}",
                        other.type_name()
                    ))
                }
            };
            Ok(Value::string(std::env::var(key).unwrap_or_default()))
        }
        // 词法扫描原语：把"按字符集推进"的循环下沉到原生实现，
        // 供自举编译器 tokenizer 使用（O(run) 原生，替代 VM 里每字符数十条指令）。
        "char_class" => {
            expect_args(&args, 1, name)?;
            let cls = match &args[0] {
                Value::String(s) => s
                    .as_str()
                    .chars()
                    .next()
                    .map(char_class_of)
                    .unwrap_or(0),
                other => return Err(format!("char_class requires a string, got {}", other.type_name())),
            };
            Ok(Value::Number(Fraction::from_i128(cls)))
        }
        "char_class_at" => {
            expect_args(&args, 2, name)?;
            let text = match &args[0] {
                Value::String(s) => s.clone(),
                other => {
                    return Err(format!(
                        "char_class_at requires a string, got {}",
                        other.type_name()
                    ))
                }
            };
            let idx = into_num(args[1].clone(), "char_class_at index")?
                .to_nonneg_integer(usize::MAX)?;
            let ch = if text.is_ascii() {
                text.as_str().as_bytes().get(idx).map(|b| *b as char)
            } else {
                text.nth_char(idx)
            };
            let cls = ch.map(char_class_of).unwrap_or(0);
            Ok(Value::Number(Fraction::from_i128(cls)))
        }
        "index_of" => {
            expect_args(&args, 2, name)?;
            match &args[0] {
                Value::Array(a) => {
                    let idx = a
                        .iter()
                        .position(|v| v == &args[1])
                        .map(|i| i as i128)
                        .unwrap_or(-1);
                    Ok(Value::Number(Fraction::from_i128(idx)))
                }
                Value::String(sv) => match &args[1] {
                    Value::String(needle) => {
                        let idx = if needle.as_str().is_empty() {
                            0i128
                        } else {
                            sv.as_str()
                                .find(needle.as_str())
                                .map(|b| sv.as_str()[..b].chars().count() as i128)
                                .unwrap_or(-1)
                        };
                        Ok(Value::Number(Fraction::from_i128(idx)))
                    }
                    other => Err(format!(
                        "index_of string haystack requires a string needle, got {}",
                        other.type_name()
                    )),
                },
                other => Err(format!(
                    "index_of requires an array or string, got {}",
                    other.type_name()
                )),
            }
        }
        "scan_span" => {
            expect_args(&args, 3, name)?;
            let text = match &args[0] {
                Value::String(s) => s.clone(),
                other => return Err(format!("scan_span requires a string, got {}", other.type_name())),
            };
            let start = into_num(args[1].clone(), "scan_span start")?.to_nonneg_integer(usize::MAX)?;
            let allowed = match &args[2] {
                Value::String(a) => a.as_str().to_string(),
                other => return Err(format!("scan_span requires a string charset, got {}", other.type_name())),
            };
            let j = scan_run(&text, start, &allowed, true);
            Ok(Value::Number(Fraction::from_i128(j as i128)))
        }
        "scan_until" => {
            expect_args(&args, 3, name)?;
            let text = match &args[0] {
                Value::String(s) => s.clone(),
                other => return Err(format!("scan_until requires a string, got {}", other.type_name())),
            };
            let start = into_num(args[1].clone(), "scan_until start")?.to_nonneg_integer(usize::MAX)?;
            let stops = match &args[2] {
                Value::String(a) => a.as_str().to_string(),
                other => return Err(format!("scan_until requires a string charset, got {}", other.type_name())),
            };
            let j = scan_run(&text, start, &stops, false);
            Ok(Value::Number(Fraction::from_i128(j as i128)))
        }
        "in_list" => {
            expect_args(&args, 2, name)?;
            let items = match &args[0] {
                Value::Array(a) => a.clone(),
                other => {
                    return Err(format!(
                        "in_list requires an array as first argument, got {}",
                        other.type_name()
                    ))
                }
            };
            let needle = &args[1];
            let found = items.iter().any(|v| v == needle);
            Ok(Value::Number(Fraction::from_i128(if found { 1 } else { 0 })))
        }
        "hash_str" => {
            expect_args(&args, 1, name)?;
            let text = match &args[0] {
                Value::String(t) => t.as_str().to_string(),
                other => {
                    return Err(format!(
                        "hash_str requires a string, got {}",
                        other.type_name()
                    ))
                }
            };
            Ok(Value::string(fnv_hex(&text)))
        }
        "cache_get" => {
            expect_args(&args, 1, name)?;
            let text = match &args[0] {
                Value::String(t) => t.as_str().to_string(),
                other => {
                    return Err(format!(
                        "cache_get requires a string, got {}",
                        other.type_name()
                    ))
                }
            };
            if std::env::var("LUCK_CACHE").unwrap_or_default() != "1" {
                Ok(Value::string(String::new()))
            } else {
                let path = format!("lucky/hull_v3_{}.lasm", fnv_hex(&text));
                Ok(Value::string(cache_read(&path)))
            }
        }
        "parallel_available" => {
            expect_args(&args, 0, name)?;
            Ok(Value::Number(Fraction::from_i128(0)))
        }
        "parallel_call" => {
            expect_args(&args, 2, name)?;
            Err("parallel_call is only supported by the typed native backend".to_string())
        }
        "token_key_scan" => {
            expect_args(&args, 1, name)?;
            match &args[0] {
                Value::String(_) => Ok(Value::string(String::new())),
                other => Err(format!("token_key_scan requires a string, got {}", other.type_name())),
            }
        }
        "token_cache_key" => {
            expect_args(&args, 2, name)?;
            let toks = match &args[0] {
                Value::Array(a) => a,
                other => return Err(format!("token_cache_key toks must be array, got {}", other.type_name())),
            };
            let kinds = match &args[1] {
                Value::Array(k) => k,
                other => return Err(format!("token_cache_key kinds must be array, got {}", other.type_name())),
            };
            if toks.len() != kinds.len() {
                return Err("token_cache_key: toks/kinds length mismatch".to_string());
            }
            let mut h: u64 = 0xcbf29ce484222325;
            for i in 0..toks.len() {
                let t = match &toks[i] {
                    Value::String(x) => x.as_str(),
                    other => return Err(format!("token_cache_key toks[{i}] must be string, got {}", other.type_name())),
                };
                let k = match &kinds[i] {
                    Value::Number(n) => n.display_exact(),
                    other => return Err(format!("token_cache_key kinds[{i}] must be number, got {}", other.type_name())),
                };
                for b in t.as_bytes() { h ^= *b as u64; h = h.wrapping_mul(0x100000001b3); }
                h ^= 0x1f; h = h.wrapping_mul(0x100000001b3);
                for b in k.as_bytes() { h ^= *b as u64; h = h.wrapping_mul(0x100000001b3); }
                h ^= 0x1e; h = h.wrapping_mul(0x100000001b3);
            }
            Ok(Value::string(format!("tok|{h:016x}")))
        }
        "split_str" => {
            expect_args(&args, 2, name)?;
            let text = match &args[0] {
                Value::String(t) => t.as_str().to_string(),
                other => return Err(format!("split_str requires a string, got {}", other.type_name())),
            };
            let sep = match &args[1] {
                Value::String(t) => t.as_str().to_string(),
                other => return Err(format!("split_str separator must be a string, got {}", other.type_name())),
            };
            let parts: Vec<Value> = if sep.is_empty() {
                vec![Value::string(text)]
            } else {
                text.split(&sep).map(|p| Value::string(p.to_string())).collect()
            };
            Ok(Value::array(parts))
        }
        "fn_span_key" => {
            expect_args(&args, 4, name)?;
            let toks = match &args[0] {
                Value::Array(a) => a.clone(),
                other => return Err(format!("fn_span_key requires token array, got {}", other.type_name())),
            };
            let start = match &args[1] {
                Value::Number(n) => n.to_nonneg_integer(usize::MAX)?,
                other => return Err(format!("fn_span_key start must be number, got {}", other.type_name())),
            };
            let end = match &args[2] {
                Value::Number(n) => n.to_nonneg_integer(usize::MAX)?,
                other => return Err(format!("fn_span_key end must be number, got {}", other.type_name())),
            };
            let extra = match &args[3] {
                Value::String(t) => t.as_str().to_string(),
                other => return Err(format!("fn_span_key extra must be string, got {}", other.type_name())),
            };
            let mut buf = String::new();
            buf.push_str(&extra);
            buf.push('\u{1f}');
            let e = end.min(toks.len());
            let st = start.min(e);
            for idx in st..e {
                if let Value::String(t) = &toks[idx] {
                    buf.push_str(t.as_str());
                }
                buf.push('\u{1e}');
            }
            Ok(Value::string(fnv_hex(&buf)))
        }
        "cache_get_many" => {
            expect_args(&args, 1, name)?;
            let keys: Vec<String> = match &args[0] {
                Value::Array(a) => {
                    let mut v = Vec::with_capacity(a.len());
                    for x in a.iter() {
                        match x {
                            Value::String(t) => v.push(t.as_str().to_string()),
                            other => return Err(format!("cache_get_many keys must be strings, got {}", other.type_name())),
                        }
                    }
                    v
                }
                other => return Err(format!("cache_get_many requires array, got {}", other.type_name())),
            };
            if std::env::var("LUCK_CACHE").unwrap_or_default() != "1" {
                return Ok(Value::array(
                    keys.iter().map(|_| Value::string(String::new())).collect(),
                ));
            }
            let mut out: Vec<String> = vec![String::new(); keys.len()];
            if keys.len() <= 1 {
                for (i, k) in keys.iter().enumerate() {
                    let path = format!("lucky/hull_v3_{}.lasm", fnv_hex(k));
                    out[i] = cache_read(&path);
                }
            } else {
                let per_thread = ((keys.len() + 3) / 4).max(1);
                std::thread::scope(|scope| {
                    let mut handles = Vec::new();
                    for chunk in keys.chunks(per_thread) {
                        let owned: Vec<String> = chunk.to_vec();
                        handles.push(scope.spawn(move || {
                            owned
                                .iter()
                                .map(|k| {
                                    let path = format!("lucky/hull_v3_{}.lasm", fnv_hex(k));
                                    cache_read(&path)
                                })
                                .collect::<Vec<String>>()
                        }));
                    }
                    for h in handles {
                        if let Ok(part) = h.join() {
                            for (j, v) in part.into_iter().enumerate() {
                                let _ = j;
                                out.push(v);
                            }
                        }
                    }
                });
                // threads appended after the initial empty vector; take the appended tail
                out = out.into_iter().skip(keys.len()).collect();
                if out.len() < keys.len() {
                    out.resize(keys.len(), String::new());
                }
            }
            Ok(Value::array(
                out.into_iter().map(Value::string).collect(),
            ))
        }
        "fn_cache_blocks" => {
            expect_args(&args, 5, name)?;
            let toks = match &args[0] {
                Value::Array(a) => a.clone(),
                other => return Err(format!("fn_cache_blocks toks must be array, got {}", other.type_name())),
            };
            let names = match &args[1] {
                Value::Array(a) => a.clone(),
                other => return Err(format!("fn_cache_blocks names must be array, got {}", other.type_name())),
            };
            let params = match &args[2] {
                Value::Array(a) => a.clone(),
                other => return Err(format!("fn_cache_blocks params must be array, got {}", other.type_name())),
            };
            let starts = match &args[3] {
                Value::Array(a) => a.clone(),
                other => return Err(format!("fn_cache_blocks starts must be array, got {}", other.type_name())),
            };
            let ends = match &args[4] {
                Value::Array(a) => a.clone(),
                other => return Err(format!("fn_cache_blocks ends must be array, got {}", other.type_name())),
            };
            let n = names.len();
            let enabled = std::env::var("LUCK_CACHE").unwrap_or_default() == "1";
            if !enabled {
                return Ok(Value::array(vec![Value::string(String::new()); n]));
            }
            let keys: Vec<String> = (0..n)
                .map(|i| {
                    let mut sig = String::from("FUNC ");
                    if let Value::String(t) = &names[i] {
                        sig.push_str(t.as_str());
                    }
                    if let Some(Value::Array(ps)) = params.get(i) {
                        for p in ps.iter() {
                            if let Value::String(t) = p {
                                sig.push(' ');
                                sig.push_str(t.as_str());
                            }
                        }
                    }
                    let st = match starts.get(i) {
                        Some(Value::Number(x)) => x.to_nonneg_integer(usize::MAX).unwrap_or(0),
                        _ => 0,
                    };
                    let en = match ends.get(i) {
                        Some(Value::Number(x)) => x.to_nonneg_integer(usize::MAX).unwrap_or(0),
                        _ => 0,
                    };
                    fn_key_for(&toks, st, en, &sig)
                })
                .collect();
            let per_thread = ((n + 3) / 4).max(1);
            let mut collected: Vec<String> = Vec::new();
            std::thread::scope(|scope| {
                let mut handles = Vec::new();
                for chunk in keys.chunks(per_thread) {
                    let owned: Vec<String> = chunk.to_vec();
                    handles.push(scope.spawn(move || {
                        owned
                            .iter()
                            .map(|k| {
                                let path = format!("lucky/hull_v3_{}.lasm", fnv_hex(k));
                                cache_read(&path)
                            })
                            .collect::<Vec<String>>()
                    }));
                }
                for h in handles {
                    if let Ok(part) = h.join() {
                        collected.extend(part);
                    }
                }
            });
            collected.resize(n, String::new());
            Ok(Value::array(collected.into_iter().map(Value::string).collect()))
        }
        "fn_cache_save" => {
            expect_args(&args, 6, name)?;
            let toks = match &args[0] {
                Value::Array(a) => a.clone(),
                other => return Err(format!("fn_cache_save toks must be array, got {}", other.type_name())),
            };
            let name_s = match &args[1] {
                Value::String(t) => t.as_str().to_string(),
                other => return Err(format!("fn_cache_save name must be string, got {}", other.type_name())),
            };
            let params = match &args[2] {
                Value::Array(a) => a.clone(),
                other => return Err(format!("fn_cache_save params must be array, got {}", other.type_name())),
            };
            let st = match &args[3] {
                Value::Number(x) => x.to_nonneg_integer(usize::MAX)?,
                other => return Err(format!("fn_cache_save start must be number, got {}", other.type_name())),
            };
            let en = match &args[4] {
                Value::Number(x) => x.to_nonneg_integer(usize::MAX)?,
                other => return Err(format!("fn_cache_save end must be number, got {}", other.type_name())),
            };
            let block = match &args[5] {
                Value::String(t) => t.as_str().to_string(),
                other => return Err(format!("fn_cache_save block must be string, got {}", other.type_name())),
            };
            if std::env::var("LUCK_CACHE").unwrap_or_default() != "1" {
                return Ok(Value::Number(Fraction::from_i128(0)));
            }
            let mut sig = String::from("FUNC ");
            sig.push_str(&name_s);
            for p in params.iter() {
                if let Value::String(t) = p {
                    sig.push(' ');
                    sig.push_str(t.as_str());
                }
            }
            let key = fn_key_for(&toks, st, en, &sig);
            let _ = std::fs::create_dir_all("lucky");
            let path = format!("lucky/hull_v3_{}.lasm", fnv_hex(&key));
            let ok = cache_write(&path, &block);
            Ok(Value::Number(Fraction::from_i128(if ok { 1 } else { 0 })))
        }
        "cache_put" => {
            expect_args(&args, 2, name)?;
            let text = match &args[0] {
                Value::String(t) => t.as_str().to_string(),
                other => {
                    return Err(format!(
                        "cache_put requires a string key, got {}",
                        other.type_name()
                    ))
                }
            };
            let body = match &args[1] {
                Value::String(t) => t.as_str().to_string(),
                other => {
                    return Err(format!(
                        "cache_put requires a string body, got {}",
                        other.type_name()
                    ))
                }
            };
            if std::env::var("LUCK_CACHE").unwrap_or_default() != "1" {
                Ok(Value::Number(Fraction::from_i128(0)))
            } else {
                let _ = std::fs::create_dir_all("lucky");
                let path = format!("lucky/hull_v3_{}.lasm", fnv_hex(&text));
                let ok = cache_write(&path, &body);
                Ok(Value::Number(Fraction::from_i128(if ok { 1 } else { 0 })))
            }
        }
        "tokenize_all" => {
            expect_args(&args, 1, name)?;
            let text = match &args[0] {
                Value::String(t) => t.clone(),
                other => {
                    return Err(format!(
                        "tokenize_all requires a string, got {}",
                        other.type_name()
                    ))
                }
            };
            let (toks, kinds, braces) = tokenize_all_values(&text);
            Ok(Value::array(vec![
                Value::array(toks),
                Value::array(kinds),
                Value::array(braces),
            ]))
        }
        "join_str" => {
            expect_args(&args, 2, name)?;
            let items = match &args[0] {
                Value::Array(a) => a.clone(),
                other => {
                    return Err(format!(
                        "join_str requires an array, got {}",
                        other.type_name()
                    ))
                }
            };
            let sep = match &args[1] {
                Value::String(t) => t.as_str().to_string(),
                other => {
                    return Err(format!(
                        "join_str separator must be a string, got {}",
                        other.type_name()
                    ))
                }
            };
            let mut out = String::new();
            for (i, v) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(&sep);
                }
                match v {
                    Value::String(t) => out.push_str(t.as_str()),
                    other => {
                        return Err(format!(
                            "join_str expects string elements, got {} at index {i}",
                            other.type_name()
                        ))
                    }
                }
            }
            Ok(Value::string(out))
        }
        "brace_pairs" => {
            expect_args(&args, 1, name)?;
            let toks = match &args[0] {
                Value::Array(a) => a,
                other => {
                    return Err(format!(
                        "brace_pairs requires an array of token strings, got {}",
                        other.type_name()
                    ))
                }
            };
            let mut ends: Vec<i128> = vec![-1; toks.len()];
            let mut stack: Vec<usize> = Vec::new();
            for (i, t) in toks.iter().enumerate() {
                let text = match t {
                    Value::String(t) => t.as_str(),
                    other => {
                        return Err(format!(
                            "brace_pairs expects token strings, got {} at index {i}",
                            other.type_name()
                        ))
                    }
                };
                if text == "{" {
                    stack.push(i);
                } else if text == "}" {
                    if let Some(open) = stack.pop() {
                        ends[open] = i as i128;
                    }
                }
            }
            // 未闭合的开括号保持 -1（调用方视为扫到文件尾）
            Ok(Value::array(
                ends.into_iter()
                    .map(|x| Value::Number(Fraction::from_i128(x)))
                    .collect(),
            ))
        }
        "next_token" => {
            expect_args(&args, 2, name)?;
            let text = match &args[0] {
                Value::String(t) => t.clone(),
                other => {
                    return Err(format!(
                        "next_token requires a string, got {}",
                        other.type_name()
                    ))
                }
            };
            let start = into_num(args[1].clone(), "next_token start")?
                .to_nonneg_integer(usize::MAX)?;
            let (next, token, kind) = lex_next_token(&text, start);
            Ok(Value::array(vec![
                Value::Number(Fraction::from_i128(next as i128)),
                Value::string(token),
                Value::Number(Fraction::from_i128(kind)),
            ]))
        }
        "ord" => {
            expect_args(&args, 1, name)?;
            match &args[0] {
                Value::String(s) => {
                    let mut chars = s.as_str().chars();
                    let c = chars.next().ok_or_else(|| "ord requires a one-character string".to_string())?;
                    if chars.next().is_some() {
                        return Err("ord requires a one-character string".to_string());
                    }
                    Ok(Value::Number(Fraction::from_i128(c as i128)))
                }
                other => Err(format!("ord requires a string, got {}", other.type_name())),
            }
        }
        "chr" => {
            expect_args(&args, 1, name)?;
            let n = into_num(args.into_iter().next().unwrap(), "chr")?
                .to_nonneg_integer(0x10FFFF)?;
            let c = char::from_u32(n as u32)
                .ok_or_else(|| format!("chr: {n} is not a Unicode scalar value"))?;
            Ok(Value::string(c.to_string()))
        }
        "len" => {
            expect_args(&args, 1, name)?;
            let n = match &args[0] {
                Value::String(s) => s.char_len(),
                Value::Array(a) => a.len(),
                Value::Struct(_, f) => f.len(),
                Value::Tensor(t) => t.data.len(),
                Value::Phase(p) => p.direction.len(),
                Value::Section { normal, .. } => normal.len(),
                Value::Number(_) => return Err("len is not defined for a scalar number".to_string()),
            };
            Ok(Value::Number(Fraction::from_i128(n as i128)))
        }
        "type" => {
            expect_args(&args, 1, name)?;
            Ok(Value::string(args[0].type_name()))
        }
        "str" | "to_string" => {
            expect_args(&args, 1, name)?;
            Ok(Value::string(args[0].display()))
        }
        "keys" => {
            expect_args(&args, 1, name)?;
            match &args[0] {
                Value::Struct(_, fields) => Ok(Value::array(
                    fields.keys().map(|k| Value::string(k.clone())).collect(),
                )),
                other => Err(format!("keys requires a struct, got {}", other.type_name())),
            }
        }
        "get" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let target = it.next().unwrap();
            let index = it.next().unwrap();
            index_value(target, index)
        }
        "has_field" => {
            expect_args(&args, 2, name)?;
            match (&args[0], &args[1]) {
                (Value::Struct(_, fields), Value::String(key)) => {
                    Ok(Value::bool(fields.contains_key(key.as_str())))
                }
                _ => Err("has_field requires (struct, string)".to_string()),
            }
        }
        "append" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let mut arr = match it.next().unwrap() {
                Value::Array(a) => Rc::unwrap_or_clone(a),
                other => return Err(format!("append requires an array, got {}", other.type_name())),
            };
            arr.push(it.next().unwrap());
            Ok(Value::array(arr))
        }
        "concat" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let a = it.next().unwrap();
            let b = it.next().unwrap();
            match (a, b) {
                (Value::Array(x), Value::Array(y)) => {
                    let mut x = Rc::unwrap_or_clone(x);
                    x.extend(y.iter().cloned());
                    Ok(Value::array(x))
                }
                (Value::String(x), Value::String(y)) => Ok(Value::string(format!("{}{}", x.as_str(), y.as_str()))),
                (x, y) => Err(format!("concat requires two arrays or two strings, got {} and {}", x.type_name(), y.type_name())),
            }
        }
        "slice" => {
            expect_args(&args, 3, name)?;
            let mut it = args.into_iter();
            let target = it.next().unwrap();
            let start = into_num(it.next().unwrap(), "slice start")?.to_nonneg_integer(usize::MAX)?;
            let end = into_num(it.next().unwrap(), "slice end")?.to_nonneg_integer(usize::MAX)?;
            if start > end {
                return Err(format!("slice start {start} exceeds end {end}"));
            }
            match target {
                Value::Array(a) => {
                    if end > a.len() {
                        return Err(format!("slice end {end} out of bounds (length {})", a.len()));
                    }
                    Ok(Value::array(a[start..end].to_vec()))
                }
                Value::String(s) => {
                    let total = s.char_len_fast();
                    if end > total {
                        return Err(format!("slice end {end} out of bounds (length {total})"));
                    }
                    Ok(Value::string(s.slice_chars(start, end)))
                }
                other => Err(format!("slice requires an array or string, got {}", other.type_name())),
            }
        }
        "range" => {
            expect_args(&args, 2, name)?;
            let start = into_num(args[0].clone(), "range start")?.to_nonneg_integer(usize::MAX)?;
            let end = into_num(args[1].clone(), "range end")?.to_nonneg_integer(usize::MAX)?;
            if end < start {
                return Err(format!("range {start}..{end} runs backwards"));
            }
            if end - start > 1_000_000 {
                return Err("range exceeds 1,000,000 elements".to_string());
            }
            Ok(array_of_numbers(
                (start..end).map(|i| Fraction::from_i128(i as i128)).collect(),
            ))
        }
        "sum" => {
            expect_args(&args, 1, name)?;
            let xs = numbers_from_value(args.into_iter().next().unwrap(), name)?;
            let mut total = Fraction::zero();
            for x in xs {
                total = total + x;
            }
            Ok(Value::Number(total))
        }
        "mean" => {
            expect_args(&args, 1, name)?;
            let xs = numbers_from_value(args.into_iter().next().unwrap(), name)?;
            if xs.is_empty() {
                return Err("mean requires a non-empty array".to_string());
            }
            let mut total = Fraction::zero();
            for x in &xs {
                total = total + x.clone();
            }
            Ok(Value::Number(total / Fraction::from_i128(xs.len() as i128)))
        }
        "is_number" | "is_string" | "is_array" | "is_struct" | "is_tensor" | "is_phase" | "is_section" => {
            expect_args(&args, 1, name)?;
            let want = match name {
                "is_number" => "number",
                "is_string" => "string",
                "is_array" => "array",
                "is_struct" => "struct",
                "is_tensor" => "tensor",
                "is_phase" => "phase",
                _ => "section",
            };
            let ok = args[0].type_name() == want;
            Ok(Value::bool(ok))
        }
        "is_finite" => {
            expect_args(&args, 1, name)?;
            let ok = match &args[0] {
                Value::Number(n) => n.is_finite(),
                Value::Array(_) | Value::Tensor(_) => all_finite(&args[0]),
                _ => true,
            };
            Ok(Value::bool(ok))
        }
        "is_nan" => {
            expect_args(&args, 1, name)?;
            let ok = match &args[0] {
                Value::Number(n) => n.is_nan(),
                Value::Array(_) | Value::Tensor(_) => has_nan(&args[0]),
                _ => false,
            };
            Ok(Value::bool(ok))
        }
        "all_finite" => {
            expect_args(&args, 1, name)?;
            Ok(Value::bool(all_finite(&args[0])))
        }
        "close" | "assert_close" => {
            expect_args(&args, 3, name)?;
            let a = as_num(&args[0], name)?;
            let b = as_num(&args[1], name)?;
            let tol = as_num(&args[2], name)?;
            if !tol.is_real() || tol.to_f64() < 0.0 {
                return Err(format!("{name} requires a non-negative real tolerance"));
            }
            let diff = (a - b).abs();
            let ok = diff <= tol;
            if name == "assert_close" && !ok {
                return Err(format!(
                    "assert_close failed: |{} - {}| = {} > {}",
                    args[0].display(),
                    args[1].display(),
                    diff.display_exact(),
                    args[2].display()
                ));
            }
            Ok(Value::bool(ok))
        }
        "validate_len" => {
            expect_args(&args, 2, name)?;
            let n = as_usize(&args[1], name)?;
            let actual = match &args[0] {
                Value::Array(a) => a.len(),
                Value::String(s) => s.char_len(),
                Value::Tensor(t) => t.data.len(),
                _ => return Err("validate_len requires an array, string, or tensor".to_string()),
            };
            Ok(Value::bool(actual == n))
        }
        "phase_along" => {
            if args.len() != 2 && args.len() != 3 {
                return Err(format!("phase_along expects 2 or 3 arguments, got {}", args.len()));
            }
            let turns = args[0].as_phase_turns()?;
            let direction = numbers_from_value(args[1].clone(), "phase_along direction")?;
            let amplitude = if args.len() == 3 {
                as_num(&args[2], "phase_along amplitude")?
            } else {
                Fraction::one()
            };
            Ok(Value::Phase(PhaseValue {
                turns,
                direction,
                amplitude,
            }))
        }
        "phase_direction" => {
            expect_args(&args, 1, name)?;
            let p = phase_from_value(args.into_iter().next().unwrap(), name)?;
            Ok(array_of_numbers(p.direction))
        }
        "phase_turns" => {
            expect_args(&args, 1, name)?;
            Ok(Value::Number(args[0].as_phase_turns()?))
        }
        "phase_amplitude" => {
            expect_args(&args, 1, name)?;
            let p = phase_from_value(args.into_iter().next().unwrap(), name)?;
            Ok(Value::Number(p.amplitude))
        }
        "section" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let phase = phase_from_value(it.next().unwrap(), "section")?;
            let normal = numbers_from_value(it.next().unwrap(), "section normal")?;
            Ok(Value::Section { phase, normal })
        }
        "section_phase" => {
            expect_args(&args, 1, name)?;
            match args.into_iter().next().unwrap() {
                Value::Section { phase, .. } => Ok(Value::Phase(phase)),
                other => Err(format!("section_phase requires a section, got {}", other.type_name())),
            }
        }
        "section_normal" => {
            expect_args(&args, 1, name)?;
            match args.into_iter().next().unwrap() {
                Value::Section { normal, .. } => Ok(array_of_numbers(normal)),
                other => Err(format!("section_normal requires a section, got {}", other.type_name())),
            }
        }
        "combine_phases" | "phase_combine" => {
            let phases: Vec<PhaseValue> = if name == "phase_combine" {
                expect_args(&args, 2, name)?;
                let mut out = Vec::new();
                for v in args {
                    out.push(phase_from_value(v, name)?);
                }
                out
            } else {
                expect_args(&args, 1, name)?;
                let items = match args.into_iter().next().unwrap() {
                    Value::Array(items) => Rc::unwrap_or_clone(items),
                    other => return Err(format!("combine_phases requires an array, got {}", other.type_name())),
                };
                let mut out = Vec::new();
                for v in items {
                    out.push(phase_from_value(v, name)?);
                }
                out
            };
            // 同向相位：合并标量相量并保留共同的
            // 振动方向。
            let first_dir = phases.iter().find(|p| !p.direction.is_empty()).map(|p| p.direction.clone());
            if let Some(dir) = &first_dir {
                for p in &phases {
                    if !p.direction.is_empty() && p.direction.len() != dir.len() {
                        return Err("combine_phases requires matching direction dimensions".to_string());
                    }
                }
            }
            let weights = vec![1.0; phases.len()];
            let mut combined = complex_sum_phases(phases, weights, None)?;
            combined.direction = first_dir.unwrap_or_default();
            Ok(Value::Phase(combined))
        }
        "combine_sections" => {
            expect_args(&args, 1, name)?;
            let items = match args.into_iter().next().unwrap() {
                Value::Array(items) => Rc::unwrap_or_clone(items),
                other => return Err(format!("combine_sections requires an array, got {}", other.type_name())),
            };
            let mut phases = Vec::new();
            let mut weights = Vec::new();
            let mut normals = Vec::new();
            for item in items {
                match item {
                    Value::Section { phase, normal } => {
                        let weight = if phase.direction.is_empty() || normal.is_empty() {
                            1.0
                        } else if phase.direction.len() != normal.len() {
                            return Err("section direction and normal dimensions differ".to_string());
                        } else {
                            let mut dot = Fraction::zero();
                            for (a, b) in phase.direction.iter().zip(normal.iter()) {
                                dot = dot + a.clone() * b.clone();
                            }
                            dot.to_f64()
                        };
                        phases.push(phase);
                        weights.push(weight);
                        normals.push(normal);
                    }
                    other => return Err(format!("combine_sections expects sections, got {}", other.type_name())),
                }
            }
            let combined = complex_sum_phases(phases, weights, Some(normals))?;
            Ok(Value::Phase(combined))
        }
        "laplacian" => {
            expect_args(&args, 1, name)?;
            let xs = numbers_from_value(args.into_iter().next().unwrap(), name)?;
            Ok(array_of_numbers(laplacian_numbers(&xs)?))
        }
        "gradient" => {
            expect_args(&args, 1, name)?;
            let xs = numbers_from_value(args.into_iter().next().unwrap(), name)?;
            if xs.len() < 2 {
                return Ok(array_of_numbers(vec![Fraction::zero(); xs.len()]));
            }
            let n = xs.len();
            let mut out = Vec::with_capacity(n);
            out.push(xs[1].clone() - xs[0].clone());
            for i in 1..n - 1 {
                out.push((xs[i + 1].clone() - xs[i - 1].clone()) / Fraction::from_i128(2));
            }
            out.push(xs[n - 1].clone() - xs[n - 2].clone());
            Ok(array_of_numbers(out))
        }
        "diffuse" => {
            expect_args(&args, 3, name)?;
            let mut it = args.into_iter();
            let mut xs = numbers_from_value(it.next().unwrap(), "diffuse")?;
            let rate = into_num(it.next().unwrap(), "diffuse rate")?;
            let steps = into_num(it.next().unwrap(), "diffuse steps")?.to_nonneg_integer(10_000)?;
            for _ in 0..steps {
                let lap = laplacian_numbers(&xs)?;
                for (x, l) in xs.iter_mut().zip(lap.into_iter()) {
                    *x = x.clone() + rate.clone() * l;
                }
            }
            Ok(array_of_numbers(xs))
        }
        "wave_step" => {
            expect_args(&args, 4, name)?;
            let mut it = args.into_iter();
            let current = numbers_from_value(it.next().unwrap(), "wave_step current")?;
            let previous = numbers_from_value(it.next().unwrap(), "wave_step previous")?;
            if current.len() != previous.len() {
                return Err("wave_step arrays must have the same length".to_string());
            }
            let c = into_num(it.next().unwrap(), "wave_step c")?;
            let dt = into_num(it.next().unwrap(), "wave_step dt")?;
            let factor = (c * dt).pow_int(2);
            let lap = laplacian_numbers(&current)?;
            let mut out = Vec::with_capacity(current.len());
            for i in 0..current.len() {
                out.push(
                    Fraction::from_i128(2) * current[i].clone() - previous[i].clone()
                        + factor.clone() * lap[i].clone(),
                );
            }
            Ok(array_of_numbers(out))
        }
        "tensor" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let shape_val = match it.next().unwrap() {
                Value::Array(a) => Rc::unwrap_or_clone(a),
                other => return Err(format!("tensor shape must be an array, got {}", other.type_name())),
            };
            let mut shape = Vec::new();
            for v in shape_val {
                shape.push(into_num(v, "tensor shape")?.to_nonneg_integer(1024)?);
            }
            let data = numbers_from_value(it.next().unwrap(), "tensor data")?;
            Ok(Value::Tensor(Tensor::new(shape, data)?))
        }
        "tensor_shape" => {
            expect_args(&args, 1, name)?;
            let t = expect_tensor(args.into_iter().next().unwrap(), name)?;
            Ok(array_of_numbers(t.shape.into_iter().map(|d| Fraction::from_i128(d as i128)).collect()))
        }
        "tensor_rank" => {
            expect_args(&args, 1, name)?;
            let t = expect_tensor(args.into_iter().next().unwrap(), name)?;
            Ok(Value::Number(Fraction::from_i128(t.rank() as i128)))
        }
        "tensor_data" => {
            expect_args(&args, 1, name)?;
            let t = expect_tensor(args.into_iter().next().unwrap(), name)?;
            Ok(array_of_numbers(t.data))
        }
        "tensor_get" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let t = expect_tensor(it.next().unwrap(), name)?;
            let idx_val = it.next().unwrap();
            let indices = match idx_val {
                Value::Array(items) => Rc::unwrap_or_clone(items)
                    .into_iter()
                    .map(|v| into_num(v, "tensor_get index")?.to_nonneg_integer(usize::MAX))
                    .collect::<Result<Vec<_>, _>>()?,
                Value::Number(n) => vec![n.to_nonneg_integer(usize::MAX)?],
                other => return Err(format!("tensor_get indices must be an array, got {}", other.type_name())),
            };
            let flat = t.index(&indices)?;
            Ok(Value::Number(t.data[flat].clone()))
        }
        "tensor_add" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let a = expect_tensor(it.next().unwrap(), name)?;
            let b = expect_tensor(it.next().unwrap(), name)?;
            if a.shape != b.shape {
                return Err("tensor_add requires matching shapes".to_string());
            }
            let data = a.data.into_iter().zip(b.data.into_iter()).map(|(x, y)| x + y).collect();
            Ok(Value::Tensor(Tensor::new(a.shape, data)?))
        }
        "tensor_scale" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let t = expect_tensor(it.next().unwrap(), name)?;
            let s = into_num(it.next().unwrap(), "tensor_scale factor")?;
            let data = t.data.into_iter().map(|x| x * s.clone()).collect();
            Ok(Value::Tensor(Tensor::new(t.shape, data)?))
        }
        "tensor_transpose" => {
            expect_args(&args, 1, name)?;
            let t = expect_tensor(args.into_iter().next().unwrap(), name)?;
            if t.rank() != 2 {
                return Err("tensor_transpose requires a rank-2 tensor".to_string());
            }
            let (m, n) = (t.shape[0], t.shape[1]);
            let mut data = vec![Fraction::zero(); m * n];
            for i in 0..m {
                for j in 0..n {
                    data[j * m + i] = t.data[i * n + j].clone();
                }
            }
            Ok(Value::Tensor(Tensor::new(vec![n, m], data)?))
        }
        "tensor_trace" => {
            expect_args(&args, 1, name)?;
            let t = expect_tensor(args.into_iter().next().unwrap(), name)?;
            if t.rank() != 2 || t.shape[0] != t.shape[1] {
                return Err("tensor_trace requires a square rank-2 tensor".to_string());
            }
            let n = t.shape[0];
            let mut total = Fraction::zero();
            for i in 0..n {
                total = total + t.data[i * n + i].clone();
            }
            Ok(Value::Number(total))
        }
        "tensor_reshape" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let t = expect_tensor(it.next().unwrap(), name)?;
            let shape_val = match it.next().unwrap() {
                Value::Array(a) => Rc::unwrap_or_clone(a),
                other => return Err(format!("tensor_reshape shape must be an array, got {}", other.type_name())),
            };
            let mut shape = Vec::new();
            for v in shape_val {
                shape.push(into_num(v, "tensor_reshape shape")?.to_nonneg_integer(1024)?);
            }
            Ok(Value::Tensor(Tensor::new(shape, t.data)?))
        }
        "matmul" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let a = expect_tensor(it.next().unwrap(), name)?;
            let b = expect_tensor(it.next().unwrap(), name)?;
            if a.rank() != 2 || b.rank() != 2 {
                return Err("matmul requires rank-2 tensors".to_string());
            }
            let (m, k1) = (a.shape[0], a.shape[1]);
            let (k2, n) = (b.shape[0], b.shape[1]);
            if k1 != k2 {
                return Err(format!("matmul inner dimensions differ: {k1} vs {k2}"));
            }
            let mut data = vec![Fraction::zero(); m * n];
            for i in 0..m {
                for j in 0..n {
                    let mut total = Fraction::zero();
                    for k in 0..k1 {
                        total = total + a.data[i * k1 + k].clone() * b.data[k * n + j].clone();
                    }
                    data[i * n + j] = total;
                }
            }
            Ok(Value::Tensor(Tensor::new(vec![m, n], data)?))
        }
        "outer" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let a = numbers_from_value(it.next().unwrap(), "outer")?;
            let b = numbers_from_value(it.next().unwrap(), "outer")?;
            let mut data = Vec::with_capacity(a.len() * b.len());
            for x in &a {
                for y in &b {
                    data.push(x.clone() * y.clone());
                }
            }
            Ok(Value::Tensor(Tensor::new(vec![a.len(), b.len()], data)?))
        }
        "tensor_contract" => {
            expect_args(&args, 3, name)?;
            let mut it = args.into_iter();
            let t = expect_tensor(it.next().unwrap(), name)?;
            let axis_a = into_num(it.next().unwrap(), "tensor_contract axis")?.to_nonneg_integer(usize::MAX)?;
            let axis_b = into_num(it.next().unwrap(), "tensor_contract axis")?.to_nonneg_integer(usize::MAX)?;
            contract_tensor(t, axis_a, axis_b)
        }
        "gaussian_curvature" => {
            expect_args(&args, 18, name)?;
            let mut vals = Vec::with_capacity(18);
            for a in args {
                vals.push(into_num(a, name)?);
            }
            Ok(Value::Number(gaussian_curvature_from_values(&vals)?))
        }
        "scalar_curvature_2d" => {
            expect_args(&args, 18, name)?;
            let mut vals = Vec::with_capacity(18);
            for a in args {
                vals.push(into_num(a, name)?);
            }
            let k = gaussian_curvature_from_values(&vals)?;
            Ok(Value::Number(k * Fraction::from_i128(2)))
        }
        "mean_curvature" | "gaussian_curvature_form" => {
            expect_args(&args, 6, name)?;
            let mut v = Vec::with_capacity(6);
            for a in args {
                v.push(into_num(a, name)?);
            }
            let em = v[0].clone();
            let fm = v[1].clone();
            let gm = v[2].clone();
            let e2 = v[3].clone();
            let f2 = v[4].clone();
            let g2 = v[5].clone();
            let denom = em.clone() * gm.clone() - fm.clone() * fm.clone();
            if denom.is_zero() {
                return Err(format!("{name} requires a non-degenerate first fundamental form (EG-F^2 != 0)"));
            }
            let out = if name == "mean_curvature" {
                (e2 * gm.clone() - Fraction::from_i128(2) * f2.clone() * fm.clone() + g2 * em)
                    / (Fraction::from_i128(2) * denom)
            } else {
                (e2 * g2 - f2.clone() * f2) / denom
            };
            Ok(Value::Number(out))
        }
        "phase_projection" => {
            expect_args(&args, 2, name)?;
            let p = phase_from_value(args[0].clone(), name)?;
            let normal = numbers_from_value(args[1].clone(), name)?;
            if p.direction.is_empty() {
                return Ok(Value::Number(Fraction::zero()));
            }
            if p.direction.len() != normal.len() {
                return Err(format!(
                    "phase_projection dimension mismatch: direction has {}, normal has {}",
                    p.direction.len(),
                    normal.len()
                ));
            }
            let mut dot = Fraction::zero();
            for (a, b) in p.direction.iter().zip(normal.iter()) {
                dot = dot + a.clone() * b.clone();
            }
            Ok(Value::Number(dot))
        }
        "phase_rotate" => {
            expect_args(&args, 2, name)?;
            let target = args[0].clone();
            let turns = args[1].as_phase_turns()?;
            let theta = Fraction::from_float(turns.to_f64() * std::f64::consts::TAU);
            let factor = Fraction::cis(&theta)?;
            mul_values(target, Value::Number(factor))
        }
        "assert_finite" => {
            expect_args(&args, 1, name)?;
            if !all_finite(&args[0]) {
                return Err(format!("assert_finite failed: {} contains a non-finite value", args[0].display()));
            }
            Ok(Value::bool(true))
        }
        "assert_len" => {
            expect_args(&args, 2, name)?;
            let expected = into_num(args[1].clone(), "assert_len expected length")?.to_nonneg_integer(usize::MAX)?;
            let actual = match &args[0] {
                Value::Array(a) => a.len(),
                Value::String(s) => s.char_len(),
                Value::Tensor(t) => t.data.len(),
                other => return Err(format!("assert_len requires an array, string, or tensor, got {}", other.type_name())),
            };
            if actual != expected {
                return Err(format!("assert_len failed: length {actual} != expected {expected}"));
            }
            Ok(Value::bool(true))
        }
        "assert_in_range" => {
            expect_args(&args, 3, name)?;
            let lo = as_num(&args[1], name)?;
            let hi = as_num(&args[2], name)?;
            let mut vals = Vec::new();
            collect_numbers(&args[0], &mut vals, name)?;
            for x in &vals {
                if order_values(&Value::Number(x.clone()), &Value::Number(lo.clone()))? == Ordering::Less
                    || order_values(&Value::Number(x.clone()), &Value::Number(hi.clone()))? == Ordering::Greater
                {
                    return Err(format!(
                        "assert_in_range failed: {} not in [{}, {}]",
                        x.display_exact(),
                        lo.display_exact(),
                        hi.display_exact()
                    ));
                }
            }
            Ok(Value::bool(true))
        }
        "assert_shape" => {
            expect_args(&args, 2, name)?;
            let t = expect_tensor(args[0].clone(), name)?;
            let shape_vals = match &args[1] {
                Value::Array(items) => Rc::unwrap_or_clone(items.clone()),
                Value::Tensor(u) => u.data.iter().cloned().map(Value::Number).collect(),
                other => return Err(format!("assert_shape expected shape array, got {}", other.type_name())),
            };
            let mut shape = Vec::new();
            for v in shape_vals {
                shape.push(into_num(v, "assert_shape dimension")?.to_nonneg_integer(1024)?);
            }
            if t.shape != shape {
                return Err(format!("assert_shape failed: tensor shape {:?} != expected {:?}", t.shape, shape));
            }
            Ok(Value::bool(true))
        }
        "tensor_det" => {
            expect_args(&args, 1, name)?;
            let t = expect_tensor(args.into_iter().next().unwrap(), name)?;
            if t.rank() != 2 || t.shape[0] != t.shape[1] {
                return Err("tensor_det requires a square rank-2 tensor".to_string());
            }
            Ok(Value::Number(determinant_flat(&t.data, t.shape[0])?))
        }
        "tensor_permute" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let t = expect_tensor(it.next().unwrap(), name)?;
            let axes_val = it.next().unwrap();
            let axes_items = match axes_val {
                Value::Array(a) => Rc::unwrap_or_clone(a),
                Value::Tensor(u) => u.data.into_iter().map(Value::Number).collect(),
                other => return Err(format!("tensor_permute axes must be an array, got {}", other.type_name())),
            };
            let mut axes = Vec::new();
            for v in axes_items {
                axes.push(into_num(v, "tensor_permute axis")?.to_nonneg_integer(usize::MAX)?);
            }
            let rank = t.rank();
            if axes.len() != rank {
                return Err(format!("tensor_permute expected {rank} axes, got {}", axes.len()));
            }
            let mut seen = vec![false; rank];
            for &ax in &axes {
                if ax >= rank {
                    return Err(format!("tensor_permute axis {ax} out of range for rank {rank}"));
                }
                if seen[ax] {
                    return Err(format!("tensor_permute axis {ax} repeated"));
                }
                seen[ax] = true;
            }
            let new_shape: Vec<usize> = axes.iter().map(|&a| t.shape[a]).collect();
            let mut data = vec![Fraction::zero(); t.data.len()];
            for flat in 0..t.data.len() {
                let idx = decode_index(&t.shape, flat);
                let out_idx: Vec<usize> = axes.iter().map(|&a| idx[a]).collect();
                let out_flat = encode_index(&new_shape, &out_idx);
                data[out_flat] = t.data[flat].clone();
            }
            Ok(Value::Tensor(Tensor::new(new_shape, data)?))
        }
        "tensor_update" => {
            expect_args(&args, 3, name)?;
            let mut it = args.into_iter();
            let mut t = expect_tensor(it.next().unwrap(), name)?;
            let idx_val = it.next().unwrap();
            let value = into_num(it.next().unwrap(), "tensor_update value")?;
            let indices = match idx_val {
                Value::Array(items) => Rc::unwrap_or_clone(items)
                    .into_iter()
                    .map(|v| into_num(v, "tensor_update index")?.to_nonneg_integer(usize::MAX))
                    .collect::<Result<Vec<_>, _>>()?,
                Value::Number(n) => vec![n.to_nonneg_integer(usize::MAX)?],
                other => return Err(format!("tensor_update indices must be an array, got {}", other.type_name())),
            };
            let flat = t.index(&indices)?;
            t.data[flat] = value;
            Ok(Value::Tensor(t))
        }
        "tensor_sum" => {
            expect_args(&args, 1, name)?;
            let t = expect_tensor(args.into_iter().next().unwrap(), name)?;
            let mut total = Fraction::zero();
            for x in t.data {
                total = total + x;
            }
            Ok(Value::Number(total))
        }
        "tensor_norm" => {
            expect_args(&args, 1, name)?;
            let t = expect_tensor(args.into_iter().next().unwrap(), name)?;
            let mut total = Fraction::zero();
            for x in t.data {
                total = total + x.norm_sq();
            }
            Ok(Value::Number(total.sqrt()?))
        }
        "tensor_dot" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let a = expect_tensor(it.next().unwrap(), name)?;
            let b = expect_tensor(it.next().unwrap(), name)?;
            tensor_dot_general(a, b)
        }
        "christoffel_symbols" => {
            expect_args(&args, 3, name)?;
            let mut it = args.into_iter();
            let g_vals = flatten_numbers(it.next().unwrap(), "christoffel_symbols metric")?;
            let dg_vals = flatten_numbers(it.next().unwrap(), "christoffel_symbols metric derivative")?;
            let dim = into_num(it.next().unwrap(), "christoffel_symbols dimension")?.to_nonneg_integer(8)?;
            if dim == 0 {
                return Err("christoffel_symbols requires dimension >= 1".to_string());
            }
            if g_vals.len() != dim * dim {
                return Err(format!("christoffel_symbols metric has {} entries, expected {}", g_vals.len(), dim * dim));
            }
            if dg_vals.len() != dim * dim * dim {
                return Err(format!(
                    "christoffel_symbols derivative tensor has {} entries, expected {}",
                    dg_vals.len(), dim * dim * dim
                ));
            }
            let inv = invert_matrix(&g_vals, dim)?;
            let mut out = vec![Fraction::zero(); dim * dim * dim];
            let half = Fraction::one().checked_div(&Fraction::from_i128(2))?;
            for l in 0..dim {
                for i in 0..dim {
                    for j in 0..dim {
                        let mut acc = Fraction::zero();
                        for m in 0..dim {
                            let d1 = dg_vals[i * dim * dim + j * dim + m].clone();
                            let d2 = dg_vals[j * dim * dim + i * dim + m].clone();
                            let d3 = dg_vals[m * dim * dim + i * dim + j].clone();
                            acc = acc + inv[l * dim + m].clone() * (d1 + d2 - d3);
                        }
                        out[l * dim * dim + i * dim + j] = half.clone() * acc;
                    }
                }
            }
            Ok(array_of_numbers(out))
        }
        "laplacian_2d" => {
            expect_args(&args, 3, name)?;
            let mut it = args.into_iter();
            let vals = flatten_numbers(it.next().unwrap(), name)?;
            let rows = into_num(it.next().unwrap(), "laplacian_2d rows")?.to_nonneg_integer(usize::MAX)?;
            let cols = into_num(it.next().unwrap(), "laplacian_2d cols")?.to_nonneg_integer(usize::MAX)?;
            Ok(array_of_numbers(laplacian_2d_numbers(&vals, rows, cols)?))
        }
        "divergence_2d" | "curl_2d" => {
            expect_args(&args, 4, name)?;
            let mut it = args.into_iter();
            let vx = flatten_numbers(it.next().unwrap(), name)?;
            let vy = flatten_numbers(it.next().unwrap(), name)?;
            let rows = into_num(it.next().unwrap(), "grid rows")?.to_nonneg_integer(usize::MAX)?;
            let cols = into_num(it.next().unwrap(), "grid cols")?.to_nonneg_integer(usize::MAX)?;
            if vx.len() != rows * cols || vy.len() != rows * cols {
                return Err(format!("{name} expects two vectors with rows*cols = {} entries", rows * cols));
            }
            let half = Fraction::one().checked_div(&Fraction::from_i128(2))?;
            let mut out = vec![Fraction::zero(); rows * cols];
            for r in 0..rows {
                for c in 0..cols {
                    let dx = |field: &[Fraction]| -> Fraction {
                        if cols <= 1 {
                            Fraction::zero()
                        } else if c == 0 {
                            field[r * cols + 1].clone() - field[r * cols].clone()
                        } else if c + 1 == cols {
                            field[r * cols + c].clone() - field[r * cols + c - 1].clone()
                        } else {
                            half.clone() * (field[r * cols + c + 1].clone() - field[r * cols + c - 1].clone())
                        }
                    };
                    let dy = |field: &[Fraction]| -> Fraction {
                        if rows <= 1 {
                            Fraction::zero()
                        } else if r == 0 {
                            field[cols + c].clone() - field[c].clone()
                        } else if r + 1 == rows {
                            field[r * cols + c].clone() - field[(r - 1) * cols + c].clone()
                        } else {
                            half.clone() * (field[(r + 1) * cols + c].clone() - field[(r - 1) * cols + c].clone())
                        }
                    };
                    out[r * cols + c] = if name == "divergence_2d" {
                        dx(&vx) + dy(&vy)
                    } else {
                        dx(&vy) - dy(&vx)
                    };
                }
            }
            Ok(array_of_numbers(out))
        }
        "heat_step" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let xs = numbers_from_value(it.next().unwrap(), name)?;
            let rate = into_num(it.next().unwrap(), "heat_step rate")?;
            let lap = laplacian_numbers(&xs)?;
            let out: Vec<Fraction> = xs
                .iter()
                .zip(lap.iter())
                .map(|(x, l)| x.clone() + rate.clone() * l.clone())
                .collect();
            Ok(array_of_numbers(out))
        }
        "pde_heat" => {
            expect_args(&args, 3, name)?;
            let mut it = args.into_iter();
            let mut xs = numbers_from_value(it.next().unwrap(), name)?;
            let rate = into_num(it.next().unwrap(), "pde_heat rate")?;
            let steps = into_num(it.next().unwrap(), "pde_heat steps")?.to_nonneg_integer(10_000)?;
            for _ in 0..steps {
                let lap = laplacian_numbers(&xs)?;
                for (x, l) in xs.iter_mut().zip(lap.into_iter()) {
                    *x = x.clone() + rate.clone() * l;
                }
            }
            Ok(array_of_numbers(xs))
        }
        "pde_wave" => {
            expect_args(&args, 5, name)?;
            let mut it = args.into_iter();
            let mut current = numbers_from_value(it.next().unwrap(), name)?;
            let mut previous = numbers_from_value(it.next().unwrap(), name)?;
            let c = into_num(it.next().unwrap(), "pde_wave c")?;
            let dt = into_num(it.next().unwrap(), "pde_wave dt")?;
            let steps = into_num(it.next().unwrap(), "pde_wave steps")?.to_nonneg_integer(10_000)?;
            for _ in 0..steps {
                let next = wave_step_numbers(&current, &previous, &c, &dt)?;
                previous = current;
                current = next;
            }
            Ok(array_of_numbers(current))
        }
        "advect" => {
            expect_args(&args, 3, name)?;
            let mut it = args.into_iter();
            let xs = numbers_from_value(it.next().unwrap(), name)?;
            let velocity = into_num(it.next().unwrap(), "advect velocity")?;
            let dt = into_num(it.next().unwrap(), "advect dt")?;
            if xs.is_empty() {
                return Ok(Value::array(Vec::new()));
            }
            let coef = velocity * dt;
            let mut out = Vec::with_capacity(xs.len());
            out.push(xs[0].clone());
            for i in 1..xs.len() {
                out.push(xs[i].clone() - coef.clone() * (xs[i].clone() - xs[i - 1].clone()));
            }
            Ok(array_of_numbers(out))
        }

        "char_poly" => {
            expect_args(&args, 1, name)?;
            let (n, data) = matrix_from_value(args.into_iter().next().unwrap(), name)?;
            let coeffs = char_poly_coeffs(&data, n)?;
            Ok(array_of_numbers(coeffs))
        }
        "cayley_hamilton_residual" => {
            expect_args(&args, 1, name)?;
            let (n, data) = matrix_from_value(args.into_iter().next().unwrap(), name)?;
            let residual = cayley_hamilton_residual_matrix(&data, n)?;
            Ok(Value::Tensor(Tensor::new(vec![n, n], residual)?))
        }
        "eigen_sym" => {
            expect_args(&args, 1, name)?;
            let (n, data) = matrix_from_value(args.into_iter().next().unwrap(), name)?;
            let spec = symmetric_spectrum(&data, n)?;
            let trace = matrix_trace(&data, n);
            let det = determinant_flat(&data, n)?;
            let evec_data: Vec<Fraction> = spec.vectors.iter().map(|x| Fraction::from_float(*x)).collect();
            Ok(value_struct(
                "Spectrum",
                vec![
                    ("eigenvalues", array_of_numbers(spec.values.clone())),
                    ("eigenvectors", Value::Tensor(Tensor::new(vec![n, n], evec_data)?)),
                    ("trace", Value::Number(trace)),
                    ("determinant", Value::Number(det)),
                    ("residual", Value::Number(Fraction::from_float(spec.residual))),
                    ("converged", Value::bool(true)),
                    ("sweeps", Value::Number(Fraction::from_i128(spec.sweeps as i128))),
                ],
            ))
        }
        "mass_spectrum" => {
            expect_args(&args, 1, name)?;
            let (n, data) = matrix_from_value(args.into_iter().next().unwrap(), name)?;
            let spec = symmetric_spectrum(&data, n)?;
            let trace = matrix_trace(&data, n);
            let det = determinant_flat(&data, n)?;
            mass_spectrum_struct_with_modes(&spec.values, trace, det, spec.residual, None)
        }
        "ring_mass_spectrum" => {
            expect_args(&args, 3, name)?;
            let n = as_usize(&args[0], "ring_mass_spectrum n")?;
            if n == 0 || n > 10_000 {
                return Err("ring_mass_spectrum requires 1 <= n <= 10000".to_string());
            }
            let stiffness = as_num(&args[1], "ring_mass_spectrum stiffness")?;
            let twist = as_num(&args[2], "ring_mass_spectrum twist")?;
            if !stiffness.is_real() || !twist.is_real() {
                return Err("ring_mass_spectrum requires a real stiffness and twist".to_string());
            }
            let sf = stiffness.to_f64();
            let tf = twist.to_f64();
            let mut pairs: Vec<(f64, usize)> = Vec::with_capacity(n);
            for k in 0..n {
                let angle = std::f64::consts::TAU * ((k as f64) + tf) / (n as f64);
                let mut cs = angle.cos();
                if cs.abs() < 1e-14 {
                    cs = 0.0;
                } else if (cs - 1.0).abs() < 1e-14 {
                    cs = 1.0;
                } else if (cs + 1.0).abs() < 1e-14 {
                    cs = -1.0;
                }
                let lambda = 2.0 * sf * (1.0 - cs);
                pairs.push((lambda, k));
            }
            pairs.sort_by(|a, b| {
                a.0.partial_cmp(&b.0)
                    .unwrap_or(Ordering::Equal)
                    .then_with(|| a.1.cmp(&b.1))
            });
            let values: Vec<Fraction> = pairs.iter().map(|(l, _)| Fraction::from_float(*l)).collect();
            let modes: Vec<Fraction> = pairs.iter().map(|(_, k)| Fraction::from_i128(*k as i128)).collect();
            let trace = Fraction::from_i128(2) * stiffness * Fraction::from_i128(n as i128);
            let mut det_f = 1.0f64;
            for (l, _) in &pairs {
                det_f *= *l;
            }
            let det = Fraction::from_float(det_f);
            mass_spectrum_struct_with_modes(&values, trace, det, 0.0, Some(modes))
        }
        "mass_ladder" => {
            expect_args(&args, 3, name)?;
            let base = as_num(&args[0], "mass_ladder base")?;
            let ratio = as_num(&args[1], "mass_ladder ratio")?;
            let count = as_usize(&args[2], "mass_ladder count")?;
            if count > 1024 {
                return Err("mass_ladder count must be <= 1024".to_string());
            }
            let mut levels = Vec::with_capacity(count);
            let mut cur = base;
            for _ in 0..count {
                levels.push(cur.clone());
                cur = cur * ratio.clone();
            }
            Ok(array_of_numbers(levels))
        }
        "kinetic_energy" => {
            expect_args(&args, 1, name)?;
            let mut nums = Vec::new();
            collect_numbers(&args[0], &mut nums, name)?;
            let mut total = Fraction::zero();
            for x in nums {
                total = total + x.clone() * x;
            }
            Ok(Value::Number(total / Fraction::from_i128(2)))
        }
        "advect_2d" => {
            expect_args(&args, 6, name)?;
            let mut it = args.into_iter();
            let field = numbers_from_value(it.next().unwrap(), "advect_2d field")?;
            let vx = numbers_from_value(it.next().unwrap(), "advect_2d vx")?;
            let vy = numbers_from_value(it.next().unwrap(), "advect_2d vy")?;
            let rows = into_num(it.next().unwrap(), "advect_2d rows")?.to_nonneg_integer(usize::MAX)?;
            let cols = into_num(it.next().unwrap(), "advect_2d cols")?.to_nonneg_integer(usize::MAX)?;
            let dt = into_num(it.next().unwrap(), "advect_2d dt")?;
            if rows == 0 || cols == 0 {
                return Err("advect_2d requires rows and cols > 0".to_string());
            }
            let cells = rows
                .checked_mul(cols)
                .ok_or_else(|| "advect_2d grid size overflows".to_string())?;
            if field.len() != cells || vx.len() != cells || vy.len() != cells {
                return Err(format!(
                    "advect_2d expected {cells} entries for field/vx/vy, got {}/{}/{}",
                    field.len(),
                    vx.len(),
                    vy.len()
                ));
            }
            let zero = Fraction::zero();
            let one = Fraction::one();
            let max_x = Fraction::from_i128((cols - 1) as i128);
            let max_y = Fraction::from_i128((rows - 1) as i128);
            let mut out = vec![Fraction::zero(); cells];
            for r in 0..rows {
                for c in 0..cols {
                    let idx = r * cols + c;
                    let xf = Fraction::from_i128(c as i128) - vx[idx].clone() * dt.clone();
                    let yf = Fraction::from_i128(r as i128) - vy[idx].clone() * dt.clone();
                    let x = if xf < zero { zero.clone() } else if xf > max_x { max_x.clone() } else { xf };
                    let y = if yf < zero { zero.clone() } else if yf > max_y { max_y.clone() } else { yf };
                    let x0f = x.to_floor()?;
                    let y0f = y.to_floor()?;
                    let x0 = x0f.to_nonneg_integer(usize::MAX)?;
                    let y0 = y0f.to_nonneg_integer(usize::MAX)?;
                    let x1 = (x0 + 1).min(cols - 1);
                    let y1 = (y0 + 1).min(rows - 1);
                    let fx = x - x0f;
                    let fy = y - y0f;
                    let f00 = field[y0 * cols + x0].clone();
                    let f01 = field[y0 * cols + x1].clone();
                    let f10 = field[y1 * cols + x0].clone();
                    let f11 = field[y1 * cols + x1].clone();
                    let top = f00 * (one.clone() - fx.clone()) + f01 * fx.clone();
                    let bot = f10 * (one.clone() - fx.clone()) + f11 * fx.clone();
                    out[idx] = top * (one.clone() - fy.clone()) + bot * fy;
                }
            }
            Ok(array_of_numbers(out))
        }
        "det_n" => {
            if args.is_empty() {
                return Err("det_n expects at least 1 argument".to_string());
            }
            let n = as_usize(&args[0], "det_n dimension")?;
            if n > 32 {
                return Err("det_n dimension must be <= 32".to_string());
            }
            let expected = 1 + n * n;
            if args.len() != expected {
                return Err(format!(
                    "det_n with dimension {n} expects {expected} argument(s), got {}",
                    args.len()
                ));
            }
            let entries: Vec<Fraction> = args
                .into_iter()
                .skip(1)
                .map(|v| into_num(v, "det_n entry"))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Value::Number(determinant_flat(&entries, n)?))
        }
        "dot_n" => {
            if args.is_empty() {
                return Err("dot_n expects at least 1 argument".to_string());
            }
            let n = as_usize(&args[0], "dot_n dimension")?;
            if n > 32 {
                return Err("dot_n dimension must be <= 32".to_string());
            }
            let expected = 1 + 2 * n;
            if args.len() != expected {
                return Err(format!(
                    "dot_n with dimension {n} expects {expected} argument(s), got {}",
                    args.len()
                ));
            }
            let entries: Vec<Fraction> = args
                .into_iter()
                .skip(1)
                .map(|v| into_num(v, "dot_n entry"))
                .collect::<Result<Vec<_>, _>>()?;
            let mut total = Fraction::zero();
            for i in 0..n {
                total = total + entries[i].clone() * entries[n + i].clone();
            }
            Ok(Value::Number(total))
        }
        other => Err(format!("unknown builtin {other:?}")),
    }
}


fn value_struct(name: &str, fields: Vec<(&str, Value)>) -> Value {
    let mut map = BTreeMap::new();
    for (k, v) in fields {
        map.insert(k.to_string(), v);
    }
    Value::Struct(name.to_string(), map)
}

fn matrix_from_value(v: Value, what: &str) -> Result<(usize, Vec<Fraction>), String> {
    match v {
        Value::Tensor(t) => {
            if t.rank() != 2 || t.shape[0] != t.shape[1] {
                return Err(format!(
                    "{what} requires a square rank-2 tensor, got shape {:?}",
                    t.shape
                ));
            }
            if t.shape[0] == 0 {
                return Err(format!("{what} requires a non-empty matrix"));
            }
            Ok((t.shape[0], t.data))
        }
        Value::Array(items) => {
            let items = Rc::unwrap_or_clone(items);
            if items.is_empty() {
                return Err(format!("{what} requires a non-empty matrix"));
            }
            let all_rows = items.iter().all(|x| matches!(x, Value::Array(_)));
            if all_rows {
                let n = items.len();
                let mut data = Vec::with_capacity(n * n);
                for row in items {
                    match row {
                        Value::Array(cells) => {
                            let cells = Rc::unwrap_or_clone(cells);
                            if cells.len() != n {
                                return Err(format!(
                                    "{what} requires a square matrix, got row length {} for dimension {n}",
                                    cells.len()
                                ));
                            }
                            for cell in cells {
                                data.push(into_num(cell, what)?);
                            }
                        }
                        _ => unreachable!(),
                    }
                }
                Ok((n, data))
            } else {
                let len = items.len();
                let n = (len as f64).sqrt().round() as usize;
                if n == 0 || n * n != len {
                    return Err(format!(
                        "{what}: flat matrix length {len} is not a perfect square"
                    ));
                }
                let data = items
                    .into_iter()
                    .map(|x| into_num(x, what))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok((n, data))
            }
        }
        other => Err(format!(
            "{what} requires a square matrix (tensor, nested arrays, or flat array), got {}",
            other.type_name()
        )),
    }
}

fn identity_matrix(n: usize) -> Vec<Fraction> {
    let mut out = vec![Fraction::zero(); n * n];
    for i in 0..n {
        out[i * n + i] = Fraction::one();
    }
    out
}

fn mat_mul_square(a: &[Fraction], b: &[Fraction], n: usize) -> Vec<Fraction> {
    let mut out = vec![Fraction::zero(); n * n];
    for i in 0..n {
        for k in 0..n {
            let aik = &a[i * n + k];
            if aik.is_zero() {
                continue;
            }
            for j in 0..n {
                out[i * n + j] = out[i * n + j].clone() + aik.clone() * b[k * n + j].clone();
            }
        }
    }
    out
}

fn matrix_trace(a: &[Fraction], n: usize) -> Fraction {
    let mut trace = Fraction::zero();
    for i in 0..n {
        trace = trace + a[i * n + i].clone();
    }
    trace
}

fn char_poly_coeffs(a: &[Fraction], n: usize) -> Result<Vec<Fraction>, String> {
    let mut coeffs = Vec::with_capacity(n + 1);
    coeffs.push(Fraction::one());
    let mut b = identity_matrix(n);
    for k in 1..=n {
        let ab = mat_mul_square(a, &b, n);
        let trace = matrix_trace(&ab, n);
        let ck = -(trace.checked_div(&Fraction::from_i128(k as i128))?);
        coeffs.push(ck.clone());
        let mut next = ab;
        for i in 0..n {
            let idx = i * n + i;
            next[idx] = next[idx].clone() + ck.clone();
        }
        b = next;
    }
    Ok(coeffs)
}

fn cayley_hamilton_residual_matrix(a: &[Fraction], n: usize) -> Result<Vec<Fraction>, String> {
    let coeffs = char_poly_coeffs(a, n)?;
    let mut r = identity_matrix(n);
    for c in &coeffs[1..] {
        let mut next = mat_mul_square(a, &r, n);
        for i in 0..n {
            let idx = i * n + i;
            next[idx] = next[idx].clone() + c.clone();
        }
        r = next;
    }
    Ok(r)
}

struct SymmetricSpectrum {
    values: Vec<Fraction>,
    /// 行优先 n x n 矩阵，其各列为标准正交特征向量。
    vectors: Vec<f64>,
    residual: f64,
    sweeps: usize,
}

fn sign_normalize(v: &mut [f64]) {
    let mut max_idx = 0usize;
    let mut max_abs = 0.0f64;
    for (i, x) in v.iter().enumerate() {
        if x.abs() > max_abs {
            max_abs = x.abs();
            max_idx = i;
        }
    }
    if max_abs > 0.0 && v[max_idx] < 0.0 {
        for x in v.iter_mut() {
            *x = -*x;
        }
    }
}

fn spectral_residual_float(a: &[Fraction], n: usize, values: &[Fraction], vectors: &[f64]) -> f64 {
    let af: Vec<f64> = a.iter().map(|x| x.to_f64()).collect();
    let mut residual = 0.0f64;
    for j in 0..n {
        let lam = values[j].to_f64();
        for i in 0..n {
            let mut sum = 0.0f64;
            for k in 0..n {
                sum += af[i * n + k] * vectors[k * n + j];
            }
            let diff = (sum - lam * vectors[i * n + j]).abs();
            if diff > residual {
                residual = diff;
            }
        }
    }
    residual
}

fn symmetric_spectrum(a: &[Fraction], n: usize) -> Result<SymmetricSpectrum, String> {
    for i in 0..n {
        for j in (i + 1)..n {
            if a[i * n + j] != a[j * n + i] {
                return Err(format!(
                    "eigen_sym requires a symmetric matrix: entry ({i},{j}) != ({j},{i})"
                ));
            }
        }
    }
    for x in a {
        if !x.is_real() {
            return Err("eigen_sym requires real matrix entries".to_string());
        }
    }
    if n == 1 {
        let mut vectors = vec![1.0f64];
        let values = vec![a[0].clone()];
        let residual = spectral_residual_float(a, 1, &values, &vectors);
        vectors[0] = 1.0;
        return Ok(SymmetricSpectrum { values, vectors, residual, sweeps: 0 });
    }
    if n == 2 {
        let a00 = a[0].clone();
        let a01 = a[1].clone();
        let a11 = a[3].clone();
        let mut vectors = vec![0.0f64; 4];
        if a01.is_zero() {
            if a00.to_f64() <= a11.to_f64() {
                vectors[0] = 1.0;
                vectors[3] = 1.0;
                let values = vec![a00, a11];
                let residual = spectral_residual_float(a, 2, &values, &vectors);
                return Ok(SymmetricSpectrum { values, vectors, residual, sweeps: 0 });
            } else {
                vectors[1] = 1.0;
                vectors[2] = 1.0;
                let values = vec![a11, a00];
                let residual = spectral_residual_float(a, 2, &values, &vectors);
                return Ok(SymmetricSpectrum { values, vectors, residual, sweeps: 0 });
            }
        }
        let diff = a00.clone() - a11.clone();
        let disc = diff.clone() * diff + Fraction::from_i128(4) * a01.clone() * a01.clone();
        let root = disc.sqrt()?;
        let sum = a00.clone() + a11.clone();
        let two = Fraction::from_i128(2);
        let l1 = (sum.clone() - root.clone()).checked_div(&two)?;
        let l2 = (sum + root.clone()).checked_div(&two)?;
        let make_vec = |lam: &Fraction| -> (f64, f64) {
            let x = a01.to_f64();
            let y = (lam.clone() - a00.clone()).to_f64();
            let norm = x.hypot(y);
            if norm == 0.0 {
                (1.0, 0.0)
            } else if x.abs() >= y.abs() {
                let sx = x / norm;
                let sy = y / norm;
                if sx < 0.0 { (-sx, -sy) } else { (sx, sy) }
            } else {
                let sx = x / norm;
                let sy = y / norm;
                if sy < 0.0 { (-sx, -sy) } else { (sx, sy) }
            }
        };
        let (x1, y1) = make_vec(&l1);
        let (mut x2, mut y2) = if root.is_zero() {
            (-y1, x1)
        } else {
            make_vec(&l2)
        };
        let norm2 = x2.hypot(y2);
        if norm2 > 0.0 {
            x2 /= norm2;
            y2 /= norm2;
            let mut v2 = [x2, y2];
            sign_normalize(&mut v2);
            x2 = v2[0];
            y2 = v2[1];
        }
        vectors[0] = x1;
        vectors[2] = y1;
        vectors[1] = x2;
        vectors[3] = y2;
        let values = vec![l1, l2];
        let residual = spectral_residual_float(a, 2, &values, &vectors);
        return Ok(SymmetricSpectrum { values, vectors, residual, sweeps: 0 });
    }

    let mut mat: Vec<Vec<f64>> = (0..n)
        .map(|i| (0..n).map(|j| a[i * n + j].to_f64()).collect())
        .collect();
    let mut vecs: Vec<Vec<f64>> = (0..n)
        .map(|i| (0..n).map(|j| if i == j { 1.0 } else { 0.0 }).collect())
        .collect();
    let scale = a.iter().map(|x| x.to_f64().abs()).fold(0.0f64, f64::max);
    let eps = 1e-14 * scale.max(1.0);
    let max_sweeps = 100usize.max(50 * n * n);
    let mut sweeps = 0usize;
    for _ in 0..max_sweeps {
        let mut p = 0usize;
        let mut q = 1usize;
        let mut max_off = 0.0f64;
        for i in 0..n {
            for j in (i + 1)..n {
                let v = mat[i][j].abs();
                if v > max_off {
                    max_off = v;
                    p = i;
                    q = j;
                }
            }
        }
        if max_off <= eps {
            break;
        }
        sweeps += 1;
        let app = mat[p][p];
        let aqq = mat[q][q];
        let apq = mat[p][q];
        let tau = (aqq - app) / (2.0 * apq);
        let t = if tau >= 0.0 {
            1.0 / (tau + (1.0 + tau * tau).sqrt())
        } else {
            -1.0 / (-tau + (1.0 + tau * tau).sqrt())
        };
        let c = 1.0 / (1.0 + t * t).sqrt();
        let s = t * c;
        for k in 0..n {
            if k != p && k != q {
                let mkp = mat[k][p];
                let mkq = mat[k][q];
                mat[k][p] = c * mkp - s * mkq;
                mat[p][k] = mat[k][p];
                mat[k][q] = s * mkp + c * mkq;
                mat[q][k] = mat[k][q];
            }
        }
        mat[p][p] = c * c * app - 2.0 * s * c * apq + s * s * aqq;
        mat[q][q] = s * s * app + 2.0 * s * c * apq + c * c * aqq;
        mat[p][q] = 0.0;
        mat[q][p] = 0.0;
        for k in 0..n {
            let vkp = vecs[k][p];
            let vkq = vecs[k][q];
            vecs[k][p] = c * vkp - s * vkq;
            vecs[k][q] = s * vkp + c * vkq;
        }
    }
    let mut final_off = 0.0f64;
    for i in 0..n {
        for j in (i + 1)..n {
            final_off = final_off.max(mat[i][j].abs());
        }
    }
    if final_off > 1e-10 * scale.max(1.0) {
        return Err(format!(
            "eigen_sym did not converge within {max_sweeps} sweeps (off-diagonal {final_off})"
        ));
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&i, &j| {
        mat[i][i]
            .partial_cmp(&mat[j][j])
            .unwrap_or(Ordering::Equal)
            .then_with(|| i.cmp(&j))
    });
    let mut values = Vec::with_capacity(n);
    let mut vectors = vec![0.0f64; n * n];
    for (new_col, &old_col) in order.iter().enumerate() {
        values.push(Fraction::from_float(mat[old_col][old_col]));
        let mut col: Vec<f64> = (0..n).map(|r| vecs[r][old_col]).collect();
        sign_normalize(&mut col);
        for r in 0..n {
            vectors[r * n + new_col] = col[r];
        }
    }
    let residual = spectral_residual_float(a, n, &values, &vectors);
    Ok(SymmetricSpectrum { values, vectors, residual, sweeps })
}

fn mass_spectrum_struct_with_modes(
    values: &[Fraction],
    trace: Fraction,
    determinant: Fraction,
    residual: f64,
    modes: Option<Vec<Fraction>>,
) -> Result<Value, String> {
    let masses: Vec<Fraction> = values
        .iter()
        .map(|v| v.sqrt())
        .collect::<Result<Vec<_>, _>>()?;
    let gaps: Vec<Fraction> = values
        .windows(2)
        .map(|w| w[1].clone() - w[0].clone())
        .collect();
    let scale = values
        .iter()
        .map(|v| v.to_f64().abs())
        .fold(0.0f64, f64::max);
    let zero_tol = 1e-12 * scale.max(1.0);
    let mut positive = 0i128;
    let mut zero = 0i128;
    let mut negative = 0i128;
    for v in values {
        let x = v.to_f64();
        if x > zero_tol {
            positive += 1;
        } else if x < -zero_tol {
            negative += 1;
        } else {
            zero += 1;
        }
    }
    let mut fields = vec![
        ("eigenvalues", array_of_numbers(values.to_vec())),
        ("masses", array_of_numbers(masses)),
        ("gaps", array_of_numbers(gaps)),
        ("trace", Value::Number(trace)),
        ("determinant", Value::Number(determinant)),
        ("positive", Value::Number(Fraction::from_i128(positive))),
        ("zero", Value::Number(Fraction::from_i128(zero))),
        ("negative", Value::Number(Fraction::from_i128(negative))),
        ("residual", Value::Number(Fraction::from_float(residual))),
        ("zero_tolerance", Value::Number(Fraction::from_float(zero_tol))),
    ];
    if let Some(modes) = modes {
        fields.push(("modes", array_of_numbers(modes)));
    }
    Ok(value_struct("MassSpectrum", fields))
}

fn flatten_numbers(v: Value, what: &str) -> Result<Vec<Fraction>, String> {
    match v {
        Value::Array(items) => {
            let mut out = Vec::new();
            for item in Rc::unwrap_or_clone(items) {
                match item {
                    Value::Number(n) => out.push(n),
                    Value::Array(_) | Value::Tensor(_) => out.extend(flatten_numbers(item, what)?),
                    other => return Err(format!("{what} requires numeric data, got {}", other.type_name())),
                }
            }
            Ok(out)
        }
        Value::Tensor(t) => Ok(t.data),
        Value::Number(n) => Ok(vec![n]),
        other => Err(format!("{what} requires numeric data, got {}", other.type_name())),
    }
}

fn collect_numbers(v: &Value, out: &mut Vec<Fraction>, what: &str) -> Result<(), String> {
    match v {
        Value::Number(n) => out.push(n.clone()),
        Value::Array(items) => {
            for item in items.iter() {
                collect_numbers(item, out, what)?;
            }
        }
        Value::Tensor(t) => out.extend(t.data.iter().cloned()),
        other => return Err(format!("{what} requires numeric data, got {}", other.type_name())),
    }
    Ok(())
}

fn decode_index(shape: &[usize], mut flat: usize) -> Vec<usize> {
    let mut idx = vec![0usize; shape.len()];
    for i in (0..shape.len()).rev() {
        if shape[i] == 0 {
            idx[i] = 0;
        } else {
            idx[i] = flat % shape[i];
            flat /= shape[i];
        }
    }
    idx
}

fn encode_index(shape: &[usize], idx: &[usize]) -> usize {
    let mut flat = 0usize;
    for (d, i) in shape.iter().zip(idx.iter()) {
        flat = flat * d + i;
    }
    flat
}

fn invert_matrix(m: &[Fraction], n: usize) -> Result<Vec<Fraction>, String> {
    let mut a = vec![vec![Fraction::zero(); 2 * n]; n];
    for i in 0..n {
        for j in 0..n {
            a[i][j] = m[i * n + j].clone();
        }
        a[i][n + i] = Fraction::one();
    }
    for col in 0..n {
        let pivot_row = (col..n).find(|&r| !a[r][col].is_zero())
            .ok_or_else(|| "matrix is singular".to_string())?;
        if pivot_row != col {
            a.swap(col, pivot_row);
        }
        let pivot = a[col][col].clone();
        for j in 0..2 * n {
            a[col][j] = a[col][j].clone().checked_div(&pivot)?;
        }
        for r in 0..n {
            if r == col {
                continue;
            }
            let factor = a[r][col].clone();
            if factor.is_zero() {
                continue;
            }
            for j in 0..2 * n {
                let sub = factor.clone() * a[col][j].clone();
                a[r][j] = a[r][j].clone() - sub;
            }
        }
    }
    let mut inv = vec![Fraction::zero(); n * n];
    for i in 0..n {
        for j in 0..n {
            inv[i * n + j] = a[i][n + j].clone();
        }
    }
    Ok(inv)
}

fn determinant_flat(data: &[Fraction], n: usize) -> Result<Fraction, String> {
    let mut a = data.to_vec();
    let mut det = Fraction::one();
    for col in 0..n {
        let pivot_row = (col..n).find(|&r| !a[r * n + col].is_zero());
        let Some(pivot_row) = pivot_row else {
            return Ok(Fraction::zero());
        };
        if pivot_row != col {
            for j in 0..n {
                a.swap(col * n + j, pivot_row * n + j);
            }
            det = -det;
        }
        let pivot = a[col * n + col].clone();
        det = det * pivot.clone();
        for r in (col + 1)..n {
            let factor = a[r * n + col].clone().checked_div(&pivot)?;
            if factor.is_zero() {
                continue;
            }
            for j in col..n {
                let sub = factor.clone() * a[col * n + j].clone();
                a[r * n + j] = a[r * n + j].clone() - sub;
            }
        }
    }
    Ok(det)
}

fn tensor_dot_general(a: Tensor, b: Tensor) -> Result<Value, String> {
    if a.rank() == 0 || b.rank() == 0 {
        return Err("tensor_dot requires non-scalar tensors".to_string());
    }
    let k = a.shape[a.rank() - 1];
    if b.shape[0] != k {
        return Err(format!(
            "tensor_dot contracted dimensions differ: {} vs {}",
            k, b.shape[0]
        ));
    }
    let mut out_shape = a.shape[..a.rank() - 1].to_vec();
    out_shape.extend_from_slice(&b.shape[1..]);
    let outer_a: usize = a.shape[..a.rank() - 1].iter().product();
    let outer_b: usize = b.shape[1..].iter().product();
    let mut out = vec![Fraction::zero(); outer_a * outer_b];
    for oa in 0..outer_a {
        for ob in 0..outer_b {
            let mut total = Fraction::zero();
            for kk in 0..k {
                total = total
                    + a.data[oa * k + kk].clone() * b.data[kk * outer_b + ob].clone();
            }
            out[oa * outer_b + ob] = total;
        }
    }
    Ok(Value::Tensor(Tensor::new(out_shape, out)?))
}

fn laplacian_2d_numbers(data: &[Fraction], rows: usize, cols: usize) -> Result<Vec<Fraction>, String> {
    if rows == 0 || cols == 0 || data.len() != rows * cols {
        return Err(format!(
            "laplacian_2d expects rows*cols = {} entries, got {}",
            rows.saturating_mul(cols),
            data.len()
        ));
    }
    let four = Fraction::from_i128(4);
    let mut out = vec![Fraction::zero(); rows * cols];
    for r in 0..rows {
        for c in 0..cols {
            let center = data[r * cols + c].clone();
            let left = if c == 0 { center.clone() } else { data[r * cols + c - 1].clone() };
            let right = if c + 1 == cols { center.clone() } else { data[r * cols + c + 1].clone() };
            let up = if r == 0 { center.clone() } else { data[(r - 1) * cols + c].clone() };
            let down = if r + 1 == rows { center.clone() } else { data[(r + 1) * cols + c].clone() };
            out[r * cols + c] = left + right + up + down - four.clone() * center;
        }
    }
    Ok(out)
}

fn wave_step_numbers(current: &[Fraction], previous: &[Fraction], c: &Fraction, dt: &Fraction) -> Result<Vec<Fraction>, String> {
    if current.len() != previous.len() {
        return Err("wave_step arrays must have the same length".to_string());
    }
    let factor = (c.clone() * dt.clone()).pow_int(2);
    let lap = laplacian_numbers(current)?;
    let two = Fraction::from_i128(2);
    let mut out = Vec::with_capacity(current.len());
    for i in 0..current.len() {
        out.push(two.clone() * current[i].clone() - previous[i].clone() + factor.clone() * lap[i].clone());
    }
    Ok(out)
}

fn gaussian_curvature_from_values(vals: &[Fraction]) -> Result<Fraction, String> {
    let e = vals[0].clone();
    let f = vals[1].clone();
    let g = vals[2].clone();
    let e_u = vals[3].clone();
    let e_v = vals[4].clone();
    let f_u = vals[5].clone();
    let f_v = vals[6].clone();
    let g_u = vals[7].clone();
    let _g_v = vals[8].clone();
    let _e_uu = vals[9].clone();
    let _e_uv = vals[10].clone();
    let e_vv = vals[11].clone();
    let _f_uu = vals[12].clone();
    let f_uv = vals[13].clone();
    let _f_vv = vals[14].clone();
    let g_uu = vals[15].clone();
    let _g_uv = vals[16].clone();
    let _g_vv = vals[17].clone();
    let half = Fraction::one().checked_div(&Fraction::from_i128(2))?;
    let a = -(half.clone() * e_vv) + f_uv.clone() - half.clone() * g_uu.clone();
    let b = half.clone() * e_u;
    let c = f_u - half.clone() * e_v.clone();
    let d = f_v - half.clone() * g_u.clone();
    let m1 = [
        a, b, c,
        d, e.clone(), f.clone(),
        half.clone() * g_u.clone(), f.clone(), g.clone(),
    ];
    let m2 = [
        Fraction::zero(), half.clone() * e_v.clone(), half.clone() * g_u.clone(),
        half.clone() * e_v.clone(), e.clone(), f.clone(),
        half.clone() * g_u.clone(), f.clone(), g.clone(),
    ];
    let det1 = det3_values(&m1);
    let det2 = det3_values(&m2);
    let egf2 = e * g - f.clone() * f;
    if egf2.is_zero() {
        return Err("gaussian_curvature requires a non-degenerate metric (EG-F^2 != 0)".to_string());
    }
    Ok((det1 - det2) / (egf2.clone() * egf2))
}

fn all_finite(v: &Value) -> bool {
    match v {
        Value::Number(n) => n.is_finite(),
        Value::Array(items) => items.iter().all(all_finite),
        Value::Tensor(t) => t.data.iter().all(|n| n.is_finite()),
        Value::Struct(_, f) => f.values().all(all_finite),
        Value::Phase(p) => p.turns.is_finite() && p.direction.iter().all(|n| n.is_finite()),
        Value::Section { phase, normal } => {
            phase.turns.is_finite()
                && phase.direction.iter().all(|n| n.is_finite())
                && normal.iter().all(|n| n.is_finite())
        }
        _ => true,
    }
}

fn has_nan(v: &Value) -> bool {
    match v {
        Value::Number(n) => n.is_nan(),
        Value::Array(items) => items.iter().any(has_nan),
        Value::Tensor(t) => t.data.iter().any(|n| n.is_nan()),
        Value::Struct(_, f) => f.values().any(has_nan),
        Value::Phase(p) => p.turns.is_nan() || p.direction.iter().any(|n| n.is_nan()),
        Value::Section { phase, normal } => {
            phase.turns.is_nan()
                || phase.direction.iter().any(|n| n.is_nan())
                || normal.iter().any(|n| n.is_nan())
        }
        _ => false,
    }
}

fn expect_tensor(v: Value, what: &str) -> Result<Tensor, String> {
    match v {
        Value::Tensor(t) => Ok(t),
        other => Err(format!("{what} requires a tensor, got {}", other.type_name())),
    }
}

fn laplacian_numbers(xs: &[Fraction]) -> Result<Vec<Fraction>, String> {
    if xs.is_empty() {
        return Err("laplacian requires a non-empty array".to_string());
    }
    let n = xs.len();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let left = if i == 0 { xs[0].clone() } else { xs[i - 1].clone() };
        let right = if i + 1 == n { xs[n - 1].clone() } else { xs[i + 1].clone() };
        out.push(left + right - Fraction::from_i128(2) * xs[i].clone());
    }
    Ok(out)
}

fn det3_values(m: &[Fraction; 9]) -> Fraction {
    m[0].clone() * (m[4].clone() * m[8].clone() - m[5].clone() * m[7].clone())
        - m[1].clone() * (m[3].clone() * m[8].clone() - m[5].clone() * m[6].clone())
        + m[2].clone() * (m[3].clone() * m[7].clone() - m[4].clone() * m[6].clone())
}

fn contract_tensor(t: Tensor, axis_a: usize, axis_b: usize) -> Result<Value, String> {
    let rank = t.rank();
    if axis_a >= rank || axis_b >= rank || axis_a == axis_b {
        return Err(format!("tensor_contract axes {axis_a},{axis_b} invalid for rank {rank}"));
    }
    let dim = t.shape[axis_a];
    if t.shape[axis_b] != dim {
        return Err(format!(
            "tensor_contract axes have different dimensions: {} vs {}",
            t.shape[axis_a], t.shape[axis_b]
        ));
    }
    let remaining: Vec<usize> = (0..rank).filter(|&a| a != axis_a && a != axis_b).collect();
    let out_shape: Vec<usize> = remaining.iter().map(|&a| t.shape[a]).collect();
    let mut out_len = 1usize;
    for &d in &out_shape {
        out_len = out_len.checked_mul(d).ok_or_else(|| "contracted tensor shape overflows".to_string())?;
    }
    let mut out = vec![Fraction::zero(); out_len];
    let mut out_idx = vec![0usize; remaining.len()];
    for flat_out in 0..out_len {
        // 解码当前输出位置对应的 out_idx。
        if out_len > 0 {
            let mut rem = flat_out;
            for pos in (0..remaining.len()).rev() {
                let d = out_shape[pos];
                out_idx[pos] = if d == 0 { 0 } else { rem % d };
                if d != 0 {
                    rem /= d;
                }
            }
        }
        let mut total = Fraction::zero();
        for k in 0..dim {
            let mut full = vec![0usize; rank];
            full[axis_a] = k;
            full[axis_b] = k;
            for (pos, &axis) in remaining.iter().enumerate() {
                full[axis] = out_idx[pos];
            }
            let flat = t.index(&full)?;
            total = total + t.data[flat].clone();
        }
        out[flat_out] = total;
    }
    Ok(Value::Tensor(Tensor::new(out_shape, out)?))
}


/// 解析并检查可选类型标注（运行时动态回退层）。
pub fn value_matches_type(value: &Value, spec: &str) -> Result<bool, String> {
    let spec = spec.trim();
    if let Some(rest) = spec.strip_prefix("tensor[") {
        let inner = rest.strip_suffix(']').ok_or_else(|| format!("invalid tensor type {spec:?}"))?;
        let mut shape = Vec::new();
        if !inner.trim().is_empty() {
            for part in inner.split(',') {
                let d = part.trim().parse::<usize>().map_err(|_| format!("invalid tensor dimension in {spec:?}"))?;
                shape.push(d);
            }
        }
        return Ok(matches!(value, Value::Tensor(t) if t.shape == shape));
    }
    if spec == "phase" || spec.starts_with("phase<") {
        if spec.starts_with("phase<") && !spec.ends_with('>') {
            return Err(format!("invalid phase type {spec:?}"));
        }
        return Ok(matches!(value, Value::Phase(_)));
    }
    Ok(match spec {
        "any" | "value" | "dynamic" => true,
        "number" | "scalar" | "num" => matches!(value, Value::Number(_)),
        "rational" | "rat" | "exact" => matches!(value, Value::Number(crate::fraction::Number::Rat(_))),
        "float" | "f64" => matches!(value, Value::Number(crate::fraction::Number::Float(_))),
        "complex" | "c64" => matches!(value, Value::Number(crate::fraction::Number::Complex { .. })),
        "string" | "str" => matches!(value, Value::String(_)),
        "array" | "list" => matches!(value, Value::Array(_)),
        "struct" => matches!(value, Value::Struct(_, _)),
        "tensor" => matches!(value, Value::Tensor(_)),
        "section" => matches!(value, Value::Section { .. }),
        "bool" | "boolean" => matches!(value, Value::Number(n) if *n == Fraction::zero() || *n == Fraction::one()),
        other => return Err(format!("unknown type annotation {other:?}")),
    })
}

/// 确定性并行求和：只允许 Number 数组；线程内保持原序累加，线程结果按块序合并。
fn parallel_sum_values(items: &[Value]) -> Result<Fraction, String> {
    if items.is_empty() {
        return Ok(Fraction::zero());
    }
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, 8);
    if items.len() < 64 || threads <= 1 {
        let mut acc = Fraction::zero();
        for v in items {
            let n = match v {
                Value::Number(n) => n.clone(),
                other => return Err(format!("parallel_sum requires numbers, got {}", other.type_name())),
            };
            acc = match add_values(Value::Number(acc), Value::Number(n))? {
                Value::Number(n) => n,
                _ => unreachable!("number addition returns number"),
            };
        }
        return Ok(acc);
    }
    let nums: Result<Vec<Fraction>, String> = items
        .iter()
        .map(|v| match v {
            Value::Number(n) => Ok(n.clone()),
            other => Err(format!("parallel_sum requires numbers, got {}", other.type_name())),
        })
        .collect();
    let nums = nums?;
    let chunk_len = (nums.len() + threads - 1) / threads;
    let chunks: Vec<&[Fraction]> = nums.chunks(chunk_len).collect();
    let partials: Vec<Result<Fraction, String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = chunks
            .into_iter()
            .map(|chunk| {
                scope.spawn(move || {
                    let mut acc = Fraction::zero();
                    for n in chunk {
                        acc = match add_values(Value::Number(acc), Value::Number(n.clone()))? {
                            Value::Number(n) => n,
                            _ => unreachable!("number addition returns number"),
                        };
                    }
                    Ok(acc)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .map_err(|_| "parallel_sum worker panicked".to_string())
                    .and_then(|r| r)
            })
            .collect()
    });
    let mut total = Fraction::zero();
    for p in partials {
        let part = p?;
        total = match add_values(Value::Number(total), Value::Number(part))? {
            Value::Number(n) => n,
            _ => unreachable!("number addition returns number"),
        };
    }
    Ok(total)
}
