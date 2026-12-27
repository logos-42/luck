use std::fs;
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_luck")
}

#[test]
fn cli_capability_and_budget_enforcement() {
    let dir = std::env::temp_dir().join(format!("luck_caps_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let src = dir.join("hw.lk");
    fs::write(
        &src,
        "let h = hw_open(\"gravity-field-sim\")\nassert hw_write(h, \"setpoint\", 1/2) == 1\nassert hw_close(h) == 1\nprint \"ok\"\n",
    )
    .unwrap();

    // Strict check without a manifest must fail for a hardware program.
    let out = Command::new(bin())
        .args(["check", src.to_str().unwrap(), "--strict"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    assert!(String::from_utf8_lossy(&out.stderr).contains("luck.caps"));

    // Manifest without hw: runtime must deny the profile.
    let deny = dir.join("deny.caps");
    fs::write(&deny, "goal x\n").unwrap();
    let out = Command::new(bin())
        .args(["run", src.to_str().unwrap(), "--no-summary"])
        .env("LUCK_CAPS", &deny)
        .current_dir(&dir)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    assert!(String::from_utf8_lossy(&out.stderr).contains("capability denied"), "{:?}", out);

    // Budget too small: hw_open + hw_write + hw_close = 3 calls.
    let budget = dir.join("budget.caps");
    fs::write(&budget, "hw gravity-field-sim\nbudget hw_calls 2\n").unwrap();
    let out = Command::new(bin())
        .args(["run", src.to_str().unwrap(), "--no-summary"])
        .env("LUCK_CAPS", &budget)
        .current_dir(&dir)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    assert!(String::from_utf8_lossy(&out.stderr).contains("budget exceeded"), "{:?}", out);

    // A valid manifest passes strict check and run.
    let ok = dir.join("ok.caps");
    fs::write(&ok, "hw gravity-field-sim\nbudget hw_calls 10\n").unwrap();
    let out = Command::new(bin())
        .args(["check", src.to_str().unwrap(), "--effects", "--strict"])
        .env("LUCK_CAPS", &ok)
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "{:?}", out);
    let out = Command::new(bin())
        .args(["run", src.to_str().unwrap(), "--no-summary"])
        .env("LUCK_CAPS", &ok)
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "{:?}", out);
    assert!(String::from_utf8_lossy(&out.stdout).contains("ok"));
}
