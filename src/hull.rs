//! 知识凸包层（参考最新 P=NP `PhaseFluxHull` / `PhaseBiasHull` /
//! `PhaseHullSynthesis` / `PhaseBiasMartingale` / `PhaseBoundaryAverage`）。
//!
//! 口径：状态 τ 的能量 E = 真支能量 + 假支能量（事件面可加）；相位通量
//! `flux = E(真) - E(假)`；偏差 `bias = flux / E`；凸包区间 `-E <= flux <= E`，
//! 端点 = 强制事件（一支死，活支相位翻倍），零点 = 平手；
//! 通量为闭 1-形式：`fluxCell = flux(τ,v) - flux(τ_w真,v) - flux(τ_w假,v) = 0`；
//! 凸包字典（1 bit 的五种等价读法）：选高能支 ⇔ 0 <= flux ⇔ E(真) >= E(假)
//! ⇔ Walsh 系数 ≤ 0 ⇔ 条件密度 q(真) >= 1/2；
//! 三带：A p=0 死（证书侧）/ B 0<p<=1/2 中间带 / C p>1/2 上半带（硬核，1 bit 足够）；
//! 边界平均：`p(τ) = (Σ_{边界构型 σ} p(σ)) / 2^|S|`（边界表平均 = 全局相位）。

use crate::fraction::Fraction;
use crate::value::Value;
use std::collections::BTreeMap;

/// 本模块内建函数固定参数个数。
pub fn arity(name: &str) -> Option<usize> {
    match name {
        "hull_average" | "hull_spectrum" | "hull_rigidity" | "hull_gap" => Some(1),
        "hull_state" | "hull_dictionary" | "hull_band" | "hull_flux" | "hull_bias"
        | "hull_higher" | "hull_forced" | "hull_phase" | "hull_children_sum"
        | "hull_spectrum_equal" | "hull_bias_spread" | "hull_children_phases"
        | "hull_zero_order_walsh" | "hull_walsh_coeff" | "hull_cond_moment"
        | "hull_pair" | "hull_linear_readings" => Some(2),
        "hull_flux_cell" | "hull_band_graph" | "hull_threshold_live"
        | "hull_child_phase_le_two" | "hull_second_moment"
        | "hull_bias_gap" | "hull_bell" | "hull_cube_triangulate" => Some(3),
        "hull_pair_val" => Some(4),
        "hull_bell3" => Some(7),
        // 最新 P-NP 凸包闭合（PhaseSquareTriangulation / PhaseBellDuality /
        // HullFacetCompleteness / ScaleQuotientSphere / FeatureTarget）
        "hull_square_weights" | "hull_square_forced" | "hull_square_sign" | "hull_square_ok"
        | "hull_feature" | "hull_feature_code" | "hull_odd_energy" | "hull_facet_witness" => Some(2),
        "hull_bell_facet_ok" | "hull_bell_active" | "hull_scaled_vertex_weight"
        | "hull_doob_residual" | "hull_doob_ok" | "hull_sphere_combo" | "hull_sphere_ok" => Some(3),
        "hull_bell3_facet_ok" | "hull_bell3_active" | "hull_bell3_table" => Some(7),
        "hull_scale_quotient" | "hull_disjoint_join" | "hull_disjoint_energy"
        | "hull_disjoint_flux" => Some(4),
        _ => None,
    }
}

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

fn nonneg_int(v: &Value, what: &str) -> Result<i128, String> {
    match v {
        Value::Number(n) => {
            if !n.is_integer() {
                return Err(format!("{what} requires an integer, got {}", n.display_exact()));
            }
            let i = n
                .to_i128_exact()
                .ok_or_else(|| format!("{what} integer is out of supported i128 range"))?;
            if i < 0 {
                return Err(format!("{what} requires a nonnegative energy, got {i}"));
            }
            Ok(i)
        }
        other => Err(format!(
            "{what} requires a nonnegative integer energy, got {}",
            other.type_name()
        )),
    }
}

fn signed_num(v: &Value, what: &str) -> Result<Fraction, String> {
    match v {
        Value::Number(n) => Ok(n.clone()),
        other => Err(format!("{what} requires a number, got {}", other.type_name())),
    }
}

fn num(n: i128) -> Value {
    Value::Number(Fraction::from_i128(n))
}

fn state_fields(et: i128, ef: i128) -> Result<BTreeMap<String, Value>, String> {
    let energy = et
        .checked_add(ef)
        .ok_or_else(|| "hull_state: energy overflow".to_string())?;
    let flux = et
        .checked_sub(ef)
        .ok_or_else(|| "hull_state: flux overflow".to_string())?;
    let bias = if energy == 0 {
        Fraction::zero()
    } else {
        Fraction::new(flux, energy)?
    };
    let higher = if flux >= 0 { 1 } else { 0 };
    let forced = if et > 0 && ef == 0 {
        1
    } else if ef > 0 && et == 0 {
        -1
    } else {
        0
    };
    let tie = if et == ef { 1 } else { 0 };
    let mut m = BTreeMap::new();
    m.insert("energy".to_string(), num(energy));
    m.insert("flux".to_string(), num(flux));
    m.insert("bias".to_string(), Value::Number(bias));
    m.insert("low".to_string(), num(-energy));
    m.insert("high".to_string(), num(energy));
    m.insert("higher".to_string(), num(higher));
    m.insert("forced".to_string(), num(forced));
    m.insert("tie".to_string(), num(tie));
    m.insert(
        "dead".to_string(),
        num(if energy == 0 { 1 } else { 0 }),
    );
    Ok(m)
}

fn nums_array(v: &Value, what: &str) -> Result<Vec<Fraction>, String> {
    let xs = match v {
        Value::Array(a) => a,
        other => {
            return Err(format!(
                "{what} requires an array of numbers, got {}",
                other.type_name()
            ))
        }
    };
    let mut out = Vec::with_capacity(xs.len());
    for x in xs.iter() {
        out.push(signed_num(x, what)?);
    }
    Ok(out)
}

fn sorted_nums(mut v: Vec<Fraction>) -> Vec<Fraction> {
    v.sort_by(|a, b| {
        let d = a.clone() - b.clone();
        if d.is_zero() {
            std::cmp::Ordering::Equal
        } else if d.is_negative() {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Greater
        }
    });
    v
}

fn band_ok(b: i128) -> Result<i128, String> {
    if (0..=2).contains(&b) {
        Ok(b)
    } else {
        Err(format!("band must be 0, 1 or 2, got {b}"))
    }
}


/// 最新 P-NP 凸包闭合的标量内建（可编译期常量折叠）。
pub fn foldable_scalar(name: &str) -> bool {
    matches!(
        name,
        "hull_flux"
            | "hull_bias"
            | "hull_higher"
            | "hull_forced"
            | "hull_band"
            | "hull_phase"
            | "hull_children_sum"
            | "hull_gap"
            | "hull_spectrum_equal"
            | "hull_zero_order_walsh"
            | "hull_walsh_coeff"
            | "hull_cond_moment"
            | "hull_average"
            | "hull_pair_val"
            | "hull_square_forced"
            | "hull_square_sign"
            | "hull_square_ok"
            | "hull_bell_facet_ok"
            | "hull_bell_active"
            | "hull_scaled_vertex_weight"
            | "hull_doob_residual"
            | "hull_doob_ok"
            | "hull_sphere_ok"
            | "hull_feature_code"
            | "hull_odd_energy"
            | "hull_bell3_facet_ok"
            | "hull_bell3_active"
            | "hull_disjoint_energy"
            | "hull_disjoint_flux"
    )
}

