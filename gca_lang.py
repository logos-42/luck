#!/usr/bin/env python3
"""GCA-Lang: a small, executable prototype language for gravity-field control.

The language is a concrete surface syntax for the algebra formalized in
`ProjectionPhysics/GravityControl.lean` (GCA0–GCA7) and the μ bridge in
`ProjectionPhysics/MuFieldCoupling.lean` (TD11–TD18).

Semantics (all exact rational arithmetic):
  field f = [v_0, ..., v_{n-1}]       finite flow field on n cells
  region A = {i, ...}                 control region A ⊆ {0..n-1}
  flatten A on f                      P_A: replace f|A by its mean
  snapshot ref = f                    copy of the current field
  update mu using A from ref          η = 1 − Q_A(f)/Q_A(ref); μ ← μ + η(1−μ)
  print ... / assert ...              observability and executable checks

Cost ledger uses GCA7: each flatten costs κ·Q_A(v)/2, with κ = 1 by default.

This is a formal control-algebra prototype.  It does not implement a physical
controller and does not close the "second input gap" (where the flattening
power comes from).  No new physics claim is made.
"""
from __future__ import annotations

import argparse
import json
import re
import sys
from dataclasses import dataclass, field as dc_field
from decimal import Decimal, localcontext
from fractions import Fraction
from pathlib import Path
from typing import Any, Iterable


# ───────────────────────────── errors ─────────────────────────────

class GcaError(Exception):
    """Base error with optional source line."""

    def __init__(self, message: str, line: int | None = None):
        self.line = line
        if line is not None:
            super().__init__(f"line {line}: {message}")
        else:
            super().__init__(message)


class ParseError(GcaError):
    pass


class CheckError(GcaError):
    pass


class EvalError(GcaError):
    pass


# ───────────────────────────── numbers ─────────────────────────────

def parse_number(text: str) -> Fraction:
    return Fraction(text)


def fmt_fraction(x: Fraction) -> str:
    """Exact display: integer, terminating decimal, or reduced fraction."""
    if x.denominator == 1:
        return str(x.numerator)
    d = x.denominator
    while d % 2 == 0:
        d //= 2
    while d % 5 == 0:
        d //= 5
    if d == 1:
        with localcontext() as ctx:
            ctx.prec = 80
            s = format(Decimal(x.numerator) / Decimal(x.denominator), "f")
        if "." in s:
            s = s.rstrip("0").rstrip(".")
        return s or "0"
    return f"{x.numerator}/{x.denominator}"


def fmt_field(values: Iterable[Fraction]) -> str:
    return "[" + ", ".join(fmt_fraction(v) for v in values) + "]"


# ───────────────────────────── lexer ─────────────────────────────

@dataclass(frozen=True)
class Token:
    kind: str
    value: str
    line: int


_TOKEN_RE = re.compile(
    r"""
      (?P<COMMENT>\#[^\n]*)
    | (?P<WS>[ \t\r]+)
    | (?P<NEWLINE>\n)
    | (?P<DOTDOT>\.\.)
    | (?P<OP>==|!=|<=|>=|<|>|=)
    | (?P<NUMBER>-?\d+/\d+|-?\d+(?:\.\d+)?)
    | (?P<IDENT>[A-Za-z_][A-Za-z0-9_]*)
    | (?P<PUNCT>[\[\]{}(),])
    | (?P<MISMATCH>.)
    """,
    re.VERBOSE,
)


def lex(source: str) -> list[Token]:
    tokens: list[Token] = []
    line = 1
    for m in _TOKEN_RE.finditer(source):
        kind = m.lastgroup or "MISMATCH"
        value = m.group(0)
        if kind in ("COMMENT", "WS"):
            continue
        if kind == "NEWLINE":
            tokens.append(Token("NEWLINE", "\n", line))
            line += 1
            continue
        if kind == "MISMATCH":
            raise ParseError(f"unexpected character {value!r}", line)
        tokens.append(Token(kind, value, line))
    tokens.append(Token("EOF", "", line))
    return tokens


# ───────────────────────────── AST ─────────────────────────────

@dataclass
class FieldDecl:
    name: str
    values: list[Fraction]
    line: int


@dataclass
class RegionDecl:
    name: str
    indices: tuple[int, ...]
    line: int


@dataclass
class SnapshotDecl:
    name: str
    source: str
    line: int


@dataclass
class MuDecl:
    name: str
    value: Fraction
    line: int


@dataclass
class ParamDecl:
    name: str
    value: Fraction
    line: int


@dataclass
class Flatten:
    region: str
    field_name: str | None
    line: int


@dataclass
class UpdateMu:
    mu: str
    region: str
    snapshot: str
    field_name: str | None
    line: int


@dataclass
class Expr:
    kind: str
    name: str | None = None
    region: str | None = None
    source: str | None = None
    field_name: str | None = None
    value: Fraction | None = None
    line: int = 0


@dataclass
class Print:
    expr: Expr
    line: int


@dataclass
class AssertScalar:
    left: Expr
    op: str
    right: Expr
    line: int


@dataclass
class AssertField:
    name: str
    op: str
    values: list[Fraction]
    line: int


@dataclass
class Repeat:
    count: int
    body: list[Any]
    line: int


Statement = Any


# ───────────────────────────── parser ─────────────────────────────

