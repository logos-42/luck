use luck::effects::{analyze_program, HARDWARE};
use luck::*;

#[test]
fn hardware_simulator_contract_through_language() {
    let res = run_source(
        r#"
        let h = hw_open("gravity-field-sim")
        assert h >= 1
        assert hw_write(h, "setpoint", 1/2) == 1
        assert hw_step(h, 1/2) == 1/4
        assert hw_read(h, "field") == 1/4
        assert hw_read(h, "saturated") == 0
        assert hw_step(h, 1) == 1/2
        assert hw_read(h, "setpoint") == 1/2
        assert hw_close(h) == 1
        "#,
    )
    .expect("hardware simulator program should run");
    assert!(res.outputs.is_empty());
}

#[test]
fn hardware_safety_and_lifecycle_errors() {
    let err = run_source(
        r#"
        let h = hw_open("gravity-field-sim")
        assert hw_write(h, "setpoint", 2) == 1
        "#,
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("outside the allowed envelope"), "{err}");

    let err = run_source(
        r#"
        let h = hw_open("gravity-field-sim")
        assert hw_step(h, 0) == 1
        "#,
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("dt must be in (0, 1]"), "{err}");

    let err = run_source(r#"let h = hw_open("unknown-profile")"#)
        .unwrap_err()
        .to_string();
    assert!(err.contains("unknown device profile"), "{err}");

    let err = run_source(
        r#"
        let h = hw_open("gravity-field-sim")
        assert hw_close(h) == 1
        assert hw_read(h, "field") == 0
        "#,
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("unknown device handle"), "{err}");
}

#[test]
fn hardware_calibration_and_fault_contract() {
    let res = run_source(
        r#"
        let h = hw_open("gravity-field-sim")
        assert hw_calibrate(h, 2, 1/2) == 1
        assert hw_write(h, "setpoint", 1/2) == 1
        assert hw_step(h, 1/2) == 1
        assert hw_read(h, "raw_field") == 1/4
        assert hw_read(h, "field") == 1
        assert hw_read(h, "gain") == 2
        assert hw_read(h, "offset") == 1/2
        assert hw_inject_fault(h, "timeout") == 1
        assert hw_read(h, "fault") == 1
        assert hw_read(h, "fault_code") == "timeout"
        assert hw_inject_fault(h, "none") == 1
        assert hw_read(h, "fault") == 0
        assert hw_inject_fault(h, "saturation") == 1
        assert hw_read(h, "saturated") == 1
        assert hw_close(h) == 1
        "#,
    )
    .expect("calibration/fault contract should run");
    assert!(res.outputs.is_empty());

    let err = run_source(
        r#"
        let h = hw_open("gravity-field-sim")
        assert hw_inject_fault(h, "timeout") == 1
        assert hw_step(h, 1/2) == 1
        "#,
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("hardware fault: timeout"), "{err}");
}

#[test]
fn hardware_builtins_are_reported_as_hardware_effects() {
    let program = parse_source(
        r#"
        let h = hw_open("gravity-field-sim")
        let a = hw_write(h, "setpoint", 1/2)
        let b = hw_step(h, 1/2)
        let c = hw_close(h)
        assert a + b + c == 3
        "#,
    )
    .unwrap();
    let report = analyze_program(&program);
    assert_ne!(
        report.program.bits() & HARDWARE,
        0,
        "hardware builtins must not be optimized away as pure; effects={}",
        report.program.bits()
    );
}
