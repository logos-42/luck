use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use luck::analyzer::analyze;
use luck::asm::{optimize_asm, parse_asm, render_asm, run_asm, run_asm_with_config, verify_asm, VmConfig};
use luck::fraction::Fraction;
use luck::*;

fn f(n: i128, d: i128) -> Fraction {
    Fraction::new(n, d).unwrap()
}

fn run(src: &str) -> RunResult {
    run_source(src).unwrap_or_else(|e| panic!("run failed: {e}\n---\n{src}"))
}

#[test]
fn flat_single_region() {
    let res = run(
        r#"
        field flow = [1, 0, 0]
        region A = {0, 1}
        snapshot ref = flow
        mu m = 0
        flatten A
        assert energy A == 0
        assert field flow == [1/2, 1/2, 0]
        update m using A from ref
        assert progress A from ref == 1
        assert mu m == 1
        assert massfactor m == 0
        "#,
    );
    assert_eq!(res.fields["flow"], vec![f(1, 2), f(1, 2), f(0, 1)]);
    assert_eq!(res.mus["m"], f(1, 1));
    assert_eq!(res.cost, f(1, 4));
    assert_eq!(res.steps, 2);
}

#[test]
fn overlap_order_matters() {
    let base = r#"
        field flow = [1, 0, 0]
        region A = {0, 1}
        region B = {1, 2}
        snapshot ref = flow
        mu m = 0
        BODY
    "#;
    let ab = run(&base.replace("BODY", "flatten A\nflatten B\nupdate m using A from ref"));
    let ba = run(&base.replace("BODY", "flatten B\nflatten A\nupdate m using A from ref"));
    assert_eq!(ab.fields["flow"], vec![f(1, 2), f(1, 4), f(1, 4)]);
    assert_eq!(ba.fields["flow"], vec![f(1, 2), f(1, 2), f(0, 1)]);
    assert_ne!(ab.fields["flow"], ba.fields["flow"]);
    assert_eq!(ab.mus["m"], f(15, 16));
    assert_eq!(ba.mus["m"], f(1, 1));
}

#[test]
fn td17_update_order() {
    let src = r#"
        field flow = [1, 0]
        region A = {0, 1}
        snapshot ref = flow
        mu m = 0
        BODY
    "#;
    let before = run(&src.replace("BODY", "update m using A from ref\nflatten A"));
    let after = run(&src.replace("BODY", "flatten A\nupdate m using A from ref"));
    assert_eq!(before.mus["m"], f(0, 1));
    assert_eq!(after.mus["m"], f(1, 1));
}

#[test]
fn region_syntax_ranges_and_duplicates() {
    let res = run(
        r#"
        field flow = [1, 0, 2, 0]
        region A = {0..1, 1}
        region B = {2, 3}
        flatten A
        assert field flow == [1/2, 1/2, 2, 0]
        flatten B
        assert field flow == [1/2, 1/2, 1, 1]
        "#,
    );
    assert_eq!(res.fields["flow"], vec![f(1, 2), f(1, 2), f(1, 1), f(1, 1)]);
}

#[test]
fn repeat_and_cost() {
    let res = run(
        r#"
        field flow = [1, 0, 0]
        region A = {0, 1}
        repeat 2 {
            flatten A
        }
        assert energy A == 0
        "#,
    );
    assert_eq!(res.steps, 2);
    assert_eq!(res.cost, f(1, 4));
    assert_eq!(res.ledger[1]["cost"], "0");
}

#[test]
fn analyzer_laminar_vs_overlap() {
    let laminar = r#"
        field flow = [1, 0, 2, -1]
        region L = {0, 1}
        region R = {2, 3}
        region All = {0, 1, 2, 3}
        flatten L
        flatten R
        flatten All
    "#;
    let (a, opt) = check_source(laminar).unwrap();
    assert!(a.laminar());
    assert!(!a.warnings.iter().any(|w| w.contains("GCA6c")));
    assert!(a.infos.iter().any(|w| w.contains("GCA6a/b")));
    let plan = luck::ast::render_program(&opt);
    let flats: Vec<&str> = plan.lines().filter(|l| l.starts_with("flatten")).collect();
    assert_eq!(flats, vec!["flatten All"]);

    let overlap = r#"
        field flow = [1, 0, 0]
        region A = {0, 1}
        region B = {1, 2}
        flatten A
        flatten B
    "#;
    let (a2, opt2) = check_source(overlap).unwrap();
    assert!(!a2.laminar());
    assert!(a2.warnings.iter().any(|w| w.contains("GCA6c")));
    let plan2 = luck::ast::render_program(&opt2);
    let flats2: Vec<&str> = plan2.lines().filter(|l| l.starts_with("flatten")).collect();
    assert_eq!(flats2, vec!["flatten A", "flatten B"]);
}

#[test]
fn td17_warning() {
    let (a, _) = check_source(
        r#"
        field flow = [1, 0, 0]
        region A = {0, 1}
        region B = {1, 2}
        snapshot ref = flow
        mu m = 0
        flatten A
        update m using B from ref
        "#,
    )
    .unwrap();
    assert!(a.warnings.iter().any(|w| w.contains("TD17")));
}

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0
    }
    fn range(&mut self, n: u64) -> u64 {
        (self.next() >> 33) % n
    }
}

#[test]
fn optimizer_preserves_field_and_cost_on_laminar_programs() {
    let mut rng = Lcg(20261225);
    let regions: Vec<(&str, Vec<usize>)> = vec![
        ("A", vec![0, 1]),
        ("B", vec![2, 3]),
        ("C", vec![0, 1, 2, 3]),
        ("D", vec![4, 5]),
        ("E", vec![0, 1, 2, 3, 4, 5]),
    ];
    for _ in 0..40 {
        let vals: Vec<i64> = (0..6).map(|_| rng.range(7) as i64 - 3).collect();
        let seq_len = 1 + rng.range(7) as usize;
        let seq: Vec<&str> = (0..seq_len)
            .map(|_| regions[rng.range(regions.len() as u64) as usize].0)
            .collect();
        let decls = regions
            .iter()
            .map(|(name, idx)| {
                let nums: Vec<String> = idx.iter().map(|i| i.to_string()).collect();
                format!("region {name} = {{{}}}", nums.join(", "))
            })
            .collect::<Vec<_>>()
            .join("\n");
        let body = seq.iter().map(|n| format!("flatten {n}")).collect::<Vec<_>>().join("\n");
        let val_str = vals.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(", ");
        let src = format!("field flow = [{val_str}]\n{decls}\n{body}\n");
        let program = parse_source(&src).unwrap();
        let analysis = analyze(&program);
        assert!(analysis.errors.is_empty(), "{:?}", analysis.errors);
        assert!(analysis.laminar());
        let orig = run(&src);
        let optimized = optimizer::optimize_program(&program);
        let opt_res = run_program(&optimized, &analysis).unwrap();
        assert_eq!(orig.fields["flow"], opt_res.fields["flow"], "vals={vals:?} seq={seq:?}");
        assert_eq!(orig.cost, opt_res.cost, "vals={vals:?} seq={seq:?}");
    }
}

#[test]
fn zero_baseline_progress_errors() {
    let res = run_source(
        r#"
        field flow = [1, 0]
        region A = {0, 1}
        flatten A
        snapshot flat = flow
        mu m = 0
        update m using A from flat
        "#,
    );
    assert!(res.is_err());
}

#[test]
fn assert_failure() {
    let res = run_source(
        r#"
        field flow = [1, 0]
        region A = {0, 1}
        flatten A
        assert field flow == [1, 0]
        "#,
    );
    assert!(res.is_err());
}

#[test]
fn parse_error() {
    assert!(parse_source("flatten A B\n").is_err());
}

#[test]
fn kappa_param() {
    let res = run(
        r#"
        param kappa = 2
        field flow = [1, 0, 0]
        region A = {0, 1}
        flatten A
        "#,
    );
    assert_eq!(res.cost, f(1, 2));
}

#[test]
fn programming_features() {
    let res = run(
        r#"
        field flow = [1, 0, 0]
        region A = {0, 1}
        snapshot ref = flow
        mu m = 0

        fn fact(n) {
            if n <= 1 {
                return 1
            } else {
                return n * fact(n - 1)
            }
        }
        fn classify(x) {
            if x < 0 {
                return -1
            } else if x == 0 {
                return 0
            } else {
                return 1
            }
        }

        assert fact(5) == 120
        assert classify(-2) == -1
        assert classify(0) == 0
        assert classify(2) == 1
        assert 2 * (3 + 4) - 5 == 9

        let k = 0
        let total = 0
        while k < 3 {
            set total = total + k
            set k = k + 1
        }
        assert total == 3
        assert k == 3

        if total == 3 and not (k < 0) {
            flatten A
        } else {
            assert false
        }
        update m using A from ref
        assert mu m == 1
        assert progress A from ref == 1
        assert 1 / 2 + 1 / 3 == 5 / 6
        "#,
    );
    assert_eq!(res.fields["flow"], vec![f(1, 2), f(1, 2), f(0, 1)]);
    assert_eq!(res.mus["m"], f(1, 1));
    assert_eq!(res.cost, f(1, 4));
}

#[test]
fn assembly_compiles_and_runs_equivalently() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|s| s.to_str()) != Some("luck") {
            continue;
        }
        let src = fs::read_to_string(&path).unwrap();
        let (analysis, optimized) = check_source(&src).unwrap();
        let orig = run_program(&optimized, &analysis).unwrap();
        let asm = compile_source(&src, "asm").unwrap();
        let via_asm = run_asm_source(&asm).unwrap();
        assert_eq!(orig.fields, via_asm.fields, "{}", path.display());
        assert_eq!(orig.snapshots, via_asm.snapshots, "{}", path.display());
        assert_eq!(orig.mus, via_asm.mus, "{}", path.display());
        assert_eq!(orig.cost, via_asm.cost, "{}", path.display());
        assert_eq!(orig.steps, via_asm.steps, "{}", path.display());
        assert_eq!(orig.outputs, via_asm.outputs, "{}", path.display());
    }
}

#[test]
fn handwritten_assembly_runs() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/assembly_demo.asm");
    let src = fs::read_to_string(path).unwrap();
    let instrs = parse_asm(&src).unwrap();
    let res = run_asm(&instrs).unwrap();
    assert_eq!(res.fields["flow"], vec![f(1, 2), f(1, 2), f(0, 1)]);
    assert_eq!(res.cost, f(1, 4));
    assert_eq!(res.steps, 2);
    assert!(res.outputs.iter().any(|s| s == "double(5) = 10"));
}

#[test]
fn examples_run_and_optimize() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|s| s.to_str()) != Some("luck") {
            continue;
        }
        let src = fs::read_to_string(&path).unwrap();
        let orig = run(&src);
        let (analysis, optimized) = check_source(&src).unwrap();
        assert!(analysis.errors.is_empty(), "{}: {:?}", path.display(), analysis.errors);
        let opt_res = run_program(&optimized, &analysis).unwrap();
        assert_eq!(orig.fields, opt_res.fields, "{}", path.display());
        assert_eq!(orig.mus, opt_res.mus, "{}", path.display());
        assert_eq!(orig.cost, opt_res.cost, "{}", path.display());
        assert_eq!(orig.outputs, opt_res.outputs, "{}", path.display());
    }
}

#[test]
fn json_output_is_valid_shape() {
    let res = run(
        r#"
        field flow = [1, 0]
        region A = {0, 1}
        flatten A
        print energy A
        "#,
    );
    let json = result_to_json(&res);
    assert!(json.contains("\"flow\""));
    assert!(json.contains("\"laminar\": true"));
    assert!(json.contains("\"energy A = 0\""));
    // 基本花括号配平检查。
    let opens = json.chars().filter(|c| *c == '{').count();
    let closes = json.chars().filter(|c| *c == '}').count();
    assert_eq!(opens, closes);
}

#[test]
fn fraction_exact_display() {
    assert_eq!(f(1, 2).display_exact(), "0.5");
    assert_eq!(f(1, 3).display_exact(), "1/3");
    assert_eq!(f(-3, 4).display_exact(), "-0.75");
    assert_eq!(f(2, 1).display_exact(), "2");
    assert_eq!(Fraction::parse("-1/2").unwrap(), f(-1, 2));
}

#[test]
fn variable_scopes_and_globals() {
    let res = run(
        r#"
        let g = 10
        fn add_g(x) {
            return x + g
        }
        assert add_g(5) == 15
        if true {
            let g = 99
            assert g == 99
        }
        assert g == 10
        "#,
    );
    assert_eq!(res.steps, 0);
}

#[test]
fn for_ranges_break_continue_and_scoping() {
    let res = run(
        r#"
        let total = 0
        for i in 0..10 {
            if i == 2 {
                continue
            }
            if i == 6 {
                break
            }
            set total = total + i
        }
        assert total == 13

        let acc = 0
        for j in 1..=3 {
            set acc = acc + j
        }
        assert acc == 6

        let outer = 7
        let pairs = 0
        for outer in 0..3 {
            for k in 0..2 {
                set pairs = pairs + 1
            }
        }
        assert pairs == 6
        assert outer == 7

        # While/repeat also support break and continue.
        let w = 0
        while w < 10 {
            set w = w + 1
            if w == 2 {
                continue
            }
            if w == 4 {
                break
            }
        }
        assert w == 4

        let r = 0
        repeat 5 {
            set r = r + 1
            if r == 2 {
                break
            }
        }
        assert r == 2

        # Zero-iteration ranges are well-defined.
        let z = 5
        for q in 5..5 {
            set z = 99
        }
        assert z == 5
        "#,
    );
    assert_eq!(res.steps, 0);
}

#[test]
fn for_loop_in_function_and_assembly() {
    let src = r#"
        fn sum_squares(n) {
            let s = 0
            for i in 1..=n {
                if i == 3 {
                    continue
                }
                set s = s + i * i
            }
            return s
        }
        assert sum_squares(4) == 1 + 4 + 16
        print sum_squares(4)
    "#;
    let res = run(src);
    assert_eq!(res.outputs, vec!["sum_squares(4) = 21".to_string()]);
    let asm = compile_source(src, "asm").unwrap();
    let via_asm = run_asm_source(&asm).unwrap();
    assert_eq!(via_asm.outputs, res.outputs);
}

