#!/usr/bin/env python3
"""Differential fuzzer: random nospace20 programs are compiled by the reference
compiler (nospace20) and by the self-hosted compiler (nsc), executed on
whitespace20, and their outputs are compared.

usage: python3 tools/selfhost/fuzz.py [--count N] [--seed S] [--compiler tmp/selfhost/nsc1.ws] [--opt]
Mismatching programs are saved to tmp/selfhost/fuzz/.
"""
import argparse
import os
import random
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from e2e import Compiler, ROOT, WS, NS, is_ws_only  # noqa: E402


class Gen:
    def __init__(self, rnd):
        self.r = rnd
        self.funcs = []  # (name, nparams)
        self.in_loop = False   # break/continue allowed in expressions
        self.in_int_func = False  # "return: e;" allowed in expressions

    def expr(self, vars_, d):
        r = self.r
        if d <= 0 or r.random() < 0.25:
            x = r.random()
            if vars_ and x < 0.55:
                return r.choice(vars_)
            if x < 0.62:
                return r.choice(["CMIN", "CMAX", "CK"])
            if x < 0.70:
                return f"ga[{r.randint(0, 7)}]"
            return str(r.randint(-20, 20))
        c = r.randint(0, 15)
        a = lambda: self.expr(vars_, d - 1)  # noqa: E731
        if c == 14 and self.in_loop:
            jump = r.choice(["break:;", "continue:;"])
            return f"{{ if: {a()} {{ {jump} }}; {a()}; }}"
        if c == 15 and self.in_int_func:
            return f"{{ if: {a()} {{ return: {a()}; }}; {a()}; }}"
        if c <= 3:
            return f"({a()} {r.choice(['+', '-', '*'])} {a()})"
        if c == 4:
            return f"({a()} {r.choice(['/', '%'])} ({a()} * {a()} * 0 + {r.randint(1, 9)}))"
        if c == 5:
            return f"({a()} {r.choice(['==', '!=', '<', '<=', '>', '>='])} {a()})"
        if c == 6:
            return f"({a()} {r.choice(['&&', '||'])} {a()})"
        if c == 7:
            return f"{r.choice(['-', '!'])}({a()})"
        if c == 8:
            return f"if: {a()} {{ {a()}; }} else: {{ {a()}; }}"
        targets = [v for v in vars_ if not v.startswith("i")]  # keep loop counters intact
        if c == 9 and targets:
            op = r.choice(['=', '+=', '-=', '*='])
            return f"({r.choice(targets)} {op} {a()})"
        if c == 10:
            return f"{{ let: t{d}({a()}); t{d} * 2 + {a()}; }}"
        if c == 11 and self.funcs:
            name, n = r.choice(self.funcs)
            return f"{name}({', '.join(a() for _ in range(n))})"
        if c == 12:
            return r.choice([f"__puti({a()})", f"ga[(({a()}) % 8 + 8) % 8]",
                             f"(ga[{r.randint(0, 7)}] = {a()})", f"*(&ga + {r.randint(0, 7)})"])
        return f"({a()})"

    def stmt(self, vars_, d, in_loop):
        saved = self.in_loop
        self.in_loop = in_loop
        try:
            return self.stmt_(vars_, d, in_loop)
        finally:
            self.in_loop = saved

    def stmt_(self, vars_, d, in_loop):
        r = self.r
        c = r.randint(0, 9)
        e = lambda: self.expr(vars_, 3)  # noqa: E731
        if c <= 2:
            return f"__puti({e()}); __putc(10);"
        targets = [v for v in vars_ if not v.startswith("i")]
        if c == 3 and targets:
            return f"{r.choice(targets)} = {e()};"
        if c == 4 and d > 0:
            body = " ".join(self.stmt(vars_, d - 1, in_loop) for _ in range(2))
            return f"if: {e()} {{ {body} }} else: {{ {self.stmt(vars_, d - 1, in_loop)} }};"
        if c == 5 and d > 0:
            v = f"i{d}{r.randint(0, 99)}"
            body = " ".join(self.stmt(vars_ + [v], d - 1, True) for _ in range(2))
            return f"repeat: {v}(0), {r.randint(0, 4)}, {{ {body} }};"
        if c == 6 and d > 0:
            v = f"w{d}{r.randint(0, 99)}"
            body = " ".join(self.stmt(vars_, d - 1, True) for _ in range(2))
            return (f"{{ let: {v}({r.randint(0, 4)}); while: {v} > 0 {{ {v} -= 1; {body} }}; }};")
        if c == 7 and in_loop:
            return r.choice(["break:;", "continue:;"])
        if c == 8:
            return f"__puti({e()}); __putc(32);"
        if c == 9 and d > 0:
            v = f"i{d}f{r.randint(0, 99)}"
            body = " ".join(self.stmt(vars_ + [v], d - 1, True) for _ in range(2))
            return (f"for: {{ let: {v}(0); static: sa{self.uid()}(__puti({r.randint(0, 9)})); }} "
                    f"{{ {v} < {r.randint(0, 3)}; }} "
                    f"{{ static: sb{self.uid()}(__puti({r.randint(0, 9)})); {v} += 1; }} "
                    f"{{ static: sc{self.uid()}(__puti({r.randint(0, 9)})); {body} }};")
        return f"{e()};"

    def uid(self):
        self.n_uid = getattr(self, "n_uid", 0) + 1
        return self.n_uid

    def program(self):
        r = self.r
        out = ["let: g0(3), g1(-4);", "static: s0(7);", "let: ga[8]([1, 2, 3, 4, 5, 6, 7, 8]);",
               "constexpr: CMIN(-9223372036854775807 - 1), CMAX(9223372036854775807), CK(CMAX / 3 + 1);"]
        gvars = ["g0", "g1", "s0"]
        for fi in range(r.randint(1, 3)):
            n = r.randint(0, 3)
            params = [f"p{i}" for i in range(n)]
            self.in_int_func = True
            body = " ".join(self.stmt(params + gvars, 2, False) for _ in range(3))
            out.append(f"func: f{fi}({', '.join(params)}) {{ {body} return: {self.expr(params + gvars, 3)}; }}")
            self.funcs.append((f"f{fi}", n))
            self.in_int_func = False
        lv = ["a", "b"]
        body = " ".join(self.stmt(lv + gvars, 3, False) for _ in range(6))
        self.in_int_func = True
        inner = f"func: h(q) {{ {self.stmt(['q'] + gvars, 1, False)} return: {self.expr(['q'] + gvars, 2)}; }}"
        self.in_int_func = False
        out.append(f"func: __main() {{ let: a(1), b(2); {inner} __puti(h(a)); {body} }}")
        return "\n".join(out) + "\n"


