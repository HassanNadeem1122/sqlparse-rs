"""Runs python-sqlparse's own four functions in Rust.

Code that says ``import sqlparse; sqlparse.parse(...)`` looks the function
up each time it calls it, so replacing it on the module is enough. That is
how Django calls it. A ``from sqlparse import parse`` that ran earlier
keeps the Python function.
"""

from __future__ import annotations

import hashlib
from collections.abc import Iterator
from typing import TYPE_CHECKING, Any

from . import _native

if TYPE_CHECKING:
    import sqlparse.sql


class _Installed:
    """The Python functions, and the settings they had when replaced."""

    def __init__(self) -> None:
        import sqlparse
        import sqlparse.exceptions
        from sqlparse import keywords
        from sqlparse.engine import grouping
        from sqlparse.lexer import Lexer

        self.error = sqlparse.exceptions.SQLParseError
        self.python = {name: getattr(sqlparse, name) for name in _REPLACEMENTS}
        self.lexer_class = Lexer
        self.grouping = grouping
        # The tables as Rust has them, or None if something has already changed
        # the ones in sqlparse.keywords. Python does all the work then.
        self.tables: tuple[Any, Any] | None = None
        fresh = Lexer()
        fresh.default_initialization()
        if _fingerprint(fresh) == _TABLES:
            self.tables = _rules(fresh), [dict(words) for words in fresh._keywords]

    def unchanged(self) -> bool:
        """Whether sqlparse still has the settings the Rust code was built with.

        A program may add keywords to the shared lexer or change the
        grouping limits. Rust can't see that, so Python has to do the work.
        """
        if self.grouping.MAX_GROUPING_DEPTH != 100 or self.grouping.MAX_GROUPING_TOKENS != 10000:
            return False
        # Python makes the shared lexer on its first call, from the tables as
        # they are at that moment. Ask for it here, so that it happens then too.
        lexer = self.lexer_class.get_default_instance()
        return self.tables is not None and (_rules(lexer), lexer._keywords) == self.tables


def _rules(lexer: Any) -> list[tuple[Any, Any]]:
    # `match` is the bound method of a compiled pattern. Patterns compare by
    # their text and flags, bound methods by identity.
    return [(match.__self__, action) for match, action in lexer._SQL_REGEX]


# The rules and keywords of sqlparse 0.6.1. A test compares it with the package.
_TABLES = "6afbbbdad115215caf8615fc2160fc86917f16cc37d80f9bc83e5e693c1acf22"


def _fingerprint(lexer: Any) -> str:
    # The one action that isn't a token type is PROCESS_AS_KEYWORD.
    rules = [
        (rule.pattern, rule.flags, str(action) if isinstance(action, tuple) else "")
        for rule, action in _rules(lexer)
    ]
    words = [sorted((word, str(kind)) for word, kind in table.items()) for table in lexer._keywords]
    return hashlib.sha256(repr((rules, words)).encode()).hexdigest()


_installed: _Installed | None = None


def _python(name: str) -> Any:
    """The Python function if the settings were changed, else None."""
    assert _installed is not None
    return None if _installed.unchanged() else _installed.python[name]


def _python_for(name: str, sql: Any) -> Any:
    """The Python function for text with half a surrogate pair in it.

    Rust strings can't hold one. Call this while handling the
    UnicodeEncodeError, which is raised again for an open file. That has been
    read by now, and Python would find it empty.
    """
    assert _installed is not None
    if not isinstance(sql, (str, bytes)):
        raise
    return _installed.python[name]


def _parsestream(stream: Any, encoding: str | None = None) -> Iterator[sqlparse.sql.Statement]:
    """Parses sql statements from file-like object. Runs in Rust."""
    python = _python("parsestream")
    if python is None:
        try:
            statements, error = _native.parse_statements(stream, encoding)
        except UnicodeEncodeError:
            python = _python_for("parsestream", stream)
    if python is not None:
        yield from python(stream, encoding)
        return
    yield from statements
    if error is not None:
        raise _translate(error)


def _parse(sql: Any, encoding: str | None = None) -> tuple[sqlparse.sql.Statement, ...]:
    """Parse sql and return a list of statements. Runs in Rust."""
    return tuple(_parsestream(sql, encoding))


def _format(sql: Any, encoding: str | None = None, **options: Any) -> str:
    """Format *sql* according to *options*. Runs in Rust."""
    python = _python("format")
    if python is None:
        try:
            return _native.format(sql, encoding, **options)
        except _native.SQLParseError as error:
            raise _translate(error) from None
        except UnicodeEncodeError:
            python = _python_for("format", sql)
    return python(sql, encoding, **options)


def _split(sql: Any, encoding: str | None = None, strip_semicolon: bool = False) -> list[str]:
    """Split *sql* into single statements. Runs in Rust."""
    python = _python("split")
    if python is None:
        try:
            return _native.split(sql, encoding, strip_semicolon)
        except UnicodeEncodeError:
            python = _python_for("split", sql)
    return python(sql, encoding, strip_semicolon)


def _translate(error: Exception) -> Exception:
    """The error as the class that code using sqlparse catches."""
    assert _installed is not None
    if isinstance(error, _native.SQLParseError):
        return _installed.error(*error.args)
    return error


_REPLACEMENTS = {"parse": _parse, "parsestream": _parsestream, "format": _format, "split": _split}


def install_as_sqlparse() -> None:
    """Make ``sqlparse.parse``, ``parsestream``, ``format`` and ``split`` run in Rust.

    Needs the sqlparse version this package reproduces, and raises
    ImportError for any other. Calling it twice does no harm.
    """
    global _installed
    import sqlparse

    if sqlparse.__version__ != _native.PYTHON_SQLPARSE_VERSION:
        raise ImportError(
            f"sqlparse_rust needs sqlparse {_native.PYTHON_SQLPARSE_VERSION}, "
            f"but {sqlparse.__version__} is installed"
        )
    if _installed is None:
        _installed = _Installed()
    for name, function in _REPLACEMENTS.items():
        setattr(sqlparse, name, function)


def uninstall_as_sqlparse() -> None:
    """Put the Python functions back."""
    import sqlparse

    if _installed is not None:
        for name, function in _installed.python.items():
            setattr(sqlparse, name, function)
