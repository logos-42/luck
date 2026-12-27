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
    assert!(html.contains("<script src=\"./app.js\" defer></script>"));
    assert!(html.contains("Content-Security-Policy"));
    assert!(dir.join("demo/dist/app.js").exists());
    assert!(dir.join("demo/dist/sw.js").exists());
    assert!(dir.join("demo/dist/manifest.webmanifest").exists());
    assert!(dir.join("demo/dist/icon-192.png").exists());
    let js = fs::read_to_string(dir.join("demo/dist/app.js")).unwrap();
    assert!(js.contains("const __screens"));
    assert!(js.contains("async function add"));
}

#[test]
fn cli_app_check_validates() {
    let out = Command::new(bin())
        .args(["app", "check", "examples/app/todo.lk", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{:?}", out);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"ok\":true"), "{stdout}");
    assert!(stdout.contains("\"screens\":2"), "{stdout}");
}
