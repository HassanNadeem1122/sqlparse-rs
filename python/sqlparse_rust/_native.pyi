from typing import IO, Any

import sqlparse.sql

PYTHON_SQLPARSE_VERSION: str
__version__: str

class SQLParseError(Exception): ...

def split(sql: str | bytes | IO[str], encoding: str | None = None, strip_semicolon: bool = False) -> list[str]: ...
def format(sql: str | bytes | IO[str], encoding: str | None = None, **options: Any) -> str: ...
def parse_statements(
    sql: str | bytes | IO[str], encoding: str | None = None
) -> tuple[list[sqlparse.sql.Statement], Exception | None]: ...
