use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> &'static str { env!("CARGO_BIN_EXE_luck") }

fn compile(dir: &Path, file: &Path, out: &Path, extra: &[&str]) -> std::process::Output {
    let mut c = Command::new(bin());
    c.arg("compile").arg(file).arg("-o").arg(out).current_dir(dir);
    for e in extra { c.arg(e); }
    c.output().expect("run luck compile")
}

fn cli_cache_files(dir: &Path) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(rd) = fs::read_dir(dir.join("lucky")) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("cli_v1_") && n.ends_with(".lasm") { v.push(e.path()); }
        }
    }
    v
}

#[test]
fn cli_compile_cache_hit_comment_edit_and_recovery() {
    let dir = std::env::temp_dir().join(format!("luck_cli_cache_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let src = dir.join("prog.lk");
    fs::write(&src, "let a = 1 + 2\nprint a\n").unwrap();
    let out1 = dir.join("o1.lasm");
    let r1 = compile(&dir, &src, &out1, &[]);
    assert!(r1.status.success(), "{}", String::from_utf8_lossy(&r1.stderr));
    let c1 = cli_cache_files(&dir);
    assert_eq!(c1.len(), 1, "expected one cli cache file");
    assert_eq!(fs::metadata(&c1[0]).unwrap().permissions().mode() & 0o777, 0o600);
    let key = dir.join("lucky/.cache_key");
    assert_eq!(fs::metadata(&key).unwrap().permissions().mode() & 0o777, 0o600);

    let out2 = dir.join("o2.lasm");
    let r2 = compile(&dir, &src, &out2, &[]);
    assert!(r2.status.success());
    assert_eq!(fs::read(&out1).unwrap(), fs::read(&out2).unwrap());

    // Comment/whitespace-only edit must hit the same normalized cache entry.
    fs::write(&src, "# changed comment\n\nlet a = 1 + 2   # inline\nprint a\n").unwrap();
    let out3 = dir.join("o3.lasm");
    let r3 = compile(&dir, &src, &out3, &[]);
    assert!(r3.status.success());
    assert_eq!(fs::read(&out1).unwrap(), fs::read(&out3).unwrap());
    assert_eq!(cli_cache_files(&dir).len(), 1, "comment edit should not create new cache entry");

    // Code edit must miss and create a second cache entry.
    fs::write(&src, "let a = 2 + 2\nprint a\n").unwrap();
    let out4 = dir.join("o4.lasm");
    let r4 = compile(&dir, &src, &out4, &[]);
    assert!(r4.status.success());
    assert_ne!(fs::read(&out1).unwrap(), fs::read(&out4).unwrap());
    let c2 = cli_cache_files(&dir);
    assert_eq!(c2.len(), 2, "code edit should create a new cache entry");

    // Corrupt every cli cache file: validation must reject and rebuild.
    for p in &c2 { fs::write(p, "GARBAGE").unwrap(); }
    let out5 = dir.join("o5.lasm");
    let r5 = compile(&dir, &src, &out5, &[]);
    assert!(r5.status.success(), "{}", String::from_utf8_lossy(&r5.stderr));
    assert_eq!(fs::read(&out4).unwrap(), fs::read(&out5).unwrap());

    // --no-cache must not touch cache in a fresh dir; --stats still works.
    let dir2 = dir.join("nocache");
    fs::create_dir_all(&dir2).unwrap();
    let src2 = dir2.join("p.lk");
    fs::write(&src2, "let x = 3\nprint x\n").unwrap();
    let rr = compile(&dir2, &src2, &dir2.join("p.lasm"), &["--no-cache"]);
    assert!(rr.status.success());
    assert!(cli_cache_files(&dir2).is_empty());
    let rs = compile(&dir2, &src2, &dir2.join("p.lasm"), &["--stats"]);
    assert!(rs.status.success());
    assert!(String::from_utf8_lossy(&rs.stdout).contains("\"verified\": true"));
    let _ = fs::remove_dir_all(&dir);
}
