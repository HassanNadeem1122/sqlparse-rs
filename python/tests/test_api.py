"""Tests for the call interface of the sqlparse_rust bindings.

Usage: python -m unittest discover -s python/tests -v

differential.py checks what the functions return on thousands of inputs.
This file checks everything around that: which option values are accepted
and what the error says when one is not, what `sql` may be besides a str,
and the few places where the bindings are known to differ.

Most tests are differential too: they make the same call to Python
sqlparse and require the same value or the same exception type and
message. So sqlparse 0.6.1 must be importable (PYTHONPATH=../upstream).
"""
import decimal
import fractions
import io
import itertools
import os
import pickle
import tempfile
import threading
import time
import unicodedata
import unittest

import sqlparse
import sqlparse.exceptions
import sqlparse_rust
import sqlparse_rust.exceptions

SQL = [
    "select 'a long string literal', ''another one'', b from t where x=1 -- note\n;"
    " select case when a then b else c end from u join v on u.id = v.id",
    'select 1',
    '',
]


class Text(str):
    """A str subclass."""


class Number(int):
    """An int subclass."""


class Odd:
    def __repr__(self):
        return '<odd>'


class Index:
    """Converts with int()."""

    def __index__(self):
        return 3

    def __repr__(self):
        return '<index 3>'


class Equal:
    """Not a str, but equal to one. `in [None, 'upper', ...]` accepts it."""

    def __init__(self, text):
        self.text = text

    def __eq__(self, other):
        return other == self.text

    def __hash__(self):
        return hash(self.text)

    def __repr__(self):
        return f'<equal to {self.text!r}>'


VALUES = [
    None, True, False, 0, 1, 2, 3, 9, 10, 11, 40, -1, 10 ** 30, -10 ** 30,
    0.0, 1.0, 2.5, float('inf'), float('nan'), decimal.Decimal(1), fractions.Fraction(0), 1j,
    '', 'upper', 'lower', 'capitalize', 'UPPER', 'title', 'sql', 'python', 'php', 'PHP', 'x', '3', ' 4 ', '1.5',
    b'upper', b'3', Text('upper'), Text('php'), Text('nope'), Number(1), Number(5), Odd(), Index(),
    Equal('upper'), Equal('php'), Equal(True),
    [], [True], (), {}, object,
]

OPTIONS = [
    'keyword_case', 'identifier_case', 'output_format', 'strip_comments', 'use_space_around_operators',
    'strip_whitespace', 'truncate_strings', 'truncate_char', 'indent_columns', 'reindent', 'reindent_aligned',
    'indent_after_first', 'indent_tabs', 'indent_width', 'wrap_after', 'comma_first', 'compact', 'right_margin',
]


def outcome(fn, *args, **kwargs):
    try:
        return 'ok', fn(*args, **kwargs)
    except Exception as e:
        return 'raised', type(e).__name__, str(e)


