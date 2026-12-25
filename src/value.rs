use std::collections::BTreeMap;
use std::fmt;

use crate::fraction::Fraction;

/// First-class runtime value in Luckin.
///
/// Fields, regions, snapshots, and mu states remain numeric (they are the
/// gravity-control substrate), while ordinary variables and the VM stack can
/// hold numbers, strings, arrays, structs, tensors, directional phases, and
/// phase cross-sections.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(Fraction),
    String(String),
    Array(Vec<Value>),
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
    /// Vibration direction.  A scalar `phase p = t` has an empty direction
    /// (isotropic); `phase p = t along [dx, dy, dz]` stores the direction.
    pub direction: Vec<Fraction>,
    /// Resultant amplitude for combined cross-sections (defaults to 1).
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
            Self::String(s) => !s.is_empty(),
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
            Self::String(s) => s.clone(),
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
