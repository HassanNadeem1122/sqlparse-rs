# Testing

## Results

| Check | Result |
|---|---|
| Upstream's pytest suite, ported to Rust | 319 of 325 test functions ported. 317 pass and 2 are ignored, which upstream marks `xfail` |
| Tests written for this port | 98 pass |
| Generated SQL and upstream's own test strings, 4,008 inputs | 136,272 comparisons, 0 differences |
| Random strings, 12,000 inputs | 408,000 comparisons, 0 differences |
| Real SQL from sqlfluff's fixtures for 28 dialects, 2,513 files | 85,442 comparisons, 0 differences |

Each input gives 34 comparisons. They are the tokens, the split result, the tree, the names, and `format` under 30 option combinations.

No difference found doesn't mean there are none. The case study lists the [limits](CASE_STUDY.md#limits-of-this-evidence).

The Python bindings have their own tests, described in [python/README.md](../python/README.md#running-the-tests).

## Running the tests

```sh
cargo test --all-features
```

That is 415 tests, counting doctests.

## Comparing with Python

You need Python 3.12 and a checkout of upstream at the commit this port targets. The commands are for a POSIX shell, so use Git Bash on Windows.

```sh
git clone https://github.com/andialbrecht/sqlparse ../upstream
git -C ../upstream checkout 7d5bbe37a381913c2e86c135833ce4329c642cd0
export PYTHONPATH=../upstream

python tools/diff/corpus.py ../upstream 3000
python tools/diff/fuzz_corpus.py fuzz.json 12000 7

for corpus in tools/diff/corpus.json fuzz.json; do
  python tools/diff/py_run.py $corpus expected.jsonl
  cargo run --release --example diff_run -- $corpus actual.jsonl
  python tools/diff/compare.py $corpus expected.jsonl actual.jsonl
done
```

This covers the first 15 option combinations. Set `SQLPARSE_DIFF_OPTIONS=tools/diff/options2.json` and run the loop again for the other 15.

To try your own SQL, build a corpus from a folder of `.sql` files with `tools/diff/dir_corpus.py`. The top of that file shows how the sqlfluff corpus was made.

## Benchmarks

Run these on mains power. On Windows the binary is `bench.exe`.

```sh
python tools/bench/make_inputs.py ../upstream
cargo build --release --example bench
python tools/bench/run_all.py target/release/examples/bench > results.json
python tools/bench/report.py results.json
```

The Benchmarks workflow does the same on a Linux runner. Start it by hand from the Actions tab. It prints the tables and every sample.

`tools/bench/chart.py` draws the pictures in the READMEs. Two smaller tools look at other things. `cargo run --release --example probe` shows how parsing and formatting scale, and this one measures peak memory:

```sh
python tools/bench/peak_memory.py target/release/examples/bench dump_4000 format
```