#[test]
fn builtin_math_functions_and_assembly_ops() {
    let src = r#"
        assert abs(-3/2) == 3/2
        assert abs(4) == 4
        assert min(4, 2) == 2
        assert max(-1, 2) == 2
        assert min(1/3, 1/2) == 1/3
        assert max(1/3, 1/2) == 1/2
        print min(7, 5)
    "#;
    let res = run(src);
    assert_eq!(res.outputs, vec!["min(7, 5) = 5".to_string()]);
    let asm = compile_source(src, "asm").unwrap();
    let via_asm = run_asm_source(&asm).unwrap();
    assert_eq!(via_asm.outputs, res.outputs);
}

#[test]
fn loop_control_validation() {
    let (a, _) = check_source("break\n").unwrap();
    assert!(a.errors.iter().any(|e| e.contains("break")));
    let (a2, _) = check_source("continue\n").unwrap();
    assert!(a2.errors.iter().any(|e| e.contains("continue")));
    let (a3, _) = check_source("for i in 0..3 {\n break\n}\n").unwrap();
    assert!(a3.errors.is_empty(), "{:?}", a3.errors);
    let (a4, _) = check_source("for i in 0..3 {\n}\nassert i == 0\n").unwrap();
    assert!(a4.errors.iter().any(|e| e.contains("unknown variable")));
    let (a5, _) = check_source("assert abs(1, 2) == 1\n").unwrap();
    assert!(a5.errors.iter().any(|e| e.contains("abs")));
}

#[test]
fn region_range_inclusive_compat() {
    let res = run(
        r#"
        field flow = [1, 0, 2, 0]
        region A = {0..=1}
        flatten A
        assert field flow == [1/2, 1/2, 2, 0]
        "#,
    );
    assert_eq!(res.fields["flow"], vec![f(1, 2), f(1, 2), f(2, 1), f(0, 1)]);
}

#[allow(dead_code)]
fn _unused_btreemap(_: BTreeMap<String, Fraction>) {}

#[test]
fn phase_vibration_predictions_and_assembly_equivalence() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/phase_vibration.luck");
    let src = fs::read_to_string(&path).unwrap();
    let res = run(&src);
    assert_eq!(res.outputs, vec![
        "rci m = 3".to_string(),
        "threshold(sigma) = 0.75".to_string(),
    ]);
    let asm = compile_source(&src, "asm").unwrap();
    let via_asm = run_asm_source(&asm).unwrap();
    assert_eq!(via_asm.outputs, res.outputs);
    assert_eq!(via_asm.mus, res.mus);
}

#[test]
fn phase_vibration_builtin_errors_are_reported() {
    assert!(run_source("assert threshold(-1/3) == 0\n").is_err());
    assert!(run_source("assert pass3(1, 1) == 0\n").is_err());
    assert!(run_source("assert flow_deviation(1, 0, 1) == 0\n").is_err());
    assert!(run_source("assert holo_ok(10, 3, 2, -1) == 0\n").is_err());
    assert!(run_source("assert min_depth(-1, 2) == 0\n").is_err());
    assert!(run_source("assert gordon_proper_time(1, 2, 1, 0) == 0\n").is_err());
    assert!(run_source("assert proper_time(1, 1, 0) == 0\n").is_err());
}

#[test]
fn phase_variables_are_lexically_scoped_and_shiftable() {
    let res = run(
        r#"
        phase p = 1/2
        fn shifted(x) {
            return closure(x)
        }
        assert shifted(p) == -1
        shift p by 1/2
        assert closure(p) == 1
        if true {
            phase p = 1/4
            assert closure(p) == 0
            shift p by 1/4
            assert closure(p) == -1
        }
        assert closure(p) == 1
        "#,
    );
    assert_eq!(res.steps, 0);
}

#[test]
fn numeric_tower_exact_float_complex_and_math() {
    let src = r#"
        assert 1/3 + 1/6 == 1/2
        assert 2 ** 100 == 1267650600228229401496703205376
        assert 7 % 3 == 1
        assert sqrt(9) == 3
        assert sqrt(2) * sqrt(2) > 1
        assert sin(0) == 0
        assert cos(0) == 1
        assert tan(0) == 0
        assert exp(0) == 1
        assert ln(exp(1)) == 1
        assert sinh(0) == 0
        assert cosh(0) == 1
        assert tanh(0) == 0
        assert asin(0) == 0
        assert acos(1) == 0
        assert atan(0) == 0
        assert atan2(1, 0) > 1
        assert ceil(7/3) == 3
        assert ceil(-7/3) == -2
        assert round(5/2) == 3
        assert round(-7/5) == -1
        assert round(-3/2) == -2
        assert sign(-4) == -1
        assert sign(0) == 0
        assert complex(3, 4) == 3 + 4i
        assert norm_sq(3 + 4i) == 25
        assert abs(3 + 4i) == 5
        assert conj(3 + 4i) == 3 - 4i
        assert re(3 + 4i) == 3
        assert im(3 + 4i) == 4
        assert cis_turns(1/2) == -1
        assert cis_turns(1/4) == 1i
        assert spinor_u(1/2) == 1i
        assert spinor_u(1) == -1
        assert polar(2, 0) == 2
        print 2 ** 100
        print complex(1, 2)
        print sqrt(2)
        "#;
    let res = run(src);
    assert_eq!(res.outputs[0], "(2 ** 100) = 1267650600228229401496703205376");
    assert_eq!(res.outputs[1], "complex(1, 2) = (1+2i)");
    assert!(res.outputs[2].starts_with("sqrt(2) = 1.414213562"));
    let asm = compile_source(src, "asm").unwrap();
    let via_asm = run_asm_source(&asm).unwrap();
    assert_eq!(via_asm.outputs, res.outputs);
}

#[test]
fn geometry_metric_and_spacetime_builtins() {
    let src = r#"
        assert dot2(1, 2, 3, 4) == 11
        assert dot3(1, 2, 3, 4, 5, 6) == 32
        assert cross2(1, 2, 3, 4) == -2
        assert cross_x(1, 2, 3, 4, 5, 6) == -3
        assert cross_y(1, 2, 3, 4, 5, 6) == 6
        assert cross_z(1, 2, 3, 4, 5, 6) == -3
        assert norm2(3, 4) == 5
        assert norm3(2, 3, 6) == 7
        assert dist2(0, 0, 3, 4) == 5
        assert dist3(0, 0, 0, 2, 3, 6) == 7
        assert det2(3/4, 1/4, 1/4, -1/4) == -1/4
        assert det3(1, 2, 3, 0, 1, 4, 5, 6, 0) == 1
        assert det4(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1) == 1
        assert gram_det2(1, 2, 3, 4) == 4
        assert gamma(0, 1) == 1
        assert rapidity(0, 1) == 0
        assert gordon_tx(1, 2) == 1/4
        assert gordon_xx(2) == -1/4
        assert gordon_det(1, 2) == -1/4
        assert minkowski_dot1(1, 0, 1, 0, 2) == 1
        assert geodesic_interval(1, 2, 0, 0, 2) == 0
        assert newtonian_phi(1, 1, 1) == -1
        assert escape_velocity(1, 1, 1) == sqrt(2)
        assert orbital_velocity(1, 1, 1) == 1
        assert schwarzschild_radius(1, 1, 1) == 2
        assert lorentz_t(1, 0, 0, 1) == 1
        assert lorentz_x(1, 0, 0, 1) == 0
        assert det3(1, 0, 0, 0, 1, 0, 0, 0, 1 + 2i) == 1 + 2i
        assert det_n(2, 1, 2, 3, 4) == -2
        assert det_n(3, 1, 2, 3, 0, 1, 4, 5, 6, 0) == 1
        assert det_n(3, 1, 2, 3, 2, 4, 6, 0, 0, 1) == 0
        assert det_n(4, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1) == 1
        assert det_n(2, 1 + 2i, 0, 0, 1) == 1 + 2i
        assert dot_n(2, 1, 2, 3, 4) == 11
        assert dot_n(3, 1, 2, 3, 4, 5, 6) == 32
        assert minkowski_dot4(1, 0, 0, 0, 1, 0, 0, 0, 2) == 1
        assert minkowski_dot4(1, 2, 0, 0, 1, 2, 0, 0, 2) == 0
        assert rank2_mass_sq(1 + 2i, 0, 0, 1) == 5
        print norm3(2, 3, 6)
        print gamma(1, 2)
        "#;
    let res = run(src);
    assert_eq!(res.outputs[0], "norm3(2, 3, 6) = 7");
    assert!(res.outputs[1].starts_with("gamma(1, 2) = 1.154700"));
    let asm = compile_source(src, "asm").unwrap();
    let via_asm = run_asm_source(&asm).unwrap();
    assert_eq!(via_asm.outputs, res.outputs);
}

#[test]
fn vm_fuel_stack_and_domain_errors() {
    let src = "let n = 0\nwhile true {\n set n = n + 1\n}\n";
    let program = parse_source(src).unwrap();
    let analysis = analyze(&program);
    let instrs = luck::asm::compile_program(&program, &analysis).unwrap();
    let cfg = VmConfig { max_steps: 200, ..VmConfig::default() };
    let err = run_asm_with_config(&instrs, &cfg).unwrap_err();
    assert!(err.message.contains("step limit"));

    assert!(run_source("assert 1 / 0 == 0\n").is_err());
    assert!(run_source("assert ln(0) == 0\n").is_err());
    assert!(run_source("assert atanh(1) == 0\n").is_err());
    assert!(run_source("assert gamma(1, 0) == 0\n").is_err());
    assert!(run_source("assert det3(1, 2) == 0\n").is_err());
    assert!(run_source("assert det_n(33, 1) == 0\n").is_err());
    assert!(run_source("assert det_n(2, 1, 2, 3) == 0\n").is_err());

    // 库级受检除法与定义域错误不得触发 panic。
    assert!(Fraction::new(1, 2).unwrap().checked_div(&Fraction::zero()).is_err());
    let nan = Fraction::one() / Fraction::zero();
    assert!(nan.is_nan());
    assert!(Fraction::one().atanh().is_err());
    assert!(Fraction::from_i128(-1).atanh().is_err());

    // 数值大小限制约束精确有理数的增长。
    let program = parse_source("assert 2 ** 1000 > 0\n").unwrap();
    let analysis = analyze(&program);
    let instrs = luck::asm::compile_program(&program, &analysis).unwrap();
    let cfg = VmConfig { max_value_bits: 128, ..VmConfig::default() };
    let err = run_asm_with_config(&instrs, &cfg).unwrap_err();
    assert!(err.message.contains("value size limit"));
}

#[test]
fn formatter_roundtrip_is_semantically_preserving() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|s| s.to_str()) != Some("luck") {
            continue;
        }
        let src = fs::read_to_string(&path).unwrap();
        let program = parse_source(&src).unwrap();
        let formatted = luck::ast::render_program(&program);
        let reparsed = parse_source(&formatted)
            .unwrap_or_else(|e| panic!("formatted {} does not parse: {e}\n{formatted}", path.display()));
        assert_eq!(luck::ast::render_program(&reparsed), formatted, "{}", path.display());
        let r1 = run(&src);
        let r2 = run(&formatted);
        assert_eq!(r1.outputs, r2.outputs, "{}", path.display());
        assert_eq!(r1.fields, r2.fields, "{}", path.display());
        assert_eq!(r1.mus, r2.mus, "{}", path.display());
    }
}

#[test]
fn directional_phase_sections_and_data_structures() {
    let src = r#"
        phase p = 1/4 along [1, 0, 0]
        phase q = 1/2 along [0, 1, 0]
        shift p by 1/4
        assert phase_turns(p) == 1/2
        assert phase_direction(p) == [1, 0, 0]
        assert phase_projection(p, [2, 0, 0]) == 2
        let s1 = section(p, [1, 0, 0])
        let s2 = section(q, [0, 1, 0])
        assert is_section(s1) == 1
        assert section_normal(s1) == [1, 0, 0]
        let c = combine_sections([s1, s2])
        assert is_phase(c) == 1

        let xs = [1, 2, 3]
        assert len(xs) == 3
        assert xs[1] == 2
        assert sum(append(xs, 4)) == 10
        assert slice(xs, 1, 3) == [2, 3]
        assert type("hi") == "string"
        assert len("hello") == 5
        assert slice("hello", 1, 4) == "ell"
        assert concat("ab", "cd") == "abcd"

        let pt = Point { x: 3, y: 4 }
        assert pt.x == 3
        assert pt["y"] == 4
        assert get(pt, "x") == 3
        assert has_field(pt, "z") == 0
        assert keys(pt) == ["x", "y"]
        assert is_struct(pt) == 1
        assert is_finite(pt) == 1
        assert all_finite([1, 2, pt.x]) == 1
        print xs[0] + pt.y
    "#;
    let res = run(src);
    let (analysis, optimized) = check_source(src).unwrap();
    let orig = run_program(&optimized, &analysis).unwrap();
    let asm = compile_source(src, "asm").unwrap();
    let via_asm = run_asm_source(&asm).unwrap();
    assert_eq!(orig.outputs, via_asm.outputs);
    assert_eq!(res.outputs, via_asm.outputs);
}

#[test]
fn arbitrary_rank_tensor_algebra() {
    let src = r#"
        let m = tensor([2, 2], [1, 2, 3, 4])
        assert tensor_rank(m) == 2
        assert tensor_shape(m) == [2, 2]
        assert tensor_get(m, [1, 0]) == 3
        assert tensor_get(m, [1, 0]) == 3
        assert tensor_det(m) == -2
        assert tensor_trace(m) == 5
        assert tensor_sum(m) == 10
        assert tensor_norm(tensor([2], [3, 4])) == 5
        let t = tensor_transpose(m)
        assert tensor_get(t, [0, 1]) == 3
        let p = tensor_permute(tensor([2, 2, 2], [1, 2, 3, 4, 5, 6, 7, 8]), [2, 0, 1])
        assert tensor_shape(p) == [2, 2, 2]
        assert tensor_get(p, [0, 0, 1]) == 3
        let u = tensor_update(m, [0, 0], 9)
        assert tensor_get(u, [0, 0]) == 9
        assert tensor_get(m, [0, 0]) == 1
        let prod = tensor_dot(m, t)
        assert tensor_get(prod, [0, 0]) == 5
        assert tensor_get(prod, [1, 1]) == 25
        let tr = tensor_contract(m, 0, 1)
        assert tensor_get(tr, []) == 5
        assert tensor_reshape(m, [4]) == tensor([4], [1, 2, 3, 4])
        assert tensor_add(m, m) == tensor_scale(m, 2)
        assert matmul(m, m) == tensor([2, 2], [7, 10, 15, 22])
        assert outer([1, 2], [3, 4]) == tensor([2, 2], [3, 4, 6, 8])
        assert is_tensor(m) == 1
        assert assert_shape(m, [2, 2]) == 1
        print tensor_get(prod, [0, 1])
    "#;
    let res = run(src);
    let asm = compile_source(src, "asm").unwrap();
    let via_asm = run_asm_source(&asm).unwrap();
    assert_eq!(res.outputs, via_asm.outputs);
}

