"""Differential test: the sqlparse_rust bindings against Python sqlparse.

Usage: python python/tests/differential.py <corpus.json> [<corpus.json> ...] [--only parse|split|format] [--jobs N] [--show N]

Each corpus is a JSON list of SQL strings, as written by
tools/diff/corpus.py, tools/diff/fuzz_corpus.py and tools/diff/dir_corpus.py.
For every input this calls both libraries in the same process and compares:

* split(sql)
* split(sql, strip_semicolon=True)
* format(sql, **options) for every option set in tools/diff/options.json
  and tools/diff/options2.json
* parse(sql): the whole tree, as trees.py describes it

A comparison passes when both return the same value, or both raise the
same exception type with the same message. Exits non-zero on any
difference. Needs sqlparse 0.6.1 importable (PYTHONPATH=../upstream) and
the sqlparse_rust wheel installed. Python sqlparse takes nearly all of the
time, so the inputs are shared out over --jobs processes (default: one
per CPU).
"""
import functools
import json
import multiprocessing
import os
import sys

import sqlparse
import sqlparse_rust
from trees import describe_all

HERE = os.path.dirname(os.path.abspath(__file__))
DIFF = os.path.join(HERE, '..', '..', 'tools', 'diff')


def load(path):
    with open(path, encoding='utf-8') as fh:
        return json.load(fh)


def parsed(module):
    return lambda sql: describe_all(module.parse(sql))


def outcome(fn, *args, **kwargs):
    """What a call did: its value, or the exception it raised."""
    try:
        return 'ok', fn(*args, **kwargs)
    except Exception as e:
        return 'raised', type(e).__name__, str(e)


def operations(only=None):
    option_sets = load(os.path.join(DIFF, 'options.json')) + load(os.path.join(DIFF, 'options2.json'))
    ops = [('parse', 'parse', {}), ('split', 'split', {}), ('split strip_semicolon', 'split', {'strip_semicolon': True})]
    ops += [(f'format {json.dumps(o, ensure_ascii=False)}', 'format', o) for o in option_sets]
    return [op for op in ops if only in (None, op[1])]


def check(chunk, only=None):
    """Compare every operation on a list of inputs. Runs in a worker."""
    ops = operations(only)
    stats = [[0, 0] for _ in ops]  # per operation: both raised, different
    examples = []
    for sql in chunk:
        for n, (label, name, kwargs) in enumerate(ops):
            # dict(kwargs): validate_options writes into the dict it is given.
            theirs, ours = getattr(sqlparse, name), getattr(sqlparse_rust, name)
            if name == 'parse':
                theirs, ours = parsed(sqlparse), parsed(sqlparse_rust)
            expected = outcome(theirs, sql, **dict(kwargs))
            actual = outcome(ours, sql, **dict(kwargs))
            if expected != actual:
                stats[n][1] += 1
                if len(examples) < 20:
                    examples.append((label, sql, expected, actual))
            elif expected[0] == 'raised':
                stats[n][0] += 1
    return len(chunk), stats, examples


def flag(argv, name, default):
    if name not in argv:
        return default
    i = argv.index(name)
    value = int(argv[i + 1])
    del argv[i:i + 2]
    return value


def main(argv):
    only = None
    if '--only' in argv:
        i = argv.index('--only')
        only = argv[i + 1]
        del argv[i:i + 2]
    show = flag(argv, '--show', 3)
    jobs = flag(argv, '--jobs', os.cpu_count() or 1)
    if not argv:
        sys.exit(__doc__)

    ops = operations(only)
    assert sqlparse.__version__ == sqlparse_rust.PYTHON_SQLPARSE_VERSION, sqlparse.__version__
    print(f'sqlparse {sqlparse.__version__} against sqlparse_rust {sqlparse_rust.__version__}, '
          f'Python {sys.version.split()[0]}, {jobs} processes')

    checked = [0] * len(ops)
    raised = [0] * len(ops)
    different = [0] * len(ops)
    examples = []
    with multiprocessing.Pool(jobs) as pool:
        for path in argv:
            corpus = load(path)
            chunks = [corpus[i:i + 50] for i in range(0, len(corpus), 50)]
            before = sum(different)
            for count, stats, found in pool.imap(functools.partial(check, only=only), chunks):
                for n, (both_raised, differs) in enumerate(stats):
                    checked[n] += count
                    raised[n] += both_raised
                    different[n] += differs
                examples += [(path, *e) for e in found]
            print(f'{path}: {len(corpus)} inputs, {len(corpus) * len(ops)} comparisons, '
                  f'{sum(different) - before} differences', flush=True)

    print(f'\n{"operation":<100} {"checked":>8} {"both raised":>12} {"different":>10}')
    for n, (label, _, _) in enumerate(ops):
        print(f'{label:<100} {checked[n]:>8} {raised[n]:>12} {different[n]:>10}')
    print(f'\ntotal: {sum(checked)} comparisons, {sum(different)} differences '
          f'({sum(raised)} where both raised the same exception)')

    for path, label, sql, expected, actual in examples[:show]:
        print('=' * 70)
        print(f'{path}  {label}\ninput: {sql!r}'[:800])
        print('--- sqlparse:   ', repr(expected)[:1500])
        print('--- sqlparse_rust:', repr(actual)[:1500])
    return 1 if sum(different) else 0


if __name__ == '__main__':
    sys.stdout.reconfigure(encoding='utf-8', errors='backslashreplace')
    sys.exit(main(sys.argv[1:]))
