"""Compares the result files of tools_plugin.py. Fails if a test differs.

The third file is Python once more. It shows what changes from run to run
without Rust.
"""
import collections
import json
import sys

python, rust, again = (json.load(open(name)) for name in sys.argv[1:4])
assert rust["rust"] and not python["rust"]
for side, data in (("Python", python), ("Rust", rust), ("Python again", again)):
    outcomes = collections.Counter(data["results"].values())
    print(f"{side}: {dict(outcomes)}, calls to sqlparse {dict(data['calls'])}")
different = [
    (test, python["results"].get(test), rust["results"].get(test))
    for test in sorted(python["results"].keys() | rust["results"].keys())
    if python["results"].get(test) != rust["results"].get(test)
]
for line in different:
    print("different:", *line)
if not sum(rust["calls"].values()):
    sys.exit("no test reached sqlparse")
sys.exit(1 if different else 0)
