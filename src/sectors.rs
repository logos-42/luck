//! 四力规范扇区层：在「单一空间流场 C」本体上，把四种基本相互作用写成
//! 相位 / 规范群的扇区读出。
//!
//! 参照 `ProjectionPhysics` 的流动空间本体：
//! - 引力 = 流动不均匀：已有 `flatten` / `energy` / `gordon_*` 层，本模块补
//!   `tidal_gradient`（一维流场剪切梯度 = 潮汐张量分量）；
//! - 电磁 = U(1) 相位扇区：电荷 = div C（`charge_flux`），E = -∂t C
//!   （`flow_electric`），洛伦兹力 / 功率（`lorentz_force` / `lorentz_power`），
//!   规范不变回路（`wilson_loop` / `gauge_phase_sum`），Aharonov–Bohm 相位
//!   （`ab_phase`）；
//! - 弱 = SU(2) 同位旋扇区：`pauli` 生成元、`su2_bracket` 对易子、
//!   Gell-Mann–Nishijima 超荷 `hypercharge(q, t3) = 2*(q - t3)` 与
//!   `weak_charge(t3, y) = t3 + y/2`；
//! - 强 = SU(3) 色扇区：`gell_mann` 生成元、`su3_bracket` 对易子、
//!   `color_triality`（Z3 中心荷）与 `color_singlet`（三色等量单态条件）。
//!
//! 全部实现保持精确语义：实有理 / 整数量保持精确有理数；虚部走数值塔的
//! 复数（IEEE-754）分支；Z3 中心荷与颜色计数是精确整数取模。

use std::collections::BTreeMap;
use std::rc::Rc;

use crate::fraction::Fraction;
use crate::value::{Tensor, Value};

/// 本模块负责的内建函数固定参数个数。
pub fn arity(name: &str) -> Option<usize> {
    match name {
        "pauli" | "gell_mann" | "charge_flux" | "wilson_loop" | "gauge_phase_sum" => Some(1),
        "su2_bracket" | "su3_bracket" | "hypercharge" | "weak_charge" | "coupling_ratio" => Some(2),
        "color_triality" | "color_singlet" | "flow_electric" | "tidal_gradient" | "ab_phase"
        | "running_coupling" => Some(3),
        "lorentz_power" => Some(7),
        "lorentz_force" => Some(10),
        _ => None,
    }
}

/// 判断名字是否属于四力扇区层。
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
                "{what} requires an exact integer (rational), got {}",
                n.display_exact()
            )
        }),
        other => Err(format!(
            "{what} requires an integer number, got {}",
            other.type_name()
        )),
    }
}

fn number_list(v: Value, what: &str) -> Result<Vec<Fraction>, String> {
    match v {
        Value::Array(items) => Rc::unwrap_or_clone(items)
            .into_iter()
            .map(|x| real_num(x, what))
            .collect::<Result<Vec<_>, _>>(),
        Value::Tensor(t) if t.rank() == 1 => Ok(t.data),
        other => Err(format!(
            "{what} requires a numeric array, got {}",
            other.type_name()
        )),
    }
}

fn array_of(xs: Vec<Fraction>) -> Value {
    Value::array(xs.into_iter().map(Value::Number).collect())
}

fn imag_one() -> Fraction {
    Fraction::complex(0.0, 1.0)
}

fn neg_imag_one() -> Fraction {
    Fraction::complex(0.0, -1.0)
}

fn matmul(n: usize, a: &[Fraction], b: &[Fraction]) -> Vec<Fraction> {
    let mut out = vec![Fraction::zero(); n * n];
    for i in 0..n {
        for j in 0..n {
            let mut total = Fraction::zero();
            for k in 0..n {
                total = total + a[i * n + k].clone() * b[k * n + j].clone();
            }
            out[i * n + j] = total;
        }
    }
    out
}

fn matsub(n: usize, a: &[Fraction], b: &[Fraction]) -> Vec<Fraction> {
    (0..n * n).map(|i| a[i].clone() - b[i].clone()).collect()
}

/// 对易子 `[A, B] = AB - BA`（精确有理 / 复数数值塔）。
fn commutator(n: usize, a: &[Fraction], b: &[Fraction]) -> Vec<Fraction> {
    let ab = matmul(n, a, b);
    let ba = matmul(n, b, a);
    matsub(n, &ab, &ba)
}

