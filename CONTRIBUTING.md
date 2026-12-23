# Contributing

The most useful report is a piece of SQL that gives a different result here and in python-sqlparse 0.6.1. Please [open an issue](https://github.com/HassanNadeem1122/sqlparse-rs/issues/new/choose) with the shortest input that shows it.

## What gets merged

This library copies the behaviour of python-sqlparse 0.6.1, oddities included. A change that makes the output better but different from Python's does not fit. These do:

- fixes that bring the output closer to Python's
- speed and memory work that leaves the output alone
- docs, tests, and SQL that the current tests do not cover

For anything large, open an issue first.

## Before you send a pull request

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
```

If you changed how SQL is read or written, also run the comparison with Python. The commands are under [Reproducing the checks](README.md#reproducing-the-checks), and CI runs them on every push. The Python bindings have their own checks in [python/README.md](python/README.md#reproducing-the-checks).

Numbers in the docs need a command that reproduces them. Benchmarks need mains power and the paired method in `tools/bench/run_all.py`: the [case study](docs/CASE_STUDY.md#method) explains why.

## Licence

Contributions are accepted under the project's BSD 3-Clause licence.
