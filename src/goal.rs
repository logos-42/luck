//! 持久 goal：控制层的最小目标状态与文件持久化合同。
//!
//! 一个 goal 记录目标值、容差、状态和步数，并原子写入
//! `lucky/goals/<name>.goal`。它是控制层的状态原语，不是物理结论，
//! 也不替代硬件安全包线。名称限制为 ASCII 字母/数字/`_`/`-`，避免路径穿越。

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::fraction::Fraction;
use crate::value::Value;

const VERSION: &str = "v1";
const GOAL_DIR: &str = "lucky/goals";
const MAX_NAME_LEN: usize = 64;

#[derive(Clone, Debug, PartialEq)]
struct Goal {
    name: String,
    target: Fraction,
    tolerance: Fraction,
    /// 0 = pending, 1 = achieved.
    status: u8,
    steps: u64,
}

#[derive(Default)]
struct State {
    next: u64,
    goals: BTreeMap<u64, Goal>,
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
        .ok_or_else(|| format!("{what} requires an integer goal handle"))?;
    if i <= 0 {
        return Err(format!("{what} requires a positive goal handle, got {i}"));
    }
    Ok(i as u64)
}

fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > MAX_NAME_LEN {
        return Err(format!(
            "goal: name must be 1..{MAX_NAME_LEN} ASCII characters"
        ));
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(format!(
            "goal: name {name:?} may only contain ASCII letters, digits, '_' and '-'"
        ));
    }
    Ok(())
}

fn ensure_dir(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("goal: cannot create {}: {e}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

fn goal_path(name: &str) -> Result<PathBuf, String> {
    validate_name(name)?;
    Ok(PathBuf::from(GOAL_DIR).join(format!("{name}.goal")))
}

fn validate_values(target: &Fraction, tolerance: &Fraction) -> Result<(), String> {
    if target.is_complex() || !target.is_real() {
        return Err("goal: target must be a real number".to_string());
    }
    if tolerance.is_complex() || !tolerance.is_real() {
        return Err("goal: tolerance must be a real number".to_string());
    }
    if tolerance.is_negative() {
        return Err("goal: tolerance must be non-negative".to_string());
    }
    Ok(())
}

fn render_goal(goal: &Goal) -> String {
    format!(
        "{VERSION}\t{}\t{}\t{}\t{}\t{}\n",
        goal.name,
        goal.target.render_literal(),
        goal.tolerance.render_literal(),
        goal.status,
        goal.steps
    )
}

fn save_goal(goal: &Goal) -> Result<(), String> {
    let dir = PathBuf::from(GOAL_DIR);
    ensure_dir(&dir)?;
    let path = dir.join(format!("{}.goal", goal.name));
    let tmp = dir.join(format!(".{}.tmp.{}", goal.name, std::process::id()));
    let body = render_goal(goal);
    {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts
            .open(&tmp)
            .map_err(|e| format!("goal: cannot write {}: {e}", tmp.display()))?;
        f.write_all(body.as_bytes())
            .map_err(|e| format!("goal: write failed: {e}"))?;
        f.sync_all()
            .map_err(|e| format!("goal: fsync failed: {e}"))?;
    }
    std::fs::rename(&tmp, &path).map_err(|e| format!("goal: rename failed: {e}"))
}

fn load_goal(name: &str) -> Result<Option<Goal>, String> {
    let path = goal_path(name)?;
    if !path.exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("goal: cannot read {}: {e}", path.display()))?;
    let line = text.lines().next().unwrap_or("");
    let parts: Vec<&str> = line.split('\t').collect();
    if parts.len() != 6 || parts[0] != VERSION {
        return Err(format!(
            "goal: malformed state file {} (expected {VERSION} with 6 fields)",
            path.display()
        ));
    }
    if parts[1] != name {
        return Err(format!("goal: state file name mismatch for {name:?}"));
    }
    let target = Fraction::parse(parts[2])
        .map_err(|e| format!("goal: invalid target in {}: {e}", path.display()))?;
    let tolerance = Fraction::parse(parts[3])
        .map_err(|e| format!("goal: invalid tolerance in {}: {e}", path.display()))?;
    validate_values(&target, &tolerance)?;
    let status: u8 = parts[4]
        .parse()
        .map_err(|_| format!("goal: invalid status in {}", path.display()))?;
    if status > 1 {
        return Err(format!("goal: invalid status {status} in {}", path.display()));
    }
    let steps: u64 = parts[5]
        .parse()
        .map_err(|_| format!("goal: invalid steps in {}", path.display()))?;
    Ok(Some(Goal {
        name: name.to_string(),
        target,
        tolerance,
        status,
        steps,
    }))
}

fn open(name: &str, target: Fraction, tolerance: Fraction) -> Result<Value, String> {
    crate::capabilities::check_goal(name)?;
    validate_name(name)?;
    validate_values(&target, &tolerance)?;
    let mut goal = load_goal(name)?.unwrap_or_else(|| Goal {
        name: name.to_string(),
        target: target.clone(),
        tolerance: tolerance.clone(),
        status: 0,
        steps: 0,
    });
    if goal.target != target || goal.tolerance != tolerance {
        goal.target = target;
        goal.tolerance = tolerance;
        goal.status = 0;
        goal.steps = 0;
    }
    save_goal(&goal)?;
    let id = STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.next += 1;
        let id = state.next;
        state.goals.insert(id, goal);
        id
    });
    Ok(Value::Number(Fraction::from_i128(id as i128)))
}

