//! 实验性硬件/软件 ABI 的第一层：确定性的引力场模拟器。
//!
//! 这一层只提供「设备句柄 + 安全包线 + 确定性步进」的最小合同，用于验证
//! Luck 程序如何描述和约束一个外部设备。它不是物理仿真，也不驱动真实硬件；
//! 真实 MCU/FPGA/仪器后端应在后续里程碑中实现同一 ABI，并保留这里的安全语义。

use std::cell::RefCell;
use std::collections::BTreeMap;

use crate::fraction::Fraction;
use crate::value::Value;

const PROFILE: &str = "gravity-field-sim";
const MAX_SETPOINT: i128 = 1;

#[derive(Clone, Debug)]
struct Device {
    field: Fraction,
    setpoint: Fraction,
    saturated: bool,
}

impl Default for Device {
    fn default() -> Self {
        Self {
            field: Fraction::zero(),
            setpoint: Fraction::zero(),
            saturated: false,
        }
    }
}

#[derive(Default)]
struct State {
    next: u64,
    devices: BTreeMap<u64, Device>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn expect_args(args: &[Value], n: usize, name: &str) -> Result<(), String> {
    if args.len() != n {
        Err(format!("builtin {name} expects {n} argument(s), got {}", args.len()))
    } else {
        Ok(())
    }
}

fn string_arg<'a>(v: &'a Value, what: &str) -> Result<&'a str, String> {
    match v {
        Value::String(s) => Ok(s.as_str()),
        other => Err(format!("{what} requires a string, got {}", other.type_name())),
    }
}

fn number_arg(v: &Value, what: &str) -> Result<Fraction, String> {
    match v {
        Value::Number(n) => Ok(n.clone()),
        other => Err(format!("{what} requires a number, got {}", other.type_name())),
    }
}

fn handle_arg(v: &Value, what: &str) -> Result<u64, String> {
    let n = number_arg(v, what)?;
    let i = n
        .to_i128_exact()
        .ok_or_else(|| format!("{what} requires an integer device handle"))?;
    if i <= 0 {
        return Err(format!("{what} requires a positive device handle, got {i}"));
    }
    Ok(i as u64)
}

fn with_device<R>(handle: u64, f: impl FnOnce(&mut Device) -> Result<R, String>) -> Result<R, String> {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let device = state
            .devices
            .get_mut(&handle)
            .ok_or_else(|| format!("hardware: unknown device handle {handle}"))?;
        f(device)
    })
}

fn open(profile: &str) -> Result<Value, String> {
    if profile != PROFILE {
        return Err(format!(
            "hardware: unknown device profile {profile:?}; this build only provides {PROFILE:?}"
        ));
    }
    let id = STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.next += 1;
        let id = state.next;
        state.devices.insert(id, Device::default());
        id
    });
    Ok(Value::Number(Fraction::from_i128(id as i128)))
}

fn write(handle: u64, channel: &str, value: Fraction) -> Result<Value, String> {
    if channel != "setpoint" {
        return Err(format!(
            "hardware: device channel {channel:?} is read-only or unknown; writable channel is \"setpoint\""
        ));
    }
    if value.is_complex() || !value.is_real() {
        return Err("hardware: setpoint must be a real number".to_string());
    }
    let limit = Fraction::from_i128(MAX_SETPOINT);
    if value.abs() > limit {
        return Err(format!(
            "hardware safety: setpoint {} is outside the allowed envelope [-1, 1]",
            value.display_exact()
        ));
    }
    with_device(handle, |device| {
        device.setpoint = value;
        Ok(Value::one())
    })
}

fn read(handle: u64, channel: &str) -> Result<Value, String> {
    with_device(handle, |device| match channel {
        "field" => Ok(Value::Number(device.field.clone())),
        "setpoint" => Ok(Value::Number(device.setpoint.clone())),
        "saturated" => Ok(Value::bool(device.saturated)),
        other => Err(format!(
            "hardware: unknown read channel {other:?}; expected field, setpoint, or saturated"
        )),
    })
}