/// Pauli 矩阵 σ_0..σ_3（2x2；σ_0 为单位阵）。
pub fn pauli_matrix(i: i128) -> Result<Vec<Fraction>, String> {
    let z = Fraction::zero();
    let o = Fraction::one();
    let data = match i {
        0 => vec![o.clone(), z.clone(), z.clone(), o.clone()],
        1 => vec![z.clone(), o.clone(), o.clone(), z.clone()],
        2 => vec![z.clone(), neg_imag_one(), imag_one(), z.clone()],
        3 => vec![o.clone(), z.clone(), z.clone(), -o],
        other => return Err(format!("pauli index must be 0..=3, got {other}")),
    };
    Ok(data)
}

/// Gell-Mann 型 SU(3) 生成元的精确有理基 T_0..T_8。
///
/// T_1..T_7 与标准 λ_1..λ_7 一致；T_8 = diag(1, 1, -2) = √3·λ_8，
/// 使全部矩阵项保持在精确整数 / 有理数域内（需要正交归一 λ_8 时乘 1/√3）。
/// T_0 为单位阵。
pub fn gell_mann_matrix(a: i128) -> Result<Vec<Fraction>, String> {
    let z = Fraction::zero();
    let o = Fraction::one();
    let data = match a {
        0 => vec![
            o.clone(),
            z.clone(),
            z.clone(),
            z.clone(),
            o.clone(),
            z.clone(),
            z.clone(),
            z.clone(),
            o.clone(),
        ],
        1 => vec![
            z.clone(),
            o.clone(),
            z.clone(),
            o.clone(),
            z.clone(),
            z.clone(),
            z.clone(),
            z.clone(),
            z.clone(),
        ],
        2 => vec![
            z.clone(),
            neg_imag_one(),
            z.clone(),
            imag_one(),
            z.clone(),
            z.clone(),
            z.clone(),
            z.clone(),
            z.clone(),
        ],
        3 => vec![
            o.clone(),
            z.clone(),
            z.clone(),
            z.clone(),
            -o.clone(),
            z.clone(),
            z.clone(),
            z.clone(),
            z.clone(),
        ],
        4 => vec![
            z.clone(),
            z.clone(),
            o.clone(),
            z.clone(),
            z.clone(),
            z.clone(),
            o.clone(),
            z.clone(),
            z.clone(),
        ],
        5 => vec![
            z.clone(),
            z.clone(),
            neg_imag_one(),
            z.clone(),
            z.clone(),
            z.clone(),
            imag_one(),
            z.clone(),
            z.clone(),
        ],
        6 => vec![
            z.clone(),
            z.clone(),
            z.clone(),
            z.clone(),
            z.clone(),
            o.clone(),
            z.clone(),
            o.clone(),
            z.clone(),
        ],
        7 => vec![
            z.clone(),
            z.clone(),
            z.clone(),
            z.clone(),
            z.clone(),
            neg_imag_one(),
            z.clone(),
            imag_one(),
            z.clone(),
        ],
        8 => vec![
            o.clone(),
            z.clone(),
            z.clone(),
            z.clone(),
            o.clone(),
            z.clone(),
            z.clone(),
            z.clone(),
            -(o.clone() + o.clone()),
        ],
        other => return Err(format!("gell_mann index must be 0..=8, got {other}")),
    };
    Ok(data)
}

/// SU(2) 生成元 T_i = σ_i / 2（i = 1..3），返回对易子 `[T_i, T_j]`。
pub fn su2_bracket(i: i128, j: i128) -> Result<Vec<Fraction>, String> {
    if !(1..=3).contains(&i) || !(1..=3).contains(&j) {
        return Err(format!("su2_bracket indices must be 1..=3, got ({i}, {j})"));
    }
    let half = Fraction::new(1, 2)?;
    let a: Vec<Fraction> = pauli_matrix(i)?
        .into_iter()
        .map(|x| x * half.clone())
        .collect();
    let b: Vec<Fraction> = pauli_matrix(j)?
        .into_iter()
        .map(|x| x * half.clone())
        .collect();
    Ok(commutator(2, &a, &b))
}

/// SU(3) 生成元精确基 T_a（a = 1..8），返回对易子 `[T_a, T_b]`。
pub fn su3_bracket(a: i128, b: i128) -> Result<Vec<Fraction>, String> {
    if !(1..=8).contains(&a) || !(1..=8).contains(&b) {
        return Err(format!("su3_bracket indices must be 1..=8, got ({a}, {b})"));
    }
    let ma = gell_mann_matrix(a)?;
    let mb = gell_mann_matrix(b)?;
    Ok(commutator(3, &ma, &mb))
}

