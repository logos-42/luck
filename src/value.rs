use std::collections::BTreeMap;
use std::fmt;

use std::cell::RefCell;
use std::rc::Rc;

use crate::fraction::Fraction;

/// 共享字符串数据：克隆只增引用计数；首次按下标取字符时惰性构建
/// char→byte 偏移表，之后 O(1)。这让反复扫描长字符串的编译器程序从
/// O(n^2) 降到 O(n)（原实现 `chars().nth(i)` 每次 O(i)，且每取一次都克隆整串）。
#[derive(Debug, Default, Clone)]
pub struct StrData {
    pub text: String,
    offsets: RefCell<Option<Vec<u32>>>,
    /// 是否纯 ASCII（创建时计算一次；扫描原语据此走字节快路径，char 索引 == 字节索引）。
    ascii: bool,
}

impl StrData {
    pub fn new(text: String) -> Self {
        let ascii = text.is_ascii();
        Self {
            text,
            offsets: RefCell::new(None),
            ascii,
        }
    }

    pub fn is_ascii(&self) -> bool {
        self.ascii
    }

    /// 确保惰性 char→byte 偏移表已构建（非 ASCII 字符串的 O(1) 下标/切片基础）。
    fn ensure_offsets(&self) {
        if self.offsets.borrow().is_none() {
            let mut v: Vec<u32> = self
                .text
                .char_indices()
                .map(|(b, _)| b as u32)
                .collect();
            v.push(self.text.len() as u32);
            *self.offsets.borrow_mut() = Some(v);
        }
    }

    /// 按字符下标取子串；ASCII 直接字节切片；非 ASCII 用偏移表 O(end-start)，
    /// 不再 chars().skip(start)（那是 O(start)，对长中文源码会退化成 O(n^2)）。
    pub fn slice_chars(&self, start: usize, end: usize) -> String {
        if self.ascii {
            self.text[start..end].to_string()
        } else {
            self.ensure_offsets();
            let offs = self.offsets.borrow();
            let offs = offs.as_ref().unwrap();
            let total = offs.len() - 1;
            let s = start.min(total);
            let e = end.min(total);
            self.text[offs[s] as usize..offs[e] as usize].to_string()
        }
    }

    /// 从字符下标 `start` 起按字符集扫描（供 scan_span/scan_until 使用）。
    /// 首次调用构建 char→byte 偏移表（O(n) 一次），之后每次扫描 O(run)。
    pub fn scan_chars(&self, start: usize, charset: &str, want_in: bool) -> usize {
        if self.offsets.borrow().is_none() {
            let mut v: Vec<u32> = self.text.char_indices().map(|(b, _)| b as u32).collect();
            v.push(self.text.len() as u32);
            *self.offsets.borrow_mut() = Some(v);
        }
        let offs = self.offsets.borrow();
        let offs = offs.as_ref().unwrap();
        let total = offs.len() - 1;
        let ascii_set = charset.is_ascii();
        let mut mask = [false; 256];
        if ascii_set {
            for b in charset.bytes() {
                mask[b as usize] = true;
            }
        }
        let set: Vec<char> = if ascii_set {
            Vec::new()
        } else {
            charset.chars().collect()
        };
        let mut j = start.min(total);
        while j < total {
            let ch = self.text[offs[j] as usize..offs[j + 1] as usize]
                .chars()
                .next()
                .unwrap();
            let in_set = if ascii_set {
                let o = ch as u32;
                o < 256 && mask[o as usize]
            } else {
                set.contains(&ch)
            };
            if in_set == want_in {
                j += 1;
            } else {
                break;
            }
        }
        j
    }

