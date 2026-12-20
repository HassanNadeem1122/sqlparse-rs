"""Turn run_all.py output into Markdown tables.

Usage: python tools/bench/report.py results.json > tables.md
Prints: a full table (every input x operation), a short table for the
README, and throughput lines. Speedup = Python time / Rust time.
"""
import json
import sys

data = json.load(open(sys.argv[1], encoding='utf-8'))
rows = data['results']
t = {(r['impl'], r['input'], r['op']): r for r in rows}
inputs = sorted({r['input'] for r in rows}, key=lambda n: next(r['chars'] for r in rows if r['input'] == n))
ops = ['tokenize', 'split', 'parse', 'format', 'format_reindent']


def fmt_time(s):
    if s >= 1:
        return f'{s:.2f} s'
    if s >= 1e-3:
        return f'{s * 1e3:.1f} ms'
    return f'{s * 1e6:.0f} µs'


def speedup(inp, op):
    return t[('python', inp, op)]['secs'] / t[('rust', inp, op)]['secs']


print('### Full results\n')
print('| Input | Size | Operation | Python | Rust | Speedup | Note |')
print('|---|---:|---|---:|---:|---:|---|')
for inp in inputs:
    for op in ops:
        p, r = t[('python', inp, op)], t[('rust', inp, op)]
        note = ''
        if p.get('error') or r.get('error'):
            pe, re_ = p.get('error'), r.get('error')
            note = f'both reject: {pe}' if pe == re_ else f'python: {pe} / rust: {re_}'
        print(f"| `{inp}` | {p['chars']:,} | {op} | {fmt_time(p['secs'])} | {fmt_time(r['secs'])} "
              f"| {speedup(inp, op):.0f}x | {note} |")

print('\n### Summary (README)\n')
pick = [i for i in ['small.sql', 'procedure.sql', 'huge_select.sql', 'analytics.sql', 'dump_4000.sql'] if i in inputs]
print('| Input | ' + ' | '.join(ops) + ' |')
print('|---|' + '---:|' * len(ops))
for inp in pick:
    size = t[('python', inp, 'split')]['chars']
    cells = [f'{speedup(inp, op):.0f}x' for op in ops]
    print(f'| `{inp}` ({size:,} chars) | ' + ' | '.join(cells) + ' |')

print('\n### Throughput on dump_4000.sql\n')
inp = 'dump_4000.sql'
if inp in inputs:
    size = t[('python', inp, 'split')]['chars']
    for op in ops:
        p, r = t[('python', inp, op)]['secs'], t[('rust', inp, op)]['secs']
        print(f'- {op}: Python {size / p / 1e3:,.0f} K chars/s, Rust {size / r / 1e6:,.1f} M chars/s')

all_sp = [speedup(i, o) for i in inputs for o in ops]
print(f'\nSpeedup range over all {len(all_sp)} cells: {min(all_sp):.0f}x to {max(all_sp):.0f}x; '
      f'median {sorted(all_sp)[len(all_sp) // 2]:.0f}x')

print('\n### Scaling (dump_N.sql, parse)\n')
print('| Statements | Chars | Python | Rust | Python per 1k chars | Rust per 1k chars |')
print('|---:|---:|---:|---:|---:|---:|')
for inp in [i for i in inputs if i.startswith('dump_')]:
    n = inp[5:-4]
    p, r = t[('python', inp, 'parse')], t[('rust', inp, 'parse')]
    c = p['chars']
    print(f"| {n} | {c:,} | {fmt_time(p['secs'])} | {fmt_time(r['secs'])} "
          f"| {fmt_time(p['secs'] / c * 1000)} | {fmt_time(r['secs'] / c * 1000)} |")
print(f"\n_meta: {json.dumps(data['meta'])}, rounds: {data['rounds']}_")