fn bell2_weights(alpha: &Fraction, gamma: &Fraction, c: &Fraction) -> (Vec<Fraction>, Vec<Fraction>) {
    let one = Fraction::one();
    let four = Fraction::from_i128(4);
    let v1 = one.clone() + alpha.clone() + gamma.clone() + c.clone();
    let v2 = one.clone() + alpha.clone() - gamma.clone() - c.clone();
    let v3 = one.clone() - alpha.clone() + gamma.clone() - c.clone();
    let v4 = one.clone() - alpha.clone() - gamma.clone() + c.clone();
    let qs = vec![
        v1.checked_div(&four).unwrap_or_else(|_| Fraction::zero()),
        v2.checked_div(&four).unwrap_or_else(|_| Fraction::zero()),
        v3.checked_div(&four).unwrap_or_else(|_| Fraction::zero()),
        v4.checked_div(&four).unwrap_or_else(|_| Fraction::zero()),
    ];
    (vec![v1, v2, v3, v4], qs)
}

fn bell3_weights(
    j1: &Fraction,
    j2: &Fraction,
    j3: &Fraction,
    c12: &Fraction,
    c13: &Fraction,
    c23: &Fraction,
    t: &Fraction,
) -> Vec<Fraction> {
    let one = Fraction::one();
    let eight = Fraction::from_i128(8);
    let mut out = Vec::with_capacity(8);
    // 顺序 w000,w001,w010,w011,w100,w101,w110,w111（0=false→s=-1, 1=true→s=+1）
    for idx in 0..8usize {
        let b = (idx >> 2) & 1;
        let c = (idx >> 1) & 1;
        let d = idx & 1;
        let s1 = if b == 1 { 1i128 } else { -1i128 };
        let s2 = if c == 1 { 1i128 } else { -1i128 };
        let s3 = if d == 1 { 1i128 } else { -1i128 };
        let f1 = Fraction::from_i128(s1);
        let f2 = Fraction::from_i128(s2);
        let f3 = Fraction::from_i128(s3);
        let v = one.clone()
            + f1.clone() * j1.clone()
            + f2.clone() * j2.clone()
            + f3.clone() * j3.clone()
            + f1.clone() * f2.clone() * c12.clone()
            + f1.clone() * f3.clone() * c13.clone()
            + f2.clone() * f3.clone() * c23.clone()
            + f1 * f2 * f3 * t.clone();
        out.push(v.checked_div(&eight).unwrap_or_else(|_| Fraction::zero()));
    }
    out
}

fn points3_array(v: &Value, what: &str) -> Result<Vec<[Fraction; 3]>, String> {
    let xs = match v {
        Value::Array(a) => a,
        other => {
            return Err(format!(
                "{what} requires an array of 3D points, got {}",
                other.type_name()
            ))
        }
    };
    let mut pts = Vec::with_capacity(xs.len());
    for p in xs.iter() {
        let coords = nums_array(p, what)?;
        if coords.len() != 3 {
            return Err(format!("{what} requires 3 coordinates per point, got {}", coords.len()));
        }
        pts.push([coords[0].clone(), coords[1].clone(), coords[2].clone()]);
    }
    Ok(pts)
}

fn sphere_combo_eval(r2v: &Value, weights_v: &Value, points_v: &Value) -> Result<(i128, Fraction, i128, i128), String> {
    let r2 = signed_num(r2v, "hull_sphere_ok r2")?;
    if r2.is_negative() {
        return Err("hull_sphere_ok r2 must be nonnegative".to_string());
    }
    let ws = nums_array(weights_v, "hull_sphere_ok weights")?;
    let pts = points3_array(points_v, "hull_sphere_ok points")?;
    if ws.len() != pts.len() || ws.is_empty() {
        return Err("hull_sphere_ok weights/points length mismatch".to_string());
    }
    let mut wsum = Fraction::zero();
    let mut nonneg = true;
    for w in &ws {
        if w.is_negative() { nonneg = false; }
        wsum = wsum + w.clone();
    }
    let weights_ok = nonneg && wsum == Fraction::one();
    let mut on_sphere = true;
    for p in &pts {
        let n2 = p[0].clone() * p[0].clone() + p[1].clone() * p[1].clone() + p[2].clone() * p[2].clone();
        if n2 != r2 { on_sphere = false; }
    }
    let mut cx = Fraction::zero();
    let mut cy = Fraction::zero();
    let mut cz = Fraction::zero();
    for (w, p) in ws.iter().zip(pts.iter()) {
        cx = cx + w.clone() * p[0].clone();
        cy = cy + w.clone() * p[1].clone();
        cz = cz + w.clone() * p[2].clone();
    }
    let norm2 = cx.clone() * cx + cy.clone() * cy + cz.clone() * cz;
    let ok = weights_ok && on_sphere && norm2 <= r2.clone();
    Ok((if ok { 1 } else { 0 }, norm2, if weights_ok { 1 } else { 0 }, if on_sphere { 1 } else { 0 }))
}

