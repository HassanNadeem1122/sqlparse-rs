"""Runs python-sqlparse's own four functions in Rust.

Code that says ``import sqlparse; sqlparse.parse(...)`` looks the function
up each time it calls it, so replacing it on the module is enough. That is
how Django calls it. A ``from sqlparse import parse`` that ran earlier
keeps the Python function.
"""

from __future__ import annotations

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
        fresh = Lexer()
        fresh.default_initialization()
        self.rules = _rules(fresh)
        self.words = [(words, len(words)) for words in fresh._keywords]
        # The last lexer rule list found to be the default one.
        self.known: Any = None

    def unchanged(self) -> bool:
        """Whether sqlparse still has the settings the Rust code was built with.

        A program may add keywords to the shared lexer or change the
        grouping limits. Rust can't see that, so Python has to do the work.
        """
        if self.grouping.MAX_GROUPING_DEPTH != 100 or self.grouping.MAX_GROUPING_TOKENS != 10000:
            return False
        lexer = self.lexer_class._default_instance
        if lexer is None:
            return True
        words = lexer._keywords
        if len(words) != len(self.words):
            return False
        for found, (default, size) in zip(words, self.words):
            if found is not default or len(found) != size:
                return False
        if lexer._SQL_REGEX is not self.known:
            if _rules(lexer) != self.rules:
                return False
            self.known = lexer._SQL_REGEX
        return True


def _rules(lexer: Any) -> list[tuple[Any, Any]]:
    # `match` is the bound method of a compiled pattern. Patterns compare by
    # their text and flags, bound methods by identity.
    return [(match.__self__, action) for match, action in lexer._SQL_REGEX]


_installed: _Installed | None = None


def _python(name: str, sql: Any = None) -> Any:
    """The Python function when it has to do the work, else None."""
    assert _installed is not None
    if not _installed.unchanged():
        return _installed.python[name]
    if isinstance(sql, str):
        try:
            sql.encode("utf-8")
        except UnicodeEncodeError:
            # Half a surrogate pair. Rust strings can't hold one.
            return _installed.python[name]
    return None


def _parsestream(stream: Any, encoding: str | None = None) -> Iterator[sqlparse.sql.Statement]:
    """Parses sql statements from file-like object. Runs in Rust."""
    python = _python("parsestream", stream)
    if python is not None:
        yield from python(stream, encoding)
        return
    statements, error = _native.parse_statements(stream, encoding)
    yield from statements
    if error is not None:
        raise _translate(error)


def _parse(sql: Any, encoding: str | None = None) -> tuple[sqlparse.sql.Statement, ...]:
    """Parse sql and return a list of statements. Runs in Rust."""
    return tuple(_parsestream(sql, encoding))


def _format(sql: Any, encoding: str | None = None, **options: Any) -> str:
    """Format *sql* according to *options*. Runs in Rust."""
    python = _python("format", sql)
    if python is not None:
        return python(sql, encoding, **options)
    try:
        return _native.format(sql, encoding, **options)
    except _native.SQLParseError as error:
        raise _translate(error) from None


def _split(sql: Any, encoding: str | None = None, strip_semicolon: bool = False) -> list[str]:
    """Split *sql* into single statements. Runs in Rust."""
    python = _python("split", sql)
    if python is not None:
        return python(sql, encoding, strip_semicolon)
    return _native.split(sql, encoding, strip_semicolon)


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
