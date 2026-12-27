use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;

fn lcg(state: &mut u64) -> u64 {
    *state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    *state
}

#[test]
fn parser_never_panics_on_random_input() {
    let alphabet: Vec<char> = "abc012 \t\n#/\"'=+-*/()[]{}<>!,.:;\\".chars().collect();
    let mut st = 0x1234_5678_9abc_def0u64;
    for _ in 0..300 {
        let n = (lcg(&mut st) % 160) as usize;
        let mut s = String::new();
        for _ in 0..n {
            let idx = (lcg(&mut st) as usize) % alphabet.len();
            s.push(alphabet[idx]);
        }
        // Parse may succeed or fail; it must never panic or loop forever.
        let _ = luck::parse_source(&s);
    }
}

#[test]
fn cache_mac_key_modes_and_corrupt_recovery() {
    let bin = env!("CARGO_BIN_EXE_luck");
    let root = env!("CARGO_MANIFEST_DIR");
    let dir: PathBuf = std::env::temp_dir().join(format!("luck_cache_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let src = dir.join("tiny.lk");
    fs::write(&src, "let a = 1 + 2\nprint a\n").unwrap();
    let out1 = dir.join("out1.lasm");
    let out2 = dir.join("out2.lasm");
    let run = |out: &PathBuf| {
        Command::new(bin)
            .arg("run")
            .arg(format!("{root}/examples/selfhost/luckc.lk"))
            .arg("--no-summary")
            .current_dir(&dir)
            .env("LUCK_CACHE", "1")
            .env("LUCK_SRC", &src)
            .env("LUCK_OUT", out)
            .output()
            .expect("run luckc")
    };
    let r1 = run(&out1);
    assert!(r1.status.success(), "run1 failed: {:?}", String::from_utf8_lossy(&r1.stderr));
    let key = dir.join("lucky/.cache_key");
    assert!(key.is_file(), "cache key missing");
    assert_eq!(fs::metadata(&key).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(fs::metadata(dir.join("lucky")).unwrap().permissions().mode() & 0o777, 0o700);
    let mut cache_file: Option<PathBuf> = None;
    for ent in fs::read_dir(dir.join("lucky")).unwrap() {
        let p = ent.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        if name.starts_with("hull_v3_") && name.ends_with(".lasm") {
            assert_eq!(fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600, "{name}");
            cache_file = Some(p);
        }
    }
    let cache_file = cache_file.expect("no hull_v3 cache file");
    // Corrupt the cache: MAC/length checks must reject it and rebuild.
    fs::write(&cache_file, "GARBAGE").unwrap();
    let r2 = run(&out2);
    assert!(r2.status.success(), "run2 failed: {:?}", String::from_utf8_lossy(&r2.stderr));
    let a = fs::read(&out1).unwrap();
    let b = fs::read(&out2).unwrap();
    assert_eq!(a, b, "corrupted cache did not recover to identical output");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cache_key_keeps_phase_not_only_frequency() {
    // P-NP ScaleQuotientSphere: zero scale distance / same frequency is NOT same point.
    // Cache identity must include the phase/order bit, not only token frequency.
    let src = r#"
let a = token_cache_key(["let", "a", "=", "1", "let", "b", "=", "2"], [0, 0, 0, 1, 0, 0, 0, 1])
let b = token_cache_key(["let", "b", "=", "2", "let", "a", "=", "1"], [0, 0, 0, 1, 0, 0, 0, 1])
let c = token_cache_key(["let", "a", "=", "1", "let", "b", "=", "2"], [0, 0, 0, 1, 0, 0, 0, 1])
assert a != b
assert a == c
"#;
    let program = luck::parse_source(src).unwrap();
    let analysis = luck::analyzer::analyze(&program);
    assert!(analysis.errors.is_empty(), "{:?}", analysis.errors);
    luck::run_program(&program, &analysis).expect("token cache keys must be phase sensitive");
}