/// Z3 中心荷（triality）：颜色内容 (r, g, b) 的总基本表示数模 3，
/// 取值 0 / 1 / 2（精确整数）。
pub fn color_triality(r: i128, g: i128, b: i128) -> i128 {
    let total = r + g + b;
    ((total % 3) + 3) % 3
}

/// 三色等量（重子型颜色单态）条件：r == g == b。
pub fn color_singlet(r: i128, g: i128, b: i128) -> bool {
    r == g && g == b
}

/// Gell-Mann–Nishijima 超荷：Y = 2*(Q - T3)。
pub fn hypercharge(q: Fraction, t3: Fraction) -> Fraction {
    (q - t3) * Fraction::from_i128(2)
}

/// 弱同位旋荷：Q = T3 + Y/2。
pub fn weak_charge(t3: Fraction, y: Fraction) -> Result<Fraction, String> {
    Ok(t3 + y / Fraction::from_i128(2))
}

/// 洛伦兹力 F = q (E + v × B)，返回 3 分量。
pub fn lorentz_force(
    q: &Fraction,
    e: &[Fraction; 3],
    b: &[Fraction; 3],
    v: &[Fraction; 3],
) -> [Fraction; 3] {
    let cx = v[1].clone() * b[2].clone() - v[2].clone() * b[1].clone();
    let cy = v[2].clone() * b[0].clone() - v[0].clone() * b[2].clone();
    let cz = v[0].clone() * b[1].clone() - v[1].clone() * b[0].clone();
    [
        q.clone() * (e[0].clone() + cx),
        q.clone() * (e[1].clone() + cy),
        q.clone() * (e[2].clone() + cz),
    ]
}

/// 洛伦兹功率 q (E · v)。
pub fn lorentz_power(q: &Fraction, e: &[Fraction; 3], v: &[Fraction; 3]) -> Fraction {
    q.clone()
        * (e[0].clone() * v[0].clone() + e[1].clone() * v[1].clone() + e[2].clone() * v[2].clone())
}

/// 一维流场净通量（离散高斯电荷）：末项减首项，即 Σ_i (C_{i+1} - C_i)。
pub fn charge_flux(field: &[Fraction]) -> Result<Fraction, String> {
    match (field.first(), field.last()) {
        (Some(first), Some(last)) => Ok(last.clone() - first.clone()),
        _ => Err("charge_flux requires a non-empty flow field".to_string()),
    }
}

/// 由流场时间片得到电场 E = -∂t C：E_i = -(next_i - prev_i) / dt。
pub fn flow_electric(
    prev: &[Fraction],
    next: &[Fraction],
    dt: &Fraction,
) -> Result<Vec<Fraction>, String> {
    if prev.len() != next.len() {
        return Err(format!(
            "flow_electric requires equal-length fields, got {} and {}",
            prev.len(),
            next.len()
        ));
    }
    if dt.is_zero() {
        return Err("flow_electric requires dt != 0".to_string());
    }
    Ok(prev
        .iter()
        .zip(next.iter())
        .map(|(p, n)| -((n.clone() - p.clone()) / dt.clone()))
        .collect())
}

/// 一维流场剪切（潮汐梯度）：(v2 - v1) / d，d != 0。
pub fn tidal_gradient(v1: &Fraction, v2: &Fraction, d: &Fraction) -> Result<Fraction, String> {
    if d.is_zero() {
        return Err("tidal_gradient requires d != 0".to_string());
    }
    Ok((v2.clone() - v1.clone()) / d.clone())
}

/// exp(2*pi*i*turns)：在整数 / 四分之一圈倍数上保持精确，其余走 IEEE-754 三角。
pub fn cis_turns(turns: &Fraction) -> Result<Fraction, String> {
    let fl = turns.to_floor()?;
    let frac = turns.clone() - fl;
    if frac.is_zero() {
        return Ok(Fraction::one());
    }
    if frac == Fraction::new(1, 4)? {
        return Ok(imag_one());
    }
    if frac == Fraction::new(1, 2)? {
        return Ok(-Fraction::one());
    }
    if frac == Fraction::new(3, 4)? {
        return Ok(neg_imag_one());
    }
    let theta = frac.to_f64() * std::f64::consts::TAU;
    Fraction::cis(&Fraction::from_float(theta))
}