class Differential(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.comparisons = 0

    def same(self, name, *args, **kwargs):
        """Both libraries do the same thing for this call."""
        # validate_options writes into the dict it is given, so each side gets its own.
        expected = outcome(getattr(sqlparse, name), *args, **dict(kwargs))
        actual = outcome(getattr(sqlparse_rust, name), *args, **dict(kwargs))
        type(self).comparisons += 1
        self.assertEqual(expected, actual, f'{name}(*{args!r}, **{kwargs!r})')
        return actual

    @classmethod
    def tearDownClass(cls):
        print(f'\n{cls.__name__}: {cls.comparisons} comparisons with sqlparse {sqlparse.__version__}')


class OptionValues(Differential):
    def test_every_option_with_every_value(self):
        for option, value, sql in itertools.product(OPTIONS, VALUES, SQL):
            self.same('format', sql, **{option: value})

    def test_every_option_with_every_value_while_reindenting(self):
        # The layout options only do something next to reindent.
        for option, value in itertools.product(OPTIONS, VALUES):
            if option != 'reindent':
                self.same('format', SQL[0], reindent=True, **{option: value})

    def test_first_invalid_option_wins(self):
        # validate_options checks in a fixed order and stops at the first
        # bad value, so with two bad values the message names one of them.
        bad = {'keyword_case': 'x', 'identifier_case': 'x', 'output_format': 'x', 'strip_comments': 2,
               'use_space_around_operators': 2, 'strip_whitespace': 2, 'truncate_strings': 'x',
               'indent_columns': 2, 'reindent': 2, 'reindent_aligned': 2, 'indent_after_first': 2,
               'indent_tabs': 2, 'indent_width': 'x', 'wrap_after': 'x', 'comma_first': 2, 'compact': 2,
               'right_margin': 'x'}
        for a, b in itertools.combinations(bad, 2):
            result = self.same('format', 'select 1', **{a: bad[a], b: bad[b]})
            self.assertEqual(result[:2], ('raised', 'SQLParseError'))
        self.assertEqual(self.same('format', 'select 1', **bad)[0], 'raised')

    def test_reindent_group(self):
        # indent_columns switches reindent on before reindent is checked,
        # and the reindent_aligned message shows the value of reindent.
        values = [True, False, None, 0, 1, 2, 'x']
        for a, b, c in itertools.product(values, repeat=3):
            self.same('format', SQL[0], indent_columns=a, reindent=b, reindent_aligned=c)
            self.same('format', SQL[0], reindent=b, reindent_aligned=c)

    def test_truncate_char(self):
        # Any object is accepted. One that is not a str only fails when a
        # string is actually cut.
        for chr_, width, sql in itertools.product(VALUES, [2, 5, 100, 10 ** 30], SQL):
            self.same('format', sql, truncate_strings=width, truncate_char=chr_)
        self.assertEqual(self.same('format', "select 'abcdef'", truncate_strings=3, truncate_char=None)[1],
                         'TypeError')
        self.assertEqual(self.same('format', "select 'abc'", truncate_strings=3, truncate_char=None)[0], 'ok')

    def test_integers(self):
        for option in ('truncate_strings', 'indent_width', 'wrap_after', 'right_margin'):
            for value in list(range(-2, 13)) + [2 ** 31, 2 ** 63, 2 ** 64, '7', '-7', 7.9, True, False]:
                if option == 'indent_width' and value not in (True, False) and int(value) > 12:
                    continue  # billions of spaces per indent: slow and not the point
                self.same('format', SQL[0], reindent=True, **{option: value})

    def test_a_value_that_is_only_equal_to_a_valid_one(self):
        # Validation passes it, then Python uses it as a str and fails.
        self.assertEqual(self.same('format', 'select 1', keyword_case=Equal('upper'))[1], 'TypeError')
        self.assertEqual(self.same('format', 'select 1', identifier_case=Equal('lower'))[1], 'TypeError')
        self.assertEqual(self.same('format', 'select 1', output_format=Equal('php'))[1], 'AttributeError')
        self.assertEqual(self.same('format', 'select 1', keyword_case=Text('upper')), ('ok', 'SELECT 1'))
        self.assertEqual(self.same('format', 'select 1', output_format=Text('php')), ('ok', '$sql = "select 1";'))

    def test_unknown_options_are_ignored(self):
        self.same('format', 'select 1', no_such_option=1, reindent=True)
        self.same('format', 'select 1', **{'not an identifier': object()})

    def test_right_margin_is_not_implemented(self):
        self.assertEqual(self.same('format', 'select 1', right_margin=40), ('raised', 'NotImplementedError', ''))
        # No statement, nothing to fail on.
        self.assertEqual(self.same('format', '', right_margin=40), ('ok', ''))

    def test_strip_semicolon(self):
        for value in VALUES:
            self.same('split', 'select 1; select 2;', strip_semicolon=value)
            self.same('split', 'select 1; select 2;', None, value)


class Inputs(Differential):
    def test_bytes(self):
        for data in (b'select 1; select 2', 'select "\u00e9", \u65e5'.encode(), 'select "\u00e9"'.encode('latin-1'),
                     b'select "\\u00e9 \xff"', b'', b'\xff\xfe'):
            for encoding in (None, '', 'utf-8', 'latin-1', 'ascii', 'utf-16', 'no-such-codec', 5):
                self.same('split', data, encoding)
                self.same('split', data, encoding=encoding)
                self.same('format', data, encoding, keyword_case='upper')
                self.same('format', data, encoding=encoding, reindent=True)

    def test_encoding_is_ignored_for_str(self):
        for encoding in (None, 'utf-8', 'no-such-codec', 5):
            self.same('split', 'select 1; select "\u00e9"', encoding)
            self.same('format', 'select 1; select "\u00e9"', encoding, keyword_case='upper')

    def test_text_streams(self):
        # A stream can be read once, so each library gets its own.
        for name, kwargs in (('split', {}), ('format', {'reindent': True})):
            self.assertEqual(outcome(getattr(sqlparse, name), io.StringIO('select 1; select 2'), **kwargs),
                             outcome(getattr(sqlparse_rust, name), io.StringIO('select 1; select 2'), **kwargs))
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, 'q.sql')
            with open(path, 'w', encoding='utf-8') as fh:
                fh.write('select a, b from t;\nselect 2')
            for name, kwargs in (('split', {}), ('format', {'reindent': True})):
                with open(path, encoding='utf-8') as one, open(path, encoding='utf-8') as two:
                    self.assertEqual(outcome(getattr(sqlparse, name), one, **kwargs),
                                     outcome(getattr(sqlparse_rust, name), two, **kwargs))

    def test_other_types_raise_type_error(self):
        for value in (None, 5, 1.5, ['select 1'], bytearray(b'select 1'), memoryview(b'select 1'),
                      io.BytesIO(b'select 1'), object()):
            self.assertEqual(self.same('split', value)[1], 'TypeError')
            self.assertEqual(self.same('format', value, reindent=True)[1], 'TypeError')

    def test_options_are_checked_before_the_input(self):
        self.assertEqual(self.same('format', None, keyword_case='x')[1], 'SQLParseError')

    def test_str_subclass(self):
        self.same('split', Text('select 1; select 2'))
        self.same('format', Text('select 1; select 2'), keyword_case='upper')

    def test_keyword_and_positional_forms(self):
        self.same('split', sql='select 1; select 2')
        self.same('format', sql='select 1', keyword_case='upper')
        self.same('format', 'select 1', None, keyword_case='upper')

    def test_empty_and_whitespace(self):
        for sql in ('', ' ', '\n', ';', ';;', ' ; ', '\x00', '\ufeffselect 1'):
            self.same('split', sql)
            self.same('split', sql, strip_semicolon=True)
            self.same('format', sql, reindent=True)

    def test_grouping_limits(self):
        # Inputs from upstream's tests/test_dos_prevention.py.
        deep = 'SELECT ' + '(' * 1000 + '1' + ')' * 1000
        wide = 'SELECT ' + ', '.join(f'col{i}' for i in range(15000)) + ' FROM table1'
        for sql in (deep, wide):
            self.same('split', sql)
            self.same('format', sql)
            result = self.same('format', sql, reindent=True)
            self.assertEqual(result[:2], ('raised', 'SQLParseError'))