class Parser:
    def __init__(self, tokens: list[Token]):
        self.tokens = tokens
        self.pos = 0

    @property
    def cur(self) -> Token:
        return self.tokens[self.pos]

    def peek(self, offset: int = 1) -> Token:
        idx = min(self.pos + offset, len(self.tokens) - 1)
        return self.tokens[idx]

    def advance(self) -> Token:
        tok = self.cur
        if tok.kind != "EOF":
            self.pos += 1
        return tok

    def skip_newlines(self) -> None:
        while self.cur.kind == "NEWLINE":
            self.advance()

    def expect(self, kind: str | None = None, value: str | None = None) -> Token:
        tok = self.cur
        if kind is not None and tok.kind != kind:
            raise ParseError(f"expected {kind}, got {tok.kind} {tok.value!r}", tok.line)
        if value is not None and tok.value != value:
            raise ParseError(f"expected {value!r}, got {tok.value!r}", tok.line)
        return self.advance()

    def expect_keyword(self, word: str) -> Token:
        tok = self.expect("IDENT")
        if tok.value != word:
            raise ParseError(f"expected keyword {word!r}, got {tok.value!r}", tok.line)
        return tok

    def expect_ident(self) -> Token:
        return self.expect("IDENT")

    def expect_number(self) -> tuple[Fraction, Token]:
        tok = self.expect("NUMBER")
        return parse_number(tok.value), tok

    def expect_int(self) -> tuple[int, Token]:
        value, tok = self.expect_number()
        if value.denominator != 1:
            raise ParseError(f"expected integer, got {tok.value!r}", tok.line)
        return value.numerator, tok

    def expect_stmt_end(self) -> None:
        if self.cur.kind in ("NEWLINE", "EOF"):
            if self.cur.kind == "NEWLINE":
                self.advance()
            return
        raise ParseError(
            f"expected end of statement, got {self.cur.value!r}", self.cur.line
        )

    def parse_program(self) -> list[Statement]:
        stmts: list[Statement] = []
        self.skip_newlines()
        while self.cur.kind != "EOF":
            stmts.append(self.parse_statement())
            self.skip_newlines()
        return stmts

    def parse_block(self) -> list[Statement]:
        # assumes '{' already consumed
        stmts: list[Statement] = []
        self.skip_newlines()
        while not (self.cur.kind == "PUNCT" and self.cur.value == "}"):
            if self.cur.kind == "EOF":
                raise ParseError("unterminated block, expected '}'", self.cur.line)
            stmts.append(self.parse_statement())
            self.skip_newlines()
        self.expect("PUNCT", "}")
        return stmts

    def parse_statement(self) -> Statement:
        tok = self.cur
        if tok.kind != "IDENT":
            raise ParseError(f"expected statement keyword, got {tok.value!r}", tok.line)
        kw = tok.value
        if kw == "field":
            return self.parse_field_decl()
        if kw == "region":
            return self.parse_region_decl()
        if kw == "snapshot":
            return self.parse_snapshot_decl()
        if kw == "mu":
            return self.parse_mu_decl()
        if kw == "param":
            return self.parse_param_decl()
        if kw == "flatten":
            return self.parse_flatten()
        if kw == "update":
            return self.parse_update()
        if kw == "print":
            return self.parse_print()
        if kw == "assert":
            return self.parse_assert()
        if kw == "repeat":
            return self.parse_repeat()
        raise ParseError(f"unknown statement {kw!r}", tok.line)

    def parse_field_decl(self) -> FieldDecl:
        line = self.expect_keyword("field").line
        name = self.expect_ident().value
        self.expect("OP", "=")
        self.expect("PUNCT", "[")
        values: list[Fraction] = []
        if not (self.cur.kind == "PUNCT" and self.cur.value == "]"):
            while True:
                value, _ = self.expect_number()
                values.append(value)
                if self.cur.kind == "PUNCT" and self.cur.value == ",":
                    self.advance()
                    continue
                break
        self.expect("PUNCT", "]")
        self.expect_stmt_end()
        return FieldDecl(name, values, line)

    def parse_region_decl(self) -> RegionDecl:
        line = self.expect_keyword("region").line
        name = self.expect_ident().value
        self.expect("OP", "=")
        self.expect("PUNCT", "{")
        indices: list[int] = []
        if not (self.cur.kind == "PUNCT" and self.cur.value == "}"):
            while True:
                start, tok = self.expect_int()
                if self.cur.kind == "DOTDOT":
                    self.advance()
                    end, _ = self.expect_int()
                    if end < start:
                        raise ParseError(
                            f"region range {start}..{end} runs backwards", tok.line
                        )
                    indices.extend(range(start, end + 1))
                else:
                    indices.append(start)
                if self.cur.kind == "PUNCT" and self.cur.value == ",":
                    self.advance()
                    continue
                break
        self.expect("PUNCT", "}")
        self.expect_stmt_end()
        return RegionDecl(name, tuple(sorted(set(indices))), line)

    def parse_snapshot_decl(self) -> SnapshotDecl:
        line = self.expect_keyword("snapshot").line
        name = self.expect_ident().value
        self.expect("OP", "=")
        source = self.expect_ident().value
        self.expect_stmt_end()
        return SnapshotDecl(name, source, line)

    def parse_mu_decl(self) -> MuDecl:
        line = self.expect_keyword("mu").line
        name = self.expect_ident().value
        self.expect("OP", "=")
        value, _ = self.expect_number()
        self.expect_stmt_end()
        return MuDecl(name, value, line)

    def parse_param_decl(self) -> ParamDecl:
        line = self.expect_keyword("param").line
        name = self.expect_ident().value
        self.expect("OP", "=")
        value, _ = self.expect_number()
        self.expect_stmt_end()
        return ParamDecl(name, value, line)

    def parse_flatten(self) -> Flatten:
        line = self.expect_keyword("flatten").line
        region = self.expect_ident().value
        field_name = None
        if self.cur.kind == "IDENT" and self.cur.value == "on":
            self.advance()
            field_name = self.expect_ident().value
        self.expect_stmt_end()
        return Flatten(region, field_name, line)

    def parse_update(self) -> UpdateMu:
        line = self.expect_keyword("update").line
        mu = self.expect_ident().value
        self.expect_keyword("using")
        region = self.expect_ident().value
        self.expect_keyword("from")
        snapshot = self.expect_ident().value
        field_name = None
        if self.cur.kind == "IDENT" and self.cur.value == "on":
            self.advance()
            field_name = self.expect_ident().value
        self.expect_stmt_end()
        return UpdateMu(mu, region, snapshot, field_name, line)

    def parse_print(self) -> Print:
        line = self.expect_keyword("print").line
        expr = self.parse_expr()
        self.expect_stmt_end()
        return Print(expr, line)

    def parse_assert(self) -> Statement:
        line = self.expect_keyword("assert").line
        if self.cur.kind == "IDENT" and self.cur.value == "field":
            self.advance()
            name = self.expect_ident().value
            op_tok = self.expect("OP")
            if op_tok.value not in ("==", "!="):
                raise ParseError(
                    f"field assertion only supports == or !=, got {op_tok.value!r}",
                    op_tok.line,
                )
            self.expect("PUNCT", "[")
            values: list[Fraction] = []
            if not (self.cur.kind == "PUNCT" and self.cur.value == "]"):
                while True:
                    value, _ = self.expect_number()
                    values.append(value)
                    if self.cur.kind == "PUNCT" and self.cur.value == ",":
                        self.advance()
                        continue
                    break
            self.expect("PUNCT", "]")
            self.expect_stmt_end()
            return AssertField(name, op_tok.value, values, line)
        left = self.parse_expr()
        op_tok = self.expect("OP")
        if op_tok.value not in ("==", "!=", "<", "<=", ">", ">="):
            raise ParseError(f"bad comparison operator {op_tok.value!r}", op_tok.line)
        right = self.parse_expr()
        self.expect_stmt_end()
        return AssertScalar(left, op_tok.value, right, line)

    def parse_repeat(self) -> Repeat:
        line = self.expect_keyword("repeat").line
        count, _ = self.expect_int()
        self.expect("PUNCT", "{")
        body = self.parse_block()
        self.expect_stmt_end()
        return Repeat(count, body, line)

    def parse_expr(self) -> Expr:
        tok = self.cur
        if tok.kind == "NUMBER":
            self.advance()
            return Expr("number", value=parse_number(tok.value), line=tok.line)
        if tok.kind != "IDENT":
            raise ParseError(f"expected expression, got {tok.value!r}", tok.line)
        kw = tok.value
        self.advance()
        if kw == "field":
            name = self.expect_ident().value
            return Expr("field", name=name, line=tok.line)
        if kw == "energy":
            region = self.expect_ident().value
            field_name = None
            if self.cur.kind == "IDENT" and self.cur.value == "on":
                self.advance()
                field_name = self.expect_ident().value
            return Expr("energy", region=region, field_name=field_name, line=tok.line)
        if kw == "mu":
            name = self.expect_ident().value
            return Expr("mu", name=name, line=tok.line)
        if kw == "massfactor":
            name = self.expect_ident().value
            return Expr("massfactor", name=name, line=tok.line)
        if kw == "progress":
            region = self.expect_ident().value
            self.expect_keyword("from")
            source = self.expect_ident().value
            field_name = None
            if self.cur.kind == "IDENT" and self.cur.value == "on":
                self.advance()
                field_name = self.expect_ident().value
            return Expr(
                "progress", region=region, source=source, field_name=field_name, line=tok.line
            )
        if kw == "cost":
            return Expr("cost", line=tok.line)
        if kw == "steps":
            return Expr("steps", line=tok.line)
        raise ParseError(f"unknown expression {kw!r}", tok.line)


