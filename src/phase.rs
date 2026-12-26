//! 相位底层：流动空间的最底层是相位振动（中微子相位）。
//!
//! 语言里相位以圈数计（`turns = θ / (2π)`），本模块给出从相位数学本身推导
//! 出来的精确量（全部可用 `phase p = ...` 变量接入）：
//!
//! - `phase_canon(t)`：规范相位 `t mod 1 ∈ [0, 1)`（U(1) 上的点）；
//! - `phase_winding(t) = floor(t)`：绕数（相位走过的整圈数）；
//! - `phase_order(t)`：相位在 U(1) 中的精确阶（最简有理分母；`n·t ∈ Z` 的
//!   最小 `n`）；非有理（浮点）相位没有有限阶，返回 0；
//! - `phase_quantized(t, q)`：`q·t ∈ Z` 的 `Z_q` 量子化判据（接 P-NP 的 ZMod q）；
//! - `phase_majorana(t)`：自共轭相位 `2t ∈ Z`（Majorana 型，`phase = ±1`）；
//! - `phase_conj(t)`：相位共轭（电荷共轭）`-t mod 1`；
//! - `phase_diff(a, b)`：相对相位 `(a - b) mod 1`；
//! - `flavor_osc(mixing_turns, phase_turns)`：两味中微子振荡概率
//!   `P = sin²(2π·mixing)·sin²(2π·phase)`，在 1/8 圈倍数上给出精确有理值
//!   （如 `flavor_osc(1/8, 1/4) = 1/2`，`flavor_osc(1/8, 1/2) = 0`），其余走
//!   IEEE-754 三角。

use crate::fraction::Fraction;
use crate::value::Value;

/// 本模块负责的内建函数固定参数个数。
pub fn arity(name: &str) -> Option<usize> {
    match name {
        "phase_canon" | "phase_winding" | "phase_order" | "phase_conj" | "phase_majorana" => {
            Some(1)
        }
        "phase_diff" | "phase_quantized" | "flavor_osc" => Some(2),
        _ => None,
    }
}

/// 判断名字是否属于相位底层。
pub fn is_builtin(name: &str) -> bool {
    arity(name).is_some()
}

fn expect_args(args: &[Value], expected: usize, name: &str) -> Result<(), String> {
    if args.len() != expected {
        Err(format!(
            "builtin {name} expects {expected} argument(s), got {}",
            args.len()
        ))
    } else {
        Ok(())
    }
}

fn real_num(v: Value, what: &str) -> Result<Fraction, String> {
    match v {
        Value::Number(n) if n.is_real() && n.is_finite() && !n.is_nan() => Ok(n),
        Value::Number(n) => Err(format!(
            "{what} requires a finite real number, got {}",
            n.display_exact()
        )),
        other => Err(format!(
            "{what} requires a number, got {}",
            other.type_name()
        )),
    }
}

fn exact_int(v: Value, what: &str) -> Result<i128, String> {
    match v {
        Value::Number(n) => n.to_i128_exact().ok_or_else(|| {
            format!(
                "{what} requires an exact integer, got {}",
                n.display_exact()
            )
        }),
        other => Err(format!(
            "{what} requires an integer number, got {}",
            other.type_name()
        )),
    }
}

/// 规范相位：`t mod 1 ∈ [0, 1)`（精确有理数保持精确）。
pub fn phase_canon(t: &Fraction) -> Result<Fraction, String> {
    let fl = t.to_floor()?;
    Ok(t.clone() - fl)
}

/// 绕数：`floor(t)`（相位走过的整圈数）。
pub fn phase_winding(t: &Fraction) -> Result<Fraction, String> {
    t.to_floor()
}

/// U(1) 中的精确阶：最简有理分母（`n·t ∈ Z` 的最小 `n > 0`）。
/// 非有理相位（浮点 / 复数）返回 0：它们没有有限阶。
pub fn phase_order(t: &Fraction) -> Result<Fraction, String> {
    let canon = phase_canon(t)?;
    match canon.exact_denominator() {
        Some(d) => Ok(d),
        None => Ok(Fraction::zero()),
    }
}

/// `Z_q` 量子化：`q` 为精确整数 `>= 1` 且 `q·t` 是整数。
pub fn phase_quantized(t: &Fraction, q: i128) -> Result<bool, String> {
    if q < 1 {
        return Err(format!("phase_quantized requires q >= 1, got {q}"));
    }
    if !t.is_real() {
        return Err("phase_quantized requires a real phase".to_string());
    }
    let prod = t.clone() * Fraction::from_i128(q);
    Ok(prod.is_integer())
}

