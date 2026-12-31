"""split(), format() and parse() from python-sqlparse 0.6.1, run in Rust.

    >>> import sqlparse_rust
    >>> sqlparse_rust.split("select 1; select 2")
    ['select 1;', 'select 2']
    >>> print(sqlparse_rust.format("select a, b from t", reindent=True, keyword_case="upper"))
    SELECT a,
           b
    FROM t
    >>> sqlparse_rust.parse("select a, b from t")[0].get_type()
    'SELECT'

The functions take the arguments of the ones in ``sqlparse`` and raise the
same errors. ``parse()`` returns objects of python-sqlparse's own classes,
so it needs sqlparse 0.6.1 installed. ``split()`` and ``format()`` don't.

``install_as_sqlparse()`` makes ``sqlparse.parse`` and the others run in
Rust for code that already imports sqlparse. In a Django project, add
``"sqlparse_rust.django"`` to ``INSTALLED_APPS`` instead.
"""

from __future__ import annotations

from collections.abc import Iterator
from typing import IO, TYPE_CHECKING

from . import exceptions
from ._install import install_as_sqlparse, uninstall_as_sqlparse
from ._native import PYTHON_SQLPARSE_VERSION, __version__, format, parse_statements as _parse_statements, split
from .exceptions import SQLParseError

if TYPE_CHECKING:
    import sqlparse.sql

__all__ = [
    "PYTHON_SQLPARSE_VERSION",
    "SQLParseError",
    "exceptions",
    "format",
    "install_as_sqlparse",
    "parse",
    "parsestream",
    "split",
    "uninstall_as_sqlparse",
]


def parse(sql: str | bytes | IO[str], encoding: str | None = None) -> tuple[sqlparse.sql.Statement, ...]:
    """Parse sql and return a tuple of statements.

    :param sql: A string containing one or more SQL statements.
    :param encoding: The encoding of the statement, used when *sql* is bytes (optional).
    :returns: A tuple of :class:`sqlparse.sql.Statement` instances.
    """
    return tuple(parsestream(sql, encoding))


def parsestream(stream: str | bytes | IO[str], encoding: str | None = None) -> Iterator[sqlparse.sql.Statement]:
    """Parses sql statements from file-like object.

    The whole input is read and parsed at the first step. Statements before
    a bad one are yielded before the error is raised, as in Python.

    :param stream: A file-like object, or what :func:`parse` takes.
    :param encoding: The encoding of the stream contents (optional).
    :returns: A generator of :class:`sqlparse.sql.Statement` instances.
    """
    statements, error = _parse_statements(stream, encoding)
    yield from statements
    if error is not None:
        raise error
