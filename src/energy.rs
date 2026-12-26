//! 整数作为几何能量投影的精确内建层（全息尺度几何口径，参考 P-NP）。
//!
//! 口径（与 README 的读出层边界一致：这是精确代数读出层，不是硬件控制器）：
//! - P-NP 离散几何（`Pnp/DiscreteGeometry.lean`）：格点胞腔有尺度
//!   `dim = k = eiCountCap`（自由比特数 / 观测半径层数），体积
//!   `volume = 2^k`，能量 `E = 解的个数 = 条数`，相位（密度）
//!   `p = E / volume`，恒有 `volume * phase = energy`。
//! - 全息尺度几何的成本是**边界比特数 / 尺度层数**，不是欧氏距离：
//!   分隔集 `vs` 的边界构型有 `2^|S|` 个，索引成本 `indexCost = |S|`
//!   （`indexCost_boundary_card : card (SeparatorBoundary vs) = 2 ^ indexCost vs`）；
//!   共享索引分解的单位表下理由 `WireIndexRankBoundary` 给出 `d ≥ |A|`，
//!   对边界表 `d ≥ 2^|S|`，即 `log2 d ≥ |S|` = 尺度比特成本（这里尺度比特数
//!   就是 `dim`，因为胞腔体积 `volume = 2^dim` 精确给出 `log2 volume = dim`）。
//! - 尺度几何定律：
//!   * 事件面劈分（`EventGeometry.measure_cut`）：`E = E_left + E_right`；
//!   * 不相交块张量积（`PhaseFactorization`）：能量相乘、尺度相加、相位相乘；
//!   * 块切（`DiscreteGeometry`）：降 m 维、体积除以 `2^m`；密度（相位）均匀/平坦时
//!     保持相位的整数条数几何才可切（否则显式报错，不伪造有理条数）；
//!   * 共享边界并合的尺度成本：两块边界比特 `da + db` 共享 `s` 比特时成本
//!     `da + db - s`（共享比特只计一次；对应 P-NP 分隔集把两侧边界识别成
//!     同一组 `|S|` 比特）。
//! - 整数 = 几何能量的投影：任意整数 `n` 实现为带方向符号的 `|n|` 条单位能量，
//!   `energy_of_int(n)` 取最小胞腔尺度 `dim = ceil_log2|n|`，
//!   `energy_project(g)` 把它投影回整数 `sign * bars`。

use std::collections::BTreeMap;

use crate::fraction::Fraction;
use crate::value::Value;

const MAX_DIM: u32 = 120;

/// 本模块负责的内建函数固定参数个数。
pub fn arity(name: &str) -> Option<usize> {
    match name {
        "energy_of_int" | "energy_project" | "energy_bars" | "energy_phase" | "energy_dim"
        | "energy_volume" | "energy_sign" | "energy_index_cost" | "energy_scale"
        | "energy_boundary_cost" | "energy_boundary_states" => Some(1),
        "energy_add" | "energy_sub" | "energy_tensor" | "energy_branch" | "energy_block_cut" => {
            Some(2)
        }
        "energy_compose_cost" => Some(3),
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
    /// 全息尺度 k：volume = 2^k = 边界构型数/索引大小（比特成本即 k）。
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
    let mut put = |k: &str, v: Value| {
        m.insert(k.to_string(), v);
    };
    put(
        "value",
        Value::Number(Fraction::from_i128(g.sign as i128 * g.bars)),
    );
    put("bars", Value::Number(Fraction::from_i128(g.bars)));
    put("sign", Value::Number(Fraction::from_i128(g.sign as i128)));
    put("dim", Value::Number(Fraction::from_i128(g.dim as i128)));
    put("volume", Value::Number(Fraction::from_i128(volume)));
    put("phase", Value::Number(phase));
    put(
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
        other => Err(format!(
            "{what} requires an integer, got {}",
            other.type_name()
        )),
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

/// 接受几何结构体或整数（整数按最小尺度胞腔几何提升）。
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
                return Err(format!(
                    "{what}: energy_geom bars must be nonnegative, got {bars}"
                ));
            }
            if sign != -1 && sign != 0 && sign != 1 {
                return Err(format!(
                    "{what}: energy_geom sign must be -1, 0 or 1, got {sign}"
                ));
            }
            if bars == 0 && sign != 0 {
                return Err(format!("{what}: zero bars must have sign 0"));
            }
            if bars > 0 && sign == 0 {
                return Err(format!("{what}: nonzero bars must have nonzero sign"));
            }
            if dim < 0 {
                return Err(format!(
                    "{what}: energy_geom dim must be nonnegative, got {dim}"
                ));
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

/// 尺度比特（全息边界成本）：几何用胞腔尺度 dim（= log2 volume 精确）；
/// 整数用最小尺度 ceil_log2|n|。绝不使用欧氏距离/半周长。
fn scale_bits_of(v: &Value, what: &str) -> Result<i128, String> {
    match v {
        Value::Struct(_, _) => Ok(parse_geom(v, what)?.dim as i128),
        Value::Number(_) => {
            let n = int_of(v, what)?;
            Ok(ceil_log2_u128(n.unsigned_abs()) as i128)
        }
        other => Err(format!(
            "{what} requires an integer or energy_geom, got {}",
            other.type_name()
        )),
    }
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
        "energy_dim" | "energy_scale" | "energy_boundary_cost" => {
            expect_args(&args, 1, name)?;
            let g = parse_geom(&args[0], name)?;
            Ok(Value::Number(Fraction::from_i128(g.dim as i128)))
        }
        "energy_volume" | "energy_boundary_states" => {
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
                .ok_or_else(|| format!("{name}: tensor scale overflow"))?;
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
        "energy_block_cut" => {
            expect_args(&args, 2, name)?;
            let g = parse_geom(&args[0], name)?;
            let m = int_of(&args[1], name)?;
            if m < 0 || m > g.dim as i128 {
                return Err(format!(
                    "{name}: cut m={m} must be in [0, dim={}]",
                    g.dim
                ));
            }
            let m = m as u32;
            let new_dim = g.dim - m;
            let factor = 1i128 << m;
            if g.bars % factor != 0 {
                return Err(format!(
                    "{name}: bars={} not divisible by 2^{m}; non-flat density cannot be block-cut while keeping integer energy",
                    g.bars
                ));
            }
            let bars = g.bars / factor;
            let sign = if bars == 0 { 0 } else { g.sign };
            geom_value(&Geom {
                sign,
                bars,
                dim: new_dim,
            })
        }
        "energy_index_cost" => {
            expect_args(&args, 1, name)?;
            let bits = scale_bits_of(&args[0], name)?;
            Ok(Value::Number(Fraction::from_i128(bits)))
        }
        "energy_compose_cost" => {
            expect_args(&args, 3, name)?;
            let da = scale_bits_of(&args[0], name)?;
            let db = scale_bits_of(&args[1], name)?;
            let shared = int_of(&args[2], "energy_compose_cost shared_bits")?;
            if shared < 0 || shared > da.min(db) {
                return Err(format!(
                    "{name}: shared_bits={shared} must be in [0, min(bits_a={da}, bits_b={db})]"
                ));
            }
            Ok(Value::Number(Fraction::from_i128(da + db - shared)))
        }
        _ => Err(format!("unknown energy builtin {name:?}")),
    }
}