def parse_source(source: str) -> list[Statement]:
    return Parser(lex(source)).parse_program()


# ───────────────────────────── algebra ─────────────────────────────

def region_mean(region: tuple[int, ...], values: list[Fraction]) -> Fraction:
    return sum((values[i] for i in region), Fraction(0)) / len(region)


def flatten_field(region: tuple[int, ...], values: list[Fraction]) -> list[Fraction]:
    mean = region_mean(region, values)
    out = list(values)
    for i in region:
        out[i] = mean
    return out


def fluctuation_energy(region: tuple[int, ...], values: list[Fraction]) -> Fraction:
    mean = region_mean(region, values)
    return sum(((values[i] - mean) ** 2 for i in region), Fraction(0))


def progress(region: tuple[int, ...], current: list[Fraction], ref: list[Fraction]) -> Fraction:
    q0 = fluctuation_energy(region, ref)
    if q0 == 0:
        raise EvalError(
            "progress is undefined: reference snapshot is already flat on this region (Q=0)"
        )
    q = fluctuation_energy(region, current)
    return 1 - q / q0


# ───────────────────────────── static analysis ─────────────────────────────

@dataclass
class Analysis:
    fields: dict[str, list[Fraction]] = dc_field(default_factory=dict)
    regions: dict[str, tuple[int, ...]] = dc_field(default_factory=dict)
    snapshots: dict[str, str] = dc_field(default_factory=dict)
    mus: dict[str, Fraction] = dc_field(default_factory=dict)
    params: dict[str, Fraction] = dc_field(default_factory=dict)
    flatten_ops: list[Flatten] = dc_field(default_factory=list)
    update_ops: list[UpdateMu] = dc_field(default_factory=list)
    relations: list[tuple[str, str, str]] = dc_field(default_factory=list)
    warnings: list[str] = dc_field(default_factory=list)
    infos: list[str] = dc_field(default_factory=list)
    errors: list[str] = dc_field(default_factory=list)

    @property
    def laminar(self) -> bool:
        return all(rel in ("disjoint", "subset", "superset", "equal") for _, _, rel in self.relations)


def relation(a: tuple[int, ...], b: tuple[int, ...]) -> str:
    sa, sb = set(a), set(b)
    if sa == sb:
        return "equal"
    inter = sa & sb
    if not inter:
        return "disjoint"
    if sa < sb:
        return "subset"
    if sb < sa:
        return "superset"
    return "partial-overlap"


def _walk_stmts(stmts: list[Statement]) -> Iterable[Statement]:
    for st in stmts:
        yield st
        if isinstance(st, Repeat):
            yield from _walk_stmts(st.body)


