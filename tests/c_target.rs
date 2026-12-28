use std::fs;
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_luck")
}

fn cc_available() -> bool {
    Command::new("cc")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn tmp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("luck_ctarget_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Phase 2 验收：同一份程序在 VM 模拟器与嵌入式 C 目标（定点 Q32.32）上
/// 输出必须逐字节相同。
#[test]
fn c_target_matches_vm_on_hw_sim_and_control_probe() {
    if !cc_available() {
        eprintln!("skipping C target differential test: no `cc` on PATH");
        return;
    }
    let dir = tmp_dir("diff");
    for prog in ["examples/hw_sim.lk", "examples/c_target_control.lk"] {
        let vm = Command::new(bin())
            .args(["run", prog, "--no-summary"])
            .output()
            .unwrap();
        assert!(vm.status.success(), "vm run failed for {prog}: {:?}", vm);

        let stem = std::path::Path::new(prog).file_stem().unwrap().to_string_lossy().to_string();
        let c_path = dir.join(format!("{stem}.c"));
        let exe_path = dir.join(&stem);
        let out = Command::new(bin())
            .args([
                "compile",
                prog,
                "--target",
                "c",
                "--no-cache",
                "-o",
                c_path.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(out.status.success(), "c compile failed for {prog}: {:?}", out);

        let cc = Command::new("cc")
            .args(["-O2", "-std=c99", "-o", exe_path.to_str().unwrap(), c_path.to_str().unwrap()])
            .output()
            .unwrap();
        assert!(cc.status.success(), "cc failed for {prog}: {:?}", cc);

        let run = Command::new(&exe_path).output().unwrap();
        assert!(run.status.success(), "c target failed for {prog}: {:?}", run);
        assert_eq!(
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&vm.stdout),
            "outputs differ for {prog}"
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

/// 不支持的构造必须是显式编译错误，而不是静默降级成「能编译但不正确」。
#[test]
fn c_target_rejects_unsupported_constructs() {
    let dir = tmp_dir("reject");
    let cases: [(&str, &str); 2] = [
        ("goal", "let g = goal_open(\"demo\", 1, 1)\nassert goal_close(g) == 1\n"),
        ("physics", "field f = [1, 2]\nregion r = {0, 1}\nflatten f\n"),
    ];
    for (name, src) in cases {
        let file = dir.join(format!("{name}.lk"));
        fs::write(&file, src).unwrap();
        let c_path = dir.join(format!("{name}.c"));
        let out = Command::new(bin())
            .args([
                "compile",
                file.to_str().unwrap(),
                "--target",
                "c",
                "--no-cache",
                "-o",
                c_path.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(
            !out.status.success(),
            "{name}: expected the C target to reject the program, got success"
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("c backend") || stderr.contains("error:"),
            "{name}: unexpected error text: {stderr}"
        );
    }
    let _ = fs::remove_dir_all(&dir);
}
