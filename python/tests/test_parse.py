"""Tests for sqlparse_rust.parse and parsestream.

They return objects of python-sqlparse's own classes, so the main test is
that the whole tree equals the one Python sqlparse builds. differential.py
does the same on thousands of inputs.
"""
import copy
import gc
import io
import types
import unittest

import sqlparse
import sqlparse.exceptions
import sqlparse.sql
import sqlparse.tokens as T
import sqlparse_rust
from trees import describe, describe_all

# Between them these produce every class the grouping engine creates.
SQL = [
    '',
    '   \n ',
    'select 1',
    'select 1; select 2;\n',
    "select a.b as c, count(*) over (partition by d) x from t where a = 1 and b like 'x%' -- note\n;",
    'CREATE TABLE "t" ("id" integer NOT NULL PRIMARY KEY, "n" integer CHECK ("n" >= 0), UNIQUE ("id", "n"))',
    "insert into t (a, b) values (1, 'two'), (3, 'four')",
    'select case when a then b else c end, d[1][2], e::int, f + 1 from g',
    "select DATE '2001-09-28', INTERVAL '2 hours'",
    'begin a := 1; if a then b; end if; for x in y loop z; end loop; end',
    'foreach a in b loop c; end loop',
    'select a from t having b > 1',
    "select 'caf\u00e9', '\U0001f600', stra\u00dfe from t /* multi\nline */",
    'select )(',
]


class ParseTest(unittest.TestCase):

    def test_trees_match_python(self):
        for sql in SQL:
            with self.subTest(sql=sql):
                self.assertEqual(describe_all(sqlparse_rust.parse(sql)), describe_all(sqlparse.parse(sql)))

    def test_the_comparison_notices_any_change(self):
        """Every slot of a token and of a group, changed one at a time."""
        changes = {
            'value': 'other', 'normalized': 'OTHER', 'ttype': T.Error, 'is_keyword': None, 'is_group': None,
            'is_whitespace': None, 'is_newline': None, 'parent': None,
        }
        self.assertEqual(set(sqlparse.sql.Token.__slots__), set(changes))
        self.assertEqual(sqlparse.sql.TokenList.__slots__, 'tokens')
        sql = 'select a.b from t'
        expected = describe(sqlparse_rust.parse(sql)[0])
        for name, value in changes.items():
            statement = sqlparse_rust.parse(sql)[0]
            group = statement.tokens[2]
            # A leaf has no children to walk, so only a group can change is_group.
            token = group if name == 'is_group' else group.tokens[0]
            setattr(token, name, not getattr(token, name) if name.startswith('is_') else value)
            with self.subTest(slot=name):
                self.assertNotEqual(describe(statement), expected)
        statement = sqlparse_rust.parse(sql)[0]
        statement.tokens[2].tokens.reverse()
        self.assertNotEqual(describe(statement), expected)
        statement = sqlparse_rust.parse(sql)[0]
        statement.tokens[2].__class__ = sqlparse.sql.Function
        self.assertNotEqual(describe(statement), expected)

    def test_returns_what_python_returns(self):
        statements = sqlparse_rust.parse('select 1; select 2')
        self.assertIs(type(statements), tuple)
        self.assertEqual([str(s) for s in statements], ['select 1; ', 'select 2'])
        self.assertIs(type(statements[0]), sqlparse.sql.Statement)
        self.assertIs(statements[0].tokens[0].ttype, T.DML)
        self.assertEqual(statements[0].get_type(), 'SELECT')
        self.assertIsInstance(sqlparse_rust.parsestream('select 1'), types.GeneratorType)

    def test_methods_work_on_the_result(self):
        # The objects are changed as Python code changes them.
        theirs, ours = sqlparse.parse(SQL[4])[0], sqlparse_rust.parse(SQL[4])[0]
        for statement in (theirs, ours):
            statement.insert_after(statement.tokens[0], sqlparse.sql.Token(T.Whitespace, '  '))
            statement.group_tokens(sqlparse.sql.TokenList, 0, 2)
        self.assertEqual(describe_all([ours]), describe_all([theirs]))
        # A deep copy has its own copies of the token types, so leave out which
        # object each one is.
        rows = [[row[:1] + row[2:] for row in describe(copy.deepcopy(s))] for s in (ours, theirs)]
        self.assertEqual(*rows)

    def test_inputs(self):
        class Text(str):
            pass
        cases = [
            (b'select 1',), ('select \u00e9'.encode('latin-1'),), ('select \u00e9'.encode('latin-1'), 'latin-1'),
            (Text('select 1'),), (None,), (1,), (io.BytesIO(b'select 1'),),
        ]
        for args in cases:
            with self.subTest(args=args):
                self.assertEqual(outcome(sqlparse_rust.parse, *args), outcome(sqlparse.parse, *args))
        self.assertEqual(
            describe_all(sqlparse_rust.parse(io.StringIO(SQL[4]))), describe_all(sqlparse.parse(SQL[4])))

    def test_stream_is_read_on_the_first_step(self):
        for module in (sqlparse, sqlparse_rust):
            with self.subTest(module=module.__name__):
                stream = io.StringIO('select 1; select 2')
                statements = module.parsestream(stream)
                self.assertEqual(stream.tell(), 0)
                self.assertEqual(str(next(statements)), 'select 1; ')
                self.assertEqual(stream.tell(), 18)

    def test_statements_before_an_error_come_first(self):
        sql = 'select 1; select ' + '(' * 200 + ')' * 200 + '; select 3'
        results = []
        for module, error in ((sqlparse, sqlparse.exceptions.SQLParseError),
                              (sqlparse_rust, sqlparse_rust.SQLParseError)):
            statements = module.parsestream(sql)
            first = next(statements)
            with self.assertRaises(error) as caught:
                next(statements)
            results.append((describe_all([first]), str(caught.exception)))
            with self.assertRaises(error):
                module.parse(sql)
        self.assertEqual(*results)

    def test_deep_and_wide_trees(self):
        for sql in ('select ' + '(' * 99 + '1' + ')' * 99, 'select ' + ', '.join(f'c{n}' for n in range(3000))):
            self.assertEqual(outcome(sqlparse_rust.parse, sql), outcome(sqlparse.parse, sql))

    def test_trees_are_freed(self):
        # Parent and child point at each other, so this is the garbage
        # collector's job, as it is for Python's trees. The classes have
        # __slots__ and no weak references; a subclass of nothing here can
        # be watched, so count the objects instead.
        def count():
            gc.collect()
            return sum(isinstance(o, sqlparse.sql.Token) for o in gc.get_objects())
        before = count()
        statements = sqlparse_rust.parse(SQL[4])
        self.assertGreater(count(), before)
        del statements
        self.assertEqual(count(), before)


def outcome(function, *args):
    try:
        return describe_all(function(*args))
    except Exception as e:
        return type(e).__name__, str(e)


if __name__ == '__main__':
    unittest.main()