class Package(unittest.TestCase):
    def test_exception_class(self):
        self.assertIs(sqlparse_rust.SQLParseError, sqlparse_rust.exceptions.SQLParseError)
        self.assertTrue(issubclass(sqlparse_rust.SQLParseError, Exception))
        self.assertEqual(sqlparse_rust.SQLParseError.__mro__[1:], sqlparse.exceptions.SQLParseError.__mro__[1:])
        self.assertEqual(sqlparse_rust.SQLParseError.__module__, 'sqlparse_rust.exceptions')
        with self.assertRaises(sqlparse_rust.exceptions.SQLParseError) as caught:
            sqlparse_rust.format('select 1', keyword_case='x')
        self.assertEqual(caught.exception.args, ("Invalid value for keyword_case: 'x'",))
        again = pickle.loads(pickle.dumps(caught.exception))
        self.assertIs(type(again), sqlparse_rust.SQLParseError)
        self.assertEqual(again.args, caught.exception.args)

    def test_it_is_a_separate_class_from_upstream(self):
        # Mirrored, not shared: `except sqlparse.exceptions.SQLParseError`
        # does not catch errors from this package.
        self.assertFalse(issubclass(sqlparse_rust.SQLParseError, sqlparse.exceptions.SQLParseError))

    def test_versions(self):
        self.assertEqual(sqlparse_rust.PYTHON_SQLPARSE_VERSION, '0.6.1')
        self.assertEqual(sqlparse_rust.PYTHON_SQLPARSE_VERSION, sqlparse.__version__)
        self.assertRegex(sqlparse_rust.__version__, r'^\d+\.\d+\.\d+')

    def test_parse_is_not_bound(self):
        for name in ('parse', 'parsestream'):
            self.assertFalse(hasattr(sqlparse_rust, name))
            with self.assertRaisesRegex(AttributeError, 'split\\(\\) and format\\(\\) only'):
                getattr(sqlparse_rust, name)
        with self.assertRaisesRegex(AttributeError, "has no attribute 'nope'"):
            sqlparse_rust.nope

    def test_signatures(self):
        self.assertEqual(sqlparse_rust.split.__text_signature__, '(sql, encoding=None, strip_semicolon=False)')
        self.assertEqual(sqlparse_rust.format.__text_signature__, '(sql, encoding=None, **options)')

    def test_threads(self):
        # Calls from several threads at once do not disturb each other.
        sql = '; '.join(f"select a{i}, b from t{i} where x = {i} and y in (1, 2, 3)" for i in range(300))
        expected = sqlparse_rust.format(sql, reindent=True, keyword_case='upper')
        results = [None] * 8

        def work(n):
            for _ in range(5):
                results[n] = sqlparse_rust.format(sql, reindent=True, keyword_case='upper')

        threads = [threading.Thread(target=work, args=(n,)) for n in range(len(results))]
        for t in threads:
            t.start()
        for t in threads:
            t.join()
        self.assertEqual(results, [expected] * len(results))


    def test_gil_is_released(self):
        # Watch the clock from this thread while another one formats. If
        # the call held the GIL, this loop would stop for all of it.
        sql = 'select a, b from t where x in (1, 2, 3) and y = 4;\n' * 5000
        call = []

        def work():
            start = time.perf_counter()
            sqlparse_rust.format(sql, reindent=True)
            call.append(time.perf_counter() - start)

        thread = threading.Thread(target=work)
        longest_gap = 0
        last = time.perf_counter()
        thread.start()
        while thread.is_alive():
            now = time.perf_counter()
            longest_gap = max(longest_gap, now - last)
            last = now
        thread.join()
        self.assertLess(longest_gap, call[0] / 2)