#[test]
fn field_pde_curvature_and_validation() {
    let src = r#"
        field flow = [0, 1, 0, 0]
        let u = pde_heat(field flow, 1/4, 2)
        set field flow = u
        assert close(field flow[1], 3/8, 1/1000000) == 1
        assert heat_step([0, 1, 0], 1/4) == [1/4, 1/2, 1/4]
        assert pde_heat([0, 1, 0], 1/4, 1) == [1/4, 1/2, 1/4]
        assert pde_wave([0, 1, 0], [0, 1, 0], 1, 0, 1) == [0, 1, 0]
        assert advect([0, 1, 2], 1, 1/2) == [0, 1/2, 3/2]
        assert laplacian_2d([3, 3, 3, 3], 2, 2) == [0, 0, 0, 0]
        assert divergence_2d([0, 1, 0, 1], [0, 0, 1, 1], 2, 2) == [2, 2, 2, 2]
        assert curl_2d([0, 1, 0, 1], [0, 0, 1, 1], 2, 2) == [0, 0, 0, 0]
        assert laplacian([1, 2, 3]) == [1, 0, -1]

        let g = [1, 0, 0, 4]
        let dg = [0, 0, 0, 4, 0, 0, 0, 0]
        let ch = christoffel_symbols(g, dg, 2)
        assert ch[3] == -2
        assert ch[5] == 1/2
        assert ch[6] == 1/2
        let flat = christoffel_symbols([1, 0, 0, 1], [0, 0, 0, 0, 0, 0, 0, 0], 2)
        assert flat == [0, 0, 0, 0, 0, 0, 0, 0]
        assert gaussian_curvature(1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0) == 0
        assert scalar_curvature_2d(1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0) == 0
        assert mean_curvature(1, 0, 1, 1, 0, 1) == 1
        assert gaussian_curvature_form(1, 0, 1, 1, 0, 1) == 1

        assert assert_finite([1, 2, 3]) == 1
        assert assert_len([1, 2], 2) == 1
        assert assert_in_range(2, 1, 3) == 1
        assert assert_shape(tensor([2], [1, 2]), [2]) == 1
        assert validate_len("abc", 3) == 1
        assert close(12/10, 1, 1/5) == 1
        let checked = assert_close(1/3, 33/100, 1/100)
        assert checked == 1
        print field flow
    "#;
    let res = run(src);
    assert_eq!(res.fields["flow"], vec![f(5, 16), f(3, 8), f(1, 4), f(1, 16)]);
    let asm = compile_source(src, "asm").unwrap();
    let via_asm = run_asm_source(&asm).unwrap();
    assert_eq!(res.outputs, via_asm.outputs);
    assert_eq!(res.fields, via_asm.fields);
}

#[test]
fn modules_imports_and_formatter_roundtrip() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/modules");
    let main = dir.join("main.luck");
    let result = run_file(main.to_str().unwrap()).unwrap();
    assert!(result.outputs.iter().any(|s| s.contains("25")));

    let asm = compile_file(main.to_str().unwrap(), "asm").unwrap();
    let via_asm = run_asm_source(&asm).unwrap();
    assert_eq!(result.outputs, via_asm.outputs);

    // 内联模块语法经格式化器往返后仍保持
    // 语义不变。
    let inline = "module util {\n  pub let base = 2\n  pub fn twice(x) {\n    return x * 2\n  }\n  pub fn quad(x) {\n    return twice(twice(x)) + base\n  }\n}\nassert util.quad(3) == 14\nassert util.base == 2\nprint util.quad(2)\n";
    let program = parse_source(inline).unwrap();
    let formatted = luck::ast::render_program(&program);
    let reparsed = parse_source(&formatted).unwrap();
    assert_eq!(luck::ast::render_program(&reparsed), formatted);
    assert_eq!(run(inline).outputs, run(&formatted).outputs);
}

