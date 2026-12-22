"""Turn run_all.py output into Markdown tables.

Usage: python tools/bench/report.py results.json
Prints the full table, the short README table and a one-line summary.
Speedups are medians of paired ratios, so they can differ slightly from
the ratio of the two median times shown next to them.
"""
import json
import statistics
import sys

sys.stdout.reconfigure(encoding='utf-8')
with open(sys.argv[1], encoding='utf-8') as fh:
    data = json.load(fh)
rows = sorted(data['results'], key=lambda r: r['chars'])
OPS = ['tokenize', 'split', 'parse', 'format', 'format_reindent']


def fmt_time(s):
    if s >= 1:
        return f'{s:.2f} s'
    if s >= 1e-3:
        return f'{s * 1e3:.1f} ms'
    return f'{s * 1e6:.0f} \u00b5s'


print('| Input | Chars | Operation | Python | Rust | Speedup | Range |')
print('|---|---:|---|---:|---:|---:|---:|')
for r in rows:
    if r['python_error'] != r['rust_error']:
        sys.exit(f"results differ on {r['input']} {r['op']}: {r['python_error']} / {r['rust_error']}")
    mark = ' *' if r['python_error'] else ''
    print(f"| `{r['input']}` | {r['chars']:,} | {r['op']}{mark} | {fmt_time(r['python_secs'])} "
          f"| {fmt_time(r['rust_secs'])} | {r['speedup']:.0f}x "
          f"| {r['speedup_min']:.0f}-{r['speedup_max']:.0f}x |")

print('\n| Input | ' + ' | '.join(OPS) + ' |')
print('|---|' + '---:|' * len(OPS))
cells = {(r['input'], r['op']): r for r in rows}
for name in dict.fromkeys(r['input'] for r in rows):
    if not name.startswith('dos_'):
        print(f"| `{name}` ({cells[name, 'parse']['chars']:,} chars) | "
              + ' | '.join(f"{cells[name, op]['speedup']:.0f}x" for op in OPS) + ' |')

for label, group in (('ordinary inputs', [r for r in rows if not r['input'].startswith('dos_')]),
                     ('adversarial inputs', [r for r in rows if r['input'].startswith('dos_')])):
    sp = [r['speedup'] for r in group]
    print(f'\n{label}: {min(sp):.0f}x to {max(sp):.0f}x, median {statistics.median(sp):.0f}x')
print(f"\nmeta: {json.dumps(data['meta'])}")
