"""Write deterministic benchmark inputs to bench/inputs/.

Usage: python tools/bench/make_inputs.py <upstream checkout>
"""
import os
import random
import shutil
import sys

UP = sys.argv[1]
HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, 'inputs')
os.makedirs(OUT, exist_ok=True)
r = random.Random(42)


def write(name, text):
    with open(os.path.join(OUT, name), 'w', encoding='utf-8', newline='\n') as fh:
        fh.write(text)
    print(f'{name:<24} {len(text):>9,} chars')


write('small.sql',
      'select a, b, c from t where x = 1 and y in (1, 2, 3) order by a desc')

shutil.copy(os.path.join(UP, 'tests', 'files', 'function_psql.sql'), os.path.join(OUT, 'procedure.sql'))
print('procedure.sql            (copied from upstream tests/files/function_psql.sql)')


def insert(i):
    return ("INSERT INTO orders (id, customer_id, status, total, note, created_at) VALUES "
            f"({i}, {r.randint(1, 9999)}, '{r.choice(['new', 'paid', 'shipped'])}', "
            f"{r.randint(1, 99999) / 100}, 'it''s order {i}', '2026-0{r.randint(1, 9)}-1{r.randint(0, 9)}');\n")


shutil.copy(os.path.join(UP, 'tests', 'files', 'huge_select.sql'), os.path.join(OUT, 'huge_select.sql'))
print('huge_select.sql          (copied from upstream tests/files/huge_select.sql)')

# Adversarial inputs from upstream tests/test_dos_prevention.py.
write('dos_parens.sql', 'SELECT ' + '(' * 1000 + '1' + ')' * 1000)
case = '1'
for i in range(400):
    case = f'CASE WHEN x={i} THEN {case} ELSE NULL END'
write('dos_case.sql', f'SELECT {case} FROM t')
write('dos_quotes.sql', ('"' + chr(92)) * 20000)  # upstream: '"\\' * 20000
write('dos_wide.sql', 'SELECT ' + ', '.join(f'col{i}' for i in range(15000)) + ' FROM table1')
write('dos_tuples.sql', 'SELECT id FROM table1 WHERE (col1, col2) IN ('
      + ', '.join(f'({i}, {i * 2})' for i in range(1, 1001)) + ')')

for n in (250, 500, 1000, 2000, 4000):
    write(f'dump_{n}.sql', ''.join(insert(i) for i in range(n)))

QUERIES = [
    """-- daily revenue
WITH paid AS (
  SELECT o.customer_id, sum(o.total) AS revenue, count(*) AS n
  FROM orders o JOIN customers c ON c.id = o.customer_id
  WHERE o.status = 'paid' AND o.created_at >= date '2026-01-01'
  GROUP BY o.customer_id HAVING count(*) > {k}
)
SELECT c.name, p.revenue, rank() OVER (ORDER BY p.revenue DESC) AS r
FROM paid p LEFT JOIN customers c ON c.id = p.customer_id
WHERE p.revenue BETWEEN {k} AND {m} ORDER BY r LIMIT 100;
""",
    """select case when x > {k} then 'big' when x > 10 then 'mid' else 'small' end as size,
       coalesce(a.name, b.name) as name, cast(a.v as numeric(10, 2)) / nullif(b.v, 0) as ratio
from a /* main */ inner join b on a.id = b.a_id and b.flag is not null
where a.id in (select id from c where c.k = {k}) or a.tag like 'x%';
""",
    """update inventory set qty = qty - {k}, updated_at = now()
where sku in ('A{k}', 'B{m}', 'C1') and qty >= {k} returning sku, qty;
""",
]
for name, n in (('analytics.sql', 400),):
    write(name, ''.join(r.choice(QUERIES).format(k=r.randint(1, 500), m=r.randint(500, 9000))
                        for _ in range(n)))
