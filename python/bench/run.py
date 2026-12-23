"""Paired benchmark of the Python bindings, as a Python caller sees them.

Usage: python python/bench/run.py <rust bench exe> [rounds] > results.json
       python python/bench/run.py --report results.json

This is tools/bench/run_all.py with one more column. One pass takes three
samples for every (input, operation), back to back and equally long:

1. Python sqlparse, in a fresh Python process;
2. the sqlparse_rust bindings, in a fresh Python process, called the way
   Python code calls them, so argument handling, the str to UTF-8
   conversion and building the result str or list are all in the time;
3. the Rust library alone (examples/bench.rs), which has none of that.

After `rounds` passes each figure is a median of per-pass ratios. Sample 3
is there to show what the Python layer costs: the README's Rust-only
speedups do not apply to Python callers.

The helpers (fresh processes, the opt-out from Windows power throttling,
the machine description) are imported from tools/bench/run_all.py. Run it
on mains power; the result records which it was.
"""
import importlib
import json
import os
import statistics
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))


def helpers():
    """tools/bench/run_all.py. It imports sqlparse, which --report has no use for."""
    sys.path.insert(0, os.path.join(HERE, '..', '..', 'tools', 'bench'))
    import run_all
    return run_all


OPS = {
    'split': lambda m, s: m.split(s),
    'format': lambda m, s: m.format(s),
    'format_reindent': lambda m, s: m.format(s, reindent=True, keyword_case='upper'),
}


def child(module_name, name, op, budget):
    """Time one sample of `module_name` in this process and print it as JSON."""
    run_all = helpers()
    module = importlib.import_module(module_name)
    # newline='' keeps the bytes as they are; the Rust side reads them raw.
    with open(os.path.join(run_all.INPUTS, name), encoding='utf-8', newline='') as fh:
        text = fh.read()
    fn = OPS[op]
    fn(module, 'select 1')  # warm-up: builds the lexer
    error = None

    def run():
        nonlocal error
        try:
            fn(module, text)
        except module.exceptions.SQLParseError as e:
            error = str(e)

    t0 = time.perf_counter()
    run()
    secs = time.perf_counter() - t0
    if secs < budget:
        loops = max(1, int(budget / max(secs, 1e-7)))
        t0 = time.perf_counter()
        for _ in range(loops):
            run()
        secs = (time.perf_counter() - t0) / loops
    print(json.dumps({'chars': len(text), 'secs': secs, 'error': error}))


def measure(rust, rounds):
    import sqlparse
    import sqlparse_rust

    run_all = helpers()
    rust = os.path.abspath(rust)  # Windows will not start a relative path written with '/'
    machine = run_all.machine()
    if machine.get('power') not in (None, 'mains'):
        print(f"warning: power is {machine['power']!r}; results on battery are not comparable",
              file=sys.stderr, flush=True)
    cells = [(name, op) for name in sorted(os.listdir(run_all.INPUTS)) for op in OPS]
    samples = {cell: [] for cell in cells}
    for n in range(rounds):
        for name, op in cells:
            me = [sys.executable, __file__, '--child']
            py = run_all.run_child(me + ['sqlparse', name, op, str(run_all.BUDGET)])
            budget = str(max(run_all.BUDGET, py['secs']))
            bound = run_all.run_child(me + ['sqlparse_rust', name, op, budget])
            alone = run_all.run_child([rust, name, op, budget, '1'])['results'][0]
            samples[name, op].append((py, bound, alone))
        print(f'pass {n + 1}/{rounds} done', file=sys.stderr, flush=True)

    def summary(ratios):
        ratios = sorted(ratios)
        return {'median': statistics.median(ratios), 'min': ratios[0], 'max': ratios[-1]}

    results = []
    for (name, op), triples in samples.items():
        py, bound, alone = triples[0]
        results.append({
            'input': name, 'op': op, 'chars': py['chars'],
            'python_secs': statistics.median(p['secs'] for p, _, _ in triples),
            'bindings_secs': statistics.median(b['secs'] for _, b, _ in triples),
            'rust_secs': statistics.median(a['secs'] for _, _, a in triples),
            # Python time over bindings time: what a Python caller gains.
            'speedup': summary(p['secs'] / b['secs'] for p, b, _ in triples),
            # Python time over Rust time: the README's Rust-only figure, remeasured here.
            'rust_speedup': summary(p['secs'] / a['secs'] for p, _, a in triples),
            # Bindings time over Rust time: what the Python layer costs.
            'bindings_over_rust': summary(b['secs'] / a['secs'] for _, b, a in triples),
            'python_error': py['error'], 'bindings_error': bound['error'], 'rust_error': alone['error'],
            # Every pass, in order, so the medians above can be recomputed.
            'python_samples': [p['secs'] for p, _, _ in triples],
            'bindings_samples': [b['secs'] for _, b, _ in triples],
            'rust_samples': [a['secs'] for _, _, a in triples],
        })
    meta = {'sqlparse': sqlparse.__version__, 'sqlparse_rust': sqlparse_rust.__version__,
            'python': sys.version.split()[0], 'rounds': rounds, 'machine': machine,
            'rustc': run_all.command_output(['rustc', '--version']),
            'commit': run_all.command_output(['git', '-C', HERE, 'rev-parse', '--short', 'HEAD'])}
    json.dump({'meta': meta, 'results': results}, sys.stdout, indent=1)