#[test]
fn module_import_cycle_and_feature_errors() {
    let tmp = std::env::temp_dir().join(format!("luck_test_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp);
    let a = tmp.join("a.luck");
    let b = tmp.join("b.luck");
    fs::write(&a, "import \"b.luck\"\n").unwrap();
    fs::write(&b, "import \"a.luck\"\n").unwrap();
    let err = parse_file(a.to_str().unwrap()).unwrap_err();
    assert!(err.message.contains("cyclic import"), "{err}");
    let _ = fs::remove_dir_all(&tmp);

    assert!(run_source("assert tensor([2, 2], [1, 2, 3]) == 0\n").is_err());
    assert!(run_source("let t = tensor([2], [1, 2])\nassert tensor_get(t, [2]) == 0\n").is_err());
    assert!(run_source("assert christoffel_symbols([1, 0, 0, 0], [0, 0, 0, 0, 0, 0, 0, 0], 2) == 0\n").is_err());
    assert!(run_source("assert laplacian_2d([1, 2, 3], 2, 2) == 0\n").is_err());
    assert!(run_source("assert assert_finite(1 / 0) == 1\n").is_err());
    assert!(run_source("assert assert_len([1, 2], 3) == 1\n").is_err());
    assert!(run_source("assert assert_in_range(4, 1, 3) == 1\n").is_err());
}

#[test]
fn benchmark_api_measures_optimized_kernel() {
    let src = "let x = 1\nlet d = tensor_det(tensor([2, 2], [1, 2, 3, 4]))\nprint x + d\n";
    let bench = benchmark_source(src, 4).unwrap();
    assert_eq!(bench.iterations, 4);
    assert_eq!(bench.outputs, 1);
    assert!(bench.run_total_ns >= bench.run_min_ns);
    assert!(bench.run_min_ns > 0);
}

#[test]
fn spectral_mass_hierarchy_and_spatial_flow() {
    let src = r#"
        let m = tensor([2, 2], [2, 1, 1, 2])
        assert char_poly(m) == [1, -4, 3]
        let r = cayley_hamilton_residual(m)
        assert tensor_norm(r) == 0
        assert r == tensor([2, 2], [0, 0, 0, 0])

        let spec = eigen_sym(m)
        assert close(spec.eigenvalues[0], 1, 1/1000000) == 1
        assert close(spec.eigenvalues[1], 3, 1/1000000) == 1
        assert spec.trace == 4
        assert spec.determinant == 3
        assert close(spec.residual, 0, 1/1000000000) == 1
        assert is_finite(spec.eigenvectors) == 1

        let diag = mass_spectrum([1, 0, 0, 4])
        assert diag.eigenvalues == [1, 4]
        assert diag.masses == [1, 2]
        assert diag.gaps == [3]
        assert diag.positive == 2
        assert diag.zero == 0
        assert diag.negative == 0

        let ind = mass_spectrum([-4, 0, 0, 1])
        assert ind.negative == 1
        assert ind.positive == 1
        assert close(re(ind.masses[0]), 0, 1/1000000) == 1
        assert close(im(ind.masses[0]), 2, 1/1000000) == 1

        let tri = tensor([3, 3], [2, -1, 0, -1, 2, -1, 0, -1, 2])
        assert char_poly(tri) == [1, -6, 10, -4]
        assert tensor_norm(cayley_hamilton_residual(tri)) == 0
        let tms = mass_spectrum(tri)
        assert tms.trace == 6
        assert tms.determinant == 4
        assert tms.positive == 3
        assert close(tms.eigenvalues[1], 2, 1/1000000) == 1
        assert close(tms.residual, 0, 1/100000000) == 1

        let ring = ring_mass_spectrum(4, 1, 0)
        assert ring.trace == 8
        assert ring.zero == 1
        assert close(ring.eigenvalues[3], 4, 1/1000000) == 1
        let twisted = ring_mass_spectrum(4, 1, 1/2)
        assert twisted.trace == 8
        assert twisted.positive == 4
        assert close(twisted.eigenvalues[0], 2 - sqrt(2), 1/1000000) == 1

        assert mass_ladder(3, 2, 5) == [3, 6, 12, 24, 48]
        assert kinetic_energy([1, 2, 3]) == 7
        assert kinetic_energy(tensor([2, 2], [1, 0, 0, 1])) == 1
        assert advect_2d([1, 2, 3, 4], [1, 1, 1, 1], [0, 0, 0, 0], 2, 2, 1) == [1, 1, 3, 3]
        assert advect_2d([1, 2, 3, 4], [0, 0, 0, 0], [1, 1, 1, 1], 2, 2, 1) == [1, 2, 1, 2]
        assert advect_2d([5, 5, 5, 5], [2, -2, 1, -1], [1, -1, 1, -1], 2, 2, 3/2) == [5, 5, 5, 5]
        print mass_ladder(1, 3, 3)
    "#;
    let res = run(src);
    let asm = compile_source(src, "asm").unwrap();
    let via_asm = run_asm_source(&asm).unwrap();
    assert_eq!(res.outputs, via_asm.outputs);
    assert_eq!(via_asm.outputs[0], "mass_ladder(1, 3, 3) = [1, 3, 9]");
}

#[test]
fn spectral_and_flow_error_handling() {
    // 非方阵/非矩阵输入。
    assert!(run_source("assert char_poly([1, 2, 3]) == 0\n").is_err());
    assert!(run_source("assert char_poly(tensor([2, 3], [1, 2, 3, 4, 5, 6])) == 0\n").is_err());
    // eigen_sym 要求对称且元素为实数。
    assert!(run_source("assert is_finite(eigen_sym([1, 2, 3, 4])) == 1\n").is_err());
    assert!(run_source("assert is_finite(eigen_sym([1, sqrt(-1), sqrt(-1), 1])) == 1\n").is_err());
    // ring_mass_spectrum 边界。
    assert!(run_source("assert is_finite(ring_mass_spectrum(0, 1, 0)) == 1\n").is_err());
    assert!(run_source("assert is_finite(ring_mass_spectrum(2, 1, 1i)) == 1\n").is_err());
    // mass_ladder 边界与 advect_2d 形状检查。
    assert!(run_source("assert len(mass_ladder(1, 2, 1025)) == 1025\n").is_err());
    assert!(run_source("assert len(advect_2d([1, 2, 3], [0, 0, 0], [0, 0, 0], 2, 2, 1)) == 4\n").is_err());
    assert!(run_source("assert len(advect_2d([1], [0], [0], 0, 1, 1)) == 1\n").is_err());
    assert!(run_source("assert len(kinetic_energy([\"a\"])) == 1\n").is_err());
}

#[test]
fn assembly_verifier_labels_and_builtin_completeness() {
    // 行内标签、循环与 BUILTIN 分发（包括通过通用路径调用 det_n）。
    let src = r#"
        FIELD flow 1 0 0
        REGION A 0 1
        start: PUSH 2
        STORE_GLOBAL n
        loop: LOAD_GLOBAL n
        JZ done
        FLATTEN A
        LOAD_GLOBAL n
        PUSH 1
        SUB
        STORE_GLOBAL n
        JMP loop
        done: PUSH 2
        PUSH 1
        PUSH 2
        PUSH 3
        PUSH 4
        BUILTIN det_n 5
        PRINT_NAMED "det"
        HALT
    "#;
    let instrs = parse_asm(src).unwrap();
    let report = verify_asm(&instrs).unwrap();
    assert_eq!(report.functions, 0);
    assert_eq!(report.labels, 3);
    assert_eq!(report.builtins, vec!["det_n".to_string()]);
    let res = run_asm(&instrs).unwrap();
    assert!(res.outputs.iter().any(|s| s == "det = -2"), "{:?}", res.outputs);
    assert_eq!(res.fields["flow"], vec![f(1, 2), f(1, 2), f(0, 1)]);
    assert_eq!(res.steps, 2);

    // 验证编译后的汇编经汇编器往返一致。
    let compiled = compile_source("let x = mass_ladder(1, 2, 3)\nprint sum(x)\n", "asm").unwrap();
    let parsed = parse_asm(&compiled).unwrap();
    verify_asm(&parsed).unwrap();
    assert_eq!(render_asm(&parsed), compiled);

    // 结构验证失败情形。
    assert!(verify_asm(&parse_asm("JMP missing\nHALT\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("X: PUSH 1\nX: HALT\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("CALL f 1\nHALT\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("FUNC f x y\nLABEL fn_f\nPUSH 1\nRET\nCALL f 1\nHALT\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("BUILTIN not_a_builtin 1\nHALT\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("PUSH 1\nBUILTIN abs 2\nHALT\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("FIELD a 1 2\nFIELD b 1\nHALT\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("FIELD a 1 2\nREGION R 0 2\nHALT\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("LOAD_FIELD missing\nHALT\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("PUSH_MU missing\nHALT\n").unwrap()).is_err());
    // 库级运行路径在执行前进行验证。
    let err = run_asm_source("LABEL a\nJMP nowhere\n").unwrap_err();
    assert!(err.message.contains("assembly verification"), "{err}");
}

#[test]
fn pnp_phase_resonance_cycles_and_rolling() {
    // 覆盖运动相位、谐振能量流、交点相互作用、绕行量、超球面旋转与离散相位。
    let src = r#"
        let p = motion_phase(2, 3)
        assert p.translation == 1
        assert p.spin == 1
        assert p.chirality == 1
        assert motion_phase(2, -3).chirality == -1
        assert motion_phase(0, -1).translation == -1

        let fs = guided_energy(1, 10, 3)
        assert fs.clockwise == 13
        assert fs.counter_clockwise == 7
        assert fs.imbalance == 6
        assert fs.polarity == 1
        let fo = guided_energy(-1, 10, 3)
        assert fo.clockwise == 7
        assert fo.counter_clockwise == 13
        assert fo.polarity == -1
        assert flow_polarity(5, 5) == 0

        let rs = resonance(2, 3, 10, 2)
        assert rs.phase.chirality == 1
        assert rs.flow.polarity == 1
        assert rs.polarity == 1
        assert rs.flow.imbalance == 4
        let ro = resonance(2, -3, 10, 2)
        assert ro.chirality == -1
        assert ro.polarity == -1
        assert ro.flow.imbalance == -4

        let inter = circle_interaction(1, 0, 1, -1)
        assert inter.net_clockwise == 2
        assert inter.net_counter_clockwise == -1
        assert inter.imbalance == 3
        assert inter.polarity == 1
        assert circle_interaction(1, 1, 0, 0).polarity == -1

        assert winding([1, -1, 1, -1]) == 0
        assert winding_harmony([1, -1, 1, -1]) == 1
        assert winding([1, 1, -1]) == 1
        assert winding_harmony([1, 1, -1]) == 0

        assert plane_rotate(1/4, 1, 0) == [0, 1]
        assert plane_rotate(1/2, 2, 3) == [-2, -3]
        assert plane_rotate(3/4, 1, 0) == [0, -1]
        let pt = hypersphere_step(1/4, [1, 0, 2])
        assert pt == [0, 1, 2]
        assert pt[0]*pt[0] + pt[1]*pt[1] + pt[2]*pt[2] == 5
        assert is_finite(plane_rotate(1/8, 1, 0)) == 1

        assert zmod(7, -1) == 6
        assert zmod_phase(7, 3, 5) == 1
        assert total_phase_at(7, [2, 3], 2) == 3
        assert phase_resonant(7, [1, 2, 4]) == 1
        assert phase_resonant(7, [1, 2, 0]) == 0
        for t in 0..7 {
            assert total_phase_at(7, [1, 2, 4], t) == 0
            assert total_phase_at(7, [1, 2, 3], 7) == 0
        }

        assert cycle_phase(5, 2, 1) == 2
        assert cycle_phase(5, 2, 0) == 3
        assert cycle_phase(6, 4, 0) == 2
        assert cycle_step(5, 4) == 0
        for n in 2..9 {
            let spec = cycle_phase_spectrum(n)
            assert spec.length == n
            assert spec.step_three == 3 % n
            assert spec.closure_step == 0
            assert spec.triangle_iff_three == 1
            if n == 3 {
                assert spec.triangle_phase_zero == 1
            } else {
                assert spec.triangle_phase_zero == 0
            }
        }

        assert rolling_turns(2, 4, 3) == 3/2
        assert rolling_contact(2, 4, 3, 3/2) == 1
        assert rolling_contact(2, 4, 3, 2) == 0
        assert rolling_turns(3, 1, 1/3) == 1
        print winding([1, 1, -1])
        print cycle_phase_spectrum(6).step_three
    "#;
    let res = run(src);
    assert_eq!(res.outputs[0], "winding([1, 1, -1]) = 1");
    assert_eq!(res.outputs[1], "cycle_phase_spectrum(6).step_three = 3");
    let asm = compile_source(src, "asm").unwrap();
    let parsed = parse_asm(&asm).unwrap();
    verify_asm(&parsed).unwrap();
    let via_asm = run_asm_source(&asm).unwrap();
    assert_eq!(res.outputs, via_asm.outputs);
}

#[test]
fn pnp_walsh_spectrum_and_factorized_mass() {
    // 验证四种 NOR 谱恒等式、因子化展开求值一致、质量守恒与分支势。
    let src = r#"
        fn check_nor(a, b, c) {
            let spectrum = nor_factor_spectrum(a, b, c)
            let scale = nor_factor_scale(a, b, c)
            for x in 0..2 {
                for y in 0..2 {
                    for z in 0..2 {
                        let m = [x, y, z]
                        assert spectrum_eval(spectrum, m) == scale * nor_holds(a, b, c, m)
                    }
                }
            }
        }
        let c1 = check_nor(0, 0, 1)
        let c2 = check_nor(0, 2, 0)
        let c3 = check_nor(0, 1, 1)
        let c4 = check_nor(0, 1, 2)
        let c5 = check_nor(0, 0, 0)

        assert walsh_char([0, 1], [1, 0]) == -1
        assert walsh_char([0, 1], [1, 1]) == 1
        assert walsh_char([0, 0, 1], [1, 0]) == 1

        let clauses = [[0, 1, 2], [0, 1, 2], [0, 0, 1]]
        let factors = nor_clause_factors(clauses)
        assert factorized_spectrum_storage(factors) == 14
        let expanded = factorized_spectrum_expand(factors)
        assert len(expanded) == 5 * 5 * 4
        for x in 0..2 {
            for y in 0..2 {
                for z in 0..2 {
                    let m = [x, y, z]
                    let factored = factorized_spectrum_eval(factors, m)
                    assert factored == spectrum_eval(expanded, m)
                    assert factored == spectrum_eval(nor_factor_spectrum(0, 1, 2), m) * spectrum_eval(nor_factor_spectrum(0, 1, 2), m) * spectrum_eval(nor_factor_spectrum(0, 0, 1), m)
                }
            }
        }

        let partial = [-1, -1, -1]
        let mass = factorized_grid_mass(3, clauses, partial)
        assert mass == 512
        assert factorized_grid_frequency(3, clauses, partial) == 2
        assert mass == spectrum_grid_mass(3, factors, partial)
        assert factorized_grid_mass(3, [], partial) == 8
        assert factorized_grid_mass(3, [], [0, -1, 1]) == 2

        let s0 = factorized_mass_split(3, clauses, partial, 0)
        assert s0.current == mass
        assert s0.branch_true == 0
        assert s0.branch_false == 512
        assert s0.conserved == 1
        let s1 = factorized_mass_split(3, clauses, partial, 1)
        assert s1.conserved == 1
        assert s1.branch_true == 512
        assert s1.branch_false == 0

        assert factorized_branch_potential(3, clauses, partial, 0, 1) == 0
        assert factorized_branch_potential(3, clauses, partial, 0, 0) == 1
        assert factorized_branch_potential(3, clauses, partial, 1, 1) == 1
        assert factorized_branch_potential(3, clauses, partial, 1, 0) == 0

        let pinned = [0, -1, 1]
        assert factorized_grid_mass(3, clauses, pinned) == spectrum_grid_mass(3, factors, pinned)
        assert factorized_grid_mass(3, clauses, pinned) == 256
        print mass
        print s1.branch_true
    "#;
    let res = run(src);
    assert_eq!(res.outputs[0], "mass = 512");
    assert_eq!(res.outputs[1], "s1.branch_true = 512");
    let asm = compile_source(src, "asm").unwrap();
    let parsed = parse_asm(&asm).unwrap();
    verify_asm(&parsed).unwrap();
    let via_asm = run_asm_source(&asm).unwrap();
    assert_eq!(res.outputs, via_asm.outputs);
}

#[test]
fn pnp_math_error_handling() {
    // 严格参数域检查：拒绝非法手性、非正漂移、非整数模数与非 ±1 绕行符号。
    assert!(run_source("assert guided_energy(0, 1, 2).polarity == 1\n").is_err());
    assert!(run_source("assert resonance(1, 1, 0, 0).polarity == 1\n").is_err());
    assert!(run_source("assert resonance(1, 1, 0, -1).polarity == -1\n").is_err());
    assert!(run_source("assert winding([1, 0]) == 1\n").is_err());
    assert!(run_source("assert winding_harmony([2, -2]) == 1\n").is_err());
    assert!(run_source("assert zmod(0, 3) == 0\n").is_err());
    assert!(run_source("assert zmod(7, 1/2) == 0\n").is_err());
    assert!(run_source("assert zmod_phase(7, 3, -1) == 0\n").is_err());
    assert!(run_source("assert cycle_phase(0, 1, 1) == 0\n").is_err());
    assert!(run_source("assert cycle_phase(5, 1, 2) == 1\n").is_err());
    assert!(run_source("assert cycle_phase_spectrum(1).length == 1\n").is_err());
    assert!(run_source("assert rolling_turns(1, 0, 1) == 0\n").is_err());
    assert!(run_source("assert len(hypersphere_step(1/4, [1])) == 1\n").is_err());
    assert!(run_source("assert walsh_char([0], [2]) == 1\n").is_err());
    assert!(run_source("assert spectrum_eval([SpectrumTerm { coefficient: 1 }], [0]) == 0\n").is_err());
    assert!(run_source("assert spectrum_eval([SpectrumTerm { mask: [2], coefficient: 1 }], [0]) == 0\n").is_err());
    assert!(run_source("assert nor_holds(0, 1, 2, [1, 0]) == 0\n").is_err());
    assert!(run_source("assert factorized_grid_mass(2, [[0, 1, 2]], [-1, -1]) == 0\n").is_err());
    assert!(run_source("assert factorized_grid_mass(2, [[0, 1, 2]], [0, 0]) == 0\n").is_err());
    assert!(run_source("assert factorized_grid_frequency(3, [], [0, 1, 2]) == 0\n").is_err());
    assert!(run_source("assert factorized_mass_split(3, [], [-1, -1, -1], 3).conserved == 1\n").is_err());
    assert!(run_source("assert factorized_branch_potential(3, [], [0, -1, -1], 0, 1) == 1\n").is_err());
    // 超过 16 个自由变量的枚举请求会被明确拒绝。
    let many = "[-1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1]";
    let src = format!("assert factorized_grid_mass(17, [], {many}) == 0\n");
    let err = run_source(&src).unwrap_err();
    assert!(err.message.contains("at most 16 free variables"), "{err}");
    assert!(run_source("assert vibration_mode(0).polarity == 1\n").is_err());
    assert!(run_source("assert vibration_mode(2).polarity == 1\n").is_err());
    assert!(run_source("assert fixed_prefix_count([-1, 2]) == 0\n").is_err());
    assert!(run_source("assert len(multi_frequency_step([1], 1, [1])) == 1\n").is_err());
    assert!(run_source("assert len(multi_frequency_step([1, 1], 1, [1, 0])) == 2\n").is_err());
    assert!(run_source("assert holographic_branch(3, [], [0, -1, -1], 0).chosen == 0\n").is_err());
    assert!(run_source("assert holographic_branch(3, [], [-1, -1, -1], 3).chosen == 0\n").is_err());
}

#[test]
fn asm_optimizer_semantics_and_safe_constant_folding() {
    // 小常数折叠、行内标签与控制流保持；大幂运算不得被优化器吞掉。
    let asm = "start: PUSH 2\nPUSH 3\nADD\nPUSH 5\nEQ\nASSERT_TRUE\nPUSH 0\nJZ done\nPUSH 99\nPRINT\nHALT\ndone: HALT\n";
    let instrs = parse_asm(asm).unwrap();
    verify_asm(&instrs).unwrap();
    let opt = optimize_asm(&instrs);
    verify_asm(&opt).unwrap();
    assert!(opt.len() < instrs.len());
    let orig = run_asm(&instrs).unwrap();
    let res = run_asm(&opt).unwrap();
    assert_eq!(orig.outputs, res.outputs);
    assert!(res.outputs.is_empty());

    let src = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/pnp_structures.luck")).unwrap();
    let asm = compile_source(&src, "asm").unwrap();
    let parsed = parse_asm(&asm).unwrap();
    let opt = optimize_asm(&parsed);
    verify_asm(&opt).unwrap();
    let a = run_asm(&parsed).unwrap();
    let b = run_asm(&opt).unwrap();
    assert_eq!(a.outputs, b.outputs);
    assert_eq!(a.fields, b.fields);
    assert_eq!(a.mus, b.mus);

    // 2^1000 超过 64 位折叠阈值，必须保留 POW_OP 以便 VM 的值大小限制生效。
    let pow_src = "assert 2 ** 1000 > 0\n";
    let program = parse_source(pow_src).unwrap();
    let analysis = analyze(&program);
    let instrs = luck::asm::compile_program(&program, &analysis).unwrap();
    assert!(instrs.iter().any(|i| matches!(i, luck::asm::AsmInstr::PowOp)));
    let cfg = VmConfig { max_value_bits: 128, ..VmConfig::default() };
    let err = run_asm_with_config(&instrs, &cfg).unwrap_err();
    assert!(err.message.contains("value size limit"), "{err}");

    // 小常数条件分支可折叠为无条件跳转或删除，且保持输出语义。
    let branch_src = "PUSH 0\nJNZ skipped\nPUSH 7\nPRINT_NAMED \"value\"\nLABEL skipped\nHALT\n";
    let branch = parse_asm(branch_src).unwrap();
    verify_asm(&branch).unwrap();
    let branch_opt = optimize_asm(&branch);
    verify_asm(&branch_opt).unwrap();
    assert!(branch_opt.len() < branch.len());
    assert!(!branch_opt.iter().any(|i| matches!(i, luck::asm::AsmInstr::Jnz(_))));
    let orig_branch = run_asm(&branch).unwrap();
    let opt_branch = run_asm(&branch_opt).unwrap();
    assert_eq!(orig_branch.outputs, opt_branch.outputs);
    assert_eq!(orig_branch.outputs, vec!["value = 7".to_string()]);

    let jump_src = "PUSH 0\nJZ done\nPUSH 1\nPRINT\nLABEL done\nHALT\n";
    let jump = parse_asm(jump_src).unwrap();
    verify_asm(&jump).unwrap();
    let jump_opt = optimize_asm(&jump);
    verify_asm(&jump_opt).unwrap();
    assert!(jump_opt.len() < jump.len());
    assert!(run_asm(&jump_opt).unwrap().outputs.is_empty());

    // 超过 64 位折叠阈值的大常数条件必须保留，不能绕过 VM 数值大小限制。
    let big = "1".repeat(100);
    let huge_branch_src = format!("PUSH {big}\nJZ done\nHALT\nLABEL done\nHALT\n");
    let huge_branch = parse_asm(&huge_branch_src).unwrap();
    verify_asm(&huge_branch).unwrap();
    let huge_opt = optimize_asm(&huge_branch);
    assert!(huge_opt.iter().any(|i| matches!(i, luck::asm::AsmInstr::Jz(_))));
    verify_asm(&huge_opt).unwrap();
    let err = run_asm_with_config(&huge_opt, &cfg).unwrap_err();
    assert!(err.message.contains("value size limit"), "{err}");
}

#[test]
fn assembly_stack_verifier_enforces_discipline_and_scopes() {
    // 栈下溢、控制流深度不一致、HALT 泄漏栈值与非法返回必须在执行前报错。
    assert!(verify_asm(&parse_asm("ADD\nHALT\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("PUSH 1\nADD\nHALT\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("BUILTIN len 1\nHALT\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("PUSH 1\nHALT\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("PUSH 1\nJZ done\nPUSH 2\nLABEL done\nHALT\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("PUSH 1\nRET\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("PUSH 1\nLOAD_GLOBAL x\nHALT\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("STORE_LOCAL x\nHALT\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("HALT\nFUNC f x\nLABEL fn_f\nLOAD_LOCAL y\nRET\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("HALT\nFUNC f x\nLABEL fn_f\nPUSH 1\nPUSH 2\nRET\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("HALT\nFUNC f x\nLABEL fn_f\nPUSH 1\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("PUSH 1\nFUNC f\nLABEL fn_f\nPUSH 2\nRET\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("HALT\nFUNC f x\nLABEL fn_f\nHALT\n").unwrap()).is_err());
    assert!(verify_asm(&parse_asm("JMP nowhere\nHALT\n").unwrap()).is_err());

    // 合法递归函数、函数内局部变量与参数读取通过验证并正确执行。
    let good = parse_asm(
        "PUSH 4\nCALL fact 1\nPRINT_NAMED \"fact\"\nHALT\n         FUNC fact n\nLABEL fn_fact\n         LOAD_LOCAL n\nPUSH 1\nLE\nJZ rec\n         PUSH 1\nRET\n         LABEL rec\nLOAD_LOCAL n\nLOAD_LOCAL n\nPUSH 1\nSUB\nCALL fact 1\nMUL\nRET\n",
    )
    .unwrap();
    verify_asm(&good).unwrap();
    let res = run_asm(&good).unwrap();
    assert!(res.outputs.iter().any(|s| s == "fact = 24"), "{:?}", res.outputs);

    // 动态 DET_N 维数无法静态确定，但驱动它的至少一个维数值必须存在。
    let det = parse_asm("PUSH 1\nPUSH 2\nPUSH 3\nPUSH 4\nPUSH 2\nDET_N\nPRINT_NAMED \"det\"\nHALT\n").unwrap();
    verify_asm(&det).unwrap();
    assert!(run_asm(&det).unwrap().outputs.iter().any(|s| s == "det = -2"));
    assert!(verify_asm(&parse_asm("DET_N\nHALT\n").unwrap()).is_err());
}

#[test]
fn pnp_holographic_vibration_and_multifrequency() {
    // 对应 P-NP 的振动模式、全息分支选择、固定前缀计数与多频率平面旋转。
    let src = r#"
        let v_same = vibration_mode(1)
        assert v_same.phase.translation == 1
        assert v_same.phase.spin == 1
        assert v_same.phase.chirality == 1
        assert v_same.base == 0
        assert v_same.drift == 1
        assert v_same.flow.clockwise == 1
        assert v_same.flow.counter_clockwise == -1
        assert v_same.flow.polarity == 1
        assert v_same.polarity == 1
        let v_opp = vibration_mode(-1)
        assert v_opp.phase.spin == -1
        assert v_opp.phase.chirality == -1
        assert v_opp.flow.clockwise == -1
        assert v_opp.flow.counter_clockwise == 1
        assert v_opp.polarity == -1

        assert fixed_prefix_count([-1, 0, 1, -1]) == 2
        assert fixed_prefix_count([-1, -1]) == 0
        assert fixed_prefix_count([]) == 0

        let mf = multi_frequency_step([1/4, -1/4], 1, [1, 0, 0, 1, 7])
        assert mf == [0, 1, 1, 0, 7]
        assert mf[0]*mf[0] + mf[1]*mf[1] + mf[2]*mf[2] + mf[3]*mf[3] + mf[4]*mf[4] == 51
        let mf2 = multi_frequency_step([1, 1], 2, [1, 0, 0, 1])
        assert mf2 == [1, 0, 0, 1]
        assert multi_frequency_step([], 7, [3, 4]) == [3, 4]

        assert cycle_phase_spectrum(3).satisfiable == 1
        assert cycle_phase_spectrum(8).satisfiable == 1

        let clauses = [[0, 1, 2]]
        let partial = [-1, -1, -1]
        let hb = holographic_branch(3, clauses, partial, 0)
        assert hb.chosen == 1
        assert hb.polarity == 1
        assert hb.true_positive == 1
        assert hb.false_positive == 1
        assert hb.mass_true == 8
        assert hb.mass_false == 24
        assert hb.safe == 1
        assert hb.mode.chirality == 1
        assert hb.mode.polarity == 1
        assert hb.mode.phase.chirality == 1
        assert hb.mode.flow.clockwise == 1

        let hb2 = holographic_branch(3, [[0, 0, 1]], partial, 0)
        assert hb2.chosen == 0
        assert hb2.polarity == -1
        assert hb2.true_positive == 0
        assert hb2.false_positive == 1
        assert hb2.mass_true == 0
        assert hb2.mass_false == 8
        assert hb2.safe == 1
        assert hb2.mode.chirality == -1
        assert hb2.mode.polarity == -1
        print hb.chosen
        print hb2.mode.polarity
    "#;
    let res = run(src);
    assert_eq!(res.outputs[0], "hb.chosen = 1");
    assert_eq!(res.outputs[1], "hb2.mode.polarity = -1");
    let asm = compile_source(src, "asm").unwrap();
    let parsed = parse_asm(&asm).unwrap();
    verify_asm(&parsed).unwrap();
    let via_asm = run_asm_source(&asm).unwrap();
    assert_eq!(res.outputs, via_asm.outputs);
    let opt = optimize_asm(&parsed);
    verify_asm(&opt).unwrap();
    let via_opt = run_asm(&opt).unwrap();
    assert_eq!(res.outputs, via_opt.outputs);
}

#[test]
fn assembly_parser_and_verifier_reject_malformed_programs() {
    // 汇编器严格拒绝缺失或多余操作数，验证器检查字段断言长度与重复 kappa。
    assert!(parse_asm("HALT extra\n").is_err());
    assert!(parse_asm("PUSH\n").is_err());
    assert!(parse_asm("PUSH 1 2\n").is_err());
    assert!(parse_asm("ADD 1\n").is_err());
    assert!(parse_asm("CALL f\n").is_err());
    assert!(parse_asm("SNAPSHOT s\n").is_err());
    assert!(parse_asm("ASSERT_FIELD flow EQ\n").is_err());
    assert!(parse_asm("LABEL a b\n").is_err());
    let bad_assert = parse_asm("FIELD flow 1 0\nASSERT_FIELD flow EQ 1\nHALT\n").unwrap();
    assert!(verify_asm(&bad_assert).is_err());
    let dup_kappa = parse_asm("KAPPA 1\nKAPPA 2\nHALT\n").unwrap();
    assert!(verify_asm(&dup_kappa).is_err());
    assert!(parse_asm("FIELD flow 1 0\nASSERT_FIELD flow NE 1 0\nHALT\n").is_ok());
    assert!(parse_asm("FLATTEN A\n").is_ok());
    assert!(parse_asm("FIELD flow 1 0\nREGION A 0 1\nFLATTEN A flow\nHALT\n").is_ok());
}


#[test]
fn rust_style_modules_visibility_use_and_luck_fields() {
    // 模块系统覆盖：嵌套模块、pub 可见性边界、use 分组/别名/嵌套分组/
    // self/super/通配导入、pub use 重导出，以及 Luck 模块自有的字段、
    // 区域、快照、mu 与相位。
    let src = r#"
module phys {
  pub field flow = [1, 0, 0, 0]
  pub region A = {0, 1}
  pub snapshot ref = flow
  pub mu m = 0
  pub phase p = 0
  pub let bias = 2
  fn secret() { return 7 }

  pub module ops {
    pub fn double(x) { return x * 2 }
    pub fn plus_bias(x) { return x + super.bias }
    pub fn call_secret() { return super.secret() }
    fn hidden() { return 99 }
    pub module deep {
      pub fn triple(x) { return x * 3 }
      pub fn via_super(x) { return super.double(x) }
    }
  }

  pub use ops.double as dbl
  pub use ops.{plus_bias, deep.triple}
  pub use self.bias as root_bias

  pub fn apply() {
    flatten A
    update m using A from ref
    shift p by 1/4
  }

  pub fn read_state() {
    return mu m + p * 4 + energy A
  }
}

module alt {
  pub fn double(x) { return x * 10 }
  pub let only = 5
}

use phys.{A as PHYS_A, ops.{deep.{via_super}, call_secret}, plus_bias, dbl, triple, root_bias}
use alt.*
use phys.self as ns

assert dbl(4) == 8
assert plus_bias(3) == 5
assert triple(3) == 9
assert via_super(5) == 10
assert call_secret() == 7
assert root_bias == 2
assert double(2) == 20
assert only == 5
assert ns.ops.deep.triple(4) == 12
assert crate.phys.ops.deep.triple(2) == 6
assert crate.alt.only == 5

// 模块内函数直接操作模块封装的场状态，默认字段绑定模块自己的 flow。
let applied = ns.apply()
assert applied == 0
assert mu ns.m == 1
assert ns.p == 1/4
assert ns.read_state() == 2
assert energy PHYS_A == 0
assert field ns.flow == [1/2, 1/2, 0, 0]

// 模块级变量可从外部经复合赋值修改，也可在函数内修改。
fn add_bias(x) {
  ns.bias += x
  return ns.bias
}
assert add_bias(5) == 7
ns.bias -= 2
ns.bias *= 3
assert ns.bias == 15
set ns.bias /= 5
assert ns.bias == 3
assert root_bias == 3
print dbl(5)
print ns.bias
"#;
    let res = run(src);
    assert_eq!(res.outputs, vec!["phys.ops.double(5) = 10", "phys.bias = 3"]);
    let asm = compile_source(src, "asm").unwrap();
    let parsed = parse_asm(&asm).unwrap();
    verify_asm(&parsed).unwrap();
    let via_asm = run_asm_source(&asm).unwrap();
    assert_eq!(res.outputs, via_asm.outputs);
    assert_eq!(res.fields, via_asm.fields);
    assert_eq!(res.mus, via_asm.mus);
    let opt = optimize_asm(&parsed);
    verify_asm(&opt).unwrap();
    let via_opt = run_asm(&opt).unwrap();
    assert_eq!(result_outputs(&via_opt), res.outputs);

    // 格式化器往返保持模块与 use 语法语义。
    let program = parse_source(src).unwrap();
    let formatted = luck::ast::render_program(&program);
    let reparsed = parse_source(&formatted).unwrap();
    assert_eq!(luck::ast::render_program(&reparsed), formatted);
    let via_fmt = run(&formatted);
    assert_eq!(res.outputs, via_fmt.outputs);
    assert_eq!(res.fields, via_fmt.fields);
    assert_eq!(res.mus, via_fmt.mus);
}

fn result_outputs(vm: &luck::asm::VmResult) -> Vec<String> {
    vm.outputs.clone()
}

#[test]
fn module_visibility_use_and_name_errors() {
    // 隐私边界与名称冲突必须静态拒绝。
    let errors = [
        (
            "module m {\n  fn f() { return 1 }\n}\nassert m.f() == 1\n",
            "private",
        ),
        (
            "module m {\n  module inner { pub fn f() { return 1 } }\n}\nassert m.inner.f() == 1\n",
            "private",
        ),
        (
            "module m {\n  pub module inner { fn f() { return 1 } }\n}\nassert m.inner.f() == 1\n",
            "private",
        ),
        (
            "module m {\n  field flow = [1, 0]\n  pub region A = {0, 1}\n}\nflatten m.A\n",
            "private",
        ),
        (
            "module m {\n  module inner { fn secret() { return 1 } }\n  pub use inner.secret\n}\n",
            "private",
        ),
        (
            "module m {\n  pub fn f() { return 1 }\n  use f as g\n  pub fn h() { return g() }\n}\nassert m.h() == 1\nassert m.g() == 1\n",
            "private",
        ),
        (
            "module m {\n  module inner { pub fn f() { return 1 } }\n}\nuse m.inner as i\nassert i.f() == 1\n",
            "private",
        ),
        ("use missing_item\n", "cannot be resolved"),
        (
            "module m {\n  pub fn f() { return 1 }\n}\nuse m.f.*\n",
            "must refer to a module",
        ),
        ("use super.x\n", "super"),
        (
            "module m {\n  pub fn f() { return 1 }\n  pub fn f() { return 2 }\n}\n",
            "already defines",
        ),
        (
            "use missing.{a, b}\n",
            "cannot be resolved",
        ),
        ("let x = 1\nx += 2\n", ""),
    ];
    for (i, (src, needle)) in errors.iter().enumerate() {
        if needle.is_empty() {
            // 最后一个对照组必须成功。
            assert!(run_source(src).is_ok(), "case {i}");
            continue;
        }
        let err = run_source(src).unwrap_err().to_string();
        assert!(err.contains(needle), "case {i}: expected {needle:?} in {err:?}");
    }
}

#[test]
fn comments_compound_assignments_and_for_each() {
    let src = r#"
// 行注释与可嵌套块注释均被支持。
/* 外层注释 /* 内层注释 */ 仍在外层 */
let marker = "// 不是注释 /* 也不是 */"
assert marker == "// 不是注释 /* 也不是 */"

let x = 2
x += 3
assert x == 5
x -= 1
assert x == 4
x *= 6
assert x == 24
x /= 4
assert x == 6
x %= 4
assert x == 2
x **= 5
assert x == 32
set x += 8
assert x == 40
set x **= 2
assert x == 1600

// 函数可以更新全局变量（包括行内 `+=`）。
let counter = 0
fn bump(by) {
  counter += by
  return counter
}
assert bump(2) == 2
assert bump(3) == 5
assert counter == 5

// 可迭代对象只求值一次；数组与字符串均可 for-in 遍历。
let calls = 0
fn make_items() {
  calls += 1
  return [10, 20, 30]
}
let total = 0
for v in make_items() {
  total += v
}
assert calls == 1
assert total == 60

let joined = ""
for ch in "luck" {
  joined += ch
}
assert joined == "luck"

let picked = []
for n in 1..=6 {
  if n == 2 {
    continue
  }
  if n == 6 {
    break
  }
  picked = append(picked, n)
}
assert picked == [1, 3, 4, 5]

let pairs = 0
for a in [1, 2] {
  for b in [3, 4, 5] {
    pairs += 1
  }
}
assert pairs == 6

let outer = 9
for outer in [1, 2, 3] {
  if outer == 2 {
    assert true
  }
}
assert outer == 9
print x
print joined
"#;
    let res = run(src);
    assert_eq!(res.outputs, vec!["x = 1600", "joined = luck"]);
    let asm = compile_source(src, "asm").unwrap();
    let parsed = parse_asm(&asm).unwrap();
    verify_asm(&parsed).unwrap();
    let via_asm = run_asm_source(&asm).unwrap();
    assert_eq!(res.outputs, via_asm.outputs);
    let opt = optimize_asm(&parsed);
    verify_asm(&opt).unwrap();
    assert_eq!(run_asm(&opt).unwrap().outputs, res.outputs);

    // 注释词法与 for-in 经格式化后仍能解析并运行。
    let program = parse_source(src).unwrap();
    let formatted = luck::ast::render_program(&program);
    let reparsed = parse_source(&formatted).unwrap();
    assert_eq!(luck::ast::render_program(&reparsed), formatted);
    assert_eq!(run(&formatted).outputs, res.outputs);
    assert!(run_source("let x = 1 /* 未闭合").unwrap_err().to_string().contains("unterminated"));
}

#[test]
fn compile_pipeline_report_and_speed_verification() {
    // 结构化编译报告必须覆盖完整管线，并在宽松预算内完成多模块程序编译。
    let module_count = 48usize;
    let mut src = String::new();
    for i in 0..module_count {
        src.push_str(&format!(
            "module m{i} {{\n  pub fn f{i}(x) {{ return x + {i} }}\n}}\n"
        ));
    }
    src.push_str("let total = m0.f0(1) + m47.f47(2)\nassert total == 50\n");
    let report = compile_report_source(&src).unwrap();
    assert_eq!(report.modules, module_count);
    assert_eq!(report.functions, module_count);
    assert!(report.source_statements > report.expanded_statements);
    assert!(report.instructions > 0);
    assert!(report.labels > 0);
    assert!(report.total_ns >= report.verify_ns);
    assert!(
        report.total_ns < 5_000_000_000,
        "compile pipeline exceeded 5s budget: {} ns",
        report.total_ns
    );
    let again = compile_report_source(&src).unwrap();
    assert_eq!(report.instructions, again.instructions);
    assert_eq!(report.labels, again.labels);
    assert_eq!(report.functions, again.functions);
    assert_eq!(report.expanded_statements, again.expanded_statements);

    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples/modules/main.luck");
    let file_report = compile_report_file(path.to_str().unwrap()).unwrap();
    assert_eq!(file_report.modules, 2);
    assert!(file_report.functions >= 4);
    assert!(file_report.instructions > 0);
    assert!(compile_report_source("let x = missing\n").is_err());

    let out = std::process::Command::new(env!("CARGO_BIN_EXE_luck"))
        .arg("compile")
        .arg(&path)
        .arg("--stats")
        .output()
        .unwrap();
    assert!(out.status.success(), "{:?}", out);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("\"ok\": true"), "{text}");
    assert!(text.contains("\"verified\": true"), "{text}");
    assert!(text.contains("\"modules\": 2"), "{text}");
    assert!(text.contains("\"pipeline\":"), "{text}");
}

#[test]
fn four_force_sector_builtins() {
    // 四力规范扇区层：电磁 U(1)、弱 SU(2)、强 SU(3)、引力流动梯度的精确代数检查。
    let src = r#"
        let f = lorentz_force(1, 0, 0, 0, 0, 0, 1, 1, 0, 0)
        assert f[0] == 0
        assert f[1] == -1
        assert f[2] == 0
        assert lorentz_power(2, 1, 2, 3, 1, 0, 1) == 8
        let ef = flow_electric([1, 2], [3, 2], 1/2)
        assert ef[0] == -4
        assert ef[1] == 0
        assert charge_flux([1, 3, 5, 2]) == 1
        assert tidal_gradient(1, 2, 1/2) == 2
        let w = wilson_loop([1/4])
        assert re(w) == 0
        assert im(w) == 1
        assert wilson_loop([1/2]) == -1
        assert wilson_loop([2, 1]) == 1
        assert gauge_phase_sum([1/4, 1/2, 1/4]) == 1
        assert close(ab_phase(1, 1, 1), 1 / (2 * pi), 1e-12)
        let s = su2_bracket(1, 2)
        assert re(tensor_get(s, [0, 0])) == 0
        assert im(tensor_get(s, [0, 0])) == 1/2
        assert im(tensor_get(s, [1, 1])) == -1/2
        assert tensor_get(pauli(2), [0, 1]) == complex(0, -1)
        let c = su3_bracket(4, 5)
        assert im(tensor_get(c, [0, 0])) == 2
        assert im(tensor_get(c, [1, 1])) == 0
        assert im(tensor_get(c, [2, 2])) == -2
        assert tensor_get(gell_mann(8), [2, 2]) == -2
        assert hypercharge(-1, -1/2) == -1
        assert hypercharge(2/3, 1/2) == 1/3
        assert weak_charge(-1/2, -1) == -1
        assert color_singlet(1, 1, 1) == 1
        assert color_singlet(2, 1, 1) == 0
        assert color_triality(1, 0, 0) == 1
        assert color_triality(2, 0, 0) == 2
        assert color_triality(-1, 0, 0) == 2
        assert running_coupling(1/10, 1, 5) == 1/5
        assert coupling_ratio(1/2, 3/4) == 4/9
        print 7
    "#;
    let res = run(src);
    assert_eq!(res.outputs, vec!["7 = 7".to_string()]);

    // 参数错误必须报错，而不是静默给值。
    for bad in [
        "let x = pauli(4)\n",
        "let x = gell_mann(9)\n",
        "let x = su2_bracket(0, 1)\n",
        "let x = su3_bracket(1, 9)\n",
        "let x = color_singlet(1/2, 1, 1)\n",
        "let x = charge_flux([])\n",
        "let x = tidal_gradient(1, 2, 0)\n",
        "let x = flow_electric([1], [1, 2], 1)\n",
        "let x = ab_phase(1, 1, 0)\n",
        "let x = running_coupling(1, 1, 1)\n",
        "let x = coupling_ratio(1, 0)\n",
    ] {
        assert!(run_source(bad).is_err(), "expected error for {bad}");
    }
}

#[test]
fn four_force_asm_opcodes_and_compilation() {
    // 手写 Luck-ASM 直接使用四力扇区指令；验证报告不得把它们记为通用 BUILTIN。
    let asm_src = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/forces_demo.asm"),
    )
    .unwrap();
    let instrs = parse_asm(&asm_src).unwrap();
    let report = verify_asm(&instrs).unwrap();
    assert!(report.builtins.is_empty(), "{:?}", report.builtins);
    let res = run_asm(&instrs).unwrap();
    assert_eq!(res.outputs, vec!["forces_ok = 1".to_string()]);

    // 高层调用下降到专用操作码，而不是通用 BUILTIN。
    // 用变量作为实参，避免常量折叠把整条查询折成字面量，从而真正覆盖到操作码下降。
    let src = r#"
        let q = 1
        let vx = 1
        let dz = 1
        let f = lorentz_force(q, 0, 0, 0, 0, 0, dz, vx, 0, 0)
        assert f[1] == -1
        assert lorentz_power(q, 6, 0, 0, 2, vx, 0) == 12
        let flow = [1, 3]
        assert charge_flux(flow) == 2
        let turns = [1/2]
        assert wilson_loop(turns) == -1
        assert hypercharge(q, 0) == 2
        assert weak_charge(1/2, q) == 1
        assert color_singlet(q, q, q) == 1
        assert color_triality(q, 0, 0) == 1
        assert tidal_gradient(q, 2, q) == 1
        print 3
    "#;
    let asm = compile_source(src, "asm").unwrap();
    for op in [
        "LORENTZ_FORCE",
        "LORENTZ_POWER",
        "CHARGE_FLUX",
        "WILSON_LOOP",
        "HYPERCHARGE",
        "WEAK_CHARGE",
        "COLOR_SINGLET",
        "COLOR_TRIALITY",
        "TIDAL_GRADIENT",
    ] {
        assert!(asm.contains(op), "missing {op} in:\n{asm}");
    }
    let parsed = parse_asm(&asm).unwrap();
    verify_asm(&parsed).unwrap();
    assert_eq!(run_asm(&parsed).unwrap().outputs, run(src).outputs);
}

#[test]
fn pnp_constant_folding_optimizes_without_changing_outputs() {
    // P-NP 精确代数（有限格点分支势、绕行量、ZMod 周期相位）在编译期折叠：
    // 分支条件变成常量，指令数减少，输出与未优化版本一致。
    let src = r#"
        let clauses = [[0, 1, 2]]
        if factorized_branch_potential(3, [[0, 1, 2]], [-1, -1, -1], 0, 1) == 1 {
          print 1
        }
        if winding([1, 1, -1]) == 1 {
          print 9
        }
        assert zmod(7, -1) == 6
        assert cycle_phase(5, 2, 0) == 3
        repeat 0 { print 5 }
        while 0 == 1 { print 6 }
        print clauses
    "#;
    let program = parse_source(src).unwrap();
    let analysis = analyze(&program);
    let unopt = luck::asm::compile_program(&program, &analysis).unwrap();
    let folded = luck::optimizer::optimize_program(&program);
    let opt = luck::asm::compile_program(&folded, &analysis).unwrap();
    assert!(opt.len() < unopt.len(), "optimizer did not shrink code");
    let a = run_asm(&unopt).unwrap();
    let b = run_asm(&opt).unwrap();
    assert_eq!(a.outputs, b.outputs);
    assert!(
        !opt.iter().any(
            |i| matches!(i, luck::asm::AsmInstr::Builtin(n, _) if n == "factorized_branch_potential")
        ),
        "P-NP branch potential should be folded away"
    );
    // print 的表达式标签不能被改写成常量。
    assert!(b.outputs.iter().any(|o| o == "clauses = [[0, 1, 2]]"), "{:?}", b.outputs);
    assert!(b.outputs.iter().any(|o| o == "9 = 9"), "{:?}", b.outputs);
    assert!(b.outputs.iter().all(|o| !o.starts_with("winding(")), "{:?}", b.outputs);

    // 求值失败的查询不得被优化器吞掉：运行期仍报同样的错。
    let err_src = "assert zmod(0, 1) == 0\n";
    let err_program = parse_source(err_src).unwrap();
    let err_folded = luck::optimizer::optimize_program(&err_program);
    let err_analysis = analyze(&err_program);
    let err_asm = luck::asm::compile_program(&err_folded, &err_analysis).unwrap();
    assert!(run_asm(&err_asm).is_err());
    assert!(run_source(err_src).is_err());
}

#[test]
fn phase_bottom_layer_primitives() {
    // 相位底层：规范相位、绕数、U(1) 阶、Z_q 量子化、Majorana、共轭、相对相位、中微子振荡。
    let src = r#"
        assert phase_canon(7/4) == 3/4
        assert phase_canon(-1/4) == 3/4
        assert phase_canon(1) == 0
        assert phase_winding(7/4) == 1
        assert phase_winding(-1/4) == -1
        assert phase_order(3/4) == 4
        assert phase_order(2/3) == 3
        assert phase_order(4) == 1
        assert phase_order(sqrt(2)) == 0
        assert phase_quantized(3/4, 4) == 1
        assert phase_quantized(3/4, 2) == 0
        assert phase_majorana(1/2) == 1
        assert phase_majorana(1/4) == 0
        assert phase_conj(1/4) == 3/4
        assert phase_diff(1/4, 1/2) == 3/4
        assert flavor_osc(1/8, 1/4) == 1/2
        assert flavor_osc(1/8, 1/2) == 0
        assert flavor_osc(1/4, 1/4) == 1
        assert flavor_osc(1/8, 1/8) == 1/4
        print 5
    "#;
    assert_eq!(run(src).outputs, vec!["5 = 5".to_string()]);

    // 错误路径：q 必须 >= 1；参数缺失/类型错都要报错。
    assert!(run_source("assert phase_quantized(1/2, 0) == 1\n").is_err());
    assert!(run_source("assert phase_order() == 1\n").is_err());
    assert!(run_source("assert phase_canon(1i) == 0\n").is_err());

    // 相位底层也有专用 ASM 操作码。
    let asm = compile_source(
        "let q = 4\nassert phase_quantized(3/4, q) == 1\nassert phase_order(3/4) == q\nassert phase_canon(7/4) == 3/4\nprint 1\n",
        "asm",
    )
    .unwrap();
    for op in ["PHASE_QUANTIZED", "PHASE_ORDER", "PHASE_CANON"] {
        assert!(asm.contains(op), "missing {op} in:\n{asm}");
    }
    let parsed = parse_asm(&asm).unwrap();
    verify_asm(&parsed).unwrap();
    assert_eq!(run_asm(&parsed).unwrap().outputs, vec!["1 = 1".to_string()]);

    // 示例文件必须在 Luck VM 与优化路径下一致。
    let ex = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/phase_bottom.luck"),
    )
    .unwrap();
    let res = run(&ex);
    let asm = compile_source(&ex, "asm").unwrap();
    let via_asm = run_asm(&parse_asm(&asm).unwrap()).unwrap();
    assert_eq!(res.outputs, via_asm.outputs);
}

#[test]
fn build_cache_lucky_package() {
    // 自带 SHA-256 的已知向量。
    assert_eq!(
        luck::cache::sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        luck::cache::sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );

    let dir = std::env::temp_dir().join(format!("luck_cache_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let src_path = dir.join("prog.luck");
    fs::create_dir_all(&dir).unwrap();
    fs::write(&src_path, "let x = 1 + 2\nprint x\nassert x == 3\n").unwrap();

    let first = luck::cache::build_file(src_path.to_str().unwrap(), &dir).unwrap();
    assert!(!first.cached);
    assert!(first.bytes > 0);
    assert!(dir.join(&first.artifact).exists());
    assert!(dir.join("manifest.tsv").exists());
    let text = fs::read_to_string(dir.join(&first.artifact)).unwrap();
    let via_asm = run_asm(&parse_asm(&text).unwrap()).unwrap();
    assert_eq!(via_asm.outputs, vec!["x = 3".to_string()]);

    // 第二次命中缓存，键与外层产物不变。
    let second = luck::cache::build_file(src_path.to_str().unwrap(), &dir).unwrap();
    assert!(second.cached);
    assert_eq!(second.hash, first.hash);
    assert_eq!(second.artifact, first.artifact);
    assert_eq!(second.bytes, first.bytes);

    // 源文件改变 → 新键、重新编译。
    fs::write(&src_path, "let x = 1 + 2\nprint x + 10\n").unwrap();
    let third = luck::cache::build_file(src_path.to_str().unwrap(), &dir).unwrap();
    assert!(!third.cached);
    assert_ne!(third.hash, first.hash);
    assert_ne!(third.artifact, first.artifact);

    // 产物被破坏 → 不能当命中，必须重编并恢复。
    fs::write(dir.join(&third.artifact), "GARBAGE\n").unwrap();
    let fourth = luck::cache::build_file(src_path.to_str().unwrap(), &dir).unwrap();
    assert!(!fourth.cached);
    assert_eq!(fourth.hash, third.hash);
    let repaired = fs::read_to_string(dir.join(&fourth.artifact)).unwrap();
    assert!(parse_asm(&repaired).is_ok());

    // 清理：只允许看起来像构建目录的目录。
    assert!(luck::cache::clean_cache(&dir).unwrap());
    assert!(!dir.exists());
    assert!(luck::cache::clean_cache(&dir).unwrap() == false);
    let other = dir.clone();
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("keep.txt"), "x").unwrap();
    assert!(luck::cache::clean_cache(&other).is_err());
    let _ = fs::remove_dir_all(&other);
}

#[test]
fn self_hosted_compiler_runs_on_luck_vm() {
    // luck_in_luck.luck 是 Luck 写的 mini-Luck→Luck-ASM 编译器（bootstrap level 0）：
    // 在 Luck VM 里运行它，取出它生成的 ASM，再 verify + run。
    let src = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/luck_in_luck.luck"),
    )
    .unwrap();
    let res = run(&src);
    let joined = res.outputs.join("\n");
    let lines: Vec<&str> = joined.lines().collect();
    let start = lines
        .iter()
        .position(|l| l.ends_with("===LUCKASM_BEGIN==="))
        .expect("missing begin marker");
    let end = lines
        .iter()
        .position(|l| l.ends_with("===LUCKASM_END==="))
        .expect("missing end marker");
    let mut body: Vec<&str> = lines[start + 1..end].to_vec();
    assert!(!body.is_empty());
    let prefix = "program = ";
    assert!(body[0].starts_with(prefix), "{:?}", body[0]);
    body[0] = &body[0][prefix.len()..];
    let asm_text = body.join("\n") + "\n";
    let instrs = parse_asm(&asm_text).unwrap();
    let report = verify_asm(&instrs).unwrap();
    assert_eq!(report.functions, 0);
    assert!(report.builtins.is_empty());
    let out = run_asm(&instrs).unwrap();
    assert!(
        out.outputs.iter().any(|o| o == "a = 55"),
        "{:?}",
        out.outputs
    );
    assert!(
        out.outputs.iter().any(|o| o == "b + a = 144"),
        "{:?}",
        out.outputs
    );
}

#[test]
fn file_io_and_env_builtins() {
    let dir = std::env::temp_dir().join(format!("luck_io_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("io.txt");
    let p = path.to_str().unwrap();
    let first = format!(
        r#"
        assert file_exists("{p}") == 0
        let n = write_file("{p}", "hello\nluck")
        assert n == 10
        assert file_exists("{p}") == 1
        print 1
    "#
    );
    assert_eq!(run(&first).outputs, vec!["1 = 1".to_string()]);
    let src = format!(
        r#"
        let s = read_file("{p}")
        assert len(s) == 10
        assert s == "hello\nluck"
        print 1
    "#
    );
    let asm = compile_source(&src, "asm").unwrap();
    let via = run_asm(&parse_asm(&asm).unwrap()).unwrap();
    assert_eq!(via.outputs, vec!["1 = 1".to_string()]);

    assert!(run_source("let s = read_file(\"/nonexistent/luck_missing_file.txt\")\n").is_err());
    assert!(run_source("let n = write_file(1, \"x\")\n").is_err());
    assert!(run_source("let n = env(1)\n").is_err());
    assert!(run_source("let x = file_exists([1])\n").is_err());

    std::env::set_var("LUCK_TEST_ENV_VAR", "phase42");
    let r = run("let v = env(\"LUCK_TEST_ENV_VAR\")\nprint v\n");
    assert_eq!(r.outputs, vec!["v = phase42".to_string()]);
    std::env::remove_var("LUCK_TEST_ENV_VAR");
    let r = run("let v = env(\"LUCK_TEST_ENV_NOT_SET_XYZ\")\nassert v == \"\"\n");
    assert_eq!(r.steps, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn reserved_constant_names_are_rejected() {
    for bad in [
        "let pi = 0\n",
        "let e = 1\n",
        "let tau = 2\n",
        "fn f(pi) { return pi }\n",
        "let x = 1\nfor e in 0..2 {\n  print e\n}\n",
    ] {
        let a = analyze_source(bad).unwrap();
        assert!(!a.errors.is_empty(), "expected error for {bad:?}");
    }
    let r = run("assert pi > 3\nassert e > 2\nassert tau > 6\n");
    assert_eq!(r.steps, 0);
}

#[test]
fn luckc_self_hosted_compiler_compiles_functions_strings_arrays() {
    // luckc.luck（Luck 写的编译器）通过 read_file/env/write_file 读入并编译
    // 一个使用函数、字符串、数组、短路条件的程序，产物必须通过 verify_asm 且可执行。
    let dir = std::env::temp_dir().join(format!("luckc_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let src_path = dir.join("in.luck");
    let out_path = dir.join("out.lasm");
    let prog = r#"
fn add(x, y) {
  return x + y
}
fn greet(name) {
  return "hi " + name
}
let xs = [1, 2, 3]
let total = add(xs[0], xs[2])
print total
print greet("luck")
if total == 4 and xs[1] == 2 {
  print 7
}
"#;
    fs::write(&src_path, prog).unwrap();
    let compiler = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/selfhost/luckc.luck"),
    )
    .unwrap();
    std::env::set_var("LUCK_SRC", src_path.to_str().unwrap());
    std::env::set_var("LUCK_OUT", out_path.to_str().unwrap());
    let r = run_source(&compiler);
    std::env::remove_var("LUCK_SRC");
    std::env::remove_var("LUCK_OUT");
    let r = r.unwrap();
    assert!(
        r.outputs.iter().any(|o| o.contains("luckc done")),
        "{:?}",
        r.outputs
    );
    let asm = fs::read_to_string(&out_path).unwrap();
    let instrs = parse_asm(&asm).unwrap();
    let report = verify_asm(&instrs).unwrap();
    assert_eq!(report.functions, 2);
    let out = run_asm(&instrs).unwrap();
    assert!(out.outputs.iter().any(|o| o == "total = 4"), "{:?}", out.outputs);
    assert!(
        out.outputs.iter().any(|o| o == "greet ( \"luck\" ) = hi luck"),
        "{:?}",
        out.outputs
    );
    assert!(out.outputs.iter().any(|o| o == "7 = 7"), "{:?}", out.outputs);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn string_array_runtime_and_add_accumulation() {
    let src = r#"
        let s = "abc"
        assert s[0] == "a"
        assert ord("A") == 65
        assert chr(66) == "B"
        let t = "x"
        set t = t + "y"
        set t = t + "z"
        assert t == "xyz"
        let xs = [1, 2]
        let ys = xs
        let zs = append(ys, 3)
        assert len(zs) == 3
        assert len(xs) == 2
        assert zs[2] == 3
        print t
    "#;
    let r = run(src);
    assert_eq!(r.outputs, vec!["t = xyz".to_string()]);
    let asm = compile_source(
        "let t = \"a\"\nset t = t + \"b\" + \"c\"\nassert t == \"abc\"\nprint t\n",
        "asm",
    )
    .unwrap();
    assert!(asm.contains("ADD_GLOBAL"), "{asm}");
    let parsed = parse_asm(&asm).unwrap();
    verify_asm(&parsed).unwrap();
    assert_eq!(run_asm(&parsed).unwrap().outputs, vec!["t = abc".to_string()]);
    // `x = x + e` 中 e 引用 x 时不能退化成就地累加
    let selfref = compile_source("let x = \"a\"\nset x = x + x\nprint x\n", "asm").unwrap();
    assert!(!selfref.contains("ADD_GLOBAL"), "{selfref}");
    assert_eq!(run_source("let x = \"a\"\nset x = x + x\nprint x\n").unwrap().outputs, vec!["x = aa".to_string()]);
    assert!(run_source("let x = ord(\"ab\")\n").is_err());
    assert!(run_source("let x = ord(\"\")\n").is_err());
    assert!(run_source("let x = chr(-1)\n").is_err());
    assert!(run_source("let x = chr(1114112)\n").is_err());
}

#[test]
fn append_in_place_is_copy_on_write_and_cond_branch_codegen() {
    let src = r#"
        let xs = [1]
        let ys = xs
        set xs = append(xs, 2)
        assert len(ys) == 1
        assert len(xs) == 2
        let s = "ab"
        set s = s + "c"
        assert s == "abc"
        let n = 0
        if n == 0 or n > 5 { print "zero" }
        if not (n == 1) and n <= 0 { print "branch" }
    "#;
    let r = run(src);
    assert_eq!(r.outputs, vec!["\"zero\" = zero", "\"branch\" = branch"]);
    let asm = compile_source(src, "asm").unwrap();
    assert!(asm.contains("APPEND_GLOBAL"), "{asm}");
    assert!(asm.contains("ADD_GLOBAL"), "{asm}");
    let parsed = parse_asm(&asm).unwrap();
    verify_asm(&parsed).unwrap();
    assert_eq!(
        run_asm(&parsed).unwrap().outputs,
        vec!["\"zero\" = zero", "\"branch\" = branch"]
    );
}

#[test]
fn holographic_scale_tail_merge_is_state_phase_safe() {
    // 两个分支具有完全相同的平衡尾部（同样的作用域与入口栈深/相位 Z3）→ 应共享尾部。
    let src = "\
PUSH 0
STORE_GLOBAL x
LOAD_GLOBAL x
JZ L1
PUSH 10
STORE_GLOBAL a
LOAD_GLOBAL a
PUSH 1
ADD
STORE_GLOBAL b
JMP END
LABEL L1
PUSH 20
STORE_GLOBAL a
LOAD_GLOBAL a
PUSH 1
ADD
STORE_GLOBAL b
JMP END
PUSH 0
LABEL END
LOAD_GLOBAL b
PRINT
HALT
";
    let instrs = parse_asm(src).unwrap();
    let opt = crate::asm::optimize_asm(&instrs);
    let text = crate::asm::render_asm(&opt);
    assert!(text.contains("holo_tail_"), "{text}");
    assert!(opt.len() < instrs.len(), "tail merge should remove instructions");
    verify_asm(&opt).unwrap();
    let r = run_asm(&opt).unwrap();
    assert_eq!(r.outputs, vec!["21".to_string()]);
    // 原程序（未合并）结果必须相同
    let r0 = run_asm(&instrs).unwrap();
    assert_eq!(r.outputs, r0.outputs);
}

#[test]
fn native_rust_backend_subset_smoke() {
    let src = "let a = 1\nlet b = a + 2\nprint b\n";
    let rs = compile_source(src, "rust").unwrap();
    assert!(rs.contains("fn main()"), "{rs}");
    assert!(rs.contains("lits_init"), "{rs}");
    assert!(rs.contains("add_v"), "{rs}");
    // 不在原生子集内的构造应显式报错而不是静默降级
    assert!(compile_source("let p = phase(1)\n", "rust").is_err());
}

#[test]
fn energy_projection_arithmetic_and_tensor_geometry() {
    // 整数=几何能量投影：加法并合、减法抵消、乘法张量积、事件劈分、
    // P=NP 能量=体积×相位与全息尺度几何（边界比特成本、块切、共享边界并合）。
    let src = "let a = energy_of_int(3)\nlet b = energy_of_int(5)\nlet c = energy_add(a, b)\nlet t = energy_tensor(a, b)\nassert energy_project(energy_add(a, b)) == 8\nassert energy_project(energy_sub(a, b)) == -2\nassert energy_project(t) == 15\nassert t.dim == 5\nassert t.phase == 15/32\nassert energy_phase(t) == energy_phase(a) * energy_phase(b)\nassert energy_volume(t) == 32\nassert energy_scale(c) == 3\nassert energy_boundary_cost(c) == 3\nassert energy_boundary_states(c) == 8\nassert energy_index_cost(8) == 3\nlet cut = energy_block_cut(c, 1)\nassert energy_project(cut) == 4\nassert energy_dim(cut) == 2\nassert energy_phase(cut) == energy_phase(c)\nassert energy_compose_cost(a, b, 1) == 4\nprint energy_project(t)\n";
    let res = run(src);
    let out = res.outputs.join("\n");
    assert!(out.contains("15"), "{out}");
    // 非整数不能提升为能量投影；负能量不能劈分；越界劈分/共享比特报错；
    // 非平坦密度（条数不被 2^m 整除）不能做块切。
    assert!(run_source("let x = energy_of_int(1/2)\n").is_err());
    assert!(run_source("let p = energy_branch(energy_of_int(3), 5)\n").is_err());
    assert!(run_source("let p = energy_branch(energy_of_int(-3), 1)\n").is_err());
    assert!(run_source("let p = energy_block_cut(energy_of_int(3), 1)\n").is_err());
    assert!(run_source("let p = energy_compose_cost(energy_of_int(8), energy_of_int(4), 5)\n").is_err());
}

#[test]
fn knowledge_hull_flux_bias_bands_dictionary_and_boundary_average() {
    let src = "let s = hull_state(7, 3)\nassert s.flux == 4\nassert s.bias == 2/5\nassert s.higher == 1\nassert hull_higher(3, 7) == 0\nassert hull_band(0, 3) == 0\nassert hull_band(4, 3) == 1\nassert hull_band(5, 3) == 2\nlet d = hull_dictionary(7, 3)\nassert d.q_true == 7/10\nassert d.q_ge_half == 1\nassert hull_flux_cell(5, 2, 3) == 0\nassert hull_average([1, 0, 1/2, 0]) == 3/8\nprint hull_flux(7, 3)\n";
    let res = run(src);
    assert!(res.outputs.join("\n").contains("4"));
    // 负能量拒绝；空边界表拒绝；能量超出胞腔拒绝
    assert!(run_source("let s = hull_state(-1, 2)\n").is_err());
    assert!(run_source("let a = hull_average([])\n").is_err());
    assert!(run_source("let b = hull_band(9, 3)\n").is_err());
}

#[test]
fn knowledge_hull_band_graph_spectrum_gap_and_rigidity() {
    let src = "assert hull_band_graph(0, 0, 0) == 1\nassert hull_band_graph(1, 2, 2) == 0\nassert hull_band_graph(2, 2, 1) == 1\nassert hull_children_sum(7, 3) == 10\nassert hull_child_phase_le_two(3/10, 6/10, 0) == 1\nassert hull_gap(3) == 1/8\nassert hull_threshold_live(1/16, 3, 1) == 1\nlet sp = hull_spectrum([1, 0, 1/2, 0])\nassert sp.mean == 3/8\nassert hull_spectrum_equal([1, 0, 1/2, 0], [0, 1/2, 0, 1]) == 1\nassert hull_rigidity([0, 0]) == 0\nassert hull_rigidity([1, 1]) == 1\nassert hull_rigidity([1, 0]) == 2\nprint hull_gap(2)\n";
    let res = run(src);
    assert!(res.outputs.join("\n").contains("0.25"));
    assert!(run_source("let x = hull_band_graph(3, 0, 0)\n").is_err());
    assert!(run_source("let x = hull_threshold_live(1/2, 3, 1)\n").is_err());
    assert!(run_source("let x = hull_spectrum([])\n").is_err());
}

#[test]
fn knowledge_hull_bias_spread_second_moment_and_walsh_moment() {
    let src = "let b = hull_bias_spread(7, 3)\nassert b.beta == 2/5\nassert b.second_moment_ratio == 29/25\nlet c = hull_children_phases(5/8, 2/5)\nassert c.p_true == 7/8\nassert c.p_false == 3/8\nlet s = hull_second_moment(7, 3, 4)\nassert s.ok == 1\nassert s.lhs == s.rhs\nassert hull_zero_order_walsh(10, 4) == 5/8\nassert hull_walsh_coeff(4, 4) == 1/4\nassert hull_cond_moment(4, 10) == 2/5\nprint hull_cond_moment(4, 10)\n";
    let res = run(src);
    assert!(res.outputs.join("\n").contains("0.4"));
    assert!(run_source("let x = hull_cond_moment(1, 0)\n").is_err());
    assert!(run_source("let x = hull_second_moment(9, 0, 4)\n").is_err());
}

#[test]
fn knowledge_hull_pair_triangulation_gap_and_bell() {
    let src = "let pp = hull_pair(3/4, 5/8)\nassert pp.bias == 1/11\nassert pp.triangle == 1\nassert pp.w1 == 1/8\nassert pp.forced_weight == 1/8\nassert hull_pair_val(3/4, 5/8, 1, -1) == 1/8\nlet lr = hull_linear_readings(3/4, 5/8)\nassert lr.sign == 1\nassert lr.threshold_bits_underdetermine == 1\nlet cb = hull_cube_triangulate(1/2, 3/4, 1/4)\nassert cb.w0 == 1/4\nlet bg = hull_bias_gap(7, 3, 4)\nassert bg.inv_energy == 1/10\nassert bg.pow_gap == 1/16\nassert bg.even_gap == 1/5\nassert bg.ok == 1\nlet bg0 = hull_bias_gap(4, 4, 3)\nassert bg0.tie_free == 1\nlet be = hull_bell(0, 0, 0)\nassert be.qTT == 1/4\nassert be.sum == 1\nassert be.ok == 1\nassert hull_bell(2, 0, 0).ok == 0\nlet b3 = hull_bell3(0, 0, 0, 0, 0, 0, 0)\nassert b3.min == 1\nassert b3.nonneg_count == 8\nassert hull_bell3(2, 0, 0, 0, 0, 0, 0).ok == 0\n";
    assert!(run_source(src).is_ok());
    assert!(run_source("let x = hull_pair(1/4)\n").is_err());
    assert!(run_source("let x = hull_bias_gap(7, 3, 130)\n").is_err());
}

#[test]
fn effects_aware_optimizer_dce_cse_and_failure_safety() {
    // 未使用且 total 的字面量绑定可删除；重复纯常量通过 CSE 复用绑定。
    let src = "let unused = 123\nlet a = 7\nlet b = 7\nassert b == 7\nprint b\n";
    let (analysis, optimized) = check_source(src).unwrap();
    assert!(analysis.errors.is_empty(), "{:?}", analysis.errors);
    let plan = luck::ast::render_program(&optimized);
    assert!(!plan.contains("let unused"), "{plan}");
    assert!(plan.contains("let b = a"), "{plan}");
    assert_eq!(run(src).outputs, vec!["b = 7".to_string()]);

    // 可能失败的求值即使结果未使用也不能被删除，否则会吞掉运行期错误。
    let div_zero = "let unused = 1 / 0\nprint 1\n";
    assert!(run_source(div_zero).is_err());
    let missing_io = "let unused = read_file(\"/definitely/missing/luck/file\")\nprint 1\n";
    assert!(run_source(missing_io).is_err());
    // 递归调用即使没有外部 I/O，也必须在资源耗尽时报错，不能被 DCE 删除。
    let recursive = "fn loop(x) { return loop(x) }\nlet unused = loop(1)\nprint 1\n";
    assert!(run_source(recursive).is_err());
    let (_, opt_rec) = check_source(recursive).unwrap();
    assert!(luck::ast::render_program(&opt_rec).contains("loop(1)"));

    // 赋值后不能复用旧表达式，避免把更新过的变量当旧值。
    let stale = "let a = 1\nlet b = 1\nset a = 2\nlet c = a\nassert b == 1\nassert c == 2\nprint c\n";
    let res = run(stale);
    assert_eq!(res.outputs, vec!["c = 2".to_string()]);
}

#[test]
fn linked_asm_ir_matches_vm_and_keeps_resource_limits() {
    let src = "fn add(a, b) { return a + b }\nlet x = 0\nrepeat 3 { set x = x + 1 }\nlet y = add(x, 4)\nif y == 7 { print \"ok\" } else { print \"bad\" }\n";
    let asm = compile_source(src, "asm").unwrap();
    let instrs = parse_asm(&asm).unwrap();
    let direct = run_asm(&instrs).unwrap();
    let link = luck::asm::link_asm(&instrs).unwrap();
    assert_eq!(link.instruction_count(), instrs.len());
    assert!(link.label_count() > 0);
    let linked = luck::asm::run_linked(&link).unwrap();
    assert_eq!(direct.outputs, linked.outputs);
    assert_eq!(direct.steps, linked.steps);
    assert_eq!(direct.cost, linked.cost);
    assert_eq!(direct.fields, linked.fields);
    assert_eq!(linked.outputs, vec!["\"ok\" = ok".to_string()]);

    // 同一资源限制也作用于已链接执行路径。
    let mut cfg = VmConfig::from_env();
    cfg.max_steps = 2;
    assert!(luck::asm::run_linked_with_config(&link, &cfg).is_err());
}

#[test]
fn cache_tracks_import_dependencies_and_rust_target() {
    let root = std::env::temp_dir().join(format!("luck_cache_dep_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let dir = root.join("lucky");
    fs::create_dir_all(&root).unwrap();
    let lib = root.join("lib.luck");
    let prog = root.join("prog.luck");
    fs::write(&lib, "let base = 2\n").unwrap();
    fs::write(&prog, "import \"lib.luck\"\nlet x = base + 3\nprint x\n").unwrap();

    let first = luck::cache::build_file(prog.to_str().unwrap(), &dir).unwrap();
    assert!(!first.cached);
    let text = fs::read_to_string(dir.join(&first.artifact)).unwrap();
    let out = run_asm(&parse_asm(&text).unwrap()).unwrap();
    assert_eq!(out.outputs, vec!["x = 5".to_string()]);
    let second = luck::cache::build_file(prog.to_str().unwrap(), &dir).unwrap();
    assert!(second.cached);
    assert_eq!(second.hash, first.hash);

    // 只改 import 依赖也必须使缓存失效并重编。
    fs::write(&lib, "let base = 8\n").unwrap();
    let third = luck::cache::build_file(prog.to_str().unwrap(), &dir).unwrap();
    assert!(!third.cached);
    assert_ne!(third.hash, first.hash);
    let text3 = fs::read_to_string(dir.join(&third.artifact)).unwrap();
    let out3 = run_asm(&parse_asm(&text3).unwrap()).unwrap();
    assert_eq!(out3.outputs, vec!["x = 11".to_string()]);
    let fourth = luck::cache::build_file(prog.to_str().unwrap(), &dir).unwrap();
    assert!(fourth.cached);
    assert_eq!(fourth.hash, third.hash);

    // 原生 Rust 目标同样内容寻址缓存并检验产物摘要。
    let rs1 = luck::cache::build_file_for_target(prog.to_str().unwrap(), &dir, "rust").unwrap();
    assert!(!rs1.cached);
    assert!(rs1.artifact.ends_with(".rs"), "{}", rs1.artifact);
    let rs_text = fs::read_to_string(dir.join(&rs1.artifact)).unwrap();
    assert!(rs_text.contains("fn main()"), "{rs_text}");
    let rs2 = luck::cache::build_file_for_target(prog.to_str().unwrap(), &dir, "rust").unwrap();
    assert!(rs2.cached);
    fs::write(dir.join(&rs1.artifact), "GARBAGE\n").unwrap();
    let rs3 = luck::cache::build_file_for_target(prog.to_str().unwrap(), &dir, "rust").unwrap();
    assert!(!rs3.cached);
    assert_eq!(rs3.hash, rs1.hash);
    let repaired = fs::read_to_string(dir.join(&rs3.artifact)).unwrap();
    assert!(repaired.contains("fn main()"));
    assert!(luck::cache::build_file_for_target(prog.to_str().unwrap(), &dir, "bogus").is_err());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn gradual_typing_static_checks_and_dynamic_fallback() {
    let good = "let a: number = 1.5e0\nlet b: rational = 1/2\nlet c: float = 1.5e0\nfn inc(x: number) -> number { return x + 1 }\nassert inc(2) == 3\n";
    let a = luck::analyze_source(good).unwrap();
    assert!(a.errors.is_empty(), "{:?}", a.errors);
    assert!(run_source(good).is_ok());

    for bad in [
        "let x: string = 1\n",
        "let x: rational = 1.5e0\n",
        "fn f(x: string) -> number { return x }\n",
        "fn g() -> string { return 1 }\n",
    ] {
        let analysis = luck::analyze_source(bad).unwrap();
        assert!(!analysis.errors.is_empty(), "应静态拒绝: {bad}");
    }

    // 未标注参数的函数返回 Unknown：静态层放行动态回退，正确值运行通过，错误值运行时拒绝。
    let dyn_ok = "fn id(x) { return x }\nlet ok: string = id(\"abc\")\nassert ok == \"abc\"\n";
    assert!(luck::analyze_source(dyn_ok).unwrap().errors.is_empty());
    assert!(run_source(dyn_ok).is_ok());
    let dyn_bad = "fn id(x) { return x }\nlet bad: string = id(5)\n";
    assert!(luck::analyze_source(dyn_bad).unwrap().errors.is_empty());
    let err = run_source(dyn_bad).unwrap_err().to_string();
    assert!(err.contains("type annotation"), "{err}");
}

#[test]
fn option_result_match_and_test_blocks() {
    let src = "let got = 0\nmatch some(41) {\n    Some(v) => { set got = v + 1 }\n    None => { set got = -1 }\n}\nassert got == 42\nlet n = none()\nmatch n {\n    Some(v) => { set got = v }\n    None => { set got = 7 }\n}\nassert got == 7\nmatch ok(\"yes\") {\n    Ok(v) => { if v == \"yes\" { set got = 1 } else { set got = 2 } }\n    Err(er) => { set got = 3 }\n}\nassert got == 1\nmatch err(\"bad\") {\n    Ok(v) => { set got = 4 }\n    Err(er) => { if er == \"bad\" { set got = 5 } else { set got = 6 } }\n}\nassert got == 5\nlet x = 3\nmatch x {\n    1 => { set got = 10 }\n    3 => { set got = 30 }\n    _ => { set got = 99 }\n}\nassert got == 30\nprint got\n";
    let res = run(src);
    assert_eq!(res.outputs, vec!["got = 30".to_string()]);

    let tests = "let base = 10\ntest \"root\" { assert base == 10 }\nmodule m {\n    test \"nested\" { assert 2 + 2 == 4 }\n}\n";
    let outcome = run_tests_source(tests).unwrap();
    assert_eq!(outcome.tests, 2);
    let failing = "test \"fail\" { assert 1 == 2 }\n";
    assert!(run_tests_source(failing).is_err());
}

#[test]
fn parallel_sum_is_exact_deterministic_and_rejects_non_numbers() {
    let mut items = Vec::new();
    for i in 1..=150 {
        items.push(i.to_string());
    }
    let src = format!(
        "let xs = [{}]\nlet total = parallel_sum(xs)\nassert total == 11325\nprint total\n",
        items.join(", ")
    );
    for _ in 0..3 {
        let res = run(&src);
        assert_eq!(res.outputs, vec!["total = 11325".to_string()]);
    }
    assert!(run_source("let bad = parallel_sum([1, \"x\"])\n").is_err());
}

#[test]
fn field_snapshot_cow_semantics_and_constfold_safety() {
    let base = "field flow = [1, 0, 2, 0]\nsnapshot old = flow\nregion A = {0, 1}\nflatten A\nassert field flow == [1/2, 1/2, 2, 0]\n";
    let res = run(base);
    assert_eq!(res.fields["flow"], vec![f(1, 2), f(1, 2), f(2, 1), f(0, 1)]);
    // 快照在 flatten 后仍保持原始场值（写时复制未污染共享快照）。
    assert_eq!(res.snapshots["old"], vec![f(1, 1), f(0, 1), f(2, 1), f(0, 1)]);
    let fold_src = format!("{base}repeat 0 {{ flatten A }}\nwhile 1 == 2 {{ flatten A }}\n");
    let parsed = parse_source(&fold_src).unwrap();
    let optimized = optimizer::optimize_program(&parsed);
    let plan = luck::ast::render_program(&optimized);
    assert!(!plan.contains("repeat 0"), "{plan}");
    assert!(!plan.contains("while"), "{plan}");
    // 可能除零的条件不能被常量折叠消去，运行期错误必须保留。
    assert!(run_source("let d = 0\nif 1 / d == 1 { print 1 } else { print 2 }\n").is_err());
}
