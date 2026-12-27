use std::fs;
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_luck")
}

#[test]
fn cli_app_new_and_build() {
    let dir = std::env::temp_dir().join(format!("luck_app_cli_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let out = Command::new(bin())
        .args(["app", "new", "demo"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "{:?}", out);
    assert!(dir.join("demo/app.lk").exists());

    let out = Command::new(bin())
        .args(["app", "build", "demo/app.lk", "--out", "demo/dist"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "{:?}", out);
    let html = fs::read_to_string(dir.join("demo/dist/index.html")).unwrap();
    assert!(html.contains("<div id=\"app\"></div>"));
    assert!(html.contains("Luck App") || html.contains("demo"));
    assert!(html.contains("const __screens"));
}
