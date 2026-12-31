"""Runs python-sqlparse's own tests with its functions replaced by the Rust ones.

    PYTHONPATH=python/tests python -m pytest -p upstream_plugin ../upstream/tests
"""
import sqlparse_rust

sqlparse_rust.install_as_sqlparse()
