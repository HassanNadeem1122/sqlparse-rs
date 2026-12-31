"""Tests for install_as_sqlparse(): sqlparse's own functions, run in Rust."""
import io
import subprocess
import sys
import unittest
from unittest import mock

import sqlparse
import sqlparse.exceptions
import sqlparse_rust
from sqlparse import keywords, tokens as T
from sqlparse.engine import FilterStack, grouping
from sqlparse.lexer import Lexer
from sqlparse_rust import _install
from trees import describe_all

NAMES = ('format', 'parse', 'parsestream', 'split')
ORIGINAL = {name: getattr(sqlparse, name) for name in NAMES}
PYTHON = dict(ORIGINAL)
SQL = "select a, b from t where x = 'y'; select 2"


def python_parse(sql):
    """What Python makes of it. PYTHON['parse'] won't do: it calls parsestream,
    which is the Rust one while installed."""
    stack = FilterStack()
    stack.enable_grouping()
    return tuple(stack.run(sql))


PYTHON['parse'] = python_parse
TOO_DEEP = 'select 1; select ' + '(' * 200 + ')' * 200


class InstallTest(unittest.TestCase):

    def setUp(self):
        self.addCleanup(sqlparse_rust.uninstall_as_sqlparse)
        self.addCleanup(Lexer.get_default_instance().default_initialization)
        sqlparse_rust.install_as_sqlparse()

    def ran_in_rust(self, call):
        """Whether `call` reached the compiled module."""
        native = _install._native
        with mock.patch.object(_install, '_native', mock.Mock(wraps=native, SQLParseError=native.SQLParseError)) as spy:
            call()
        return bool(spy.method_calls)

    def assertRust(self, expected):
        for name in NAMES:
            with self.subTest(name=name):
                self.assertIs(self.ran_in_rust(lambda: list(getattr(sqlparse, name)(SQL))), expected)

    def test_replaces_and_restores(self):
        self.assertRust(True)
        for name in NAMES:
            self.assertIsNot(getattr(sqlparse, name), ORIGINAL[name])
        sqlparse_rust.install_as_sqlparse()  # a second call changes nothing
        sqlparse_rust.uninstall_as_sqlparse()
        for name in NAMES:
            self.assertIs(getattr(sqlparse, name), ORIGINAL[name])
        sqlparse_rust.uninstall_as_sqlparse()

    def test_same_results(self):
        self.assertEqual(sqlparse.split(SQL), PYTHON['split'](SQL))
        self.assertEqual(sqlparse.split(SQL, None, True), PYTHON['split'](SQL, None, True))
        self.assertEqual(sqlparse.format(SQL, reindent=True), PYTHON['format'](SQL, reindent=True))
        self.assertEqual(describe_all(sqlparse.parse(SQL)), describe_all(PYTHON['parse'](SQL)))
        self.assertEqual(describe_all(sqlparse.parsestream(io.StringIO(SQL))), describe_all(PYTHON['parse'](SQL)))

    def test_errors_are_sqlparse_errors(self):
        for name, args, options in (
            ('parse', (TOO_DEEP,), {}), ('format', (TOO_DEEP,), {'reindent': True}),
            ('format', (SQL,), {'keyword_case': 'x'}),
        ):
            with self.subTest(name=name, options=options):
                with self.assertRaises(sqlparse.exceptions.SQLParseError) as ours:
                    getattr(sqlparse, name)(*args, **options)
                with self.assertRaises(sqlparse.exceptions.SQLParseError) as theirs:
                    PYTHON[name](*args, **options)
                self.assertEqual(ours.exception.args, theirs.exception.args)
        statements = sqlparse.parsestream(TOO_DEEP)
        self.assertEqual(str(next(statements)), 'select 1; ')
        with self.assertRaises(sqlparse.exceptions.SQLParseError):
            next(statements)

    def test_half_a_surrogate_pair_goes_to_python(self):
        sql = "select '\ud800'"
        self.assertEqual(sqlparse.split(sql), [sql])
        self.assertEqual(sqlparse.format(sql, keyword_case='upper'), "SELECT '\ud800'")
        self.assertEqual(describe_all(sqlparse.parse(sql)), describe_all(PYTHON['parse'](sql)))
        # Bytes that aren't UTF-8 are read as unicode-escape, which can make one.
        sql = b"select '\\ud800' \xe9"
        for name in ('split', 'format'):
            self.assertEqual(getattr(sqlparse, name)(sql), PYTHON[name](sql))
        self.assertEqual(describe_all(sqlparse.parse(sql)), describe_all(PYTHON['parse'](sql)))
        options = {'truncate_strings': 3, 'truncate_char': '\ud800'}
        self.assertEqual(sqlparse.format("select 'abcdefgh'", **options), "select 'abc\ud800'")

    def test_half_a_pair_in_a_file_still_raises(self):
        # The file has been read by then, so Python would see an empty one.
        with self.assertRaises(UnicodeEncodeError):
            sqlparse.split(io.StringIO("select '\ud800'"))

    def test_a_changed_lexer_goes_to_python(self):
        lexer = Lexer.get_default_instance()
        lexer.add_keywords({'FOO': T.Keyword})
        self.assertRust(False)
        self.assertIs(sqlparse.parse('foo')[0].tokens[0].ttype, T.Keyword)
        lexer.default_initialization()
        self.assertRust(True)
        lexer.set_SQL_REGEX(keywords.SQL_REGEX[:-1])
        self.assertRust(False)
        lexer.default_initialization()
        with mock.patch.object(Lexer, '_default_instance', None):
            self.assertRust(True)
        with mock.patch.dict(keywords.KEYWORDS, {'FOO': T.Keyword}):
            self.assertRust(False)
        self.assertRust(True)
        with mock.patch.dict(keywords.KEYWORDS, {'ABORT': T.Name.Builtin}):
            self.assertRust(False)
            self.assertIs(sqlparse.parse('abort')[0].tokens[0].ttype, T.Name.Builtin)
        self.assertRust(True)

    def test_tables_changed_before_the_lexer_exists(self):
        with mock.patch.object(Lexer, '_default_instance', None):
            with mock.patch.dict(keywords.KEYWORDS, {'FOO': T.Keyword}):
                self.assertRust(False)
                self.assertIs(sqlparse.parse('foo')[0].tokens[0].ttype, T.Keyword)
        rules = [(r'foo', T.Operator), *keywords.SQL_REGEX]
        with mock.patch.object(Lexer, '_default_instance', None), mock.patch.object(keywords, 'SQL_REGEX', rules):
            self.assertRust(False)
            self.assertIs(sqlparse.parse('foo')[0].tokens[0].ttype, T.Operator)
        self.assertRust(True)

    def test_tables_changed_before_installing(self):
        for change in ("keywords.KEYWORDS['FOO'] = T.Keyword", "keywords.KEYWORDS['ABORT'] = T.Name",
                       "keywords.SQL_REGEX.insert(0, ('foo', T.Operator))"):
            code = (
                f"import sqlparse, sqlparse_rust; from sqlparse import keywords, tokens as T; {change};"
                "sql = 'foo abort'; expected = [t.ttype for t in sqlparse.parse(sql)[0].tokens];"
                "sqlparse.lexer.Lexer._default_instance = None; sqlparse_rust.install_as_sqlparse();"
                "found = [t.ttype for t in sqlparse.parse(sql)[0].tokens]; raise SystemExit(found != expected)"
            )
            with self.subTest(change=change):
                self.assertEqual(subprocess.run([sys.executable, '-c', code]).returncode, 0)

    def test_the_tables_are_the_ones_rust_was_built_from(self):
        code = (
            "from sqlparse.lexer import Lexer; from sqlparse_rust import _install;"
            "raise SystemExit(_install._fingerprint(Lexer.get_default_instance()) != _install._TABLES)"
        )
        self.assertEqual(subprocess.run([sys.executable, '-c', code]).returncode, 0)

    def test_changed_limits_go_to_python(self):
        for name, value in (('MAX_GROUPING_DEPTH', 5), ('MAX_GROUPING_TOKENS', None)):
            with mock.patch.object(grouping, name, value):
                self.assertRust(False)
        self.assertRust(True)

    def test_other_sqlparse_versions_are_refused(self):
        sqlparse_rust.uninstall_as_sqlparse()
        with mock.patch.object(sqlparse, '__version__', '0.5.3'):
            with self.assertRaisesRegex(ImportError, r'needs sqlparse 0\.6\.1, but 0\.5\.3 is installed'):
                sqlparse_rust.install_as_sqlparse()
        self.assertIs(sqlparse.parse, ORIGINAL['parse'])

    def test_split_and_format_do_not_import_sqlparse(self):
        code = (
            "import sys, sqlparse_rust; sqlparse_rust.split('a;b'); sqlparse_rust.format('a', reindent=True);"
            "sys.exit('sqlparse' in sys.modules)"
        )
        self.assertEqual(subprocess.run([sys.executable, '-c', code]).returncode, 0)


if __name__ == '__main__':
    unittest.main()