/// 自共轭相位（Majorana 型）：`2t ∈ Z`。
pub fn phase_majorana(t: &Fraction) -> Result<bool, String> {
    let twice = t.clone() * Fraction::from_i128(2);
    let canon = phase_canon(&twice)?;
    Ok(canon.is_zero())
}

/// 相位共轭（电荷共轭）：`-t mod 1`。
pub fn phase_conj(t: &Fraction) -> Result<Fraction, String> {
    let neg = Fraction::zero() - t.clone();
    phase_canon(&neg)
}

/// 相对相位：`(a - b) mod 1`。
pub fn phase_diff(a: &Fraction, b: &Fraction) -> Result<Fraction, String> {
    phase_canon(&(a.clone() - b.clone()))
}

/// `sin²(2π·turns)`：在 1/8 圈倍数上精确（0 / 1/4 / 1/2 / 1），其余 IEEE-754。
fn sin2pi_sq(turns: &Fraction) -> Result<Fraction, String> {
    let c = phase_canon(turns)?;
    let scaled = c.clone() * Fraction::from_i128(8);
    if scaled.is_integer() {
        if let Some(k) = scaled.to_i128_exact() {
            let k = ((k % 8) + 8) % 8;
            return Ok(match k {
                0 | 4 => Fraction::zero(),
                2 | 6 => Fraction::one(),
                _ => Fraction::new(1, 2)?,
            });
        }
    }
    let theta = c.to_f64() * std::f64::consts::TAU;
    let s = theta.sin();
    Ok(Fraction::from_float(s * s))
}

/// 两味中微子振荡概率：`sin²(2π·mixing)·sin²(2π·phase)`。
///
/// `mixing` 是混合角（圈数，`mixing = 1/8` 对应最大混合 `sin²(2θ) = 1/2`），
/// `phase` 是相位差 `(Δm² L / 4E) / (2π)`（圈数）。
pub fn flavor_osc(mixing: &Fraction, phase: &Fraction) -> Result<Fraction, String> {
    let a = sin2pi_sq(mixing)?;
    let b = sin2pi_sq(phase)?;
    Ok(a * b)
}

/// 相位底层内建函数的统一调用入口。
pub fn call(name: &str, args: Vec<Value>) -> Result<Value, String> {
    match name {
        "phase_canon" => {
            expect_args(&args, 1, name)?;
            let t = real_num(args.into_iter().next().unwrap(), "phase_canon")?;
            Ok(Value::Number(phase_canon(&t)?))
        }
        "phase_winding" => {
            expect_args(&args, 1, name)?;
            let t = real_num(args.into_iter().next().unwrap(), "phase_winding")?;
            Ok(Value::Number(phase_winding(&t)?))
        }
        "phase_order" => {
            expect_args(&args, 1, name)?;
            let t = real_num(args.into_iter().next().unwrap(), "phase_order")?;
            Ok(Value::Number(phase_order(&t)?))
        }
        "phase_conj" => {
            expect_args(&args, 1, name)?;
            let t = real_num(args.into_iter().next().unwrap(), "phase_conj")?;
            Ok(Value::Number(phase_conj(&t)?))
        }
        "phase_majorana" => {
            expect_args(&args, 1, name)?;
            let t = real_num(args.into_iter().next().unwrap(), "phase_majorana")?;
            Ok(Value::bool(phase_majorana(&t)?))
        }
        "phase_diff" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let a = real_num(it.next().unwrap(), "phase_diff a")?;
            let b = real_num(it.next().unwrap(), "phase_diff b")?;
            Ok(Value::Number(phase_diff(&a, &b)?))
        }
        "phase_quantized" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let t = real_num(it.next().unwrap(), "phase_quantized phase")?;
            let q = exact_int(it.next().unwrap(), "phase_quantized q")?;
            Ok(Value::bool(phase_quantized(&t, q)?))
        }
        "flavor_osc" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let mixing = real_num(it.next().unwrap(), "flavor_osc mixing")?;
            let phase = real_num(it.next().unwrap(), "flavor_osc phase")?;
            Ok(Value::Number(flavor_osc(&mixing, &phase)?))
        }
        other => Err(format!("unknown phase-layer builtin {other:?}")),
    }
}
