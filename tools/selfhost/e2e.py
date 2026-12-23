#!/usr/bin/env python3
"""E2E test runner for the self-hosting compiler (tools/selfhost/nsc.ns).

The compiler under test is a Whitespace program (e.g. tmp/selfhost/nsc1.ws) that reads
nospace20 source on stdin and prints Whitespace code or an error number.
Test cases are taken from resources/tests/test-manifest.yaml.

usage:
  python3 tools/selfhost/e2e.py --compiler tmp/selfhost/nsc1.ws [--filter SUBSTR] [-v]
  python3 tools/selfhost/e2e.py --reference            # run the reference compiler instead

Tests using features outside the subset are SKIP. compile_error / syntax_error must
fail with some error number. The tests listed in tools/selfhost/expected_errors.yaml
must fail with exactly that number (counted in their own "error number" row, never
SKIP). --filter matches the test name or its path under resources/tests.
"""
import argparse
import json
import os
import re
import subprocess
import sys
import tempfile

import yaml

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SELFHOST = os.path.join(ROOT, "tools", "selfhost")
TESTS = os.path.join(ROOT, "resources", "tests")
WS = os.environ.get("WHITESPACE20", os.path.join(ROOT, "target", "release", "whitespace20"))
NS = os.environ.get("NOSPACE20", os.path.join(ROOT, "target", "release", "nospace20"))
EXPECTED_ERRORS = os.path.join(SELFHOST, "expected_errors.yaml")
TIMEOUT_SEC = 30

# Features intentionally left out of the subset (see tools/selfhost/README.md).
UNSUPPORTED_PATTERNS = [
    (r"\balias\s*:", "alias/template"),
    (r"\bnamespace\s*:", "namespace"),
    (r"\bimport\s*:", "import"),
    (r"\bstruct\s*:", "struct"),
    (r"@", "type annotation"),
    (r"\$", "namespace access"),
    (r"\bconstexpr\s*:\s*\w+\s*\{", "constexpr block"),
]
# runtime checks done only by the reference alloc runtime
UNSUPPORTED_RUNTIME = ["free: invalid address", "access to freed memory", "alloc: invalid size",
                       "invalid memory access"]

# tests that depend on compiler options / limits of the reference implementation
UNSUPPORTED_TESTS = [
    ("nesting_too_deep", "reference nesting limit (128)"),
    ("alloc_not_enabled", "--std-ext option"),
    ("free_not_enabled", "--std-ext option"),
]

DIR_OF_TYPE = {
    "success": "passes",
    "success_io": "passes",
    "compile_error": "fails/compile",
    "syntax_error": "fails/syntax",
    "runtime_error": "fails/runtime",
}


def test_key(t):
    """path of a manifest test relative to resources/tests, as in expected_errors.yaml"""
    return DIR_OF_TYPE[t["type"]] + "/" + t["path"]


def load_expected_errors():
    """{test key: error number nsc must print}"""
    with open(EXPECTED_ERRORS) as f:
        entries = yaml.safe_load(f)
    expected = {}
    for e in entries:
        if e["path"] in expected:
            sys.exit(f"expected_errors.yaml: duplicate entry {e['path']}")
        expected[e["path"]] = int(e["error"])
    return expected


def strip_comments(src):
    return re.sub(r"#[^#]*(#|$)", "", src)


def unsupported_reason(src):
    body = strip_comments(src)
    for pat, why in UNSUPPORTED_PATTERNS:
        if re.search(pat, body):
            return why
    return None


def is_ws_only(text):
    return all(c in " \t\n" for c in text)


class Compiler:
    def __init__(self, ws_path=None, reference=False):
        self.ws_path = ws_path
        self.reference = reference

    def compile(self, src_path):
        """returns (ok, ws_code_or_error_text)"""
        if self.reference:
            p = subprocess.run([NS, "--std-ext", "debug", src_path], capture_output=True,
                               text=True, timeout=TIMEOUT_SEC)
            if p.returncode != 0:
                return False, (p.stderr.strip().splitlines() or ["?"])[0]
            return True, p.stdout
        p = subprocess.run([WS, "--max-memory-cells", "0", "-i", src_path, self.ws_path],
                           capture_output=True, text=True, timeout=TIMEOUT_SEC)
        if p.returncode != 0:
            return False, "COMPILER CRASH: " + p.stderr.strip()
        if p.stdout and is_ws_only(p.stdout):
            return True, p.stdout
        return False, "E" + p.stdout.strip()


def run_ws(code, stdin_data, debug_ext):
    with tempfile.NamedTemporaryFile("w", suffix=".ws", delete=False) as f:
        f.write(code)
        path = f.name
    try:
        args = [WS, "--debug", path]
        if debug_ext:
            args[1:1] = ["--std-ext", "debug"]
        p = subprocess.run(args, input=stdin_data.encode(), capture_output=True,
                           timeout=TIMEOUT_SEC)
        return p.returncode, p.stdout.decode("utf-8", "replace"), p.stderr.decode("utf-8", "replace")
    finally:
        os.unlink(path)


def parse_traces(stderr):
    m = re.search(r"Traced values: \{([^}]*)\}", stderr)
    result = {}
    if m and m.group(1).strip():
        for kv in m.group(1).split(","):
            k, v = kv.split(":")
            result[int(k)] = int(v)
    return result


