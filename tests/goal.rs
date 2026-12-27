use luck::effects::{analyze_program, PERSIST};
use luck::*;

fn goal_file(name: &str) -> std::path::PathBuf {
    std::path::Path::new("lucky").join("goals").join(format!("{name}.goal"))
}

#[test]
fn persistent_goal_contract_and_state_transitions() {
    let name = format!("test_goal_{}", std::process::id());
    let src = format!(
        r#"
        let g = goal_open("{name}", 1/2, 1/10)
        assert goal_exists("{name}") == 1
        assert goal_get(g, "target") == 1/2
        assert goal_get(g, "tolerance") == 1/10
        assert goal_get(g, "status") == 0
        assert goal_step(g, 1/4) == 0
        assert goal_get(g, "steps") == 1
        assert goal_step(g, 3/5) == 1
        assert goal_get(g, "status") == 1
        assert goal_reset(g) == 1
        assert goal_get(g, "status") == 0
        assert goal_get(g, "steps") == 0
        assert goal_set(g, 3/4, 1/20) == 1
        assert goal_get(g, "target") == 3/4
        assert goal_get(g, "tolerance") == 1/20
        assert goal_close(g) == 1
        "#,
    );
    let _ = std::fs::remove_file(goal_file(&name));
    run_source(&src).expect("goal contract should run");
    let path = goal_file(&name);
    assert!(path.exists(), "goal file {} missing", path.display());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "goal state file must be private");
    }
    let _ = std::fs::remove_file(&path);
}

#[test]
fn persistent_goal_survives_process_boundary() {
    let name = format!("test_goal_persist_{}", std::process::id());
    let _ = std::fs::remove_file(goal_file(&name));
    let first = format!(
        r#"
        let g = goal_open("{name}", 1/2, 1/10)
        assert goal_step(g, 3/5) == 1
        assert goal_save(g) == 1
        assert goal_close(g) == 1
        "#
    );
    run_source(&first).expect("first run should run");
    let second = format!(
        r#"
        let g = goal_open("{name}", 1/2, 1/10)
        assert goal_get(g, "status") == 1
        assert goal_get(g, "steps") == 1
        assert goal_close(g) == 1
        "#
    );
    run_source(&second).expect("second run should load the persisted goal");
    let _ = std::fs::remove_file(goal_file(&name));
}

#[test]
fn persistent_goal_rejects_path_traversal_and_bad_values() {
    let err = run_source(r#"let g = goal_open("../escape", 0, 0)"#)
        .unwrap_err()
        .to_string();
    assert!(err.contains("may only contain"), "{err}");

    let name = format!("test_goal_bad_{}", std::process::id());
    let src = format!(
        r#"
        let g = goal_open("{name}", 0, -1)
        "#
    );
    let err = run_source(&src).unwrap_err().to_string();
    assert!(err.contains("tolerance must be non-negative"), "{err}");

    let src = format!(
        r#"
        let g = goal_open("{name}", 0, 1)
        assert goal_get(g, "missing") == 0
        "#
    );
    let err = run_source(&src).unwrap_err().to_string();
    assert!(err.contains("unknown field"), "{err}");
    let _ = std::fs::remove_file(goal_file(&name));
}

#[test]
fn goal_builtins_report_persistent_effect() {
    let name = format!("test_goal_effect_{}", std::process::id());
    let src = format!(
        r#"
        let g = goal_open("{name}", 0, 1)
        let a = goal_step(g, 0)
        let b = goal_close(g)
        assert a + b == 2
        "#
    );
    let program = parse_source(&src).unwrap();
    let report = analyze_program(&program);
    assert_ne!(
        report.program.bits() & PERSIST,
        0,
        "goal builtins must carry the PERSIST effect; effects={}",
        report.program.bits()
    );
    let _ = std::fs::remove_file(goal_file(&name));
}
