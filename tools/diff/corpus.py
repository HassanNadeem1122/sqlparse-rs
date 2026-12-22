"""Build the differential-testing corpus.

Sources:
  1. every string literal in upstream's test suite,
  2. every file in upstream tests/files,
  3. random SQL stitched together from fragments (seeded, reproducible).

Usage: python tools/diff/corpus.py <upstream checkout> [n_random] [seed] [out.json]
Writes tools/diff/corpus.json: a list of SQL strings.
"""
import ast
import json
import os
import random
import sys

UP = sys.argv[1]
N_RANDOM = int(sys.argv[2]) if len(sys.argv) > 2 else 3000
seen = set()
corpus = []


def add(s):
    if isinstance(s, str) and s not in seen and len(s) < 200_000:
        seen.add(s)
        corpus.append(s)


for name in sorted(os.listdir(os.path.join(UP, 'tests'))):
    if name.endswith('.py'):
        path = os.path.join(UP, 'tests', name)
        tree = ast.parse(open(path, encoding='utf-8').read())
        for node in ast.walk(tree):
            if isinstance(node, ast.Constant) and isinstance(node.value, str):
                add(node.value)

files = os.path.join(UP, 'tests', 'files')
for name in sorted(os.listdir(files)):
    for enc in ('utf-8', 'gbk', 'cp1251'):
        try:
            add(open(os.path.join(files, name), encoding=enc).read())
            break
        except UnicodeDecodeError:
            pass

FRAGS = [
    'select', 'SELECT', 'from', 'where', 'and', 'or', 'not', 'null', 'NULL', 'is', 'in', 'as', 'AS',
    'join', 'left join', 'left outer join', 'inner join', 'cross join', 'natural join', 'on', 'using',
    'group by', 'order by', 'having', 'limit', 'offset', 'union', 'union all', 'except', 'intersect',
    'insert into', 'values', 'update', 'set', 'delete', 'create table', 'create or replace view',
    'drop table', 'alter table', 'add column', 'primary key', 'not null', 'default', 'with',
    'recursive', 'case', 'when', 'then', 'else', 'end', 'end if', 'end loop', 'if', 'begin',
    'declare', 'for', 'loop', 'while', 'do', 'returning', 'into', 'over', 'partition by', 'asc',
    'desc', 'nulls first', 'between', 'like', 'not like', 'ilike', 'regexp', 'exists',
    'if not exists', 'distinct', 'count(*)', 'sum(x)', 'max(a.b)', 'coalesce(a, b, 1)',
    'cast(x as int)', 'x::text', "date '2020-01-01'", "interval '2 hours'",
    "timestamp '2001-09-28 01:00'", "at time zone 'UTC'", 'current_date',
    'a', 'b', 'c', 'foo', 'bar', 't1', 't2', 'tbl.col', 'schema.tbl.col', '"Quoted Name"', '`bt`',
    '[sq name]', 'arr[1]', 'x.y[2]', '@var', '#tmp', '##gtmp', ':name', '?', '%s', '%(name)s', '$1',
    '1', '42', '-7', '3.14', '.5', '1.', '1e10', '2.5E-3', '0xFF', '123abc', '1.5a',
    "'str'", "'it''s'", "'esc\\'aped'", "''", "'multi\nline'", '"dq"', '$$dollar$$',
    '$tag$ body $tag$', '=', '<>', '!=', '<', '>', '<=', '>=', '+', '-', '*', '/', '%', '||', '->',
    '->>', '#>', '@>', ':=', '(', ')', '(', ')', ',', ',', ',', ';', '.', '[', ']',
    ' ', ' ', ' ', ' ', '  ', '\n', '\n', '\t', '\r\n',
    '-- comment\n', '--+ hint\n', '# hash comment\n', '/* block */', '/*+ hint */',
    '/* multi\nline */', 'GO', 'GO 2', 'lateral view explode', 'double precision', 'handler for',
    'zorder', 'ß', 'ÄÖÜ', 'Kelvin', ' ', 'é', '日本',
]

TEMPLATES = [
    'select {c} from {t} where {e}',
    'select {c}, {c} from {t} {t} join {t} on {e} where {e} and {e} group by {c} order by {c} desc',
    'insert into {t} ({c}, {c}) values ({v}, {v}), ({v}, {v})',
    'update {t} set {c} = {v}, {c} = {v} where {e}',
    'with x as (select {c} from {t}) select * from x where {e}',
    'select case when {e} then {v} when {e} then {v} else {v} end as foo from {t}',
    'create table {t} ({c} int primary key, {c} varchar(10) not null)',
    'select {c} from (select {c}, {c} from {t} where {e}) sub',
    'select count(*) over (partition by {c} order by {c}) from {t}',
    'delete from {t} where {c} in (select {c} from {t} where {e})',
    'create or replace function f() returns int as $$ begin if {e} then return 1; end if; end; $$ '
    'language plpgsql',
    'begin; select {c} from {t}; commit;',
    'select {c} from {t} where {c} between {v} and {v} and {e}',
    'select {c} -- note\nfrom {t} /* c */ where {e};',
]

PICK = {
    'c': ['a', 'b', 'foo.bar', 'x.y.z', '"Col"', 'count(*)', 'sum(a + b)', 't.*', 'a as b', 'a b',
          'max(x) as m', 'cast(a as int)', 'a::text', 'arr[1]', 'case when a then b end'],
    't': ['t', 'tbl', 'schema.tbl', '"T"', '[tbl]', '`tbl`', 'foo f', 'bar as b'],
    'v': ['1', "'x'", 'null', '3.5', 'now()', '?', '%s', ':p', 'a + 1', "'a''b'", '-2'],
    'e': ['a = 1', 'b <> 2', "c like 'x%'", 'd is null', 'e is not null', 'f in (1, 2, 3)',
          'g between 1 and 2', 'not h', 'i > j and k < l', 'x = y or z = w', 'exists (select 1)',
          "m ilike 'a'", 'n @> o', 'p ->> q = 1'],
}


def fill(r, template):
    out = []
    i = 0
    while i < len(template):
        if template[i] == '{' and template[i + 2:i + 3] == '}' and template[i + 1] in PICK:
            out.append(r.choice(PICK[template[i + 1]]))
            i += 3
        else:
            out.append(template[i])
            i += 1
    return ''.join(out)


def rand_sql(r):
    if r.random() < 0.55:
        s = fill(r, r.choice(TEMPLATES))
        if r.random() < 0.3:
            s = s.upper()
        if r.random() < 0.3:
            s = s.replace(' ', r.choice(['\n', '  ', '\t', ' \n ']))
        return s
    parts = [r.choice(FRAGS) for _ in range(r.randint(1, 40))]
    return r.choice(['', ' ', ' ', ' ']).join(parts)


r = random.Random(int(sys.argv[3]) if len(sys.argv) > 3 else 20261220)
for _ in range(N_RANDOM):
    add(rand_sql(r))

out = sys.argv[4] if len(sys.argv) > 4 else os.path.join(os.path.dirname(os.path.abspath(__file__)), 'corpus.json')
with open(out, 'w', encoding='utf-8') as fh:
    json.dump(corpus, fh, ensure_ascii=False)
print(len(corpus), 'inputs ->', out)
