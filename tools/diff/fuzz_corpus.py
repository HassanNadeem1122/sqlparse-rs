"""Character-level fuzz corpus: short random strings over a SQL-flavoured
alphabet, weighted toward the characters the lexer treats specially
(quotes, comment openers, dollar signs, brackets, digits, dots).

Usage: python tools/diff/fuzz_corpus.py <out.json> [n] [seed]
"""
import json
import random
import sys

OUT = sys.argv[1]
N = int(sys.argv[2]) if len(sys.argv) > 2 else 10000
SEED = int(sys.argv[3]) if len(sys.argv) > 3 else 7

ATOMS = (
    list("abcxyzABCXYZ_019.,;:()[]'\"`$@#%?*+-/<>=!~|&^\\ \t\n\r")
    + ['--', '/*', '*/', '/*+', '$$', '$a$', "''", '""', '::', ':=', '->', '->>', '0x', 'e', 'E', '1.',
       '.5', 'select', 'from', 'where', 'and', 'or', 'as', 'in', 'case', 'when', 'then', 'end',
       'end if', 'begin', 'join', 'left', 'outer', 'not', 'null', 'like', 'over', 'values', 'go',
       'GO 1', 'for', 'loop', 'if', 'create', 'table', 'insert', 'into', 'ß', 'ı', 'ſ', '²', '٣',
       'é', 'Ü', '×', ' ', ' ', '\x1c', '´', '日', 'ि',
       # letters whose upper, lower and title forms need care
       'Σ', 'ΟΔΟΣ', 'ﬁ', 'ǆ', 'İ', 'ა', 'ŉ', 'ᾀ']
)

r = random.Random(SEED)
out = set()
while len(out) < N:
    out.add(''.join(r.choice(ATOMS) for _ in range(r.randint(1, 60))))
json.dump(sorted(out), open(OUT, 'w', encoding='utf-8'), ensure_ascii=False)
print(len(out), 'fuzz inputs ->', OUT)