fn mutate_goal(
    handle: u64,
    f: impl FnOnce(&mut Goal) -> Result<(), String>,
) -> Result<Goal, String> {
    let goal: Goal = STATE.with(|state| -> Result<Goal, String> {
        let mut state = state.borrow_mut();
        let goal = state
            .goals
            .get_mut(&handle)
            .ok_or_else(|| format!("goal: unknown goal handle {handle}"))?;
        f(goal)?;
        Ok(goal.clone())
    })?;
    save_goal(&goal)?;
    Ok(goal)
}

fn set(handle: u64, target: Fraction, tolerance: Fraction) -> Result<Value, String> {
    validate_values(&target, &tolerance)?;
    mutate_goal(handle, |goal| {
        goal.target = target;
        goal.tolerance = tolerance;
        goal.status = 0;
        goal.steps = 0;
        Ok(())
    })?;
    Ok(Value::one())
}

fn reset(handle: u64) -> Result<Value, String> {
    mutate_goal(handle, |goal| {
        goal.status = 0;
        goal.steps = 0;
        Ok(())
    })?;
    Ok(Value::one())
}

fn step(handle: u64, value: Fraction) -> Result<Value, String> {
    crate::capabilities::note_goal_step()?;
    if value.is_complex() || !value.is_real() {
        return Err("goal: observed value must be a real number".to_string());
    }
    let goal = mutate_goal(handle, |goal| {
        goal.steps = goal
            .steps
            .checked_add(1)
            .ok_or_else(|| "goal: step counter overflow".to_string())?;
        let distance = value.clone() - goal.target.clone();
        let achieved = distance.abs() <= goal.tolerance;
        goal.status = if achieved { 1 } else { 0 };
        Ok(())
    })?;
    Ok(Value::Number(Fraction::from_i128(goal.status as i128)))
}

fn get(handle: u64, field: &str) -> Result<Value, String> {
    STATE.with(|state| {
        let state = state.borrow();
        let goal = state
            .goals
            .get(&handle)
            .ok_or_else(|| format!("goal: unknown goal handle {handle}"))?;
        match field {
            "name" => Ok(Value::string(goal.name.clone())),
            "target" => Ok(Value::Number(goal.target.clone())),
            "tolerance" => Ok(Value::Number(goal.tolerance.clone())),
            "status" => Ok(Value::Number(Fraction::from_i128(goal.status as i128))),
            "steps" => Ok(Value::Number(Fraction::from_i128(goal.steps as i128))),
            other => Err(format!(
                "goal: unknown field {other:?}; expected name, target, tolerance, status, or steps"
            )),
        }
    })
}