def analyze(program: list[Statement]) -> Analysis:
    a = Analysis()
    default_field = "flow"

    # Pass 1: declarations + reference validation in source order.
    def check_region_against_fields(region_name: str, line: int) -> None:
        if region_name not in a.regions:
            a.errors.append(f"line {line}: unknown region {region_name!r}")
            return
        region = a.regions[region_name]
        if not region:
            a.errors.append(f"line {line}: region {region_name!r} is empty")
        if a.fields:
            n = len(next(iter(a.fields.values())))
            bad = [i for i in region if i < 0 or i >= n]
            if bad:
                a.errors.append(
                    f"line {line}: region {region_name!r} has indices outside 0..{n - 1}: {bad}"
                )

    def check_field_ref(name: str | None, line: int) -> str:
        fname = name or default_field
        if fname not in a.fields:
            a.errors.append(f"line {line}: unknown field {fname!r}")
        return fname

    for st in _walk_stmts(program):
        if isinstance(st, FieldDecl):
            if st.name in a.fields:
                a.errors.append(f"line {st.line}: duplicate field {st.name!r}")
            elif not st.values:
                a.errors.append(f"line {st.line}: field {st.name!r} must be non-empty")
            else:
                if a.fields:
                    n0 = len(next(iter(a.fields.values())))
                    if len(st.values) != n0:
                        a.errors.append(
                            f"line {st.line}: field {st.name!r} has length {len(st.values)}, "
                            f"expected {n0} (all fields share one cell grid)"
                        )
                a.fields[st.name] = st.values
        elif isinstance(st, RegionDecl):
            if st.name in a.regions:
                a.errors.append(f"line {st.line}: duplicate region {st.name!r}")
            else:
                a.regions[st.name] = st.indices
        elif isinstance(st, SnapshotDecl):
            if st.name in a.snapshots:
                a.errors.append(f"line {st.line}: duplicate snapshot {st.name!r}")
            elif st.source not in a.fields:
                a.errors.append(f"line {st.line}: snapshot source field {st.source!r} is unknown")
            else:
                a.snapshots[st.name] = st.source
        elif isinstance(st, MuDecl):
            if st.name in a.mus:
                a.errors.append(f"line {st.line}: duplicate mu state {st.name!r}")
            else:
                a.mus[st.name] = st.value
                if not (0 <= st.value <= 1):
                    a.warnings.append(
                        f"line {st.line}: mu {st.name!r} initial value {fmt_fraction(st.value)} "
                        "is outside the usual [0, 1] window"
                    )
        elif isinstance(st, ParamDecl):
            if st.name != "kappa":
                a.errors.append(
                    f"line {st.line}: unknown parameter {st.name!r} (only 'kappa' is defined)"
                )
            elif st.value <= 0:
                a.errors.append(f"line {st.line}: kappa must be > 0")
            else:
                a.params[st.name] = st.value
        elif isinstance(st, Flatten):
            check_field_ref(st.field_name, st.line)
            check_region_against_fields(st.region, st.line)
            a.flatten_ops.append(st)
        elif isinstance(st, UpdateMu):
            if st.mu not in a.mus:
                a.errors.append(f"line {st.line}: unknown mu state {st.mu!r}")
            if st.snapshot not in a.snapshots:
                a.errors.append(f"line {st.line}: unknown snapshot {st.snapshot!r}")
            check_field_ref(st.field_name, st.line)
            check_region_against_fields(st.region, st.line)
            a.update_ops.append(st)
        elif isinstance(st, Print):
            _check_expr(st.expr, a, check_field_ref, check_region_against_fields)
        elif isinstance(st, AssertScalar):
            _check_expr(st.left, a, check_field_ref, check_region_against_fields)
            _check_expr(st.right, a, check_field_ref, check_region_against_fields)
        elif isinstance(st, AssertField):
            if st.name not in a.fields:
                a.errors.append(f"line {st.line}: unknown field {st.name!r}")
        elif isinstance(st, Repeat):
            if st.count <= 0:
                a.errors.append(f"line {st.line}: repeat count must be >= 1")
            if st.count > 1000:
                a.errors.append(f"line {st.line}: repeat count {st.count} exceeds limit 1000")

    # Region relations among regions actually used by flatten.
    used = sorted({op.region for op in a.flatten_ops if op.region in a.regions})
    for i, ra in enumerate(used):
        for rb in used[i + 1 :]:
            rel = relation(a.regions[ra], a.regions[rb])
            a.relations.append((ra, rb, rel))
            if rel == "partial-overlap":
                a.warnings.append(
                    f"GCA6c: regions {ra} and {rb} partially overlap; flatten {ra} and "
                    f"flatten {rb} do NOT commute — execution order changes the field"
                )
            elif rel in ("subset", "superset"):
                small, big = (ra, rb) if rel == "subset" else (rb, ra)
                a.infos.append(
                    f"GCA6b: {small} ⊆ {big}; the two controls commute and flatten {big} "
                    f"absorbs flatten {small} in the final field (for adjacent controls the "
                    f"total cost is also preserved by variance decomposition)"
                )
    if len(used) >= 2 and a.laminar:
        a.infos.append(
            "GCA6a/b: flatten region family is laminar (pairwise disjoint or nested); "
            "all flatten operators commute as field maps"
        )

    # Feedback-order check (TD17): update μ reads Q on its region.
    for up in a.update_ops:
        if up.region not in a.regions:
            continue
        for fl in a.flatten_ops:
            if fl.region not in a.regions:
                continue
            if set(a.regions[up.region]) & set(a.regions[fl.region]):
                a.warnings.append(
                    f"TD17: update {up.mu} reads field on {up.region} while flatten {fl.region} "
                    f"changes it (regions intersect) — moving the update across the flatten "
                    f"changes η and μ"
                )
    # Deduplicate warnings while preserving order.
    a.warnings = list(dict.fromkeys(a.warnings))
    return a