/// U(1) 规范不变回路（Wilson 线）：exp(2*pi*i*Σ turns)。
pub fn wilson_loop(turns: &[Fraction]) -> Result<Fraction, String> {
    let mut total = Fraction::zero();
    for t in turns {
        total = total + t.clone();
    }
    cis_turns(&total)
}

/// 相位总和 Σ turns（精确）。
pub fn gauge_phase_sum(turns: &[Fraction]) -> Fraction {
    let mut total = Fraction::zero();
    for t in turns {
        total = total + t.clone();
    }
    total
}

/// Aharonov–Bohm 相位（圈数）：q * flux / (2*pi*hbar)。
pub fn ab_phase(q: &Fraction, flux: &Fraction, hbar: &Fraction) -> Result<Fraction, String> {
    if hbar.is_zero() {
        return Err("ab_phase requires hbar != 0".to_string());
    }
    let turns = q.to_f64() * flux.to_f64() / (std::f64::consts::TAU * hbar.to_f64());
    if !turns.is_finite() {
        return Err("ab_phase result is not finite".to_string());
    }
    Ok(Fraction::from_float(turns))
}

/// 一圈跑动耦合：α(μ) ≈ α / (1 - β0 α ln μ)。
pub fn running_coupling(
    alpha: &Fraction,
    beta0: &Fraction,
    log_mu: &Fraction,
) -> Result<Fraction, String> {
    let denom = Fraction::one() - beta0.clone() * alpha.clone() * log_mu.clone();
    if denom.is_zero() {
        return Err("running_coupling denominator 1 - beta0*alpha*log_mu is zero".to_string());
    }
    Ok(alpha.clone() / denom)
}

/// 两耦合平方比 (g1/g2)^2（相对相互作用强度）。
pub fn coupling_ratio(g1: &Fraction, g2: &Fraction) -> Result<Fraction, String> {
    if g2.is_zero() {
        return Err("coupling_ratio requires g2 != 0".to_string());
    }
    let r = g1.clone() / g2.clone();
    Ok(r.clone() * r)
}

