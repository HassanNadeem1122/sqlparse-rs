"""Interleaved benchmark driver.

For each input, run the Rust benchmark and then the Python benchmark on
that input only, so both see the same machine state. Repeat for `rounds`
rounds and keep the best (lowest) time per (input, operation).

Usage: python tools/bench/run_all.py <rust bench exe> <rounds> > results.json
"""
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
RUST = sys.argv[1]
ROUNDS = int(sys.argv[2]) if len(sys.argv) > 2 else 2
PY = sys.executable
names = sorted(os.listdir(os.path.join(HERE, 'inputs')))

best = {}
meta = {}
for rnd in range(ROUNDS):
    for name in names:
        stem = name
        for impl, cmd in (('rust', [RUST, stem]), ('python', [PY, os.path.join(HERE, 'bench.py'), stem])):
            out = subprocess.run(cmd, capture_output=True, text=True, check=True).stdout
            data = json.loads(out)
            meta[impl] = {k: v for k, v in data.items() if k != 'results'}
            for r in data['results']:
                if r['input'] != name:
                    continue
                key = (impl, r['input'], r['op'])
                if key not in best or r['secs'] < best[key]['secs']:
                    best[key] = r
        print(f'round {rnd + 1}/{ROUNDS} {name} done', file=sys.stderr, flush=True)

rows = []
for (impl, inp, op), r in sorted(best.items()):
    rows.append({'impl': impl, **r})
json.dump({'meta': meta, 'rounds': ROUNDS, 'results': rows}, sys.stdout, indent=1)
