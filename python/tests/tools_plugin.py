"""Runs the tests of a tool that uses sqlparse, on Python or on Rust.

    SQLPARSE_RUST=1 PYTHONPATH=python/tests python -m pytest -p tools_plugin

Writes the result of every test, and how often sqlparse was called, to the
file named by TOOLS_RESULT.
"""
import collections
import functools
import json
import os

import sqlparse

RUST = bool(os.environ.get("SQLPARSE_RUST"))
calls = collections.Counter()
results = {}

if RUST:
    import sqlparse_rust

    sqlparse_rust.install_as_sqlparse()

for _name in ("parse", "parsestream", "format", "split"):

    def _wrap(function=getattr(sqlparse, _name), name=_name):
        @functools.wraps(function)
        def counted(*args, **kwargs):
            calls[name] += 1
            return function(*args, **kwargs)

        return counted

    setattr(sqlparse, _name, _wrap())


def pytest_runtest_logreport(report):
    if report.when == "call" or report.outcome != "passed":
        results[report.nodeid] = report.outcome


def pytest_sessionfinish():
    with open(os.environ["TOOLS_RESULT"], "w") as file:
        json.dump({"rust": RUST, "calls": calls, "results": results}, file)