/// 四力扇区内建函数的统一调用入口。
pub fn call(name: &str, args: Vec<Value>) -> Result<Value, String> {
    match name {
        "pauli" => {
            expect_args(&args, 1, name)?;
            let i = exact_int(args.into_iter().next().unwrap(), "pauli index")?;
            Ok(Value::Tensor(Tensor::new(vec![2, 2], pauli_matrix(i)?)?))
        }
        "gell_mann" => {
            expect_args(&args, 1, name)?;
            let a = exact_int(args.into_iter().next().unwrap(), "gell_mann index")?;
            Ok(Value::Tensor(Tensor::new(
                vec![3, 3],
                gell_mann_matrix(a)?,
            )?))
        }
        "su2_bracket" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let i = exact_int(it.next().unwrap(), "su2_bracket index")?;
            let j = exact_int(it.next().unwrap(), "su2_bracket index")?;
            Ok(Value::Tensor(Tensor::new(vec![2, 2], su2_bracket(i, j)?)?))
        }
        "su3_bracket" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let a = exact_int(it.next().unwrap(), "su3_bracket index")?;
            let b = exact_int(it.next().unwrap(), "su3_bracket index")?;
            Ok(Value::Tensor(Tensor::new(vec![3, 3], su3_bracket(a, b)?)?))
        }
        "color_triality" => {
            expect_args(&args, 3, name)?;
            let mut it = args.into_iter();
            let r = exact_int(it.next().unwrap(), "color_triality r")?;
            let g = exact_int(it.next().unwrap(), "color_triality g")?;
            let b = exact_int(it.next().unwrap(), "color_triality b")?;
            Ok(Value::Number(Fraction::from_i128(color_triality(r, g, b))))
        }
        "color_singlet" => {
            expect_args(&args, 3, name)?;
            let mut it = args.into_iter();
            let r = exact_int(it.next().unwrap(), "color_singlet r")?;
            let g = exact_int(it.next().unwrap(), "color_singlet g")?;
            let b = exact_int(it.next().unwrap(), "color_singlet b")?;
            Ok(Value::bool(color_singlet(r, g, b)))
        }
        "hypercharge" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let q = real_num(it.next().unwrap(), "hypercharge q")?;
            let t3 = real_num(it.next().unwrap(), "hypercharge t3")?;
            Ok(Value::Number(hypercharge(q, t3)))
        }
        "weak_charge" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let t3 = real_num(it.next().unwrap(), "weak_charge t3")?;
            let y = real_num(it.next().unwrap(), "weak_charge y")?;
            Ok(Value::Number(weak_charge(t3, y)?))
        }
        "lorentz_force" => {
            expect_args(&args, 10, name)?;
            let nums: Vec<Fraction> = args
                .into_iter()
                .map(|v| real_num(v, "lorentz_force"))
                .collect::<Result<Vec<_>, _>>()?;
            let q = &nums[0];
            let e = [nums[1].clone(), nums[2].clone(), nums[3].clone()];
            let b = [nums[4].clone(), nums[5].clone(), nums[6].clone()];
            let v = [nums[7].clone(), nums[8].clone(), nums[9].clone()];
            let f = lorentz_force(q, &e, &b, &v);
            Ok(array_of(f.to_vec()))
        }
        "lorentz_power" => {
            expect_args(&args, 7, name)?;
            let nums: Vec<Fraction> = args
                .into_iter()
                .map(|v| real_num(v, "lorentz_power"))
                .collect::<Result<Vec<_>, _>>()?;
            let e = [nums[1].clone(), nums[2].clone(), nums[3].clone()];
            let v = [nums[4].clone(), nums[5].clone(), nums[6].clone()];
            Ok(Value::Number(lorentz_power(&nums[0], &e, &v)))
        }
        "charge_flux" => {
            expect_args(&args, 1, name)?;
            let xs = number_list(args.into_iter().next().unwrap(), "charge_flux")?;
            Ok(Value::Number(charge_flux(&xs)?))
        }
        "flow_electric" => {
            expect_args(&args, 3, name)?;
            let mut it = args.into_iter();
            let prev = number_list(it.next().unwrap(), "flow_electric prev")?;
            let next = number_list(it.next().unwrap(), "flow_electric next")?;
            let dt = real_num(it.next().unwrap(), "flow_electric dt")?;
            Ok(array_of(flow_electric(&prev, &next, &dt)?))
        }
        "tidal_gradient" => {
            expect_args(&args, 3, name)?;
            let mut it = args.into_iter();
            let v1 = real_num(it.next().unwrap(), "tidal_gradient v1")?;
            let v2 = real_num(it.next().unwrap(), "tidal_gradient v2")?;
            let d = real_num(it.next().unwrap(), "tidal_gradient d")?;
            Ok(Value::Number(tidal_gradient(&v1, &v2, &d)?))
        }
        "wilson_loop" => {
            expect_args(&args, 1, name)?;
            let turns = number_list(args.into_iter().next().unwrap(), "wilson_loop")?;
            Ok(Value::Number(wilson_loop(&turns)?))
        }
        "gauge_phase_sum" => {
            expect_args(&args, 1, name)?;
            let turns = number_list(args.into_iter().next().unwrap(), "gauge_phase_sum")?;
            Ok(Value::Number(gauge_phase_sum(&turns)))
        }
        "ab_phase" => {
            expect_args(&args, 3, name)?;
            let mut it = args.into_iter();
            let q = real_num(it.next().unwrap(), "ab_phase q")?;
            let flux = real_num(it.next().unwrap(), "ab_phase flux")?;
            let hbar = real_num(it.next().unwrap(), "ab_phase hbar")?;
            Ok(Value::Number(ab_phase(&q, &flux, &hbar)?))
        }
        "running_coupling" => {
            expect_args(&args, 3, name)?;
            let mut it = args.into_iter();
            let alpha = real_num(it.next().unwrap(), "running_coupling alpha")?;
            let beta0 = real_num(it.next().unwrap(), "running_coupling beta0")?;
            let log_mu = real_num(it.next().unwrap(), "running_coupling log_mu")?;
            Ok(Value::Number(running_coupling(&alpha, &beta0, &log_mu)?))
        }
        "coupling_ratio" => {
            expect_args(&args, 2, name)?;
            let mut it = args.into_iter();
            let g1 = real_num(it.next().unwrap(), "coupling_ratio g1")?;
            let g2 = real_num(it.next().unwrap(), "coupling_ratio g2")?;
            Ok(Value::Number(coupling_ratio(&g1, &g2)?))
        }
        other => Err(format!("unknown four-force sector builtin {other:?}")),
    }
}

/// 扇区结构体构造辅助（供后续扩展使用）。
#[allow(dead_code)]
fn sector_struct(name: &str, fields: Vec<(&str, Value)>) -> Value {
    let mut map = BTreeMap::new();
    for (k, v) in fields {
        map.insert(k.to_string(), v);
    }
    Value::Struct(name.to_string(), map)
}