pub fn call(name: &str, args: Vec<Value>) -> Result<Value, String> {
    match name {
        "hull_state" => {
            expect_args(&args, 2, name)?;
            let et = nonneg_int(&args[0], "hull_state e_true")?;
            let ef = nonneg_int(&args[1], "hull_state e_false")?;
            Ok(Value::Struct("hull_state".to_string(), state_fields(et, ef)?))
        }
        "hull_flux" => {
            expect_args(&args, 2, name)?;
            let et = nonneg_int(&args[0], "hull_flux e_true")?;
            let ef = nonneg_int(&args[1], "hull_flux e_false")?;
            Ok(num(
                et.checked_sub(ef)
                    .ok_or_else(|| "hull_flux: overflow".to_string())?,
            ))
        }
        "hull_bias" => {
            expect_args(&args, 2, name)?;
            let et = nonneg_int(&args[0], "hull_bias e_true")?;
            let ef = nonneg_int(&args[1], "hull_bias e_false")?;
            let energy = et
                .checked_add(ef)
                .ok_or_else(|| "hull_bias: energy overflow".to_string())?;
            if energy == 0 {
                Ok(Value::Number(Fraction::zero()))
            } else {
                let flux = et
                    .checked_sub(ef)
                    .ok_or_else(|| "hull_bias: flux overflow".to_string())?;
                Ok(Value::Number(Fraction::new(flux, energy)?))
            }
        }
        "hull_higher" => {
            expect_args(&args, 2, name)?;
            let et = nonneg_int(&args[0], "hull_higher e_true")?;
            let ef = nonneg_int(&args[1], "hull_higher e_false")?;
            Ok(num(if et >= ef { 1 } else { 0 }))
        }
        "hull_forced" => {
            expect_args(&args, 2, name)?;
            let et = nonneg_int(&args[0], "hull_forced e_true")?;
            let ef = nonneg_int(&args[1], "hull_forced e_false")?;
            Ok(num(if et > 0 && ef == 0 {
                1
            } else if ef > 0 && et == 0 {
                -1
            } else {
                0
            }))
        }
        "hull_band" => {
            expect_args(&args, 2, name)?;
            let e = nonneg_int(&args[0], "hull_band energy")?;
            let k = nonneg_int(&args[1], "hull_band scale k")?;
            if k > 120 {
                return Err(format!("hull_band: scale k={k} exceeds supported maximum 120"));
            }
            let volume = 1i128 << k;
            if e > volume {
                return Err(format!(
                    "hull_band: energy e={e} exceeds cell volume 2^{k}={volume}"
                ));
            }
            let band = if e == 0 {
                0
            } else if 2 * e <= volume {
                1
            } else {
                2
            };
            Ok(num(band))
        }
        "hull_phase" => {
            expect_args(&args, 2, name)?;
            let e = nonneg_int(&args[0], "hull_phase energy")?;
            let k = nonneg_int(&args[1], "hull_phase scale k")?;
            if k > 120 {
                return Err(format!("hull_phase: scale k={k} exceeds supported maximum 120"));
            }
            let volume = 1i128 << k;
            if e > volume {
                return Err(format!(
                    "hull_phase: energy e={e} exceeds cell volume 2^{k}={volume}"
                ));
            }
            Ok(Value::Number(Fraction::new(e, volume)?))
        }
        "hull_dictionary" => {
            expect_args(&args, 2, name)?;
            let et = nonneg_int(&args[0], "hull_dictionary e_true")?;
            let ef = nonneg_int(&args[1], "hull_dictionary e_false")?;
            let energy = et
                .checked_add(ef)
                .ok_or_else(|| "hull_dictionary: energy overflow".to_string())?;
            let flux_nonneg = if et >= ef { 1 } else { 0 };
            let mut m = BTreeMap::new();
            m.insert("higher_branch".to_string(), num(if flux_nonneg == 1 { 1 } else { 0 }));
            m.insert("flux_nonneg".to_string(), num(flux_nonneg));
            m.insert("freq_ge".to_string(), num(if et >= ef { 1 } else { 0 }));
            // satWalshCoeffAt ≤ 0 ⇔ E_false − E_true ≤ 0 ⇔ flux ≥ 0
            m.insert(
                "walsh_nonneg".to_string(),
                num(if ef <= et { 1 } else { 0 }),
            );
            // q_true = E_true / E；q_true ≥ 1/2 ⇔ 2·E_true ≥ E（E=0 时字典前提不成立，记 0）
            let q_true = if energy == 0 {
                Fraction::zero()
            } else {
                Fraction::new(et, energy)?
            };
            let q_ge_half = if energy > 0 && 2 * et >= energy { 1 } else { 0 };
            m.insert("q_true".to_string(), Value::Number(q_true));
            m.insert("q_ge_half".to_string(), num(q_ge_half));
            Ok(Value::Struct("hull_dictionary".to_string(), m))
        }
        "hull_flux_cell" => {
            expect_args(&args, 3, name)?;
            let fp = signed_num(&args[0], "hull_flux_cell parent flux")?;
            let ft = signed_num(&args[1], "hull_flux_cell true-child flux")?;
            let ff = signed_num(&args[2], "hull_flux_cell false-child flux")?;
            // 闭 1-形式残差 = f_parent − f_true − f_false（应为 0）
            Ok(Value::Number(fp - ft - ff))
        }
        "hull_band_graph" => {
            expect_args(&args, 3, name)?;
            let pb = band_ok(nonneg_int(&args[0], "hull_band_graph parent band")?)?;
            let tb = band_ok(nonneg_int(&args[1], "hull_band_graph true child band")?)?;
            let fb = band_ok(nonneg_int(&args[2], "hull_band_graph false child band")?)?;
            // 三带转移图（PhaseBandGraph）：D→(D,D)；M→至少一活且不能(H,H)；
            // H→两支都活且至少一支 H。
            let ok = match pb {
                0 => tb == 0 && fb == 0,
                1 => (tb != 0 || fb != 0) && !(tb == 2 && fb == 2),
                _ => tb != 0 && fb != 0 && (tb == 2 || fb == 2),
            };
            Ok(num(if ok { 1 } else { 0 }))
        }
        "hull_children_sum" => {
            expect_args(&args, 2, name)?;
            let et = nonneg_int(&args[0], "hull_children_sum e_true")?;
            let ef = nonneg_int(&args[1], "hull_children_sum e_false")?;
            Ok(num(
                et.checked_add(ef)
                    .ok_or_else(|| "hull_children_sum: overflow".to_string())?,
            ))
        }
        "hull_child_phase_le_two" => {
            // 相位(hull 9)：子相位 <= 2*父相位。父尺度 k_parent，子尺度 k_parent-1 时
            // 等价于 e_child <= e_parent；这里直接按相位有理数检验。
            expect_args(&args, 3, name)?;
            let p_parent = signed_num(&args[0], "hull_child_phase_le_two p_parent")?;
            let p_child = signed_num(&args[1], "hull_child_phase_le_two p_child")?;
            let _ = &args[2];
            let two = Fraction::from_i128(2);
            Ok(num(if two * p_parent - p_child >= Fraction::zero() {
                1
            } else {
                0
            }))
        }
        "hull_gap" => {
            expect_args(&args, 1, name)?;
            let k = nonneg_int(&args[0], "hull_gap scale k")?;
            if k > 120 {
                return Err(format!("hull_gap: scale k={k} exceeds supported maximum 120"));
            }
            Ok(Value::Number(Fraction::new(1, 1i128 << k)?))
        }
        "hull_threshold_live" => {
            // 相位间隙（hull 7）：0 <= t < 2^-k 时，t < p 等价于 p > 0（活）。
            expect_args(&args, 3, name)?;
            let t = signed_num(&args[0], "hull_threshold_live threshold")?;
            if t.is_negative() {
                return Err("hull_threshold_live: threshold must be >= 0".to_string());
            }
            let k = nonneg_int(&args[1], "hull_threshold_live scale k")?;
            if k > 120 {
                return Err(format!("hull_threshold_live: scale k={k} exceeds supported maximum 120"));
            }
            let gap = Fraction::new(1, 1i128 << k)?;
            if t >= gap {
                return Err(format!(
                    "hull_threshold_live: threshold t={} must be < 2^-{k}",
                    t.display_exact()
                ));
            }
            let e = nonneg_int(&args[2], "hull_threshold_live energy")?;
            let volume = 1i128 << k;
            if e > volume {
                return Err(format!(
                    "hull_threshold_live: energy e={e} exceeds cell volume 2^{k}={volume}"
                ));
            }
            let p = Fraction::new(e, volume)?;
            let lhs = t < p;
            let rhs = e > 0;
            Ok(num(if lhs == rhs { 1 } else { 0 }))
        }
        "hull_rigidity" => {
            // 最大/最小原理 + 刚性：边界表全 0 => 父 0；全 1 => 父 1；其余混合。
            expect_args(&args, 1, name)?;
            let xs = nums_array(&args[0], "hull_rigidity")?;
            if xs.is_empty() {
                return Err("hull_rigidity requires a nonempty boundary table".to_string());
            }
            let all_zero = xs.iter().all(|x| x.is_zero());
            let one = Fraction::from_i128(1);
            let all_one = xs.iter().all(|x| *x == one);
            Ok(num(if all_zero {
                0
            } else if all_one {
                1
            } else {
                2
            }))
        }
        "hull_spectrum" => {
            expect_args(&args, 1, name)?;
            let xs = nums_array(&args[0], "hull_spectrum")?;
            if xs.is_empty() {
                return Err("hull_spectrum requires a nonempty boundary table".to_string());
            }
            let count = xs.len();
            let mut sum = Fraction::zero();
            let mut min = xs[0].clone();
            let mut max = xs[0].clone();
            for x in &xs {
                sum = sum + x.clone();
                if *x < min {
                    min = x.clone();
                }
                if *x > max {
                    max = x.clone();
                }
            }
            let len_f = Fraction::from_i128(count as i128);
            let mean = sum.checked_div(&len_f)?;
            let sorted = sorted_nums(xs);
            let mut m = BTreeMap::new();
            m.insert("len".to_string(), num(count as i128));
            m.insert("sum".to_string(), Value::Number(sum));
            m.insert("mean".to_string(), Value::Number(mean));
            m.insert("min".to_string(), Value::Number(min));
            m.insert("max".to_string(), Value::Number(max));
            m.insert(
                "sorted".to_string(),
                Value::array(
                    sorted
                        .into_iter()
                        .map(Value::Number)
                        .collect(),
                ),
            );
            Ok(Value::Struct("hull_spectrum".to_string(), m))
        }
        "hull_spectrum_equal" => {
            // 相位谱（多重集）相同 => 父相位相同（同频归并）。
            expect_args(&args, 2, name)?;
            let a = sorted_nums(nums_array(&args[0], "hull_spectrum_equal a")?);
            let b = sorted_nums(nums_array(&args[1], "hull_spectrum_equal b")?);
            Ok(num(if a == b { 1 } else { 0 }))
        }
        "hull_bias_spread" => {
            // 凸包 11：q 是概率，|β|≤1，children = p(1±β)，二阶矩比 = 1+β²。
            expect_args(&args, 2, name)?;
            let et = nonneg_int(&args[0], "hull_bias_spread e_true")?;
            let ef = nonneg_int(&args[1], "hull_bias_spread e_false")?;
            let energy = et
                .checked_add(ef)
                .ok_or_else(|| "hull_bias_spread: energy overflow".to_string())?;
            let beta = if energy == 0 {
                Fraction::zero()
            } else {
                Fraction::new(et - ef, energy)?
            };
            let q_true = if energy == 0 {
                Fraction::zero()
            } else {
                Fraction::new(et, energy)?
            };
            let q_false = if energy == 0 {
                Fraction::zero()
            } else {
                Fraction::new(ef, energy)?
            };
            let one = Fraction::from_i128(1);
            let one_plus = one.clone() + beta.clone();
            let one_minus = one.clone() - beta.clone();
            let one_plus_beta_sq = one + beta.clone() * beta.clone();
            let mut m = BTreeMap::new();
            m.insert("beta".to_string(), Value::Number(beta));
            m.insert("q_true".to_string(), Value::Number(q_true));
            m.insert("q_false".to_string(), Value::Number(q_false));
            m.insert("one_plus_beta".to_string(), Value::Number(one_plus));
            m.insert("one_minus_beta".to_string(), Value::Number(one_minus));
            m.insert(
                "second_moment_ratio".to_string(),
                Value::Number(one_plus_beta_sq),
            );
            Ok(Value::Struct("hull_bias_spread".to_string(), m))
        }
        "hull_children_phases" => {
            // children = p(1±β)：父相位 p 与展幅 β 完全确定两支相位。
            expect_args(&args, 2, name)?;
            let p = signed_num(&args[0], "hull_children_phases p_parent")?;
            let beta = signed_num(&args[1], "hull_children_phases beta")?;
            let one = Fraction::from_i128(1);
            let p_true = p.clone() * (one.clone() + beta.clone());
            let p_false = p.clone() * (one - beta.clone());
            let mut m = BTreeMap::new();
            m.insert("p_true".to_string(), Value::Number(p_true));
            m.insert("p_false".to_string(), Value::Number(p_false));
            Ok(Value::Struct("hull_children_phases".to_string(), m))
        }
        "hull_second_moment" => {
            // 二阶矩律：(p_T^2 + p_F^2)/2 = p^2(1+β²)；子尺度 k-1，父尺度 k。
            expect_args(&args, 3, name)?;
            let et = nonneg_int(&args[0], "hull_second_moment e_true")?;
            let ef = nonneg_int(&args[1], "hull_second_moment e_false")?;
            let k = nonneg_int(&args[2], "hull_second_moment scale k")?;
            if k == 0 || k > 120 {
                return Err(format!(
                    "hull_second_moment: scale k={k} must be in 1..=120"
                ));
            }
            let cap_child = 1i128 << (k - 1);
            let cap_parent = 1i128 << k;
            if et > cap_child || ef > cap_child || et + ef > cap_parent {
                return Err(format!(
                    "hull_second_moment: children energies ({et},{ef}) exceed capacity 2^{} = {cap_child}",
                    k - 1
                ));
            }
            let pp = Fraction::new(et + ef, cap_parent)?;
            let pt = Fraction::new(et, cap_child)?;
            let pf = Fraction::new(ef, cap_child)?;
            let two = Fraction::from_i128(2);
            let lhs = (pt.clone() * pt + pf.clone() * pf).checked_div(&two)?;
            let beta = if et + ef == 0 {
                Fraction::zero()
            } else {
                Fraction::new(et - ef, et + ef)?
            };
            let one = Fraction::from_i128(1);
            let rhs = pp.clone() * pp * (one + beta.clone() * beta.clone());
            let ok = if lhs == rhs { 1 } else { 0 };
            let mut m = BTreeMap::new();
            m.insert("beta".to_string(), Value::Number(beta));
            m.insert("lhs".to_string(), Value::Number(lhs));
            m.insert("rhs".to_string(), Value::Number(rhs));
            m.insert("ok".to_string(), num(ok));
            Ok(Value::Struct("hull_second_moment".to_string(), m))
        }
        "hull_zero_order_walsh" => {
            // 凸包 9：ĉ_∅ = E / 2^n。
            expect_args(&args, 2, name)?;
            let e = nonneg_int(&args[0], "hull_zero_order_walsh energy")?;
            let n = nonneg_int(&args[1], "hull_zero_order_walsh n")?;
            if n > 120 {
                return Err(format!("hull_zero_order_walsh: n={n} exceeds maximum 120"));
            }
            Ok(Value::Number(Fraction::new(e, 1i128 << n)?))
        }
        "hull_walsh_coeff" => {
            // 凸包 12：E·ĉ_S = ĉ_∅·Σ spins ⇒ ĉ_S = spin_sum / 2^n。
            expect_args(&args, 2, name)?;
            let spin_sum = signed_num(&args[0], "hull_walsh_coeff spin_sum")?;
            let n = nonneg_int(&args[1], "hull_walsh_coeff n")?;
            if n > 120 {
                return Err(format!("hull_walsh_coeff: n={n} exceeds maximum 120"));
            }
            let denom = Fraction::from_i128(1i128 << n);
            Ok(Value::Number(spin_sum.checked_div(&denom)?))
        }
        "hull_cond_moment" => {
            // 条件自旋矩 = ĉ_S / ĉ_∅ = spin_sum / E（S=[v] 时即偏差 β）。
            expect_args(&args, 2, name)?;
            let spin_sum = signed_num(&args[0], "hull_cond_moment spin_sum")?;
            let e = nonneg_int(&args[1], "hull_cond_moment energy")?;
            if e == 0 {
                return Err("hull_cond_moment requires positive energy".to_string());
            }
            Ok(Value::Number(spin_sum.checked_div(&Fraction::from_i128(e))?))
        }
        "hull_average" => {
            expect_args(&args, 1, name)?;
            let xs = match &args[0] {
                Value::Array(a) => a,
                other => {
                    return Err(format!(
                        "hull_average requires an array of numbers, got {}",
                        other.type_name()
                    ))
                }
            };
            if xs.is_empty() {
                return Err("hull_average requires a nonempty boundary table".to_string());
            }
            let mut sum = Fraction::zero();
            for x in xs.iter() {
                let n = signed_num(x, "hull_average entry")?;
                sum = sum + n;
            }
            let len = Fraction::from_i128(xs.len() as i128);
            Ok(Value::Number(sum.checked_div(&len)?))
        }
        "hull_pair" => {
            // 凸包 13（PhasePairHull + PhaseSquareTriangulation）：
            // (x,y)=(p真,p假) ∈ 单位正方形；p=(x+y)/2；β=(x-y)/(x+y)；
            // 沿 x=y 剖成两三角形，强制角权重 = |x-y|。
            expect_args(&args, 2, name)?;
            let x = signed_num(&args[0], "hull_pair p_true")?;
            let y = signed_num(&args[1], "hull_pair p_false")?;
            let one = Fraction::one();
            let two = Fraction::from_i128(2);
            let sum = x.clone() + y.clone();
            let p = sum.checked_div(&two)?;
            let diff = x.clone() - y.clone();
            let bias = if sum.is_zero() {
                Fraction::zero()
            } else {
                diff.checked_div(&sum)?
            };
            let sign = if diff.is_negative() { -1 } else if diff.is_zero() { 0 } else { 1 };
            let dead = if x.is_zero() && y.is_zero() { 1 } else { 0 };
            let forced = if x.is_zero() && !y.is_zero() {
                -1
            } else if !x.is_zero() && y.is_zero() {
                1
            } else {
                0
            };
            let tie = if diff.is_zero() { 1 } else { 0 };
            let in_square = if !x.is_negative() && x <= one && !y.is_negative() && y <= one { 1 } else { 0 };
            let (w0, w1, w2, tri) = if x >= y {
                (one.clone() - x.clone(), x.clone() - y.clone(), y.clone(), 1)
            } else {
                (one.clone() - y.clone(), y.clone() - x.clone(), x.clone(), -1)
            };
            let mut m = BTreeMap::new();
            m.insert("x".to_string(), Value::Number(x));
            m.insert("y".to_string(), Value::Number(y.clone()));
            m.insert("sum".to_string(), Value::Number(sum));
            m.insert("p".to_string(), Value::Number(p));
            m.insert("bias".to_string(), Value::Number(bias));
            m.insert("sign".to_string(), num(sign));
            m.insert("dead".to_string(), num(dead));
            m.insert("forced".to_string(), num(forced));
            m.insert("tie".to_string(), num(tie));
            m.insert("in_square".to_string(), num(in_square));
            m.insert("triangle".to_string(), num(tri));
            m.insert("w0".to_string(), Value::Number(w0));
            m.insert("w1".to_string(), Value::Number(w1));
            m.insert("w2".to_string(), Value::Number(w2));
            m.insert("forced_weight".to_string(), Value::Number(diff.abs()));
            Ok(Value::Struct("hull_pair".to_string(), m))
        }
        "hull_pair_val" => {
            // PhaseLinearQuery: phasePairVal = a*x + b*y。
            expect_args(&args, 4, name)?;
            let x = signed_num(&args[0], "hull_pair_val x")?;
            let y = signed_num(&args[1], "hull_pair_val y")?;
            let a = signed_num(&args[2], "hull_pair_val a")?;
            let b = signed_num(&args[3], "hull_pair_val b")?;
            Ok(Value::Number(a * x + b * y))
        }
        "hull_linear_readings" => {
            // PhaseLinearQuery: 五个读数都是 (x,y) 上的线性/仿射泛函；
            // 阈值位 (x>1/2,y>1/2,x+y>1) 决定不了 x-y 符号（缺 1 bit）。
            expect_args(&args, 2, name)?;
            let x = signed_num(&args[0], "hull_linear_readings x")?;
            let y = signed_num(&args[1], "hull_linear_readings y")?;
            let one = Fraction::one();
            let half = Fraction::new(1, 2)?;
            let sum = x.clone() + y.clone();
            let diff = x.clone() - y.clone();
            let parent_gt_half = if sum > one { 1 } else { 0 };
            let x_gt_half = if x > half { 1 } else { 0 };
            let y_gt_half = if y > half { 1 } else { 0 };
            let sign = if diff.is_negative() { -1 } else if diff.is_zero() { 0 } else { 1 };
            let forced = if x.is_zero() && !y.is_zero() {
                -1
            } else if !x.is_zero() && y.is_zero() {
                1
            } else {
                0
            };
            let mut m = BTreeMap::new();
            m.insert("sum".to_string(), Value::Number(sum));
            m.insert("parent_gt_half".to_string(), num(parent_gt_half));
            m.insert("x_gt_half".to_string(), num(x_gt_half));
            m.insert("y_gt_half".to_string(), num(y_gt_half));
            m.insert("sign".to_string(), num(sign));
            m.insert("tie".to_string(), num(if diff.is_zero() { 1 } else { 0 }));
            m.insert("forced".to_string(), num(forced));
            m.insert("threshold_bits_underdetermine".to_string(), num(1));
            Ok(Value::Struct("hull_linear_readings".to_string(), m))
        }
        "hull_cube_triangulate" => {
            // PhaseCubeTriangulation: 排序 a>=b>=c 的 4 重心权重 (1-a,a-b,b-c,c)。
            expect_args(&args, 3, name)?;
            let x = signed_num(&args[0], "hull_cube_triangulate x")?;
            let y = signed_num(&args[1], "hull_cube_triangulate y")?;
            let z = signed_num(&args[2], "hull_cube_triangulate z")?;
            let one = Fraction::one();
            let mut vals = [x.clone(), y.clone(), z.clone()];
            vals.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
            let a = vals[0].clone();
            let b = vals[1].clone();
            let c = vals[2].clone();
            let w0 = one.clone() - a.clone();
            let w1 = a.clone() - b.clone();
            let w2 = b.clone() - c.clone();
            let w3 = c.clone();
            let mut m = BTreeMap::new();
            m.insert("a".to_string(), Value::Number(a));
            m.insert("b".to_string(), Value::Number(b));
            m.insert("c".to_string(), Value::Number(c));
            m.insert("w0".to_string(), Value::Number(w0));
            m.insert("w1".to_string(), Value::Number(w1));
            m.insert("w2".to_string(), Value::Number(w2));
            m.insert("w3".to_string(), Value::Number(w3));
            Ok(Value::Struct("hull_cube_triangulate".to_string(), m))
        }
        "hull_bias_gap" => {
            // PhaseCriticalGap: 活且非平手时 |β| >= 1/E >= 2^{-k}（E 偶时 >= 2/E）；
            // 平手（flux=0）且活 ⇒ 两支等相位、任选都保活（无需方向位）。
            expect_args(&args, 3, name)?;
            let et = nonneg_int(&args[0], "hull_bias_gap e_true")?;
            let ef = nonneg_int(&args[1], "hull_bias_gap e_false")?;
            let k = nonneg_int(&args[2], "hull_bias_gap scale k")?;
            if k > 120 {
                return Err(format!("hull_bias_gap: scale k={k} exceeds maximum 120"));
            }
            let energy = et.checked_add(ef).ok_or_else(|| "hull_bias_gap: energy overflow".to_string())?;
            let flux = et.checked_sub(ef).ok_or_else(|| "hull_bias_gap: flux overflow".to_string())?;
            let live = if energy > 0 { 1 } else { 0 };
            let tie = if flux == 0 { 1 } else { 0 };
            let (bias, abs_bias, inv_energy, even_gap) = if energy == 0 {
                (Fraction::zero(), Fraction::zero(), Fraction::zero(), Fraction::zero())
            } else {
                let b = Fraction::new(flux, energy)?;
                let ab = b.abs();
                let inv = Fraction::new(1, energy)?;
                let eg = if energy % 2 == 0 {
                    Fraction::new(2, energy)?
                } else {
                    Fraction::zero()
                };
                (b, ab, inv, eg)
            };
            let pow_gap = Fraction::new(1, 1i128 << k)?;
            let ok = if live == 0 || tie == 1 {
                1
            } else if abs_bias >= inv_energy && abs_bias >= pow_gap {
                1
            } else {
                0
            };
            let tie_free = if live == 1 && tie == 1 { 1 } else { 0 };
            let even_ok = if live == 1 && tie == 0 && energy % 2 == 0 {
                if abs_bias >= even_gap { 1 } else { 0 }
            } else {
                1
            };
            let mut m = BTreeMap::new();
            m.insert("energy".to_string(), num(energy));
            m.insert("flux".to_string(), num(flux));
            m.insert("live".to_string(), num(live));
            m.insert("tie".to_string(), num(tie));
            m.insert("tie_free".to_string(), num(tie_free));
            m.insert("bias".to_string(), Value::Number(bias));
            m.insert("abs_bias".to_string(), Value::Number(abs_bias));
            m.insert("inv_energy".to_string(), Value::Number(inv_energy));
            m.insert("pow_gap".to_string(), Value::Number(pow_gap));
            m.insert("even_gap".to_string(), Value::Number(even_gap));
            m.insert("ok".to_string(), num(ok));
            m.insert("even_ok".to_string(), num(even_ok));
            Ok(Value::Struct("hull_bias_gap".to_string(), m))
        }
        "hull_bell" => {
            // PhaseBellPolytope + PhaseBellDuality: Bell 凸包 (α,γ,C) 的四个不等式
            // 与四个 joint 权重 q = (1 ± α ± γ ± C)/4 等价。
            expect_args(&args, 3, name)?;
            let alpha = signed_num(&args[0], "hull_bell alpha")?;
            let gamma = signed_num(&args[1], "hull_bell gamma")?;
            let c = signed_num(&args[2], "hull_bell C")?;
            let one = Fraction::one();
            let four = Fraction::from_i128(4);
            let v1 = one.clone() + alpha.clone() + gamma.clone() + c.clone();
            let v2 = one.clone() + alpha.clone() - gamma.clone() - c.clone();
            let v3 = one.clone() - alpha.clone() + gamma.clone() - c.clone();
            let v4 = one.clone() - alpha.clone() - gamma.clone() + c.clone();
            let qtt = v1.checked_div(&four)?;
            let qtf = v2.checked_div(&four)?;
            let qft = v3.checked_div(&four)?;
            let qff = v4.checked_div(&four)?;
            let ok = if !v1.is_negative() && !v2.is_negative() && !v3.is_negative() && !v4.is_negative() { 1 } else { 0 };
            let mut m = BTreeMap::new();
            m.insert("v1".to_string(), Value::Number(v1));
            m.insert("v2".to_string(), Value::Number(v2));
            m.insert("v3".to_string(), Value::Number(v3));
            m.insert("v4".to_string(), Value::Number(v4));
            let qsum = qtt.clone() + qtf.clone() + qft.clone() + qff.clone();
            m.insert("qTT".to_string(), Value::Number(qtt));
            m.insert("qTF".to_string(), Value::Number(qtf));
            m.insert("qFT".to_string(), Value::Number(qft));
            m.insert("qFF".to_string(), Value::Number(qff));
            m.insert("sum".to_string(), Value::Number(qsum));
            m.insert("ok".to_string(), num(ok));
            Ok(Value::Struct("hull_bell".to_string(), m))
        }
        "hull_bell3" => {
            // PhaseBell3: 三变量 joint 的 8 个 Bell/Fourier 非负值；
            // 1 + s1*j1 + s2*j2 + s3*j3 + s1s2*c12 + s1s3*c13 + s2s3*c23 + s1s2s3*t >= 0。
            expect_args(&args, 7, name)?;
            let j1 = signed_num(&args[0], "hull_bell3 j1")?;
            let j2 = signed_num(&args[1], "hull_bell3 j2")?;
            let j3 = signed_num(&args[2], "hull_bell3 j3")?;
            let c12 = signed_num(&args[3], "hull_bell3 c12")?;
            let c13 = signed_num(&args[4], "hull_bell3 c13")?;
            let c23 = signed_num(&args[5], "hull_bell3 c23")?;
            let t = signed_num(&args[6], "hull_bell3 triple")?;
            let one = Fraction::one();
            let mut minv: Option<Fraction> = None;
            let mut nonneg_count = 0i128;
            for &s1 in &[-1i128, 1i128] {
                for &s2 in &[-1i128, 1i128] {
                    for &s3 in &[-1i128, 1i128] {
                        let f1 = Fraction::from_i128(s1);
                        let f2 = Fraction::from_i128(s2);
                        let f3 = Fraction::from_i128(s3);
                        let v = one.clone()
                            + f1.clone() * j1.clone()
                            + f2.clone() * j2.clone()
                            + f3.clone() * j3.clone()
                            + f1.clone() * f2.clone() * c12.clone()
                            + f1.clone() * f3.clone() * c13.clone()
                            + f2.clone() * f3.clone() * c23.clone()
                            + f1 * f2 * f3 * t.clone();
                        if !v.is_negative() { nonneg_count += 1; }
                        minv = Some(match minv { None => v, Some(m) => if v < m { v } else { m } });
                    }
                }
            }
            let mv = minv.unwrap_or_else(Fraction::zero);
            let ok = if mv.is_negative() { 0 } else { 1 };
            let mut m = BTreeMap::new();
            m.insert("min".to_string(), Value::Number(mv));
            m.insert("nonneg_count".to_string(), num(nonneg_count));
            m.insert("ok".to_string(), num(ok));
            Ok(Value::Struct("hull_bell3".to_string(), m))
        }
        "hull_square_weights" => {
            // PhaseSquareTriangulation：正方形沿 x=y 的对角线剖分，强制角权重 = |x-y|。
            expect_args(&args, 2, name)?;
            let x = signed_num(&args[0], "hull_square_weights x")?;
            let y = signed_num(&args[1], "hull_square_weights y")?;
            let one = Fraction::one();
            let diff = x.clone() - y.clone();
            let forced = diff.abs();
            let sign = if diff.is_negative() { -1 } else if diff.is_zero() { 0 } else { 1 };
            let (tri, w0, w1, w2) = if x >= y {
                (1, one.clone() - x.clone(), x.clone() - y.clone(), y.clone())
            } else {
                (2, one.clone() - y.clone(), y.clone() - x.clone(), x.clone())
            };
            let sum = w0.clone() + w1.clone() + w2.clone();
            let in_unit = !x.is_negative() && x <= one && !y.is_negative() && y <= one;
            let nonneg = !w0.is_negative() && !w1.is_negative() && !w2.is_negative() && sum == one;
            let ok = if in_unit && nonneg { 1 } else { 0 };
            let mut m = BTreeMap::new();
            m.insert("x".to_string(), Value::Number(x));
            m.insert("y".to_string(), Value::Number(y));
            m.insert("triangle".to_string(), num(tri));
            m.insert("w0".to_string(), Value::Number(w0));
            m.insert("w1".to_string(), Value::Number(w1));
            m.insert("w2".to_string(), Value::Number(w2));
            m.insert("forced_weight".to_string(), Value::Number(forced));
            m.insert("sign".to_string(), num(sign));
            m.insert("sum".to_string(), Value::Number(sum));
            m.insert("ok".to_string(), num(ok));
            Ok(Value::Struct("hull_square_weights".to_string(), m))
        }
        "hull_square_forced" => {
            expect_args(&args, 2, name)?;
            let x = signed_num(&args[0], "hull_square_forced x")?;
            let y = signed_num(&args[1], "hull_square_forced y")?;
            Ok(Value::Number((x - y).abs()))
        }
        "hull_square_sign" => {
            expect_args(&args, 2, name)?;
            let x = signed_num(&args[0], "hull_square_sign x")?;
            let y = signed_num(&args[1], "hull_square_sign y")?;
            let d = x - y;
            Ok(num(if d.is_negative() { -1 } else if d.is_zero() { 0 } else { 1 }))
        }
        "hull_square_ok" => {
            expect_args(&args, 2, name)?;
            let x = signed_num(&args[0], "hull_square_ok x")?;
            let y = signed_num(&args[1], "hull_square_ok y")?;
            let one = Fraction::one();
            let ok = !x.is_negative() && x <= one && !y.is_negative() && y <= one;
            Ok(num(if ok { 1 } else { 0 }))
        }
        "hull_bell_facet_ok" => {
            // HullFacetCompleteness k=2：四个角点权重全部非负（四面体刻面）。
            expect_args(&args, 3, name)?;
            let alpha = signed_num(&args[0], "hull_bell_facet_ok alpha")?;
            let gamma = signed_num(&args[1], "hull_bell_facet_ok gamma")?;
            let c = signed_num(&args[2], "hull_bell_facet_ok C")?;
            let (vs, _) = bell2_weights(&alpha, &gamma, &c);
            let ok = vs.iter().all(|v| !v.is_negative());
            Ok(num(if ok { 1 } else { 0 }))
        }
        "hull_bell_active" => {
            // Carathéodory 支撑大小：非零角点权个数（1..4）。
            expect_args(&args, 3, name)?;
            let alpha = signed_num(&args[0], "hull_bell_active alpha")?;
            let gamma = signed_num(&args[1], "hull_bell_active gamma")?;
            let c = signed_num(&args[2], "hull_bell_active C")?;
            let (_, qs) = bell2_weights(&alpha, &gamma, &c);
            let active = qs.iter().filter(|q| !q.is_zero()).count() as i128;
            Ok(num(active))
        }
        "hull_bell3_facet_ok" => {
            // HullFacetCompleteness k=3：8 个确定性角点权重全部非负。
            expect_args(&args, 7, name)?;
            let vals: Result<Vec<Fraction>, String> = (0..7)
                .map(|i| signed_num(&args[i], "hull_bell3_facet_ok coord"))
                .collect();
            let v = vals?;
            let ws = bell3_weights(&v[0], &v[1], &v[2], &v[3], &v[4], &v[5], &v[6]);
            let ok = ws.iter().all(|w| !w.is_negative());
            Ok(num(if ok { 1 } else { 0 }))
        }
        "hull_bell3_active" => {
            expect_args(&args, 7, name)?;
            let vals: Result<Vec<Fraction>, String> = (0..7)
                .map(|i| signed_num(&args[i], "hull_bell3_active coord"))
                .collect();
            let v = vals?;
            let ws = bell3_weights(&v[0], &v[1], &v[2], &v[3], &v[4], &v[5], &v[6]);
            let active = ws.iter().filter(|w| !w.is_zero()).count() as i128;
            Ok(num(active))
        }
        "hull_bell3_table" => {
            expect_args(&args, 7, name)?;
            let vals: Result<Vec<Fraction>, String> = (0..7)
                .map(|i| signed_num(&args[i], "hull_bell3_table coord"))
                .collect();
            let v = vals?;
            let ws = bell3_weights(&v[0], &v[1], &v[2], &v[3], &v[4], &v[5], &v[6]);
            let names = ["w000", "w001", "w010", "w011", "w100", "w101", "w110", "w111"];
            let mut sum = Fraction::zero();
            let mut active = 0i128;
            let mut m = BTreeMap::new();
            for (i, w) in ws.iter().enumerate() {
                if !w.is_zero() { active += 1; }
                sum = sum + w.clone();
                m.insert(names[i].to_string(), Value::Number(w.clone()));
            }
            let ok = if ws.iter().all(|w| !w.is_negative()) && sum == Fraction::one() { 1 } else { 0 };
            m.insert("sum".to_string(), Value::Number(sum));
            m.insert("active".to_string(), num(active));
            m.insert("ok".to_string(), num(ok));
            Ok(Value::Struct("hull_bell3_table".to_string(), m))
        }
        "hull_scaled_vertex_weight" => {
            // HullFacetCompleteness：沿顶点方向缩放 c 的闭式权重
            // target=(1+(2^k-1)c)/2^k，其它=(1-c)/2^k。
            expect_args(&args, 3, name)?;
            let k = nonneg_int(&args[0], "hull_scaled_vertex_weight k")?;
            if !(1..=40).contains(&k) {
                return Err(format!("hull_scaled_vertex_weight k={k} must be in 1..=40"));
            }
            let coef = signed_num(&args[1], "hull_scaled_vertex_weight coef")?;
            let target = nonneg_int(&args[2], "hull_scaled_vertex_weight target")?;
            if target > 1 {
                return Err(format!("hull_scaled_vertex_weight target must be 0 or 1, got {target}"));
            }
            let denom = 1i128 << k;
            let den = Fraction::from_i128(denom);
            let w = if target == 1 {
                let numr = Fraction::one() + Fraction::from_i128(denom - 1) * coef;
                numr.checked_div(&den)?
            } else {
                let numr = Fraction::one() - coef;
                numr.checked_div(&den)?
            };
            Ok(Value::Number(w))
        }
        "hull_facet_witness" => {
            // 刻面独立性见证：c=-(2^k+1)/(2^k-1)，目标面权重<0，其余面>=0。
            expect_args(&args, 2, name)?;
            let k = nonneg_int(&args[0], "hull_facet_witness k")?;
            if !(1..=40).contains(&k) {
                return Err(format!("hull_facet_witness k={k} must be in 1..=40"));
            }
            let target = nonneg_int(&args[1], "hull_facet_witness target")?;
            if target > 1 {
                return Err(format!("hull_facet_witness target must be 0 or 1, got {target}"));
            }
            let denom = 1i128 << k;
            let coef = Fraction::new(-(denom + 1), denom - 1)?;
            let den = Fraction::from_i128(denom);
            let target_w = (Fraction::one() + Fraction::from_i128(denom - 1) * coef.clone()) / den.clone();
            let other_w = (Fraction::one() - coef.clone()) / den;
            let ok = if target == 1 {
                target_w.is_negative() && !other_w.is_negative()
            } else {
                other_w.is_negative() && !target_w.is_negative()
            };
            let mut m = BTreeMap::new();
            m.insert("coef".to_string(), Value::Number(coef));
            m.insert("target_weight".to_string(), Value::Number(target_w));
            m.insert("other_weight".to_string(), Value::Number(other_w));
            m.insert("ok".to_string(), num(if ok { 1 } else { 0 }));
            Ok(Value::Struct("hull_facet_witness".to_string(), m))
        }
        "hull_doob_residual" => {
            // PhaseBellDuality: p(1-p) - [½(pT(1-pT)+pF(1-pF)) + p²(qT-qF)²]。
            expect_args(&args, 3, name)?;
            let p = signed_num(&args[0], "hull_doob_residual p")?;
            if p.is_zero() {
                return Err("hull_doob_residual requires p > 0".to_string());
            }
            let pt = signed_num(&args[1], "hull_doob_residual pT")?;
            let pf = signed_num(&args[2], "hull_doob_residual pF")?;
            let one = Fraction::one();
            let two = Fraction::from_i128(2);
            let twop = p.clone() * two.clone();
            let qt = pt.checked_div(&twop)?;
            let qf = pf.checked_div(&twop)?;
            let lhs = p.clone() * (one.clone() - p.clone());
            let t1 = pt.clone() * (one.clone() - pt.clone());
            let t2 = pf.clone() * (one.clone() - pf.clone());
            let dq = qt.clone() - qf.clone();
            let rhs = (t1 + t2).checked_div(&two)? + p.clone() * p.clone() * dq.clone() * dq;
            Ok(Value::Number(lhs - rhs))
        }
        "hull_doob_ok" => {
            expect_args(&args, 3, name)?;
            let p = signed_num(&args[0], "hull_doob_ok p")?;
            if p.is_zero() { return Err("hull_doob_ok requires p > 0".to_string()); }
            let pt = signed_num(&args[1], "hull_doob_ok pT")?;
            let pf = signed_num(&args[2], "hull_doob_ok pF")?;
            let one = Fraction::one();
            let two = Fraction::from_i128(2);
            let twop = p.clone() * two.clone();
            let qt = pt.checked_div(&twop)?;
            let qf = pf.checked_div(&twop)?;
            let lhs = p.clone() * (one.clone() - p.clone());
            let dq = qt.clone() - qf.clone();
            let rhs = (pt.clone() * (one.clone() - pt.clone()) + pf.clone() * (one.clone() - pf.clone()))
                .checked_div(&two)?
                + p.clone() * p.clone() * dq.clone() * dq;
            Ok(num(if lhs == rhs { 1 } else { 0 }))
        }
        "hull_scale_quotient" => {
            // ScaleQuotientSphere：零尺度距离 ⇔ 同频；商里同频不同相位相等，
            // 但原空间仍不同（同频 ≠ 同点）——缓存/身份必须保留 phase 位。
            expect_args(&args, 4, name)?;
            let fa = nonneg_int(&args[0], "hull_scale_quotient freqA")?;
            let pa = nonneg_int(&args[1], "hull_scale_quotient phaseA")?;
            let fb = nonneg_int(&args[2], "hull_scale_quotient freqB")?;
            let pb = nonneg_int(&args[3], "hull_scale_quotient phaseB")?;
            let same_freq = if fa == fb { 1 } else { 0 };
            let same_point = if fa == fb && pa == pb { 1 } else { 0 };
            let mut m = BTreeMap::new();
            m.insert("same_freq".to_string(), num(same_freq));
            m.insert("zero_dist".to_string(), num(same_freq));
            m.insert("quotient_equal".to_string(), num(same_freq));
            m.insert("same_point".to_string(), num(same_point));
            m.insert("quotient_identifies_not_equal".to_string(), num(if same_freq == 1 && same_point == 0 { 1 } else { 0 }));
            Ok(Value::Struct("hull_scale_quotient".to_string(), m))
        }
        "hull_sphere_combo" => {
            // ScaleQuotientSphere：球面点凸组合仍在半径球内（内积展开精确校验）。
            expect_args(&args, 3, name)?;
            let r2 = signed_num(&args[0], "hull_sphere_combo r2")?;
            let (ok, norm2, weights_ok, on_sphere) = sphere_combo_eval(&args[0], &args[1], &args[2])?;
            let mut m = BTreeMap::new();
            m.insert("norm2".to_string(), Value::Number(norm2));
            m.insert("r2".to_string(), Value::Number(r2));
            m.insert("weights_ok".to_string(), num(weights_ok));
            m.insert("points_on_sphere".to_string(), num(on_sphere));
            m.insert("ok".to_string(), num(ok));
            Ok(Value::Struct("hull_sphere_combo".to_string(), m))
        }
        "hull_sphere_ok" => {
            expect_args(&args, 3, name)?;
            let (ok, _, _, _) = sphere_combo_eval(&args[0], &args[1], &args[2])?;
            Ok(num(ok))
        }
        "hull_disjoint_join" => {
            // PhaseFactorization/FeatureTarget 局部化：变量不相交块的能量表相乘；
            // 从 2^(nA+nB) 枚举压缩为 O(1) 精确乘积。
            expect_args(&args, 4, name)?;
            let eta = nonneg_int(&args[0], "hull_disjoint_join etA")?;
            let efa = nonneg_int(&args[1], "hull_disjoint_join efA")?;
            let etb = nonneg_int(&args[2], "hull_disjoint_join etB")?;
            let efb = nonneg_int(&args[3], "hull_disjoint_join efB")?;
            let ea = eta.checked_add(efa).ok_or_else(|| "hull_disjoint_join: EA overflow".to_string())?;
            let eb = etb.checked_add(efb).ok_or_else(|| "hull_disjoint_join: EB overflow".to_string())?;
            let energy = ea.checked_mul(eb).ok_or_else(|| "hull_disjoint_join: energy overflow".to_string())?;
            let et = eta.checked_mul(eb).ok_or_else(|| "hull_disjoint_join: et overflow".to_string())?;
            let ef = efa.checked_mul(eb).ok_or_else(|| "hull_disjoint_join: ef overflow".to_string())?;
            let flux = et.checked_sub(ef).ok_or_else(|| "hull_disjoint_join: flux overflow".to_string())?;
            let mut m = BTreeMap::new();
            m.insert("et".to_string(), num(et));
            m.insert("ef".to_string(), num(ef));
            m.insert("energy".to_string(), num(energy));
            m.insert("flux".to_string(), num(flux));
            m.insert("ok".to_string(), num(if et + ef == energy { 1 } else { 0 }));
            Ok(Value::Struct("hull_disjoint_join".to_string(), m))
        }
        "hull_disjoint_energy" => {
            expect_args(&args, 4, name)?;
            let eta = nonneg_int(&args[0], "hull_disjoint_energy etA")?;
            let efa = nonneg_int(&args[1], "hull_disjoint_energy efA")?;
            let etb = nonneg_int(&args[2], "hull_disjoint_energy etB")?;
            let efb = nonneg_int(&args[3], "hull_disjoint_energy efB")?;
            let ea = eta.checked_add(efa).ok_or_else(|| "hull_disjoint_energy: EA overflow".to_string())?;
            let eb = etb.checked_add(efb).ok_or_else(|| "hull_disjoint_energy: EB overflow".to_string())?;
            Ok(num(ea.checked_mul(eb).ok_or_else(|| "hull_disjoint_energy: overflow".to_string())?))
        }
        "hull_disjoint_flux" => {
            expect_args(&args, 4, name)?;
            let eta = nonneg_int(&args[0], "hull_disjoint_flux etA")?;
            let efa = nonneg_int(&args[1], "hull_disjoint_flux efA")?;
            let etb = nonneg_int(&args[2], "hull_disjoint_flux etB")?;
            let efb = nonneg_int(&args[3], "hull_disjoint_flux efB")?;
            let eb = etb.checked_add(efb).ok_or_else(|| "hull_disjoint_flux: EB overflow".to_string())?;
            let et = eta.checked_mul(eb).ok_or_else(|| "hull_disjoint_flux: overflow".to_string())?;
            let ef = efa.checked_mul(eb).ok_or_else(|| "hull_disjoint_flux: overflow".to_string())?;
            Ok(num(et - ef))
        }
        "hull_feature" => {
            // FeatureTarget：特征可判分类（免费平手/死/满/强制/偏置）+ 奇能量强制方向位。
            expect_args(&args, 2, name)?;
            let et = nonneg_int(&args[0], "hull_feature e_true")?;
            let ef = nonneg_int(&args[1], "hull_feature e_false")?;
            let energy = et.checked_add(ef).ok_or_else(|| "hull_feature: energy overflow".to_string())?;
            let flux = et.checked_sub(ef).ok_or_else(|| "hull_feature: flux overflow".to_string())?;
            let class = if energy == 0 {
                0
            } else if flux == 0 {
                1
            } else if ef == 0 && et > 0 {
                2
            } else if et == 0 && ef > 0 {
                3
            } else {
                4
            };
            let forced = if et > 0 && ef == 0 { 1 } else if ef > 0 && et == 0 { -1 } else { 0 };
            let mut m = BTreeMap::new();
            m.insert("class".to_string(), num(class));
            m.insert("dead".to_string(), num(if class == 0 { 1 } else { 0 }));
            m.insert("tie_free".to_string(), num(if class == 1 { 1 } else { 0 }));
            m.insert("forced".to_string(), num(forced));
            m.insert("biased".to_string(), num(if class == 4 { 1 } else { 0 }));
            m.insert("odd_energy".to_string(), num(energy % 2));
            m.insert("direction_required".to_string(), num(if energy > 0 && flux != 0 { 1 } else { 0 }));
            Ok(Value::Struct("hull_feature".to_string(), m))
        }
        "hull_feature_code" => {
            expect_args(&args, 2, name)?;
            let et = nonneg_int(&args[0], "hull_feature_code e_true")?;
            let ef = nonneg_int(&args[1], "hull_feature_code e_false")?;
            let energy = et.checked_add(ef).ok_or_else(|| "hull_feature_code: energy overflow".to_string())?;
            let flux = et.checked_sub(ef).ok_or_else(|| "hull_feature_code: flux overflow".to_string())?;
            let class = if energy == 0 { 0 } else if flux == 0 { 1 } else if ef == 0 && et > 0 { 2 } else if et == 0 && ef > 0 { 3 } else { 4 };
            Ok(num(class))
        }
        "hull_odd_energy" => {
            expect_args(&args, 2, name)?;
            let et = nonneg_int(&args[0], "hull_odd_energy e_true")?;
            let ef = nonneg_int(&args[1], "hull_odd_energy e_false")?;
            let energy = et.checked_add(ef).ok_or_else(|| "hull_odd_energy: energy overflow".to_string())?;
            Ok(num(energy % 2))
        }
        _ => Err(format!("unknown hull builtin {name:?}")),
    }
}
