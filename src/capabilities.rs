//! 能力清单与运行预算：硬件/持久 goal 访问的显式声明。
//!
//! 文件默认为 `luck.caps`，可用 `LUCK_CAPS` 覆盖。格式（空白分隔，`#` 注释）：
//!
//! ```text
//! hw gravity-field-sim
//! goal goal-sim-demo
//! budget hw_calls 1000
//! budget goal_steps 10000
//! ```
//!
//! 没有清单时保持旧行为；一旦清单存在，未列出的设备 profile / goal 名称会被拒绝。
//! `hw *` 或 `goal *` 表示通配；预算行是每次运行的上限。

use std::cell::RefCell;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CapabilityManifest {
    pub declared: bool,
    pub hw: Vec<String>,
    pub goal: Vec<String>,
    pub max_hw_calls: Option<u64>,
    pub max_goal_steps: Option<u64>,
}

impl CapabilityManifest {
    pub fn parse_text(text: &str) -> Result<Self, String> {
        let mut manifest = Self {
            declared: true,
            ..Self::default()
        };
        for (idx, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
                continue;
            }
            let parts: Vec<&str> = line.split_whitespace().collect();
            match parts[0] {
                "hw" => {
                    if parts.len() != 2 {
                        return Err(format!("capabilities: line {}: expected `hw <profile>`", idx + 1));
                    }
                    manifest.hw.push(parts[1].to_string());
                }
                "goal" => {
                    if parts.len() != 2 {
                        return Err(format!("capabilities: line {}: expected `goal <name>`", idx + 1));
                    }
                    manifest.goal.push(parts[1].to_string());
                }
                "budget" => {
                    if parts.len() != 3 {
                        return Err(format!(
                            "capabilities: line {}: expected `budget <hw_calls|goal_steps> <n>`",
                            idx + 1
                        ));
                    }
                    let n: u64 = parts[2]
                        .parse()
                        .map_err(|_| format!("capabilities: line {}: invalid budget number", idx + 1))?;
                    match parts[1] {
                        "hw_calls" => manifest.max_hw_calls = Some(n),
                        "goal_steps" => manifest.max_goal_steps = Some(n),
                        other => {
                            return Err(format!(
                                "capabilities: line {}: unknown budget {other:?}",
                                idx + 1
                            ))
                        }
                    }
                }
                other => {
                    return Err(format!(
                        "capabilities: line {}: unknown capability {other:?}",
                        idx + 1
                    ))
                }
            }
        }
        Ok(manifest)
    }

    fn allows(list: &[String], value: &str) -> bool {
        !list.is_empty() && list.iter().any(|item| item == "*" || item == value)
    }

    pub fn allows_hw(&self, profile: &str) -> bool {
        !self.declared || Self::allows(&self.hw, profile)
    }

    pub fn allows_goal(&self, name: &str) -> bool {
        !self.declared || Self::allows(&self.goal, name)
    }

    pub fn has_hw(&self) -> bool {
        !self.hw.is_empty()
    }

    pub fn has_goal(&self) -> bool {
        !self.goal.is_empty()
    }
}

pub fn load() -> Result<CapabilityManifest, String> {
    let path = std::env::var("LUCK_CAPS").unwrap_or_else(|_| "luck.caps".to_string());
    match std::fs::read_to_string(&path) {
        Ok(text) => CapabilityManifest::parse_text(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(CapabilityManifest::default()),
        Err(e) => Err(format!("capabilities: cannot read {path}: {e}")),
    }
}

pub fn check_hw(profile: &str) -> Result<(), String> {
    let manifest = load()?;
    if manifest.allows_hw(profile) {
        Ok(())
    } else {
        Err(format!(
            "capability denied: hardware profile {profile:?} is not declared in luck.caps"
        ))
    }
}

pub fn check_goal(name: &str) -> Result<(), String> {
    let manifest = load()?;
    if manifest.allows_goal(name) {
        Ok(())
    } else {
        Err(format!(
            "capability denied: goal {name:?} is not declared in luck.caps"
        ))
    }
}

#[derive(Default)]
struct Counters {
    hw_calls: u64,
    goal_steps: u64,
}

thread_local! {
    static COUNTERS: RefCell<Counters> = RefCell::new(Counters::default());
}

pub fn begin_run() {
    COUNTERS.with(|c| *c.borrow_mut() = Counters::default());
}

pub fn note_hw_call() -> Result<(), String> {
    let manifest = load()?;
    if let Some(max) = manifest.max_hw_calls {
        let over = COUNTERS.with(|c| {
            let mut c = c.borrow_mut();
            c.hw_calls = c.hw_calls.saturating_add(1);
            c.hw_calls > max
        });
        if over {
            return Err(format!("budget exceeded: hardware calls > {max}"));
        }
    }
    Ok(())
}

pub fn note_goal_step() -> Result<(), String> {
    let manifest = load()?;
    if let Some(max) = manifest.max_goal_steps {
        let over = COUNTERS.with(|c| {
            let mut c = c.borrow_mut();
            c.goal_steps = c.goal_steps.saturating_add(1);
            c.goal_steps > max
        });
        if over {
            return Err(format!("budget exceeded: goal steps > {max}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_capabilities_and_budgets() {
        let m = CapabilityManifest::parse_text(
            r#"
            # comment
            hw gravity-field-sim
            hw other-profile
            goal goal-sim-demo
            budget hw_calls 3
            budget goal_steps 7
            "#,
        )
        .unwrap();
        assert!(m.declared);
        assert!(m.allows_hw("gravity-field-sim"));
        assert!(!m.allows_hw("unknown"));
        assert!(m.allows_goal("goal-sim-demo"));
        assert!(!m.allows_goal("other"));
        assert_eq!(m.max_hw_calls, Some(3));
        assert_eq!(m.max_goal_steps, Some(7));

        let wildcard = CapabilityManifest::parse_text("hw *\ngoal *\n").unwrap();
        assert!(wildcard.allows_hw("anything"));
        assert!(wildcard.allows_goal("anything"));

        assert!(CapabilityManifest::parse_text("bogus x\n").is_err());
    }

    #[test]
    fn absent_manifest_keeps_legacy_behavior() {
        let m = CapabilityManifest::default();
        assert!(!m.declared);
        assert!(m.allows_hw("anything"));
        assert!(m.allows_goal("anything"));
    }
}
