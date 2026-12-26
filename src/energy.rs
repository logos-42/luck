//! 整数作为几何能量投影的精确内建层（参考 P=NP 与算术张量几何 ATG）。
//!
//! 口径（与 README 的读出层边界一致：这是精确代数读出层，不是硬件控制器）：
//! - P=NP 的口径：格点胞腔有尺度 `dim = k`（自由变量数 / 比特数），体积
//!   `volume = 2^k`，能量 `E = 解的个数 = 条数`，相位（密度）`p = E / volume`，
//!   恒有 `energy = volume * phase`；沿事件面劈开有加法守恒
//!   `E = E_left + E_right`；不相交块的张量积有乘法性
//!   `E = E1 * E2` 且 `p = p1 * p2`；
//!   分隔集边界成本 `indexCost = |S| = log2(2^|S|)`。
//! - 算术张量几何（ATG）的口径：共享索引的代价
//!   `cost = 凸包半周长 * log2(索引可取的值数)`；两点线退化为
//!   `cost = 距离 * log2(d)`，单位距离即 `log2(d)`。
//!   本模块用格点胞腔的比特尺度 `dim = log2(volume)` 作精确的 `log2 d`
//!   （对 `d = 2^dim` 的胞腔/边界索引精确等于 ATG 的 log 因子；对一般整数
//!   `n` 取最小胞腔尺度 `ceil(log2 |n|)`，即索引比特上界）。
//!   两点线 `half_perimeter = 距离`，三点单位三角形 `half_perimeter = 3/2`。
//! - 整数 = 几何能量的投影：任意整数 `n` 实现为带方向符号的 `|n|` 条单位能量
//!   （`bars`），`energy_of_int(n)` 给出其最小胞腔几何 `dim=ceil_log2|n|`，
//!   `energy_project(g)` 把它投影回整数 `sign * bars`。整数四则运算由此在几何上
//!   落地：加/减 = 能量并合与反向抵消（不相交格点能量可加），乘 = 张量积
//!   （索引大小相乘、log 代价相加、相位相乘），劈分 = P=NP 事件面二分。

use std::collections::BTreeMap;

use crate::fraction::Fraction;
use crate::value::Value;

const MAX_DIM: u32 = 120;

