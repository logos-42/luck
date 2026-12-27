// Conformance suite entry: runs conformance/cases through VM, ASM, native
// typed backend and the self-hosted compiler via scripts/conformance.sh.
use std::process::Command;

#[test]
fn conformance_all_backends() {
    let bin = env!("CARGO_BIN_EXE_luck");
    let root = env!("CARGO_MANIFEST_DIR");
    let script = format!("{root}/scripts/conformance.sh");
    let out = Command::new("sh")
        .arg(&script)
        .env("LUCK_BIN", bin)
        .output()
        .expect("spawn conformance.sh");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "conformance failed\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}"
    );
}
