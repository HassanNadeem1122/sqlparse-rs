"""Tries to crash sqlparse_rust, or to make it leak or hang.

    python python/tests/stress.py

Every shape runs in its own process, in a thread with a small stack, because a
stack overflow in Rust would end the process and take the web server with it.
"""
import gc
import json
import os
import subprocess
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor

# musl, so Alpine Linux, gives a thread 128 KiB. python-sqlparse gives up above
# 10,000 tokens, so 4,900 pairs is the deepest thing that gets all the way in.
STACK = 128 * 1024
SIZES = (90, 1_000, 4_900, 9_900, 100_000)
OPTIONS = {"reindent": True, "keyword_case": "upper", "strip_comments": True, "use_space_around_operators": True}
OPEN = ("(", "[", "case when ", "begin ", "if x then ", "for x in ", "declare ", "select (", "/*", "'", '"', "`", "$$",
        "create function f() begin ", "loop ", "while ", "((select ", "f(", "a[")
CLOSED = (("(", ")"), ("[", "]"), ("case when ", " end"), ("begin ", " end;"), ("select * from (", ") t"),
          ("f(", ")"), ("if x then ", " end if;"))
LONG = ("a,", "a.", "a::", "a=", "a and ", "a b ", "-- x\n", "/* x */", ";", "\n", " ", "\t", "1", "a", "+", "select ",
        "select 1;", "union ", "values (1,2),", "where a=1 ", "order by a,", "'a''", "é", "\U0001f600", "\x00", "%(a)s,", "?,")
SHAPES = [("open", text) for text in OPEN] + [("closed", pair) for pair in CLOSED] + [("long", text) for text in LONG]


def build(kind, text, size):
    if kind == "closed":
        return text[0] * size + "1" + text[1] * size
    return text * size


def rss():
    with open("/proc/self/statm") as file:
        return int(file.read().split()[1]) * os.sysconf("SC_PAGE_SIZE")


def in_small_thread(work):
    result = []

    def run():
        start = time.perf_counter()
        try:
            work()
            outcome = "ok"
        except Exception as error:
            outcome = f"{type(error).__name__}: {error}"[:80]
        result.append((outcome, round(time.perf_counter() - start, 3)))

    threading.stack_size(STACK)
    thread = threading.Thread(target=run)
    thread.start()
    thread.join()
    return result[0]


def child(kind, text):
    import sqlparse_rust

    calls = {
        "split": sqlparse_rust.split,
        "format": lambda sql: sqlparse_rust.format(sql, **OPTIONS),
        "parse": sqlparse_rust.parse,
    }
    for size in SIZES:
        sql = build(kind, text, size)
        for name, call in calls.items():
            print(json.dumps([name, size, *in_small_thread(lambda: call(sql))]), flush=True)


def shapes():
    crashed, slow = [], []
    done = 0

    def run(shape):
        try:
            done = subprocess.run([sys.executable, __file__, "child", json.dumps(shape)],
                                  capture_output=True, text=True, timeout=300)
            return shape, done.stdout, done.returncode
        except subprocess.TimeoutExpired as error:
            return shape, (error.stdout or b"").decode(), "timeout"

    with ThreadPoolExecutor(os.cpu_count() // 2 or 1) as pool:
        results = list(pool.map(run, SHAPES))
    for (kind, text), output, code in results:
        lines = [json.loads(line) for line in output.splitlines()]
        done += len(lines)
        if code != 0:
            crashed.append((kind, text, code, "after", lines[-1:] or "nothing"))
        slow += [(line[3], kind, text, *line[:3]) for line in lines]
    print(f"{done} of {len(SHAPES) * len(SIZES) * 3} calls came back, stack {STACK // 1024} KiB")
    for line in crashed:
        print("CRASHED", *line)
    print("slowest:")
    for line in sorted(slow, reverse=True)[:8]:
        print("   ", *line)
    return not crashed


SQL = """create table t (a int check (a > 0), b text default 'x');
select a.b, count(*) as c from t a join u on a.id = u.id where x in (1, 2, 3) group by 1 order by c desc;
insert into t values (1, 'é'), (2, 'b'); -- done
"""


def leaks():
    """Memory after many calls. Errors as well, they take other paths."""
    import sqlparse_rust

    def one():
        sqlparse_rust.parse(SQL)
        sqlparse_rust.split(SQL)
        sqlparse_rust.format(SQL, **OPTIONS)
        for wrong in (lambda: sqlparse_rust.format(SQL, indent_width=0), lambda: sqlparse_rust.split(3),
                      lambda: sqlparse_rust.parse("\ud800"), lambda: sqlparse_rust.parse("begin " * 1_000)):
            try:
                wrong()
            except Exception:
                pass

    sizes = []
    for _ in range(6):
        for _ in range(2_000):
            one()
        gc.collect()
        sizes.append(rss() / 1024 / 1024)
    print("memory in MiB after each 2,000 rounds:", *(f"{size:.1f}" for size in sizes))
    return sizes[-1] - sizes[1] < 2


def threads():
    """Eight threads for twenty seconds. Every answer has to be the first one."""
    import sqlparse_rust

    texts = [SQL * n for n in range(1, 6)]

    def answer(sql):
        return (sqlparse_rust.split(sql), sqlparse_rust.format(sql, **OPTIONS), [str(s) for s in sqlparse_rust.parse(sql)])

    expected = [answer(sql) for sql in texts]
    wrong, count, stop = [], [0] * 8, time.monotonic() + 20

    def work(number):
        while time.monotonic() < stop:
            which = count[number] % len(texts)
            if answer(texts[which]) != expected[which]:
                wrong.append(which)
            count[number] += 1

    threading.stack_size(0)
    group = [threading.Thread(target=work, args=(number,)) for number in range(8)]
    [thread.start() for thread in group]
    [thread.join() for thread in group]
    print(f"8 threads, {sum(count)} rounds, {len(wrong)} wrong")
    return not wrong


if __name__ == "__main__":
    if sys.argv[1:2] == ["child"]:
        child(*json.loads(sys.argv[2]))
    else:
        parts = {"shapes": shapes, "leaks": leaks, "threads": threads}
        wanted = sys.argv[1:] or parts
        sys.exit(0 if all([parts[name]() for name in wanted]) else 1)