def _check_expr(expr: Expr, a: Analysis, check_field_ref, check_region_against_fields) -> None:
    if expr.kind == "number":
        return
    if expr.kind == "field":
        if expr.name not in a.fields:
            a.errors.append(f"line {expr.line}: unknown field {expr.name!r}")
    elif expr.kind in ("mu", "massfactor"):
        if expr.name not in a.mus:
            a.errors.append(f"line {expr.line}: unknown mu state {expr.name!r}")
    elif expr.kind == "energy":
        check_field_ref(expr.field_name, expr.line)
        check_region_against_fields(expr.region, expr.line)
    elif expr.kind == "progress":
        check_field_ref(expr.field_name, expr.line)
        check_region_against_fields(expr.region, expr.line)
        if expr.source not in a.snapshots:
            a.errors.append(f"line {expr.line}: unknown snapshot {expr.source!r}")
    elif expr.kind in ("cost", "steps"):
        return
    else:
        a.errors.append(f"line {expr.line}: unknown expression kind {expr.kind!r}")


# ───────────────────────────── optimizer ─────────────────────────────

def optimize_program(program: list[Statement]) -> list[Statement]:
    """Conservative algebraic normalization.

    Only rewrites that preserve both the final field and the cost ledger:
      * P_A; P_A  -> P_A                 (GCA1 idempotence; second cost is 0)
      * P_A; P_B  -> P_B; P_A  for disjoint A, B (GCA6a; energies add independently)
      * P_A; P_B  -> P_big  for nested A, B (GCA6b absorption; by variance
        decomposition Q_big(v) = Q_small(v) + Q_big(P_small v), so the total
        ledger cost is unchanged as well)

    Overlapping regions are never reordered or absorbed.
    """
    regions: dict[str, tuple[int, ...]] = {}
    for st in _walk_stmts(program):
        if isinstance(st, RegionDecl):
            regions[st.name] = st.indices
    return _optimize_block(program, regions)


def _optimize_block(
    stmts: list[Statement], regions: dict[str, tuple[int, ...]]
) -> list[Statement]:
    current: list[Statement] = []
    for st in stmts:
        if isinstance(st, Repeat):
            current.append(Repeat(st.count, _optimize_block(st.body, regions), st.line))
        else:
            current.append(st)

    changed = True
    while changed:
        changed = False

        # Pass 1: adjacent identical flatten -> one; adjacent nested pair -> big one.
        pass1: list[Statement] = []
        for st in current:
            if pass1 and isinstance(st, Flatten) and isinstance(pass1[-1], Flatten):
                prev = pass1[-1]
                if (prev.field_name or "flow") == (st.field_name or "flow"):
                    if prev.region == st.region:
                        changed = True
                        continue  # idempotence; second application costs 0
                    if prev.region in regions and st.region in regions:
                        rel = relation(regions[prev.region], regions[st.region])
                        if rel == "subset":  # prev ⊆ st, st is the big one
                            pass1[-1] = st
                            changed = True
                            continue
                        if rel == "superset":  # st ⊆ prev, prev is the big one
                            changed = True
                            continue
            pass1.append(st)

        # Pass 2: sort maximal runs of consecutive flatten on the same field whose
        # regions are all pairwise disjoint.  This is a cost-preserving commutation.
        pass2: list[Statement] = []
        i = 0
        while i < len(pass1):
            st = pass1[i]
            if not isinstance(st, Flatten):
                pass2.append(st)
                i += 1
                continue
            run = [st]
            j = i + 1
            while (
                j < len(pass1)
                and isinstance(pass1[j], Flatten)
                and (pass1[j].field_name or "flow") == (st.field_name or "flow")
            ):
                run.append(pass1[j])
                j += 1
            known = all(op.region in regions for op in run)
            pairwise_disjoint = known and all(
                relation(regions[run[a].region], regions[run[b].region]) == "disjoint"
                for a in range(len(run))
                for b in range(a + 1, len(run))
            )
            if len(run) > 1 and pairwise_disjoint:
                sorted_run = sorted(run, key=lambda op: op.region)
                if [op.region for op in sorted_run] != [op.region for op in run]:
                    changed = True
                pass2.extend(sorted_run)
            else:
                pass2.extend(run)
            i = j
        current = pass2
    return current


# ───────────────────────────── interpreter ─────────────────────────────

@dataclass
class RunResult:
    fields: dict[str, list[Fraction]]
    snapshots: dict[str, list[Fraction]]
    mus: dict[str, Fraction]
    cost: Fraction
    steps: int
    outputs: list[str]
    warnings: list[str]
    ledger: list[dict[str, Any]]
    analysis: Analysis