    /// 字符长度；ASCII 为 O(1)。
    pub fn char_len_fast(&self) -> usize {
        if self.ascii {
            self.text.len()
        } else {
            self.char_len()
        }
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn char_len(&self) -> usize {
        if self.ascii {
            self.text.len()
        } else {
            self.ensure_offsets();
            let offs = self.offsets.borrow();
            offs.as_ref().unwrap().len() - 1
        }
    }

    /// 就地追加字符串（供 ADD_GLOBAL/ADD_LOCAL 的字符串累加优化使用）。
    pub fn push_str(&mut self, s: &str) {
        if !s.is_empty() {
            self.text.push_str(s);
            *self.offsets.get_mut() = None;
        }
    }

    pub fn nth_char(&self, idx: usize) -> Option<char> {
        if self.offsets.borrow().is_none() {
            let mut v: Vec<u32> = self
                .text
                .char_indices()
                .map(|(b, _)| b as u32)
                .collect();
            v.push(self.text.len() as u32);
            *self.offsets.borrow_mut() = Some(v);
        }
        let offs = self.offsets.borrow();
        let offs = offs.as_ref().unwrap();
        if idx + 1 >= offs.len() {
            return None;
        }
        let start = offs[idx] as usize;
        let end = offs[idx + 1] as usize;
        self.text[start..end].chars().next()
    }
}

impl PartialEq for StrData {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

/// Luck 中的一等运行时值。
///
/// 字段、区域、快照和 μ 状态保持数值形式（它们是
/// 引力控制基底），而普通变量与 VM 栈可持有
/// 数值、字符串、数组、结构体、张量、方向性相位及
/// 相位截面。
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(Fraction),
    String(Rc<StrData>),
    Array(Rc<Vec<Value>>),
    Struct(String, BTreeMap<String, Value>),
    Tensor(Tensor),
    Phase(PhaseValue),
    Section { phase: PhaseValue, normal: Vec<Fraction> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tensor {
    pub shape: Vec<usize>,
    pub data: Vec<Fraction>,
}

impl Tensor {
    pub fn new(shape: Vec<usize>, data: Vec<Fraction>) -> Result<Self, String> {
        let mut expected = 1usize;
        for &d in &shape {
            expected = expected
                .checked_mul(d)
                .ok_or_else(|| "tensor shape overflows addressable size".to_string())?;
        }
        if expected != data.len() {
            return Err(format!(
                "tensor shape {:?} requires {} entries, got {}",
                shape,
                expected,
                data.len()
            ));
        }
        Ok(Self { shape, data })
    }

    pub fn rank(&self) -> usize {
        self.shape.len()
    }

    pub fn index(&self, indices: &[usize]) -> Result<usize, String> {
        if indices.len() != self.shape.len() {
            return Err(format!(
                "tensor index rank {} does not match tensor rank {}",
                indices.len(),
                self.shape.len()
            ));
        }
        let mut flat = 0usize;
        for (&idx, &dim) in indices.iter().zip(self.shape.iter()) {
            if idx >= dim {
                return Err(format!(
                    "tensor index {} out of bounds for dimension {}",
                    idx, dim
                ));
            }
            flat = flat * dim + idx;
        }
        Ok(flat)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PhaseValue {
    pub turns: Fraction,
    /// 振动方向。标量 `phase p = t` 的方向为空
    /// （各向同性）；`phase p = t along [dx, dy, dz]` 存储方向。
    pub direction: Vec<Fraction>,
    /// 合成截面的合振幅（默认为 1）。
    pub amplitude: Fraction,
}

impl PhaseValue {
    pub fn new(turns: Fraction, direction: Vec<Fraction>) -> Self {
        Self {
            turns,
            direction,
            amplitude: Fraction::one(),
        }
    }
}

impl Value {
    pub fn number(n: Fraction) -> Self {
        Self::Number(n)
    }

    pub fn zero() -> Self {
        Self::Number(Fraction::zero())
    }

    pub fn one() -> Self {
        Self::Number(Fraction::one())
    }

    pub fn string(s: impl Into<String>) -> Self {
        Self::String(Rc::new(StrData::new(s.into())))
    }

    /// 共享数组：克隆 O(1)（原 Vec 克隆在数组被反复索引时是 O(n) 拷贝）。
    pub fn array(items: Vec<Value>) -> Self {
        Self::Array(Rc::new(items))
    }

    pub fn bool(v: bool) -> Self {
        Self::Number(if v { Fraction::one() } else { Fraction::zero() })
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Number(_) => "number",
            Self::String(_) => "string",
            Self::Array(_) => "array",
            Self::Struct(_, _) => "struct",
            Self::Tensor(_) => "tensor",
            Self::Phase(_) => "phase",
            Self::Section { .. } => "section",
        }
    }

    pub fn truthy(&self) -> bool {
        match self {
            Self::Number(n) => !n.is_zero(),
            Self::String(s) => !s.text.is_empty(),
            Self::Array(a) => !a.is_empty(),
            Self::Struct(_, _) => true,
            Self::Tensor(_) => true,
            Self::Phase(_) => true,
            Self::Section { .. } => true,
        }
    }

    pub fn as_number(&self) -> Option<&Fraction> {
        match self {
            Self::Number(n) => Some(n),
            _ => None,
        }
    }

    pub fn into_number(self) -> Result<Fraction, String> {
        match self {
            Self::Number(n) => Ok(n),
            other => Err(format!("expected a number, got {}", other.type_name())),
        }
    }

    pub fn as_phase_turns(&self) -> Result<Fraction, String> {
        match self {
            Self::Number(n) => Ok(n.clone()),
            Self::Phase(p) => Ok(p.turns.clone()),
            Self::Section { phase, .. } => Ok(phase.turns.clone()),
            other => Err(format!("expected a number or phase, got {}", other.type_name())),
        }
    }

    pub fn as_phase(&self) -> Result<PhaseValue, String> {
        match self {
            Self::Number(n) => Ok(PhaseValue::new(n.clone(), Vec::new())),
            Self::Phase(p) => Ok(p.clone()),
            Self::Section { phase, .. } => Ok(phase.clone()),
            other => Err(format!("expected a phase or section, got {}", other.type_name())),
        }
    }

    pub fn display(&self) -> String {
        match self {
            Self::Number(n) => n.display_exact(),
            Self::String(s) => s.text.clone(),
            Self::Array(items) => {
                let parts: Vec<String> = items.iter().map(Value::display).collect();
                format!("[{}]", parts.join(", "))
            }
            Self::Struct(name, fields) => {
                let parts: Vec<String> = fields
                    .iter()
                    .map(|(k, v)| format!("{k}: {}", v.display()))
                    .collect();
                format!("{name} {{ {} }}", parts.join(", "))
            }
            Self::Tensor(t) => {
                let shape: Vec<String> = t.shape.iter().map(|d| d.to_string()).collect();
                let data: Vec<String> = t.data.iter().map(|v| v.display_exact()).collect();
                format!(
                    "tensor(shape=[{}], data=[{}])",
                    shape.join(", "),
                    data.join(", ")
                )
            }
            Self::Phase(p) => {
                let dir: Vec<String> = p.direction.iter().map(|v| v.display_exact()).collect();
                let base = if dir.is_empty() {
                    format!("phase({})", p.turns.display_exact())
                } else {
                    format!(
                        "phase({} along [{}])",
                        p.turns.display_exact(),
                        dir.join(", ")
                    )
                };
                if p.amplitude == Fraction::one() {
                    base
                } else {
                    format!("{base} * {}", p.amplitude.display_exact())
                }
            }
            Self::Section { phase, normal } => {
                let dir: Vec<String> = phase.direction.iter().map(|v| v.display_exact()).collect();
                let norm: Vec<String> = normal.iter().map(|v| v.display_exact()).collect();
                format!(
                    "section(phase({} along [{}]), normal=[{}])",
                    phase.turns.display_exact(),
                    dir.join(", "),
                    norm.join(", ")
                )
            }
        }
    }

    pub fn render_literal(&self) -> String {
        match self {
            Self::Number(n) => n.render_literal(),
            Self::String(s) => format!("{:?}", s),
            Self::Array(items) => {
                let parts: Vec<String> = items.iter().map(Value::render_literal).collect();
                format!("[{}]", parts.join(", "))
            }
            Self::Struct(name, fields) => {
                let parts: Vec<String> = fields
                    .iter()
                    .map(|(k, v)| format!("{k}: {}", v.render_literal()))
                    .collect();
                format!("{name} {{ {} }}", parts.join(", "))
            }
            Self::Tensor(t) => {
                let shape: Vec<String> = t.shape.iter().map(|d| d.to_string()).collect();
                let data: Vec<String> = t.data.iter().map(|v| v.render_literal()).collect();
                format!("tensor([{}], [{}])", shape.join(", "), data.join(", "))
            }
            Self::Phase(p) => {
                let dir: Vec<String> = p.direction.iter().map(|v| v.render_literal()).collect();
                format!(
                    "phase_along({}, [{}], {})",
                    p.turns.render_literal(),
                    dir.join(", "),
                    p.amplitude.render_literal()
                )
            }
            Self::Section { phase, normal } => {
                let dir: Vec<String> = phase.direction.iter().map(|v| v.render_literal()).collect();
                let norm: Vec<String> = normal.iter().map(|v| v.render_literal()).collect();
                format!(
                    "section(phase_along({}, [{}], {}), [{}])",
                    phase.turns.render_literal(),
                    dir.join(", "),
                    phase.amplitude.render_literal(),
                    norm.join(", ")
                )
            }
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.display())
    }
}