class KnownDifferences(unittest.TestCase):
    """Where the bindings do not do what Python sqlparse does. Each is in python/README.md."""

    def test_lone_surrogates(self):
        # Rust strings are UTF-8, which has no encoding for half of a
        # surrogate pair. Python sqlparse passes it through.
        sql = 'select "\ud800"'
        self.assertEqual(sqlparse.split(sql), [sql])
        with self.assertRaises(UnicodeEncodeError):
            sqlparse_rust.split(sql)
        with self.assertRaises(UnicodeEncodeError):
            sqlparse_rust.format(sql)

    def test_surrogate_truncate_char(self):
        options = {'truncate_strings': 5, 'truncate_char': '\ud800'}
        self.assertEqual(sqlparse.format("select 'ab'", **options), "select 'ab'")
        with self.assertRaises(UnicodeEncodeError):
            sqlparse_rust.format("select 'ab'", **options)

    @unittest.skipIf(unicodedata.unidata_version >= '16', 'this Python knows the case pair too')
    def test_case_pairs_newer_than_python(self):
        # U+0264 got an upper-case form in Unicode 16. Rust has it; Python
        # 3.12 ships Unicode 15.
        sql = 'select \u0264'
        self.assertEqual(sqlparse.format(sql, identifier_case='upper'), sql)
        self.assertEqual(sqlparse_rust.format(sql, identifier_case='upper'), 'select \ua7cb')

    def test_nested_begin_from_a_deep_stack(self):
        # Python runs out of its own recursion limit sooner when the caller
        # is already deep. The bindings have a fixed limit.
        sql = 'begin ' * 900 + 'end ' * 900

        def message(module, depth):
            if depth:
                return message(module, depth - 1)
            with self.assertRaises(module.exceptions.SQLParseError) as caught:
                module.format(sql, reindent=True)
            return str(caught.exception)

        self.assertEqual(message(sqlparse_rust, 0), 'Maximum grouping depth exceeded (100).')
        self.assertEqual(message(sqlparse_rust, 300), 'Maximum grouping depth exceeded (100).')
        self.assertEqual(message(sqlparse, 300), 'Maximum recursion depth exceeded')

    def test_lexer_changes_are_not_seen(self):
        # Python keeps one lexer that callers can change. The bindings
        # use the Rust library's own default lexer.
        from sqlparse import tokens
        from sqlparse.lexer import Lexer
        lexer = Lexer.get_default_instance()
        try:
            lexer.add_keywords({'ZORG': tokens.Keyword})
            self.assertEqual(sqlparse.format('select zorg from t', keyword_case='upper'), 'SELECT ZORG FROM t')
            self.assertEqual(sqlparse_rust.format('select zorg from t', keyword_case='upper'), 'SELECT zorg FROM t')
        finally:
            lexer.default_initialization()
        self.assertEqual(sqlparse.format('select zorg from t', keyword_case='upper'), 'SELECT zorg FROM t')


if __name__ == '__main__':
    unittest.main()