class Interpreter:
    def __init__(self, analysis: Analysis):
        self.a = analysis
        self.fields: dict[str, list[Fraction]] = {}
        self.regions: dict[str, tuple[int, ...]] = {}
        self.snapshots: dict[str, list[Fraction]] = {}
        self.mus: dict[str, Fraction] = {}
        self.kappa: Fraction = Fraction(1)
        self.cost: Fraction = Fraction(0)
        self.steps: int = 0
        self.outputs: list[str] = []
        self.warnings: list[str] = []
        self.ledger: list[dict[str, Any]] = []
        self.default_field = "flow"

    def field_name(self, name: str | None) -> str:
        return name or self.default_field

    def run(self, program: list[Statement]) -> RunResult:
        self.exec_block(program)
        return RunResult(
            fields={k: list(v) for k, v in self.fields.items()},
            snapshots={k: list(v) for k, v in self.snapshots.items()},
            mus=dict(self.mus),
            cost=self.cost,
            steps=self.steps,
            outputs=list(self.outputs),
            warnings=list(self.warnings),
            ledger=list(self.ledger),
            analysis=self.a,
        )

    def exec_block(self, stmts: list[Statement]) -> None:
        for st in stmts:
            self.exec_stmt(st)

    def exec_stmt(self, st: Statement) -> None:
        if isinstance(st, FieldDecl):
            if st.name in self.fields:
                raise EvalError(f"duplicate field {st.name!r}", st.line)
            if not st.values:
                raise EvalError(f"field {st.name!r} must be non-empty", st.line)
            if self.fields:
                n0 = len(next(iter(self.fields.values())))
                if len(st.values) != n0:
                    raise EvalError(
                        f"field {st.name!r} has length {len(st.values)}, expected {n0}", st.line
                    )
            self.fields[st.name] = list(st.values)
        elif isinstance(st, RegionDecl):
            if st.name in self.regions:
                raise EvalError(f"duplicate region {st.name!r}", st.line)
            if not st.indices:
                raise EvalError(f"region {st.name!r} is empty", st.line)
            self.regions[st.name] = st.indices
        elif isinstance(st, SnapshotDecl):
            if st.name in self.snapshots:
                raise EvalError(f"duplicate snapshot {st.name!r}", st.line)
            if st.source not in self.fields:
                raise EvalError(f"unknown field {st.source!r}", st.line)
            self.snapshots[st.name] = list(self.fields[st.source])
        elif isinstance(st, MuDecl):
            if st.name in self.mus:
                raise EvalError(f"duplicate mu state {st.name!r}", st.line)
            self.mus[st.name] = st.value
        elif isinstance(st, ParamDecl):
            if st.name != "kappa":
                raise EvalError(f"unknown parameter {st.name!r}", st.line)
            if st.value <= 0:
                raise EvalError("kappa must be > 0", st.line)
            self.kappa = st.value
        elif isinstance(st, Flatten):
            self.do_flatten(st)
        elif isinstance(st, UpdateMu):
            self.do_update(st)
        elif isinstance(st, Print):
            value = self.eval_expr(st.expr)
            self.outputs.append(self.format_print(st.expr, value))
        elif isinstance(st, AssertScalar):
            left = self.eval_expr(st.left)
            right = self.eval_expr(st.right)
            assert isinstance(left, Fraction) and isinstance(right, Fraction)
            if not compare(left, st.op, right):
                raise EvalError(
                    f"assertion failed: {fmt_fraction(left)} {st.op} {fmt_fraction(right)}",
                    st.line,
                )
        elif isinstance(st, AssertField):
            if st.name not in self.fields:
                raise EvalError(f"unknown field {st.name!r}", st.line)
            actual = self.fields[st.name]
            ok = actual == st.values
            if (st.op == "==" and not ok) or (st.op == "!=" and ok):
                raise EvalError(
                    f"field assertion failed: field {st.name} is {fmt_field(actual)}, "
                    f"expected {st.op} {fmt_field(st.values)}",
                    st.line,
                )
        elif isinstance(st, Repeat):
            if st.count <= 0:
                raise EvalError("repeat count must be >= 1", st.line)
            for _ in range(st.count):
                self.exec_block(st.body)
        else:
            raise EvalError(f"unsupported statement {type(st).__name__}", getattr(st, "line", None))

    def region_of(self, name: str, line: int) -> tuple[int, ...]:
        if name not in self.regions:
            raise EvalError(f"unknown region {name!r}", line)
        region = self.regions[name]
        if not region:
            raise EvalError(f"region {name!r} is empty", line)
        if self.fields:
            n = len(next(iter(self.fields.values())))
            bad = [i for i in region if i < 0 or i >= n]
            if bad:
                raise EvalError(
                    f"region {name!r} has indices outside 0..{n - 1}: {bad}", line
                )
        return region

    def field_of(self, name: str | None, line: int) -> list[Fraction]:
        fname = self.field_name(name)
        if fname not in self.fields:
            raise EvalError(f"unknown field {fname!r}", line)
        return self.fields[fname]

    def do_flatten(self, st: Flatten) -> None:
        region = self.region_of(st.region, st.line)
        fname = self.field_name(st.field_name)
        values = self.field_of(st.field_name, st.line)
        q_before = fluctuation_energy(region, values)
        cost_added = self.kappa * q_before / 2
        self.cost += cost_added
        new_values = flatten_field(region, values)
        self.fields[fname] = new_values
        self.steps += 1
        self.ledger.append(
            {
                "step": self.steps,
                "op": "flatten",
                "region": st.region,
                "field": fname,
                "Q_before": fmt_fraction(q_before),
                "cost": fmt_fraction(cost_added),
                "field_after": [fmt_fraction(v) for v in new_values],
            }
        )

    def do_update(self, st: UpdateMu) -> None:
        if st.mu not in self.mus:
            raise EvalError(f"unknown mu state {st.mu!r}", st.line)
        if st.snapshot not in self.snapshots:
            raise EvalError(f"unknown snapshot {st.snapshot!r}", st.line)
        region = self.region_of(st.region, st.line)
        values = self.field_of(st.field_name, st.line)
        ref = self.snapshots[st.snapshot]
        if len(ref) != len(values):
            raise EvalError("snapshot and field lengths differ", st.line)
        q0 = fluctuation_energy(region, ref)
        if q0 == 0:
            raise EvalError(
                f"progress is undefined: snapshot {st.snapshot!r} is already flat on "
                f"region {st.region!r} (Q=0)",
                st.line,
            )
        q = fluctuation_energy(region, values)
        eta = 1 - q / q0
        mu_before = self.mus[st.mu]
        mu_after = mu_before + eta * (1 - mu_before)
        if not (0 <= eta <= 1):
            self.warnings.append(
                f"line {st.line}: η={fmt_fraction(eta)} outside [0,1] for update {st.mu}; "
                "the μ update formula is still evaluated, but check the control order/model"
            )
        if not (0 <= mu_after <= 1):
            self.warnings.append(
                f"line {st.line}: μ={fmt_fraction(mu_after)} leaves the [0,1] window"
            )
        self.mus[st.mu] = mu_after
        self.steps += 1
        self.ledger.append(
            {
                "step": self.steps,
                "op": "update",
                "mu": st.mu,
                "region": st.region,
                "snapshot": st.snapshot,
                "Q": fmt_fraction(q),
                "Q_ref": fmt_fraction(q0),
                "eta": fmt_fraction(eta),
                "mu_before": fmt_fraction(mu_before),
                "mu_after": fmt_fraction(mu_after),
            }
        )

    def eval_expr(self, expr: Expr) -> Fraction | list[Fraction]:
        if expr.kind == "number":
            assert expr.value is not None
            return expr.value
        if expr.kind == "field":
            if expr.name not in self.fields:
                raise EvalError(f"unknown field {expr.name!r}", expr.line)
            return list(self.fields[expr.name])
        if expr.kind == "mu":
            if expr.name not in self.mus:
                raise EvalError(f"unknown mu state {expr.name!r}", expr.line)
            return self.mus[expr.name]
        if expr.kind == "massfactor":
            if expr.name not in self.mus:
                raise EvalError(f"unknown mu state {expr.name!r}", expr.line)
            return 1 - self.mus[expr.name]
        if expr.kind == "energy":
            region = self.region_of(expr.region or "", expr.line)
            values = self.field_of(expr.field_name, expr.line)
            return fluctuation_energy(region, values)
        if expr.kind == "progress":
            region = self.region_of(expr.region or "", expr.line)
            if expr.source not in self.snapshots:
                raise EvalError(f"unknown snapshot {expr.source!r}", expr.line)
            values = self.field_of(expr.field_name, expr.line)
            return progress(region, values, self.snapshots[expr.source])
        if expr.kind == "cost":
            return self.cost
        if expr.kind == "steps":
            return Fraction(self.steps)
        raise EvalError(f"unsupported expression kind {expr.kind!r}", expr.line)

    def format_print(self, expr: Expr, value: Fraction | list[Fraction]) -> str:
        if expr.kind == "field":
            return f"field {expr.name} = {fmt_field(value)}"  # type: ignore[arg-type]
        if expr.kind == "energy":
            suffix = f" on {expr.field_name}" if expr.field_name else ""
            return f"energy {expr.region}{suffix} = {fmt_fraction(value)}"  # type: ignore[arg-type]
        if expr.kind == "mu":
            return f"mu {expr.name} = {fmt_fraction(value)}"  # type: ignore[arg-type]
        if expr.kind == "massfactor":
            return f"massfactor {expr.name} = {fmt_fraction(value)}"  # type: ignore[arg-type]
        if expr.kind == "progress":
            return f"progress {expr.region} from {expr.source} = {fmt_fraction(value)}"  # type: ignore[arg-type]
        if expr.kind == "cost":
            return f"cost = {fmt_fraction(value)}"  # type: ignore[arg-type]
        if expr.kind == "steps":
            return f"steps = {fmt_fraction(value)}"  # type: ignore[arg-type]
        return fmt_fraction(value) if isinstance(value, Fraction) else fmt_field(value)


