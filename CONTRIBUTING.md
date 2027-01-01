# Contributing

The best thing you can send is a piece of SQL that comes out differently here than in python-sqlparse 0.6.1. [Open an issue](https://github.com/HassanNadeem1122/sqlparse-rs/issues/new/choose) with the shortest version you can find.

The goal is to match Python, oddities included. So a change that makes the output nicer but different won't be merged. Fixes that bring it closer to Python are welcome, and so are speedups, docs, tests, and SQL the current tests miss. If it's a big change, open an issue first.

Before you send a pull request, run:

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
```

If you touched how SQL is read or written, run the comparison with Python too. [TESTING.md](docs/TESTING.md) has the commands, and CI runs a smaller version on every push.

If you add a number to the docs, include the command that produces it. If people will notice your change, add a line to [CHANGELOG.md](CHANGELOG.md).

One person looks after this, so a review can take a few days. Everyone here follows the [code of conduct](CODE_OF_CONDUCT.md).

Contributions are under the project's BSD 3-Clause license.