/// 本模块负责的内建函数固定参数个数。
pub fn arity(name: &str) -> Option<usize> {
    match name {
        "energy_of_int" | "energy_project" | "energy_bars" | "energy_phase"
        | "energy_dim" | "energy_volume" | "energy_sign" | "energy_index_cost" => Some(1),
        "energy_add" | "energy_sub" | "energy_tensor" | "energy_branch"
        | "energy_wire_cost" => Some(2),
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

#[derive(Clone, Debug)]
struct Geom {
    /// 方向：-1 / 0 / +1（零能量条数时 sign=0）。
    sign: i8,
    /// 能量条数（非负）。
    bars: i128,
    /// 几何胞腔尺度 k：volume = 2^k = 索引可取值的个数（ATG 的 d）。
    dim: u32,
}

fn ceil_log2_u128(x: u128) -> u32 {
    if x <= 1 {
        0
    } else {
        let y = x - 1;
        128 - y.leading_zeros()
    }
}

fn volume_of(dim: u32) -> Result<i128, String> {
    if dim > MAX_DIM {
        return Err(format!(
            "energy geometry scale dim={dim} exceeds supported maximum {MAX_DIM}"
        ));
    }
    Ok(1i128 << dim)
}

fn geom_value(g: &Geom) -> Result<Value, String> {
    let volume = volume_of(g.dim)?;
    let phase = Fraction::new(g.bars, volume)?;
    let mut m = BTreeMap::new();
    let put = |m: &mut BTreeMap<String, Value>, k: &str, v: Value| {
        m.insert(k.to_string(), v);
    };
    put(
        &mut m,
        "value",
        Value::Number(Fraction::from_i128(g.sign as i128 * g.bars)),
    );
    put(&mut m, "bars", Value::Number(Fraction::from_i128(g.bars)));
    put(&mut m, "sign", Value::Number(Fraction::from_i128(g.sign as i128)));
    put(&mut m, "dim", Value::Number(Fraction::from_i128(g.dim as i128)));
    put(&mut m, "volume", Value::Number(Fraction::from_i128(volume)));
    put(&mut m, "phase", Value::Number(phase));
    put(
        &mut m,
        "exact_cell",
        Value::Number(Fraction::from_i128(if g.bars == volume { 1 } else { 0 })),
    );
    Ok(Value::Struct("energy_geom".to_string(), m))
}

fn int_of(v: &Value, what: &str) -> Result<i128, String> {
    match v {
        Value::Number(n) => {
            if !n.is_integer() {
                return Err(format!(
                    "{what} requires an integer, got {}",
                    n.display_exact()
                ));
            }
            n.to_i128_exact()
                .ok_or_else(|| format!("{what} integer is out of supported i128 range"))
        }
        other => Err(format!("{what} requires an integer, got {}", other.type_name())),
    }
}

fn geom_of_int(n: i128) -> Result<Geom, String> {
    if n == i128::MIN {
        return Err("energy_of_int: integer magnitude overflows supported range".to_string());
    }
    let bars = n.abs();
    let dim = ceil_log2_u128(bars as u128);
    Ok(Geom {
        sign: if bars == 0 {
            0
        } else if n < 0 {
            -1
        } else {
            1
        },
        bars,
        dim,
    })
}

/// 接受几何结构体或整数（整数按最小胞腔几何提升）。
fn parse_geom(v: &Value, what: &str) -> Result<Geom, String> {
    match v {
        Value::Struct(name, fields) if name == "energy_geom" => {
            let bars = fields
                .get("bars")
                .ok_or_else(|| format!("{what}: energy_geom missing field \"bars\""))
                .and_then(|x| int_of(x, what))?;
            let sign = fields
                .get("sign")
                .ok_or_else(|| format!("{what}: energy_geom missing field \"sign\""))
                .and_then(|x| int_of(x, what))?;
            let dim = fields
                .get("dim")
                .ok_or_else(|| format!("{what}: energy_geom missing field \"dim\""))
                .and_then(|x| int_of(x, what))?;
            if bars < 0 {
                return Err(format!("{what}: energy_geom bars must be nonnegative, got {bars}"));
            }
            if sign != -1 && sign != 0 && sign != 1 {
                return Err(format!("{what}: energy_geom sign must be -1, 0 or 1, got {sign}"));
            }
            if bars == 0 && sign != 0 {
                return Err(format!("{what}: zero bars must have sign 0"));
            }
            if bars > 0 && sign == 0 {
                return Err(format!("{what}: nonzero bars must have nonzero sign"));
            }
            if dim < 0 {
                return Err(format!("{what}: energy_geom dim must be nonnegative, got {dim}"));
            }
            let dim = dim as u32;
            let volume = volume_of(dim)?;
            if bars > volume {
                return Err(format!(
                    "{what}: energy_geom bars={bars} exceeds cell volume 2^{dim}={volume}"
                ));
            }
            Ok(Geom {
                sign: sign as i8,
                bars,
                dim,
            })
        }
        Value::Number(_) => {
            let n = int_of(v, what)?;
            geom_of_int(n)
        }
        other => Err(format!(
            "{what} requires an energy_geom or integer, got {}",
            other.type_name()
        )),
    }
}

fn signed_value(g: &Geom) -> i128 {
    g.sign as i128 * g.bars
}

fn from_signed(v: i128, dim_hint: u32) -> Result<Geom, String> {
    if v == i128::MIN {
        return Err("energy geometry: signed value overflows supported range".to_string());
    }
    let bars = v.abs();
    let sign = if bars == 0 {
        0
    } else if v < 0 {
        -1
    } else {
        1
    };
    let need = ceil_log2_u128(bars as u128);
    let dim = if bars == 0 { 0 } else { dim_hint.max(need) };
    let volume = volume_of(dim)?;
    if bars > volume {
        return Err(format!(
            "energy geometry: bars={bars} does not fit cell volume 2^{dim}={volume}"
        ));
    }
    Ok(Geom { sign, bars, dim })
}

pub fn call(name: &str, args: Vec<Value>) -> Result<Value, String> {
    match name {
        "energy_of_int" => {
            expect_args(&args, 1, name)?;
            let n = int_of(&args[0], name)?;
            geom_value(&geom_of_int(n)?)
        }
        "energy_project" => {
            expect_args(&args, 1, name)?;
            let g = parse_geom(&args[0], name)?;
            Ok(Value::Number(Fraction::from_i128(signed_value(&g))))
        }
        "energy_bars" => {
            expect_args(&args, 1, name)?;
            let g = parse_geom(&args[0], name)?;
            Ok(Value::Number(Fraction::from_i128(g.bars)))
        }
        "energy_sign" => {
            expect_args(&args, 1, name)?;
            let g = parse_geom(&args[0], name)?;
            Ok(Value::Number(Fraction::from_i128(g.sign as i128)))
        }
        "energy_dim" => {
            expect_args(&args, 1, name)?;
            let g = parse_geom(&args[0], name)?;
            Ok(Value::Number(Fraction::from_i128(g.dim as i128)))
        }
        "energy_volume" => {
            expect_args(&args, 1, name)?;
            let g = parse_geom(&args[0], name)?;
            let v = volume_of(g.dim)?;
            Ok(Value::Number(Fraction::from_i128(v)))
        }
        "energy_phase" => {
            expect_args(&args, 1, name)?;
            let g = parse_geom(&args[0], name)?;
            let v = volume_of(g.dim)?;
            Ok(Value::Number(Fraction::new(g.bars, v)?))
        }
        "energy_add" | "energy_sub" => {
            expect_args(&args, 2, name)?;
            let a = parse_geom(&args[0], name)?;
            let b = parse_geom(&args[1], name)?;
            let vb = if name == "energy_add" {
                signed_value(&a).checked_add(signed_value(&b))
            } else {
                signed_value(&a).checked_sub(signed_value(&b))
            }
            .ok_or_else(|| format!("{name}: energy count overflow"))?;
            let hint = a.dim.max(b.dim);
            geom_value(&from_signed(vb, hint)?)
        }
        "energy_tensor" => {
            expect_args(&args, 2, name)?;
            let a = parse_geom(&args[0], name)?;
            let b = parse_geom(&args[1], name)?;
            let bars = a
                .bars
                .checked_mul(b.bars)
                .ok_or_else(|| format!("{name}: energy tensor product overflow"))?;
            let dim = a
                .dim
                .checked_add(b.dim)
                .ok_or_else(|| format!("{name}: tensor dimension overflow"))?;
            let vol = volume_of(dim)?;
            if bars > vol {
                return Err(format!(
                    "{name}: tensor bars={bars} exceeds tensor cell volume 2^{dim}={vol}"
                ));
            }
            let sign = if a.sign == 0 || b.sign == 0 {
                0
            } else {
                a.sign * b.sign
            };
            geom_value(&Geom { sign, bars, dim })
        }
        "energy_branch" => {
            expect_args(&args, 2, name)?;
            let g = parse_geom(&args[0], name)?;
            if g.sign < 0 {
                return Err(format!(
                    "{name}: cannot split a negative-orientation energy geometry"
                ));
            }
            let left = int_of(&args[1], name)?;
            if left < 0 || left > g.bars {
                return Err(format!(
                    "{name}: split left={left} must be in [0, bars={}]",
                    g.bars
                ));
            }
            let right = g.bars - left;
            let mk = |bars: i128| -> Result<Value, String> {
                geom_value(&Geom {
                    sign: if bars == 0 { 0 } else { 1 },
                    bars,
                    dim: g.dim,
                })
            };
            Ok(Value::array(vec![mk(left)?, mk(right)?]))
        }
        "energy_index_cost" => {
            expect_args(&args, 1, name)?;
            let bits = match &args[0] {
                Value::Struct(_, _) => {
                    let g = parse_geom(&args[0], name)?;
                    ceil_log2_u128(g.bars as u128)
                }
                Value::Number(_) => {
                    let n = int_of(&args[0], name)?;
                    ceil_log2_u128(n.unsigned_abs())
                }
                other => {
                    return Err(format!(
                        "{name} requires an integer or energy_geom, got {}",
                        other.type_name()
                    ))
                }
            };
            Ok(Value::Number(Fraction::from_i128(bits as i128)))
        }
        "energy_wire_cost" => {
            expect_args(&args, 2, name)?;
            let half_perimeter = match &args[0] {
                Value::Number(n) => n.clone(),
                other => {
                    return Err(format!(
                        "{name} half_perimeter must be a number, got {}",
                        other.type_name()
                    ))
                }
            };
            let bits: i128 = match &args[1] {
                Value::Struct(_, _) => {
                    let g = parse_geom(&args[1], name)?;
                    // 胞腔索引大小 d = volume = 2^dim，log2 d = dim 精确
                    g.dim as i128
                }
                Value::Number(_) => {
                    let n = int_of(&args[1], name)?;
                    ceil_log2_u128(n.unsigned_abs()) as i128
                }
                other => {
                    return Err(format!(
                        "{name} index must be an integer or energy_geom, got {}",
                        other.type_name()
                    ))
                }
            };
            let bits_frac = Fraction::from_i128(bits);
            Ok(Value::Number(half_perimeter * bits_frac))
        }
        _ => Err(format!("unknown energy builtin {name:?}")),
    }
}