def compare(a: Fraction, op: str, b: Fraction) -> bool:
    if op == "==":
        return a == b
    if op == "!=":
        return a != b
    if op == "<":
        return a < b
    if op == "<=":
        return a <= b
    if op == ">":
        return a > b
    if op == ">=":
        return a >= b
    raise EvalError(f"unknown operator {op!r}")


# ───────────────────────────── rendering ─────────────────────────────

def render_expr(expr: Expr) -> str:
    if expr.kind == "number":
        assert expr.value is not None
        return fmt_fraction(expr.value)
    if expr.kind == "field":
        return f"field {expr.name}"
    if expr.kind == "energy":
        suffix = f" on {expr.field_name}" if expr.field_name else ""
        return f"energy {expr.region}{suffix}"
    if expr.kind == "mu":
        return f"mu {expr.name}"
    if expr.kind == "massfactor":
        return f"massfactor {expr.name}"
    if expr.kind == "progress":
        suffix = f" on {expr.field_name}" if expr.field_name else ""
        return f"progress {expr.region} from {expr.source}{suffix}"
    if expr.kind in ("cost", "steps"):
        return expr.kind
    return expr.kind


def render_region(indices: tuple[int, ...]) -> str:
    return "{" + ", ".join(str(i) for i in indices) + "}"


def render_stmt(st: Statement, indent: int = 0) -> str:
    pad = " " * indent
    if isinstance(st, FieldDecl):
        return f"{pad}field {st.name} = [{', '.join(fmt_fraction(v) for v in st.values)}]"
    if isinstance(st, RegionDecl):
        return f"{pad}region {st.name} = {render_region(st.indices)}"
    if isinstance(st, SnapshotDecl):
        return f"{pad}snapshot {st.name} = {st.source}"
    if isinstance(st, MuDecl):
        return f"{pad}mu {st.name} = {fmt_fraction(st.value)}"
    if isinstance(st, ParamDecl):
        return f"{pad}param {st.name} = {fmt_fraction(st.value)}"
    if isinstance(st, Flatten):
        suffix = f" on {st.field_name}" if st.field_name else ""
        return f"{pad}flatten {st.region}{suffix}"
    if isinstance(st, UpdateMu):
        suffix = f" on {st.field_name}" if st.field_name else ""
        return f"{pad}update {st.mu} using {st.region} from {st.snapshot}{suffix}"
    if isinstance(st, Print):
        return f"{pad}print {render_expr(st.expr)}"
    if isinstance(st, AssertScalar):
        return f"{pad}assert {render_expr(st.left)} {st.op} {render_expr(st.right)}"
    if isinstance(st, AssertField):
        return f"{pad}assert field {st.name} {st.op} [{', '.join(fmt_fraction(v) for v in st.values)}]"
    if isinstance(st, Repeat):
        lines = [f"{pad}repeat {st.count} {{"]
        for child in st.body:
            lines.append(render_stmt(child, indent + 2))
        lines.append(f"{pad}}}")
        return "\n".join(lines)
    raise TypeError(f"cannot render {type(st).__name__}")


def render_program(program: list[Statement]) -> str:
    return "\n".join(render_stmt(st) for st in program) + "\n"


# ───────────────────────────── public helpers ─────────────────────────────

