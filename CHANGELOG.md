# Changelog

Version numbers follow [semantic versioning](https://semver.org). Output that changes to match python-sqlparse 0.6.1 more closely counts as a fix.

## Unreleased

### Added

- `parse` in the Python package. It returns python-sqlparse's own classes, so code that walks the tree keeps working.
- `install_as_sqlparse()`, and a Django app that calls it. Django's own tests pass with it on SQLite, PostgreSQL and MySQL.
- CI that runs the tests of seven tools that use sqlparse, with the Rust functions in place.
- CI builds the Python wheel on an Intel Mac and tests it there.

### Fixed

- About a thousand nested `BEGIN` blocks overflowed the stack of a thread with 128 KiB, which is what Alpine Linux gives.
- The Python package notices when a program changes sqlparse's keyword tables, and hands the work back to Python.

### Changed

- The library forbids unsafe code.
- Reindenting a long list of tuples or function calls inside a function call no longer slows down with the square of its length. A long `IN` list of tuples takes about half the time it did.

## 0.1.0 (23 December 2026)

First release. It has the Rust library, the `sqlformat` command, and `split` and `format` from Python.

[0.1.0 on GitHub](https://github.com/HassanNadeem1122/sqlparse-rs/releases/tag/v0.1.0)