fn exists(name: &str) -> Result<Value, String> {
    crate::capabilities::check_goal(name)?;
    let path = goal_path(name)?;
    Ok(Value::bool(path.exists()))
}

fn close(handle: u64) -> Result<Value, String> {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        if state.goals.remove(&handle).is_none() {
            return Err(format!("goal: unknown goal handle {handle}"));
        }
        Ok(Value::one())
    })
}

fn save(handle: u64) -> Result<Value, String> {
    let goal = STATE.with(|state| {
        state
            .borrow()
            .goals
            .get(&handle)
            .cloned()
            .ok_or_else(|| format!("goal: unknown goal handle {handle}"))
    })?;
    save_goal(&goal)?;
    Ok(Value::one())
}

pub fn is_builtin(name: &str) -> bool {
    matches!(
        name,
        "goal_open"
            | "goal_set"
            | "goal_get"
            | "goal_step"
            | "goal_reset"
            | "goal_save"
            | "goal_exists"
            | "goal_close"
    )
}

/// 持久 goal 内建入口；任何失败都返回 `Err`，由调用方转成运行时错误。
pub fn call(name: &str, args: Vec<Value>) -> Result<Value, String> {
    match name {
        "goal_open" => {
            expect_args(&args, 3, name)?;
            open(
                string_arg(&args[0], name)?,
                number_arg(&args[1], name)?,
                number_arg(&args[2], name)?,
            )
        }
        "goal_set" => {
            expect_args(&args, 3, name)?;
            set(
                handle_arg(&args[0], name)?,
                number_arg(&args[1], name)?,
                number_arg(&args[2], name)?,
            )
        }
        "goal_get" => {
            expect_args(&args, 2, name)?;
            get(handle_arg(&args[0], name)?, string_arg(&args[1], name)?)
        }
        "goal_step" => {
            expect_args(&args, 2, name)?;
            step(handle_arg(&args[0], name)?, number_arg(&args[1], name)?)
        }
        "goal_reset" => {
            expect_args(&args, 1, name)?;
            reset(handle_arg(&args[0], name)?)
        }
        "goal_save" => {
            expect_args(&args, 1, name)?;
            save(handle_arg(&args[0], name)?)
        }
        "goal_exists" => {
            expect_args(&args, 1, name)?;
            exists(string_arg(&args[0], name)?)
        }
        "goal_close" => {
            expect_args(&args, 1, name)?;
            close(handle_arg(&args[0], name)?)
        }
        other => Err(format!("unknown goal builtin {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(suffix: &str) -> String {
        format!("unit_{}_{}", suffix, std::process::id())
    }

    #[test]
    fn goal_roundtrip_and_achievement() {
        let n = name("roundtrip");
        let _ = std::fs::remove_file(goal_path(&n).unwrap());
        let h = open(&n, Fraction::new(1, 2).unwrap(), Fraction::new(1, 10).unwrap()).unwrap();
        let handle = h.as_number().unwrap().to_i128_exact().unwrap() as u64;
        assert_eq!(step(handle, Fraction::new(1, 4).unwrap()).unwrap(), Value::zero());
        assert_eq!(step(handle, Fraction::new(3, 5).unwrap()).unwrap(), Value::one());
        assert_eq!(
            get(handle, "target").unwrap(),
            Value::Number(Fraction::new(1, 2).unwrap())
        );
        assert_eq!(get(handle, "status").unwrap(), Value::one());
        assert_eq!(get(handle, "steps").unwrap(), Value::Number(Fraction::from_i128(2)));
        assert_eq!(close(handle).unwrap(), Value::one());
        let _ = std::fs::remove_file(goal_path(&n).unwrap());
    }
}