def read_opt(base, check, key):
    if key in check:
        return check[key]
    if key + "_file" in check:
        # same rule as tests/code_test (e.g. "stdin_file": "in" is <test>.in)
        with open(base + "." + check[key + "_file"]) as f:
            return f.read()
    return None


def run_test(compiler, t):
    ttype = t["type"]
    base = os.path.join(TESTS, test_key(t))
    src_path = base + ".ns"
    with open(src_path, encoding="utf-8") as f:
        src = f.read()
    with open(base + ".check.json") as f:
        check = json.load(f)
    why = unsupported_reason(src)
    for key, reason in UNSUPPORTED_TESTS:
        if key in t["path"]:
            why = reason
    if why:
        return "SKIP", why
    debug_ext = "debug" not in t.get("exclude_std_ext", [])

    try:
        ok, out = compiler.compile(src_path)
    except subprocess.TimeoutExpired:
        return "FAIL", "compiler timeout"

    if ttype in ("compile_error", "syntax_error"):
        if ok:
            return "FAIL", "compiled although an error is expected"
        if out.startswith("COMPILER CRASH"):
            return "FAIL", out
        return "PASS", out
    if not ok:
        return "FAIL", "unexpected compile error: " + out

    try:
        if ttype == "runtime_error":
            if any(s in check.get("contains", []) for s in UNSUPPORTED_RUNTIME):
                return "SKIP", "alloc runtime check"
            rc, so, se = run_ws(out, "", debug_ext)
            return ("PASS", "") if rc != 0 else ("FAIL", "no runtime error")
        if ttype == "success":
            stdin = read_opt(base, check, "stdin") or ""
            rc, so, se = run_ws(out, stdin, True)
            if rc != 0:
                return "FAIL", "runtime error: " + se.strip().splitlines()[-1]
            # same rule as tests/code_test/trace_assert.rs: every index of the
            # expected list must be traced with that count; other keys are ignored
            want = check["trace_hit_counts"]
            got = parse_traces(se)
            ok = all(got.get(i) == c for i, c in enumerate(want))
            return ("PASS", "") if ok else ("FAIL", f"traces {got} != {want}")
        # success_io
        cases = check.get("cases") or [check]
        for i, c in enumerate(cases):
            stdin = read_opt(base, c, "stdin") or ""
            want = read_opt(base, c, "stdout")
            rc, so, se = run_ws(out, stdin, debug_ext)
            if rc != 0:
                return "FAIL", f"case {c.get('name', i)}: runtime error: {se.strip()[-200:]}"
            if want is not None and so != want:
                return "FAIL", f"case {c.get('name', i)}: stdout {so!r} != {want!r}"
        return "PASS", ""
    except subprocess.TimeoutExpired:
        return "FAIL", "program timeout"


def run_expected_error(compiler, src_path, want_error):
    """the output must be exactly the error number (even for features outside the subset)"""
    try:
        ok, out = compiler.compile(src_path)
    except subprocess.TimeoutExpired:
        return "FAIL", "compiler timeout"
    want = "E" + str(want_error)
    if not ok and out == want:
        return "PASS", out
    return "FAIL", f"got {out if not ok else 'success'}, want {want}"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--compiler", default=os.path.join(ROOT, "tmp", "selfhost", "nsc1.ws"))
    ap.add_argument("--reference", action="store_true")
    ap.add_argument("--filter", default="")
    ap.add_argument("-v", "--verbose", action="store_true")
    args = ap.parse_args()
    compiler = Compiler(args.compiler, args.reference)

    with open(os.path.join(TESTS, "test-manifest.yaml")) as f:
        manifest = yaml.safe_load(f)
    # the reference prints messages, not nsc's error numbers
    expected = {} if args.reference else load_expected_errors()
    stats = {}
    numbered = {"PASS": 0, "FAIL": 0}
    for t in manifest["tests"]:
        if args.filter not in test_key(t) and args.filter not in t["name"]:
            continue
        want_error = expected.pop(test_key(t), None)
        if want_error is not None:
            # counted separately: e.g. a struct test of passes/ that must fail with 32
            status, detail = run_expected_error(compiler, os.path.join(TESTS, test_key(t) + ".ns"),
                                                want_error)
            numbered[status] += 1
            label = "error number"
        else:
            status, detail = run_test(compiler, t)
            key = (t["type"], status)
            stats[key] = stats.get(key, 0) + 1
            label = t["type"]
        if args.verbose or status == "FAIL":
            print(f"[{status}] {label:14s} {test_key(t)}: {detail}")
    if not args.filter:
        for path in expected:  # entries that do not name a manifest test
            numbered["FAIL"] += 1
            print(f"[FAIL] expected_errors.yaml: {path} is not in test-manifest.yaml")
    print("\n== summary ==")
    for ttype in DIR_OF_TYPE:
        row = {s: stats.get((ttype, s), 0) for s in ("PASS", "FAIL", "SKIP")}
        print(f"{ttype:14s} pass={row['PASS']:4d} fail={row['FAIL']:4d} skip(unsupported)={row['SKIP']:4d}")
    if not args.reference:
        print(f"{'error number':14s} pass={numbered['PASS']:4d} fail={numbered['FAIL']:4d}"
              f"  (expected_errors.yaml)")
    total_fail = sum(v for (ty, s), v in stats.items() if s == "FAIL") + numbered["FAIL"]
    print(f"total failures: {total_fail}")
    sys.exit(1 if total_fail else 0)


if __name__ == "__main__":
    main()