def fmt_time(s):
    if s >= 1:
        return f'{s:.2f} s'
    if s >= 1e-3:
        return f'{s * 1e3:.1f} ms'
    return f'{s * 1e6:.0f} \u00b5s'


def report(path):
    sys.stdout.reconfigure(encoding='utf-8')
    with open(path, encoding='utf-8') as fh:
        data = json.load(fh)
    rows = sorted(data['results'], key=lambda r: r['chars'])
    print('| Input | Chars | Operation | Python sqlparse | sqlparse_rust | Speedup | Range '
          '| Rust alone | Speedup, Rust alone | sqlparse_rust time / Rust time |')
    print('|---|---:|---|---:|---:|---:|---:|---:|---:|---:|')
    for r in rows:
        if not r['python_error'] == r['bindings_error'] == r['rust_error']:
            sys.exit(f"results differ on {r['input']} {r['op']}: "
                     f"{r['python_error']} / {r['bindings_error']} / {r['rust_error']}")
        mark = ' *' if r['python_error'] else ''
        sp, rs, over = r['speedup'], r['rust_speedup'], r['bindings_over_rust']
        print(f"| `{r['input']}` | {r['chars']:,} | {r['op']}{mark} | {fmt_time(r['python_secs'])} "
              f"| {fmt_time(r['bindings_secs'])} | {sp['median']:.0f}x | {sp['min']:.0f}-{sp['max']:.0f}x "
              f"| {fmt_time(r['rust_secs'])} | {rs['median']:.0f}x | {over['median']:.2f} |")

    ops = list(OPS)
    print('\n| Input | ' + ' | '.join(ops) + ' |')
    print('|---|' + '---:|' * len(ops))
    cells = {(r['input'], r['op']): r for r in rows}
    for name in dict.fromkeys(r['input'] for r in rows):
        if not name.startswith('dos_'):
            print(f"| `{name}` ({cells[name, ops[0]]['chars']:,} chars) | "
                  + ' | '.join(f"{cells[name, op]['speedup']['median']:.0f}x" for op in ops) + ' |')

    for label, group in (('ordinary inputs', [r for r in rows if not r['input'].startswith('dos_')]),
                         ('adversarial inputs', [r for r in rows if r['input'].startswith('dos_')])):
        for key, what in (('speedup', 'sqlparse_rust against Python sqlparse'),
                          ('rust_speedup', 'Rust alone against Python sqlparse'),
                          ('bindings_over_rust', 'sqlparse_rust time over Rust time')):
            values = [r[key]['median'] for r in group]
            unit = '' if key == 'bindings_over_rust' else 'x'
            digits = 2 if key == 'bindings_over_rust' else 0
            print(f'\n{label}, {what}: {min(values):.{digits}f}{unit} to {max(values):.{digits}f}{unit}, '
                  f'median {statistics.median(values):.{digits}f}{unit}')
    print(f"\nmeta: {json.dumps(data['meta'])}")


if __name__ == '__main__':
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    if sys.argv[1] == '--child':
        child(sys.argv[2], sys.argv[3], sys.argv[4], float(sys.argv[5]))
    elif sys.argv[1] == '--report':
        report(sys.argv[2])
    else:
        measure(sys.argv[1], int(sys.argv[2]) if len(sys.argv) > 2 else 5)
