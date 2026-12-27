use luck::analyzer::analyze;
use luck::asm::{compile_program, parse_asm, render_asm};
use luck::optimizer::optimize_program;

fn run_ok(src: &str) {
    let program = luck::parse_source(src).expect("parse");
    let analysis = analyze(&program);
    assert!(analysis.errors.is_empty(), "analysis: {:?}", analysis.errors);
    let res = luck::run_program(&program, &analysis).unwrap_or_else(|e| panic!("run: {e}\n{src}"));
    let _ = res;
}

#[test]
fn hull_closure_builtins() {
    run_ok(r#"
let sw = hull_square_weights(3/4, 5/8)
assert sw.triangle == 1
assert sw.w0 == 1/4
assert sw.w1 == 1/8
assert sw.w2 == 5/8
assert sw.forced_weight == 1/8
assert sw.sign == 1
assert sw.sum == 1
assert sw.ok == 1
assert hull_square_weights(1/2, 1/2).sign == 0
assert hull_square_forced(1/2, 1/3) == 1/6
assert hull_square_sign(1/3, 1/2) == -1
assert hull_square_ok(3/2, 0) == 0
assert hull_bell_facet_ok(0, 0, 0) == 1
assert hull_bell_facet_ok(2, 0, 0) == 0
assert hull_bell_active(0, 0, 0) == 4
assert hull_bell3_facet_ok(0,0,0,0,0,0,0) == 1
assert hull_bell3_active(0,0,0,0,0,0,0) == 8
assert hull_bell3_facet_ok(2,0,0,0,0,0,0) == 0
assert hull_bell3_table(0,0,0,0,0,0,0).ok == 1
assert hull_bell3_table(0,0,0,0,0,0,0).w000 == 1/8
assert hull_bell3_table(0,0,0,0,0,0,0).sum == 1
assert hull_scaled_vertex_weight(2, -5/3, 1) == -1
assert hull_scaled_vertex_weight(2, -5/3, 0) == 2/3
let w2 = hull_facet_witness(2, 1)
assert w2.target_weight < 0
assert w2.other_weight >= 0
assert w2.ok == 1
let w3 = hull_facet_witness(3, 1)
assert w3.target_weight == -1
assert w3.other_weight == 2/7
assert w3.ok == 1
assert hull_doob_residual(1/2, 1/4, 3/4) == 0
assert hull_doob_ok(1/2, 1/4, 3/4) == 1
assert hull_doob_ok(1/2, 1, 0) == 1
let q = hull_scale_quotient(7, 0, 7, 1)
assert q.same_freq == 1
assert q.quotient_equal == 1
assert q.same_point == 0
assert q.quotient_identifies_not_equal == 1
let q2 = hull_scale_quotient(7, 0, 8, 1)
assert q2.quotient_equal == 0
let sc = hull_sphere_combo(1, [1/2, 1/2], [[1, 0, 0], [-1, 0, 0]])
assert sc.ok == 1
assert sc.weights_ok == 1
assert sc.points_on_sphere == 1
assert sc.norm2 == 0
assert hull_sphere_ok(1, [1/2, 1/2], [[2, 0, 0], [-2, 0, 0]]) == 0
let dj = hull_disjoint_join(3, 2, 5, 7)
assert dj.energy == 60
assert dj.et == 36
assert dj.ef == 24
assert dj.flux == 12
assert dj.ok == 1
assert hull_disjoint_energy(3, 2, 5, 7) == 60
assert hull_disjoint_flux(3, 2, 5, 7) == 12
assert hull_feature_code(0, 0) == 0
assert hull_feature(0, 0).dead == 1
assert hull_feature_code(4, 4) == 1
assert hull_feature(4, 4).tie_free == 1
assert hull_feature_code(5, 0) == 2
assert hull_feature(5, 0).forced == 1
assert hull_feature(5, 0).odd_energy == 1
assert hull_feature(5, 0).direction_required == 1
assert hull_feature_code(0, 3) == 3
assert hull_feature(0, 3).forced == -1
assert hull_feature_code(3, 2) == 4
assert hull_odd_energy(3, 2) == 1
"#);
}

#[test]
fn hull_scalars_constant_fold() {
    let src = r#"
let a = hull_flux(5, 3)
let b = hull_bias(5, 3)
let c = hull_square_forced(3/4, 5/8)
let d = hull_bell_facet_ok(0, 0, 0)
let e = hull_disjoint_energy(3, 2, 5, 7)
let f = hull_feature_code(4, 4)
print a + b + c + d + e + f
"#;
    let program = luck::parse_source(src).expect("parse");
    let analysis = analyze(&program);
    let opt = optimize_program(&program);
    let asm = compile_program(&opt, &analysis).expect("compile");
    let text = render_asm(&asm);
    let parsed = parse_asm(&text).expect("parse asm");
    luck::asm::verify_asm(&parsed).expect("verify");
    for name in ["hull_flux", "hull_bias", "hull_square_forced", "hull_bell_facet_ok", "hull_disjoint_energy", "hull_feature_code"] {
        assert!(!text.contains(name), "hull scalar {name} was not constant-folded:\n{text}");
    }
}
