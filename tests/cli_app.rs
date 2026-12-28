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
fn cli_app_fmt_is_idempotent_and_guards_comments() {
    let dir = std::env::temp_dir().join(format!("luck_app_fmt_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("messy.lk");
    fs::write(
        &file,
        "# comment\napp \"Demo\" {\n    state x=1\n    screen \"home\" {\n   column {\n  text(\"hi\")\n     }\n  }\n}\n",
    )
    .unwrap();

    // --check 报告未格式化
    let out = Command::new(bin())
        .args(["app", "fmt", file.to_str().unwrap(), "--check"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{:?}", out);

    // 默认写 stdout，返回规范文本
    let out = Command::new(bin())
        .args(["app", "fmt", file.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "{:?}", out);
    let formatted = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(formatted.contains("  state x = 1"), "{formatted}");
    assert!(formatted.contains("      text(\"hi\")"), "{formatted}");
    assert!(formatted.ends_with("}\n"), "{formatted}");

    // 规范文本再喂回去，格式化结果不变（幂等），且能通过 app check
    let again = dir.join("again.lk");
    fs::write(&again, &formatted).unwrap();
    let out = Command::new(bin())
        .args(["app", "fmt", again.to_str().unwrap(), "--check"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{:?}", out);
    let out = Command::new(bin())
        .args(["app", "check", again.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "{:?}", out);

    // --write 遇到注释默认拒绝，--force 才覆盖
    let out = Command::new(bin())
        .args(["app", "fmt", file.to_str().unwrap(), "--write"])
        .output()
        .unwrap();
    assert!(!out.status.success(), "comment guard should refuse: {:?}", out);
    let out = Command::new(bin())
        .args(["app", "fmt", file.to_str().unwrap(), "--write", "--force"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{:?}", out);
    let written = fs::read_to_string(&file).unwrap();
    assert!(written.contains("  state x = 1"), "{written}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cli_app_examples_are_canonically_formatted() {
    for file in ["examples/app/todo.lk", "examples/app/notes.lk"] {
        let out = Command::new(bin())
            .args(["app", "fmt", file, "--check"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{file} is not canonically formatted: {:?}", out);
    }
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
