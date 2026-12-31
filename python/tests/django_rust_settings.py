"""Settings for Django's own test suite, on SQLite, with sqlparse in Rust.

Python's SQL engine is switched off, so a test that reached it would fail.
See "Running the tests" in python/README.md.
"""
import sqlparse_rust
from sqlparse.engine import FilterStack
from test_sqlite import *  # noqa: F403  (Django's own settings, in its tests folder)

sqlparse_rust.install_as_sqlparse()


def run(self, sql, encoding=None):
    raise AssertionError("this call should have gone to Rust")


FilterStack.run = run
