"""The sqlparse_rust.django app, switched on in a small Django project."""
import subprocess
import sys
import unittest

try:
    import django
except ImportError:
    django = None

PROJECT = """
import django, sqlparse
from unittest import mock
from django.conf import settings
settings.configure(
    INSTALLED_APPS=[{app}],
    DATABASES={{'default': {{'ENGINE': 'django.db.backends.sqlite3', 'NAME': ':memory:'}}}},
)
django.setup()
print(sqlparse.parse.__module__)
from django.core.management import call_command
from django.db import connection
with connection.cursor() as c:
    for sql in connection.ops.prepare_sql_script(
            'create table "item" ("id" integer primary key, "size" integer check ("size" > 0), '
            'unique ("id", "size")); -- done\\n create index "by_size" on "item" ("size" desc);'):
        c.execute(sql)
    for name, found in sorted(connection.introspection.get_constraints(c, 'item').items()):
        print(name, sorted(found.items(), key=str))
call_command('inspectdb')
call_command('check')
"""


@unittest.skipIf(django is None, 'Django is not installed')
class DjangoTest(unittest.TestCase):

    def run_project(self, app):
        done = subprocess.run(
            [sys.executable, '-c', PROJECT.format(app=app)], capture_output=True, text=True, encoding='utf-8')
        self.assertEqual(done.returncode, 0, done.stderr)
        return done.stdout.split('\n', 1)

    def test_same_answers_with_the_app_on(self):
        python_module, python = self.run_project('')
        rust_module, rust = self.run_project("'sqlparse_rust.django'")
        self.assertEqual((python_module, rust_module), ('sqlparse', 'sqlparse_rust._install'))
        self.assertIn("('columns', ['size'])", python)
        self.assertEqual(rust, python)


if __name__ == '__main__':
    unittest.main()
