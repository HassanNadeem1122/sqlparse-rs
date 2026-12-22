"""Run Python sqlparse over the corpus and write the results as JSON lines.

Usage: python tools/diff/py_run.py <corpus.json> <out.jsonl>
Set SQLPARSE_DIFF_OPTIONS to use an option list other than options.json
(all three tools read it).
Each line holds, for one input: tokens, split, tree dump, names, and the
output of format() for every option set in options.json. The Rust side
(examples/diff_run.rs) writes the same shape; compare.py diffs the two.
"""
import io
import json
import os
import sys

import sqlparse
from sqlparse.exceptions import SQLParseError

HERE = os.path.dirname(os.path.abspath(__file__))
corpus = json.load(open(sys.argv[1], encoding='utf-8'))
OPTIONS = os.environ.get('SQLPARSE_DIFF_OPTIONS') or os.path.join(HERE, 'options.json')
options = json.load(open(OPTIONS, encoding='utf-8'))


def guard(f):
    try:
        return f()
    except SQLParseError as e:
        return 'ERROR: ' + str(e)
    except NotImplementedError:
        return 'ERROR: not implemented'
    except RecursionError:
        return 'ERROR: recursion'
    except Exception as e:  # Python itself crashes on some inputs.
        return 'CRASH: ' + type(e).__name__


def ttype_name(t):
    s = str(t)
    return s[len('Token.'):] if s.startswith('Token.') else s


def tree(sql):
    out = []
    for stmt in sqlparse.parse(sql):
        f = io.StringIO()
        stmt._pprint_tree(f=f)
        out.append(stmt.get_type() + '\n' + f.getvalue())
    return out


def names(sql):
    out = []

    def walk(tl):
        for t in tl.tokens:
            if t.is_group:
                if type(t).__name__ in ('Identifier', 'Function'):
                    out.append([type(t).__name__, str(t), t.get_real_name(), t.get_alias(),
                                t.get_name(), t.get_parent_name()])
                walk(t)

    for stmt in sqlparse.parse(sql):
        walk(stmt)
    return out


with open(sys.argv[2], 'w', encoding='utf-8') as fh:
    for sql in corpus:
        rec = {
            'tokens': guard(lambda: [[ttype_name(t), v] for t, v in sqlparse.lexer.tokenize(sql)]),
            'split': guard(lambda: sqlparse.split(sql)),
            'tree': guard(lambda: tree(sql)),
            'names': guard(lambda: names(sql)),
            'format': [guard(lambda: sqlparse.format(sql, **dict(o))) for o in options],
        }
        fh.write(json.dumps(rec, ensure_ascii=False) + '\n')
print('python done:', len(corpus))
