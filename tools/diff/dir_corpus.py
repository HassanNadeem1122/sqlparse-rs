"""Build a differential-test corpus from a directory of .sql files.

Use this to check the port against your own SQL, or against a public
collection such as sqlfluff's dialect fixtures:

    git clone --filter=blob:none --sparse https://github.com/sqlfluff/sqlfluff
    git -C sqlfluff sparse-checkout set test/fixtures/dialects
    git -C sqlfluff checkout 89191c3e0867e629666bd317857961be58a6722b
    python tools/diff/dir_corpus.py sqlfluff/test/fixtures/dialects real.json

That commit is the one the published numbers used (2,513 files). Leave the
checkout line out to test against sqlfluff's current fixtures.

Usage: python tools/diff/dir_corpus.py <directory> <out.json> [max_chars]
Files that are not valid UTF-8, are empty, or are longer than max_chars
(default 20000) are skipped and counted. Duplicates are dropped.
"""
import json
import os
import sys

root, out = sys.argv[1], sys.argv[2]
max_chars = int(sys.argv[3]) if len(sys.argv) > 3 else 20000
seen, corpus, skipped = set(), [], {'not utf-8': 0, 'too long': 0, 'empty or duplicate': 0}
for folder, _, names in sorted(os.walk(root)):
    for name in sorted(names):
        if not name.lower().endswith('.sql'):
            continue
        try:
            with open(os.path.join(folder, name), encoding='utf-8', newline='') as fh:
                text = fh.read()
        except UnicodeDecodeError:
            skipped['not utf-8'] += 1
            continue
        if len(text) > max_chars:
            skipped['too long'] += 1
        elif not text or text in seen:
            skipped['empty or duplicate'] += 1
        else:
            seen.add(text)
            corpus.append(text)
with open(out, 'w', encoding='utf-8') as fh:
    json.dump(corpus, fh, ensure_ascii=False)
print(f'{len(corpus)} files, {sum(map(len, corpus)):,} chars -> {out}; skipped {skipped}')
