"""Time Python sqlparse on the benchmark inputs.

Usage: python tools/bench/bench.py > python.json
Each (input, operation) pair is timed `repeat` times; the minimum is
reported (in seconds per call), which is the least noisy estimate.
"""
import json
import os
import sys
import time

import sqlparse

HERE = os.path.dirname(os.path.abspath(__file__))
INPUTS = os.path.join(HERE, 'inputs')

def quiet(fn):
    # Time the error path too: rejecting hostile input fast is the point
    # of the DoS guards.
    def run(s):
        try:
            fn(s)
        except sqlparse.exceptions.SQLParseError:
            pass
    return run


OPS = {
    'tokenize': lambda s: list(sqlparse.lexer.tokenize(s)),
    'split': lambda s: sqlparse.split(s),
    'parse': lambda s: sqlparse.parse(s),
    'format': lambda s: sqlparse.format(s),
    'format_reindent': lambda s: sqlparse.format(s, reindent=True, keyword_case='upper'),
}


def timeit(fn, arg, budget=2.0, repeat=5):
    # Calibrate inner loop count so one sample takes ~budget/repeat seconds.
    t0 = time.perf_counter()
    fn(arg)
    one = max(time.perf_counter() - t0, 1e-6)
    loops = max(1, int(budget / repeat / one))
    best = float('inf')
    for _ in range(repeat):
        t0 = time.perf_counter()
        for _ in range(loops):
            fn(arg)
        best = min(best, (time.perf_counter() - t0) / loops)
    return best


results = []
only = sys.argv[1] if len(sys.argv) > 1 else ''
for name in sorted(n for n in os.listdir(INPUTS) if only in n):
    text = open(os.path.join(INPUTS, name), encoding='utf-8').read()
    for op, fn in OPS.items():
        try:
            fn(text)
            error = None
        except sqlparse.exceptions.SQLParseError as e:
            error = str(e)
        secs = timeit(quiet(fn), text)
        results.append({'input': name, 'chars': len(text), 'op': op, 'secs': secs, 'error': error})
        print(f'{name:<20} {op:<16} {secs}', file=sys.stderr)
json.dump({'impl': 'python', 'version': sqlparse.__version__, 'python': sys.version.split()[0],
           'results': results}, sys.stdout, indent=1)
