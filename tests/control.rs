#[test]
fn control_loop_example_runs_with_goal_and_hardware_sim() {
    let res = luck::run_file("examples/control_loop.lk")
        .expect("control loop example should run");
    assert!(res.outputs.iter().any(|o| o.contains("control_loop: ok")));
}