def run(code, max_steps=2000000):
    p = subprocess.run([WS, "-m", str(max_steps), "-"], input=code.encode(),
                       capture_output=True, timeout=30)
    return p.returncode, p.stdout.decode("utf-8", "replace")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--count", type=int, default=200)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--compiler", default=os.path.join(ROOT, "tmp", "selfhost", "nsc1.ws"))
    ap.add_argument("--opt", action="store_true", help="reference with --opt all")
    args = ap.parse_args()
    nsc = Compiler(args.compiler)
    outdir = os.path.join(ROOT, "tmp", "selfhost", "fuzz")
    os.makedirs(outdir, exist_ok=True)
    bad = 0
    known = 0
    for i in range(args.count):
        rnd = random.Random(args.seed * 100003 + i)
        src = Gen(rnd).program()
        path = os.path.join(outdir, "cur.ns")
        with open(path, "w") as f:
            f.write(src)
        cmd = [NS, path] + (["--opt", "all"] if args.opt else [])
        p = subprocess.run(cmd, capture_output=True, text=True)
        ok2, code2 = nsc.compile(path)
        if p.returncode != 0 or not ok2:
            res = f"compile: ref={p.returncode == 0} nsc={ok2} {p.stderr[:200]} {code2[:50]}"
            same = (p.returncode == 0) == ok2
        else:
            r1, r2 = run(p.stdout), run(code2)
            same = r1 == r2
            if r1[0] != 0 and r2[0] != 0 and (r1[1].startswith(r2[1]) or r2[1].startswith(r1[1])):
                same = True  # both stopped (step limit): compare only the common prefix
            if not same and not args.opt:
                # known limitation of the reference: comparisons near the 64-bit bounds
                # are wrong at runtime but folded correctly by --opt all (nsc folds them too)
                p2 = subprocess.run([NS, path, "--opt", "all"], capture_output=True, text=True)
                if p2.returncode == 0 and run(p2.stdout) == r2:
                    same = True
                    known += 1
            res = f"ref={r1!r:.200}\nnsc={r2!r:.200}"
        if not same:
            bad += 1
            keep = os.path.join(outdir, f"mismatch_{args.seed}_{i}.ns")
            with open(keep, "w") as f:
                f.write(src)
            print(f"[MISMATCH] {keep}\n{res}")
    print(f"{args.count} programs, {bad} mismatches"
          f" ({known} matched only the reference with --opt all: 64-bit bound comparisons)")


if __name__ == "__main__":
    main()
