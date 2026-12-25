#!/usr/bin/env python3
"""Self-tests for the GCA-Lang prototype."""
from __future__ import annotations

import random
import sys
import unittest
from fractions import Fraction
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))

import gca_lang as g  # noqa: E402


class TestGcaLang(unittest.TestCase):
    def test_flat_single_region(self):
        res = g.run_source(
            """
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
            """
        )
        self.assertEqual(res.fields["flow"], [Fraction(1, 2), Fraction(1, 2), Fraction(0)])
        self.assertEqual(res.mus["m"], Fraction(1))
        self.assertEqual(res.cost, Fraction(1, 4))  # Q_A = 1/2, kappa = 1 -> cost = 1/4
        self.assertEqual(res.steps, 2)

    def test_overlap_order_matters(self):
        base = """
        field flow = [1, 0, 0]
        region A = {0, 1}
        region B = {1, 2}
        snapshot ref = flow
        mu m = 0
        BODY
        """
        ab = g.run_source(
            base.replace("BODY", "flatten A\nflatten B\nupdate m using A from ref")
        )
        ba = g.run_source(
            base.replace("BODY", "flatten B\nflatten A\nupdate m using A from ref")
        )
        self.assertEqual(ab.fields["flow"], [Fraction(1, 2), Fraction(1, 4), Fraction(1, 4)])
        self.assertEqual(ba.fields["flow"], [Fraction(1, 2), Fraction(1, 2), Fraction(0)])
        self.assertNotEqual(ab.fields["flow"], ba.fields["flow"])
        # η = 1 - (1/32)/(1/2) = 15/16 in the first order; 1 in the second.
        self.assertEqual(ab.mus["m"], Fraction(15, 16))
        self.assertEqual(ba.mus["m"], Fraction(1))
        self.assertNotEqual(ab.mus["m"], ba.mus["m"])

    def test_td17_update_order(self):
        src = """
        field flow = [1, 0]
        region A = {0, 1}
        snapshot ref = flow
        mu m = 0
        BODY
        """
        before = g.run_source(
            src.replace("BODY", "update m using A from ref\nflatten A")
        )
        after = g.run_source(
            src.replace("BODY", "flatten A\nupdate m using A from ref")
        )
        self.assertEqual(before.mus["m"], Fraction(0))
        self.assertEqual(after.mus["m"], Fraction(1))

    def test_region_syntax_ranges_and_duplicates(self):
        res = g.run_source(
            """
            field flow = [1, 0, 2, 0]
            region A = {0..1, 1}
            region B = {2, 3}
            flatten A
            assert field flow == [1/2, 1/2, 2, 0]
            flatten B
            assert field flow == [1/2, 1/2, 1, 1]
            """
        )
        self.assertEqual(res.fields["flow"], [Fraction(1, 2), Fraction(1, 2), Fraction(1), Fraction(1)])

    def test_repeat_and_cost(self):
        res = g.run_source(
            """
            field flow = [1, 0, 0]
            region A = {0, 1}
            repeat 2 {
                flatten A
            }
            assert energy A == 0
            """
        )
        self.assertEqual(res.steps, 2)
        self.assertEqual(res.cost, Fraction(1, 4))
        # second flatten cost is zero
        self.assertEqual(res.ledger[1]["cost"], "0")

    def test_analyzer_laminar_vs_overlap(self):
        laminar = """
        field flow = [1, 0, 2, -1]
        region L = {0, 1}
        region R = {2, 3}
        region All = {0, 1, 2, 3}
        flatten L
        flatten R
        flatten All
        """
        a, opt = g.check_source(laminar)
        self.assertTrue(a.laminar)
        self.assertFalse(any("GCA6c" in w for w in a.warnings))
        self.assertTrue(any("GCA6a/b" in info for info in a.infos))
        # nested absorption reduces the whole laminar plan to the big region
        plan = g.render_program(opt)
        self.assertEqual([ln for ln in plan.splitlines() if ln.startswith("flatten")], ["flatten All"])

        overlap = """
        field flow = [1, 0, 0]
        region A = {0, 1}
        region B = {1, 2}
        flatten A
        flatten B
        """
        a2, opt2 = g.check_source(overlap)
        self.assertFalse(a2.laminar)
        self.assertTrue(any("GCA6c" in w for w in a2.warnings))
        plan2 = g.render_program(opt2)
        self.assertEqual(
            [ln for ln in plan2.splitlines() if ln.startswith("flatten")],
            ["flatten A", "flatten B"],
        )

    def test_td17_warning(self):
        a, _ = g.check_source(
            """
            field flow = [1, 0, 0]
            region A = {0, 1}
            region B = {1, 2}
            snapshot ref = flow
            mu m = 0
            flatten A
            update m using B from ref
            """
        )
        self.assertTrue(any("TD17" in w for w in a.warnings))

    def test_optimizer_preserves_field_and_cost_on_laminar_programs(self):
        rng = random.Random(20261225)
        regions = {
            "A": (0, 1),
            "B": (2, 3),
            "C": (0, 1, 2, 3),
            "D": (4, 5),
            "E": (0, 1, 2, 3, 4, 5),
        }
        for _ in range(40):
            vals = [rng.randint(-3, 3) for _ in range(6)]
            seq = [rng.choice(list(regions)) for _ in range(rng.randint(1, 7))]
            decls = "\n".join(
                f"region {name} = {{{', '.join(map(str, idx))}}}" for name, idx in regions.items()
            )
            body = "\n".join(f"flatten {name}" for name in seq)
            src = f"field flow = [{', '.join(map(str, vals))}]\n{decls}\n{body}\n"
            analysis, optimized = g.check_source(src)
            self.assertTrue(analysis.laminar)
            orig = g.run_source(src)
            opt_res = g.Interpreter(g.analyze(g.parse_source(src))).run(optimized)
            self.assertEqual(orig.fields["flow"], opt_res.fields["flow"], msg=(vals, seq))
            self.assertEqual(orig.cost, opt_res.cost, msg=(vals, seq))

    def test_zero_baseline_progress_errors(self):
        with self.assertRaises(g.EvalError):
            g.run_source(
                """
                field flow = [1, 0]
                region A = {0, 1}
                flatten A
                snapshot flat = flow
                mu m = 0
                update m using A from flat
                """
            )

    def test_assert_failure(self):
        with self.assertRaises(g.EvalError):
            g.run_source(
                """
                field flow = [1, 0]
                region A = {0, 1}
                flatten A
                assert field flow == [1, 0]
                """
            )

    def test_parse_error(self):
        with self.assertRaises(g.ParseError):
            g.parse_source("flatten A B\n")

    def test_kappa_param(self):
        res = g.run_source(
            """
            param kappa = 2
            field flow = [1, 0, 0]
            region A = {0, 1}
            flatten A
            """
        )
        self.assertEqual(res.cost, Fraction(1, 2))

    def test_examples_run(self):
        for path in sorted((ROOT / "examples").glob("*.gca")):
            with self.subTest(path=path.name):
                src = path.read_text(encoding="utf-8")
                orig = g.run_source(src)
                analysis, optimized = g.check_source(src)
                self.assertFalse(analysis.errors)
                opt_res = g.Interpreter(analysis).run(optimized)
                self.assertEqual(orig.fields, opt_res.fields, msg=path.name)
                self.assertEqual(orig.mus, opt_res.mus, msg=path.name)
                self.assertEqual(orig.cost, opt_res.cost, msg=path.name)


if __name__ == "__main__":
    unittest.main()
