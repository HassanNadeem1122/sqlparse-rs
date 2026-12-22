"""Alternating benchmark driver.

For every (input, operation) pair, take a Rust sample, then a Python
sample, and repeat `rounds` times; report the best (lowest) time of each.
Samples of the two implementations are seconds apart, so background load
on the machine hits both alike instead of skewing the ratio.

Rust samples come from the bench example (timed inside the process, so
process start-up is excluded). Python samples are timed in this process
with the same calibrated-loop method as bench.py.

Usage: python tools/bench/run_all.py <rust bench exe> [rounds] > results.json
"""
import json
import os
import subprocess
import sys
import time

import sqlparse

HERE = os.path.dirname(os.path.abspath(__file__))
INPUTS = os.path.join(HERE, 'inputs')
RUST = sys.argv[1]
ROUNDS = int(sys.argv[2]) if len(sys.argv) > 2 else 3
BUDGET = 0.4  # seconds of looping per sample (at least one call)

OPS = {
    'tokenize': lambda s: list(sqlparse.lexer.tokenize(s)),
    'split': lambda s: sqlparse.split(s),
    'parse': lambda s: sqlparse.parse(s),
    'format': lambda s: sqlparse.format(s),
    'format_reindent': lambda s: sqlparse.format(s, reindent=True, keyword_case='upper'),
}


def py_sample(fn, text):
    """Return (seconds per call, error message or None)."""
    error = None

    def run():
        nonlocal error
        try:
            fn(text)
        except sqlparse.exceptions.SQLParseError as e:
            error = str(e)
    t0 = time.perf_counter()
    run()
    one = max(time.perf_counter() - t0, 1e-6)
    if one >= BUDGET:
        return one, error  # a single call already fills the sample
    loops = max(1, int(BUDGET / one))
    t0 = time.perf_counter()
    for _ in range(loops):
        run()
    return (time.perf_counter() - t0) / loops, error


def rust_sample(name, op):
    out = subprocess.run([RUST, name, op, str(BUDGET), '1'], capture_output=True, text=True, check=True).stdout
    rows = [r for r in json.loads(out)['results'] if r['input'] == name and r['op'] == op]
    return rows[0]


results = []
names = sorted(os.listdir(INPUTS))
for name in names:
    text = open(os.path.join(INPUTS, name), encoding='utf-8').read()
    for op, fn in OPS.items():
        rust_best = py_best = float('inf')
        rust_err = None
        for _ in range(ROUNDS):
            r = rust_sample(name, op)
            rust_best = min(rust_best, r['secs'])
            rust_err = r['error']
            secs, py_err = py_sample(fn, text)
            py_best = min(py_best, secs)
        results.append({'impl': 'rust', 'input': name, 'chars': len(text), 'op': op,
                        'secs': rust_best, 'error': rust_err})
        results.append({'impl': 'python', 'input': name, 'chars': len(text), 'op': op,
                        'secs': py_best, 'error': py_err})
        print(f'{name:<18} {op:<16} rust {rust_best:.6f}  python {py_best:.6f}  '
              f'x{py_best / rust_best:.0f}', file=sys.stderr, flush=True)

meta = {'python': {'version': sqlparse.__version__, 'python': sys.version.split()[0]},
        'method': f'alternating samples, best of {ROUNDS}, ~{BUDGET}s loop per sample'}
json.dump({'meta': meta, 'rounds': ROUNDS, 'results': results}, sys.stdout, indent=1)
