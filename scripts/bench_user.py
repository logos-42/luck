#!/usr/bin/env python3
"""User-visible compile budget benchmark for Luck.

Generates a medium ~1000-line .lk program, measures cold `luck compile --target asm`
and single-line-edit compile latency, and prints a Markdown report including the
environment (so numbers are reproducible and never stale in README).

Budget targets (documented in SPEC.md):
  cold compile 1000 lines : < 50 ms
  edit one line           : < 15 ms
"""
import argparse
import json
import os
import platform
import statistics
import subprocess
import sys
import tempfile
import time


def gen_program(lines: int) -> str:
    out = []
    nf = max(1, (lines - 2) // 18)
    for i in range(nf):
        out.append(f"fn work{i}(a, b) {{")
        out.append("  let t = a + b")
        out.append("  let u = t * 3")
        out.append("  let v = u - a")
        for k in range(9):
            out.append(f"  set t = t + {k + 1}")
        out.append("  if v > 0 {")
        out.append("    return t + v")
        out.append("  }")
        out.append("  return t")
        out.append("}")
    out.append("let total = 0")
    for i in range(nf):
        out.append(f"set total = total + work{i}({i + 1}, 2)")
    out.append("print total")
    return "\n".join(out) + "\n"


def time_cmd(cmd, cwd):
    t0 = time.perf_counter()
    p = subprocess.run(cmd, cwd=cwd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    dt = (time.perf_counter() - t0) * 1000.0
    if p.returncode != 0:
        raise RuntimeError(f"command failed ({p.returncode}): {' '.join(cmd)}")
    return dt


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--luck", default=os.environ.get("LUCK", "luck"))
    ap.add_argument("--lines", type=int, default=1000)
    ap.add_argument("--runs", type=int, default=7)
    ap.add_argument("--cold-budget-ms", type=float, default=50.0)
    ap.add_argument("--edit-budget-ms", type=float, default=15.0)
    ap.add_argument("--json", action="store_true")
    args = ap.parse_args()

    with tempfile.TemporaryDirectory(prefix="luck_bench_") as td:
        src = gen_program(args.lines)
        path = os.path.join(td, "medium.lk")
        out = os.path.join(td, "medium.lasm")
        with open(path, "w") as f:
            f.write(src)
        nlines = src.count("\n")
        # cold compile (no cache in this CLI path)
        cold = [time_cmd([args.luck, "compile", path, "-o", out], td) for _ in range(args.runs)]
        # single-line edit: change a numeric literal each run
        edge = []
        base = src
        for i in range(args.runs):
            edited = base.replace("  let u = t * 3", f"  let u = t * {3 + (i % 3)}", 1)
            with open(path, "w") as f:
                f.write(edited)
            edge.append(time_cmd([args.luck, "compile", path, "-o", out], td))
        with open(path, "w") as f:
            f.write(base)
        ver = subprocess.run([args.luck, "--version"], capture_output=True, text=True).stdout.strip()
        cpu = ""
        try:
            with open("/proc/cpuinfo") as f:
                for line in f:
                    if line.startswith("model name"):
                        cpu = line.split(":", 1)[1].strip()
                        break
        except OSError:
            cpu = platform.processor() or platform.machine()
        try:
            rev = subprocess.run(["git", "rev-parse", "--short", "HEAD"], capture_output=True, text=True, cwd=os.path.dirname(os.path.abspath(__file__))).stdout.strip()
        except Exception:
            rev = ""
        try:
            load = os.getloadavg()[0]
        except OSError:
            load = 0.0
        report = {
            "luck": ver,
            "rev": rev,
            "os": f"{platform.system()} {platform.release()}",
            "arch": platform.machine(),
            "cpu": cpu,
            "loadavg": round(load, 2),
            "lines": nlines,
            "bytes": len(src),
            "cold_ms": {"min": round(min(cold), 2), "median": round(statistics.median(cold), 2)},
            "edit_ms": {"min": round(min(edge), 2), "median": round(statistics.median(edge), 2)},
            "budget": {"cold_ms": args.cold_budget_ms, "edit_ms": args.edit_budget_ms},
            "ok": statistics.median(cold) < args.cold_budget_ms and statistics.median(edge) < args.edit_budget_ms,
        }
    if args.json:
        print(json.dumps(report, indent=2))
    else:
        print("## Luck user-visible compile benchmark\n")
        print(f"- Luck: `{report['luck']}` (rev `{report['rev']}`)")
        print(f"- Host: {report['os']} / {report['arch']} / {report['cpu']} / loadavg {report['loadavg']}")
        print(f"- Program: {report['lines']} lines, {report['bytes']} bytes (generated)")
        print(f"- Cold compile (`luck compile --target asm`): median **{report['cold_ms']['median']} ms** (min {report['cold_ms']['min']}, budget < {args.cold_budget_ms} ms)")
        print(f"- Single-line edit compile: median **{report['edit_ms']['median']} ms** (min {report['edit_ms']['min']}, budget < {args.edit_budget_ms} ms)")
        print(f"- Budget: {'PASS' if report['ok'] else 'FAIL'}")
    sys.exit(0 if report["ok"] else 1)


if __name__ == "__main__":
    main()
