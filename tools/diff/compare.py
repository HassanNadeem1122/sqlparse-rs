"""Compare Python and Rust differential results.

Usage: python tools/diff/compare.py corpus.json expected.jsonl actual.jsonl [--show N]
Exits non-zero on any mismatch, except inputs where Python itself crashed
(recorded as "CRASH: ..."), which are reported separately.
"""
import json
import os
import sys

corpus = json.load(open(sys.argv[1], encoding='utf-8'))
exp = [json.loads(line) for line in open(sys.argv[2], encoding='utf-8')]
act = [json.loads(line) for line in open(sys.argv[3], encoding='utf-8')]
show = int(sys.argv[sys.argv.index('--show') + 1]) if '--show' in sys.argv else 3
options = json.load(open(os.environ.get('SQLPARSE_DIFF_OPTIONS')
                         or __file__.replace('compare.py', 'options.json'), encoding='utf-8'))
assert len(exp) == len(act) == len(corpus), (len(exp), len(act), len(corpus))

fields = ['tokens', 'split', 'tree', 'names'] + [f'format[{i}]' for i in range(len(options))]
bad = {f: [] for f in fields}
crashes = {f: 0 for f in fields}
checks = 0


def get(rec, f):
    if f.startswith('format['):
        return rec['format'][int(f[7:-1])]
    return rec[f]


for i, (e, a) in enumerate(zip(exp, act)):
    for f in fields:
        ev, av = get(e, f), get(a, f)
        checks += 1
        if isinstance(ev, str) and ev.startswith('CRASH:'):
            crashes[f] += 1
            continue
        if ev != av:
            bad[f].append(i)

total_bad = sum(len(v) for v in bad.values())
print(f'inputs: {len(corpus)}   checks: {checks}   mismatches: {total_bad}   '
      f'python-crash (skipped): {sum(crashes.values())}')
for f in fields:
    label = f if not f.startswith('format[') else f'{f} {json.dumps(options[int(f[7:-1])])}'
    print(f'  {label:<110} bad={len(bad[f]):<5} crash={crashes[f]}')
for f in fields:
    for i in bad[f][:show]:
        print('=' * 70)
        print(f'{f}  input #{i}: {corpus[i]!r}'[:600])
        print('--- python:', json.dumps(get(exp[i], f), ensure_ascii=False)[:1500])
        print('--- rust:  ', json.dumps(get(act[i], f), ensure_ascii=False)[:1500])
sys.exit(1 if total_bad else 0)