def run_source(source: str) -> RunResult:
    program = parse_source(source)
    analysis = analyze(program)
    if analysis.errors:
        raise CheckError("; ".join(analysis.errors))
    return Interpreter(analysis).run(program)


def check_source(source: str) -> tuple[Analysis, list[Statement]]:
    program = parse_source(source)
    analysis = analyze(program)
    optimized = optimize_program(program)
    return analysis, optimized


def result_to_json(result: RunResult) -> dict[str, Any]:
    return {
        "fields": {
            k: {"exact": [fmt_fraction(v) for v in vals]}
            for k, vals in result.fields.items()
        },
        "snapshots": {
            k: {"exact": [fmt_fraction(v) for v in vals]}
            for k, vals in result.snapshots.items()
        },
        "mus": {k: fmt_fraction(v) for k, v in result.mus.items()},
        "massfactor": {k: fmt_fraction(1 - v) for k, v in result.mus.items()},
        "cost": fmt_fraction(result.cost),
        "steps": result.steps,
        "outputs": result.outputs,
        "warnings": result.warnings,
        "ledger": result.ledger,
        "analysis": {
            "regions": {k: list(v) for k, v in result.analysis.regions.items()},
            "relations": [
                {"a": a, "b": b, "relation": rel} for a, b, rel in result.analysis.relations
            ],
            "laminar": result.analysis.laminar,
            "warnings": result.analysis.warnings,
            "infos": result.analysis.infos,
        },
    }


# ───────────────────────────── CLI ─────────────────────────────

def _load(path: str) -> str:
    return Path(path).read_text(encoding="utf-8")


def cmd_run(args: argparse.Namespace) -> int:
    source = _load(args.file)
    program = parse_source(source)
    analysis = analyze(program)
    for warning in analysis.warnings:
        print(f"warning: {warning}", file=sys.stderr)
    for info in analysis.infos:
        if args.verbose:
            print(f"info: {info}", file=sys.stderr)
    if analysis.errors:
        for err in analysis.errors:
            print(f"error: {err}", file=sys.stderr)
        return 2
    result = Interpreter(analysis).run(program)
    for warning in result.warnings:
        print(f"warning: {warning}", file=sys.stderr)
    if args.json:
        print(json.dumps(result_to_json(result), ensure_ascii=False, indent=2))
        return 0
    for line in result.outputs:
        print(line)
    if not args.no_summary:
        print("-- final --")
        for name, values in result.fields.items():
            print(f"field {name} = {fmt_field(values)}")
        for name, mu in result.mus.items():
            print(f"mu {name} = {fmt_fraction(mu)}")
            print(f"massfactor {name} = {fmt_fraction(1 - mu)}")
        print(f"cost = {fmt_fraction(result.cost)}")
        print(f"steps = {result.steps}")
    return 0


def cmd_check(args: argparse.Namespace) -> int:
    source = _load(args.file)
    program = parse_source(source)
    analysis = analyze(program)
    optimized = optimize_program(program)
    if args.json:
        print(
            json.dumps(
                {
                    "regions": {k: list(v) for k, v in analysis.regions.items()},
                    "relations": [
                        {"a": a, "b": b, "relation": rel}
                        for a, b, rel in analysis.relations
                    ],
                    "laminar": analysis.laminar,
                    "warnings": analysis.warnings,
                    "infos": analysis.infos,
                    "errors": analysis.errors,
                    "optimized": render_program(optimized),
                },
                ensure_ascii=False,
                indent=2,
            )
        )
        return 1 if analysis.errors else 0
    for err in analysis.errors:
        print(f"error: {err}", file=sys.stderr)
    for warning in analysis.warnings:
        print(f"warning: {warning}")
    for info in analysis.infos:
        print(f"info: {info}")
    if not analysis.errors:
        if analysis.laminar:
            print("laminar: yes (all flatten controls commute as field maps)")
        else:
            print("laminar: no (overlapping controls make order semantic)")
        print("-- optimized plan --")
        print(render_program(optimized), end="")
    return 1 if analysis.errors else 0


def cmd_compile(args: argparse.Namespace) -> int:
    source = _load(args.file)
    program = parse_source(source)
    analysis = analyze(program)
    if analysis.errors:
        for err in analysis.errors:
            print(f"error: {err}", file=sys.stderr)
        return 2
    optimized = optimize_program(program)
    if args.json:
        print(
            json.dumps(
                {
                    "laminar": analysis.laminar,
                    "warnings": analysis.warnings,
                    "infos": analysis.infos,
                    "program": [
                        {"line": getattr(st, "line", None), "text": render_stmt(st)}
                        for st in optimized
                    ],
                },
                ensure_ascii=False,
                indent=2,
            )
        )
    else:
        print(render_program(optimized), end="")
    return 0


def build_arg_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(
        prog="gca-lang",
        description="GCA-Lang: executable prototype language for gravity-field control algebra.",
    )
    sub = p.add_subparsers(dest="command", required=True)

    pr = sub.add_parser("run", help="parse, check and execute a .gca program")
    pr.add_argument("file")
    pr.add_argument("--json", action="store_true", help="emit full JSON result")
    pr.add_argument("--no-summary", action="store_true", help="omit final-state summary")
    pr.add_argument("-v", "--verbose", action="store_true", help="show analyzer info lines")
    pr.set_defaults(func=cmd_run)

    pc = sub.add_parser("check", help="static check: regions, laminar/overlap, optimized plan")
    pc.add_argument("file")
    pc.add_argument("--json", action="store_true")
    pc.set_defaults(func=cmd_check)

    pp = sub.add_parser("compile", help="print conservative algebraic normalization")
    pp.add_argument("file")
    pp.add_argument("--json", action="store_true")
    pp.set_defaults(func=cmd_compile)
    return p


def main(argv: list[str] | None = None) -> int:
    parser = build_arg_parser()
    args = parser.parse_args(argv)
    try:
        return int(args.func(args))
    except GcaError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    except OSError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