fn step(handle: u64, dt: Fraction) -> Result<Value, String> {
    if dt.is_complex() || !dt.is_real() {
        return Err("hardware: dt must be a real number".to_string());
    }
    let one = Fraction::one();
    if dt <= Fraction::zero() || dt > one {
        return Err(format!(
            "hardware safety: dt must be in (0, 1], got {}",
            dt.display_exact()
        ));
    }
    with_device(handle, |device| {
        let alpha = if dt > one { one.clone() } else { dt.clone() };
        let delta = device.setpoint.clone() - device.field.clone();
        let next = device.field.clone() + delta * alpha;
        if next.abs() > one {
            device.field = if next.is_negative() { -one.clone() } else { one.clone() };
            device.saturated = true;
        } else {
            device.field = next;
        }
        Ok(Value::Number(device.field.clone()))
    })
}

fn close(handle: u64) -> Result<Value, String> {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        if state.devices.remove(&handle).is_none() {
            return Err(format!("hardware: unknown device handle {handle}"));
        }
        Ok(Value::one())
    })
}

pub fn is_builtin(name: &str) -> bool {
    matches!(name, "hw_open" | "hw_close" | "hw_read" | "hw_write" | "hw_step")
}

/// 硬件 ABI 内建函数入口。所有失败都返回 `Err`，由调用方转成运行时错误（fail-closed）。
pub fn call(name: &str, args: Vec<Value>) -> Result<Value, String> {
    match name {
        "hw_open" => {
            expect_args(&args, 1, name)?;
            open(string_arg(&args[0], name)?)
        }
        "hw_close" => {
            expect_args(&args, 1, name)?;
            close(handle_arg(&args[0], name)?)
        }
        "hw_read" => {
            expect_args(&args, 2, name)?;
            read(handle_arg(&args[0], name)?, string_arg(&args[1], name)?)
        }
        "hw_write" => {
            expect_args(&args, 3, name)?;
            write(
                handle_arg(&args[0], name)?,
                string_arg(&args[1], name)?,
                number_arg(&args[2], name)?,
            )
        }
        "hw_step" => {
            expect_args(&args, 2, name)?;
            step(handle_arg(&args[0], name)?, number_arg(&args[1], name)?)
        }
        other => Err(format!("unknown hardware builtin {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn num(n: i128) -> Value {
        Value::Number(Fraction::from_i128(n))
    }

    #[test]
    fn simulator_is_deterministic_with_zero_noise() {
        let h = call("hw_open", vec![Value::string(PROFILE)]).unwrap();
        let handle = h.as_number().unwrap().to_i128_exact().unwrap() as u64;
        assert_eq!(call("hw_read", vec![h.clone(), Value::string("field")]).unwrap(), num(0));
        assert_eq!(
            call("hw_write", vec![h.clone(), Value::string("setpoint"), num(1)]).unwrap(),
            num(1)
        );
        assert_eq!(
            call("hw_step", vec![h.clone(), Value::Number(Fraction::new(1, 2).unwrap())]).unwrap(),
            Value::Number(Fraction::new(1, 2).unwrap())
        );
        assert_eq!(call("hw_close", vec![h]).unwrap(), num(1));
        assert!(!STATE.with(|s| s.borrow().devices.contains_key(&handle)));
    }

    #[test]
    fn safety_envelope_rejects_out_of_range_setpoint() {
        let h = call("hw_open", vec![Value::string(PROFILE)]).unwrap();
        let err = call("hw_write", vec![h.clone(), Value::string("setpoint"), num(2)]).unwrap_err();
        assert!(err.contains("outside the allowed envelope"), "{err}");
        let err = call("hw_step", vec![h.clone(), num(0)]).unwrap_err();
        assert!(err.contains("dt must be in (0, 1]"), "{err}");
        let _ = call("hw_close", vec![h]);
    }
}
