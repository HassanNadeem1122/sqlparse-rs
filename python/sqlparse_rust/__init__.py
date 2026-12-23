"""split() and format() from python-sqlparse 0.6.1, run in Rust.

    >>> import sqlparse_rust
    >>> sqlparse_rust.split("select 1; select 2")
    ['select 1;', 'select 2']
    >>> print(sqlparse_rust.format("select a, b from t", reindent=True, keyword_case="upper"))
    SELECT a,
           b
    FROM t

Both functions take the arguments of ``sqlparse.split`` and
``sqlparse.format`` and raise the same errors. ``parse()`` is not bound:
this package has no token tree.
"""

from . import exceptions
from ._native import PYTHON_SQLPARSE_VERSION, __version__, format, split
from .exceptions import SQLParseError

__all__ = ["PYTHON_SQLPARSE_VERSION", "SQLParseError", "exceptions", "format", "split"]

_NOT_BOUND = ("parse", "parsestream")


def __getattr__(name):
    if name in _NOT_BOUND:
        raise AttributeError(
            f"sqlparse_rust has no {name}(): this version binds split() and format() only. "
            "Use python-sqlparse when you need the token tree."
        )
    raise AttributeError(f"module {__name__!r} has no attribute {name!r}")
