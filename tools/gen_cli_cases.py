"""Record what Python's `sqlformat` does for a list of command lines.

Writes tests/files/cli_expected.json: for each case the exit code, stdout,
stderr and the files left behind by `python -m sqlparse` (the same `main()`
as the `sqlformat` script). tests/cli.rs runs the Rust binary on the same
cases and compares, so no expected value there is written from memory.

Each case runs in an empty directory holding only its input files.

Run from the crate root with Python 3.12 and python-sqlparse 0.6.1
importable (PYTHONPATH=../upstream):  python tools/gen_cli_cases.py
"""
import json
import os
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

import sqlparse

OUT = 'tests/files/cli_expected.json'
A = 'select 1'                                  # a.sql
B = 'select 2'                                  # b.sql
C = 'select a,b,c from t where x=1 and y=2'     # c.sql
BOM16 = b'\xff\xfe'
CASES = []


def case(group, args, files=None, stdin=None, after=(), stderr_prefix=None):
    """`after`: files to record afterwards (None in the fixture if absent).
    `stderr_prefix`: compare only this start of stderr; the rest is an
    operating-system message that differs between Python and Rust."""
    files = {'a.sql': A, 'b.sql': B, 'c.sql': C} if files is None else files
    files = {k: v.encode('utf-8') if isinstance(v, str) else v for k, v in files.items()}
    CASES.append(dict(group=group, args=args, files=files, stdin=stdin, after=list(after), stderr_prefix=stderr_prefix))


# B1: an option that takes a value does not take a following option.
case('value_not_option', ['--comma_first', '-r', 'a.sql'])
case('value_not_option', ['-o', '--in-place', 'a.sql'], after=['--in-place', 'a.sql'])
case('value_not_option', ['a.sql', '-k'])
case('value_not_option', ['a.sql', '-i', '-k', 'upper'])
case('value_not_option', ['a.sql', '--encoding'])
case('value_not_option', ['-o', '--', 'a.sql'])
case('value_not_option', ['a.sql', '--indent_width', '--wrap_after', '3'])
case('value_not_option', ['a.sql', '--comma_first', '-x'])
# ... but takes "-", a negative number, and anything with a space.
case('value_not_option', ['c.sql', '-r', '--comma_first', '-1'])
case('value_not_option', ['c.sql', '-r', '--comma_first', '-x y'])
case('value_not_option', ['c.sql', '-r', '--comma_first', '-'])
case('value_not_option', ['a.sql', '-o', '-'], after=['-'])
case('value_not_option', ['c.sql', '-r', '--indent_width', '-3'])
case('value_not_option', ['c.sql', '-r', '--wrap_after', '-.5'])

# B2: values attached to short options, with and without "=".
case('attached_value', ['-o=out.sql', 'a.sql'], after=['out.sql', '=out.sql'])
case('attached_value', ['-oout.sql', 'a.sql'], after=['out.sql'])
case('attached_value', ['-k=upper', 'a.sql'])
case('attached_value', ['-kupper', 'a.sql'])
case('attached_value', ['a.sql', '-rk=upper'])
case('attached_value', ['a.sql', '-rkupper'])
case('attached_value', ['a.sql', '-rk', 'upper'])
case('attached_value', ['a.sql', '-l=php'])
case('attached_value', ['a.sql', '-lpython'])
case('attached_value', ['a.sql', '-kk=upper'])
case('attached_value', ['a.sql', '-k=='])
case('attached_value', ['a.sql', '--keywords=upper', '--identifiers', 'upper'])
case('attached_value', ['c.sql', '-ra'])
case('attached_value', ['c.sql', '-sr', '-a'])

# B3: an empty outfile is no outfile.
case('empty_outfile', ['-o', '', 'a.sql'], after=['a.sql'])
case('empty_outfile', ['--outfile=', 'a.sql'])
case('empty_outfile', ['-o=', 'a.sql'])
case('empty_outfile', ['a.sql', '-o', 'x.sql', '-o', ''], after=['x.sql'])
case('empty_outfile', ['--outfile=', 'a.sql', 'b.sql'])
case('empty_outfile', ['-o', '', 'a.sql', 'b.sql'])
case('empty_outfile', ['-o', '', 'a.sql', 'b.sql', '--in-place', '-k', 'upper'], after=['a.sql', 'b.sql'])
case('empty_outfile', ['-o', 'x.sql', 'a.sql', 'b.sql'], after=['x.sql'])

# B4: negative numbers are file names; explicit arguments of flags.
NEG = {'a.sql': A, '-1': 'select 3', '-1.5': 'select 4'}
case('negative_number', ['-1'], files=NEG)
case('negative_number', ['-1.5', '-k', 'upper'], files=NEG)
case('negative_number', ['a.sql', '-1', '--in-place', '-k', 'upper'], files=NEG, after=['a.sql', '-1'])
case('negative_number', ['a.sql', '-1.5'], files=NEG)
case('negative_number', ['-k', 'upper', '-.5'], files={'-.5': A})
case('negative_number', ['-\u0661'], files={'-\u0661': A})
case('negative_number', ['a.sql', '-1e5'], files=NEG)
case('negative_number', ['a.sql', '-1x'], files=NEG)
case('negative_number', ['-1\n'], stderr_prefix='[ERROR] Failed to read -1\n: ')
case('negative_number', ['-x y'], stderr_prefix='[ERROR] Failed to read -x y: ')
case('negative_number', ['a.sql', '-x y'])
case('negative_number', [''], stderr_prefix='[ERROR] Failed to read : ')
case('explicit_argument', ['-r=1', 'a.sql'])
case('explicit_argument', ['-r=', 'a.sql'])
case('explicit_argument', ['a.sql', '--reindent=1'])
case('explicit_argument', ['a.sql', '--in-place=yes'], after=['a.sql'])
case('explicit_argument', ['a.sql', '-r-a'])
case('explicit_argument', ['-ra=x', 'a.sql'])
case('explicit_argument', ['a.sql', '--help=1'])

# B5: integers as `int()` reads them.
for value in [' 4 ', '\t4\n', '1_0', '+3', '0_0', '00', '\u0664', '\uff14', '\u00a04\u3000', '-0', '4_', '1__0',
              '_1', '+-1', '+ 1', '1 2', '0x10', '1.0', '1e3', '', ' ', '\u00b2', '\x1c4', "it's", 'a\tb', 'a\\b',
              "'\"", '\x7f', '-' + '1' * 4300, '-' + '1' * 4301, '-9999999999999999999999999',
              '-9223372036854775809']:
    case('int_syntax', ['c.sql', '-r', '--indent_columns', '--indent_width', value])
# Python stops reading at 4300 digits. Without -r the width is not used, so
# a huge one is no problem.
for value in ['1' * 4300, '1' * 4301, '1_' * 4299 + '1', '+' + '1' * 4301]:
    case('int_syntax', ['c.sql', '--indent_width', value])
for value in ['99999999999999', '9223372036854775807', '9223372036854775808', '9' * 40, '1_0', ' 12 ', '-1', 'x']:
    case('int_syntax', ['c.sql', '-r', '--wrap_after', value])
# A width that is never used is accepted whatever its size.
case('int_syntax', ['c.sql', '--indent_width', '9' * 40])
case('int_syntax', ['c.sql', '-a', '--indent_width', '99999999999999', '--wrap_after', '99999999999999'])
case('int_syntax', ['c.sql', '-r', '--indent_width', '10000'])

# B6: usage errors, in argparse's order and wording.
case('usage_errors', [])
case('usage_errors', ['--bogus'])
case('usage_errors', ['-r'])
case('usage_errors', ['-o', 'x.sql'], after=['x.sql'])
case('usage_errors', ['--bogus', '-k', 'bad'])
case('usage_errors', ['a.sql', '--bogus', '-y'])
case('usage_errors', ['a.sql', '--bogus=1', 'b.sql', '-y', 'z'])
case('usage_errors', ['-o'])
case('usage_errors', ['a.sql', '-k', 'bad'])
case('usage_errors', ['a.sql', '--keywords=UPPER'])
case('usage_errors', ['a.sql', '-i', ''])
case('usage_errors', ['a.sql', '-l', 'Spanish'])
case('usage_errors', ['a.sql', '-l', "it's"])
case('usage_errors', ['a.sql', '-r', 'b.sql', '--in-place'], after=['a.sql', 'b.sql'])
case('usage_errors', ['-r', 'a.sql', 'b.sql', '--in-place', '-k', 'upper'], after=['a.sql', 'b.sql'])
case('usage_errors', ['a.sql', '-r', '--', 'b.sql'])
case('usage_errors', ['a.sql', '--', 'b.sql'])
case('usage_errors', ['a.sql', '--', '-r', '--in-place'], after=['a.sql'])
case('usage_errors', ['--', 'a.sql'])
case('usage_errors', ['-r', '--', 'c.sql'])
case('usage_errors', ['--', '--', 'a.sql'], stderr_prefix='[ERROR] Multiple files require --in-place flag')
case('usage_errors', ['a.sql', '--in'])
case('usage_errors', ['a.sql', '--indent'])
case('usage_errors', ['a.sql', '--re'])
case('usage_errors', ['a.sql', '--re=1'])
case('usage_errors', ['c.sql', '--reind', '--indent_w', '3'])
case('usage_errors', ['a.sql', '--key', 'upper'])
case('usage_errors', ['a.sql', '--enc=utf-8', '--out=x.sql'], after=['x.sql'])
case('usage_errors', ['a.sql', '-rx'])
case('usage_errors', ['a.sql', '-x'])
case('usage_errors', ['a.sql', '-xr'])
case('usage_errors', ['a.sql', '-=foo'])
case('usage_errors', ['a.sql', '--=foo'])
case('usage_errors', ['a.sql', '---'])
case('usage_errors', ['a.sql', '-\u00e9'])
case('usage_errors', ['a.sql', '-k', 'bad', '--help'])
case('usage_errors', ['a.sql', '--bogus', '-k', 'bad'])
case('usage_errors', ['a.sql', 'b.sql'])
case('usage_errors', ['-', '--in-place'])
case('usage_errors', ['-', '-', '--in-place'])
case('help', ['--help'])
case('help', ['-h'])
case('help', ['c.sql', '-rh'])
case('help', ['--bogus', '-h', '-k', 'bad'])
case('help', ['a.sql', '--he'])

# A3: UTF-16 and UTF-32, where Python does not end in a traceback.
U16 = {'le.sql': BOM16 + A.encode('utf-16-le'), 'be.sql': b'\xfe\xff' + A.encode('utf-16-be'),
       'u32.sql': A.encode('utf-32'), 'u32be.sql': b'\x00\x00\xfe\xff' + A.encode('utf-32-be'),
       'empty.sql': b'', 'bom.sql': BOM16, 'a.sql': A, 'astral.sql': "select '\U0001f600'".encode('utf-16')}
for name, enc in [('le.sql', 'utf-16'), ('be.sql', 'utf-16'), ('le.sql', 'UTF16'), ('le.sql', 'u16'),
                  ('empty.sql', 'utf-16'), ('bom.sql', 'utf-16'), ('astral.sql', 'utf-16'),
                  ('le.sql', 'utf-16-le'), ('le.sql', 'utf_16_le'), ('le.sql', 'UTF 16 LE'), ('le.sql', 'utf-16le'),
                  ('be.sql', 'utf-16-be'), ('be.sql', 'UTF-16BE'), ('u32.sql', 'utf-32'), ('u32be.sql', 'utf-32'),
                  ('u32.sql', 'utf-32-le'), ('u32be.sql', 'utf_32_be'), ('empty.sql', 'utf-32')]:
    case('utf16', [name, '--encoding', enc, '-k', 'upper'], files=U16)
# Reading and writing with the same codec; an empty file gets a BOM where
# the codec writes one.
SAME = {'utf-16': 'le.sql', 'utf-16-le': 'le.sql', 'utf-16-be': 'be.sql', 'utf-32': 'u32.sql',
        'utf-32-le': 'u32.sql', 'utf-32-be': 'u32be.sql', 'utf-8-sig': 'a.sql', 'utf-8': 'a.sql'}
for enc, name in SAME.items():
    case('utf16', [name, '--encoding', enc, '-k', 'upper', '-o', 'out.sql'], files=U16, after=['out.sql'])
    case('utf16', ['empty.sql', '--encoding', enc, '--in-place'], files=U16, after=['empty.sql'])
case('utf16', ['astral.sql', '--encoding', 'utf-16', '--in-place', '-k', 'upper'], files=U16, after=['astral.sql'])
case('utf16', ['-', '--encoding', 'utf-16'], files={}, stdin=BOM16 + A.encode('utf-16-le'))

# A2: names are resolved as Python resolves them.
LATIN = {'l.sql': b"select '\xe9\xfd\xa4'"}
for enc in ['latin-1', 'Latin1', 'L1', 'iso8859', '8859', 'ISO_8859-1:1987', 'iso_8859.1', 'cp819', '1252',
            'windows-1252', 'Windows_1252', ' cp1252 ', 'latin5', 'iso-8859-9', 'ISO8859_15', 'latin9', 'cp437',
            'IBM437', '437', 'cp850', 'koi8-r', 'KOI8_U', 'macintosh', 'mac-roman', 'cp866', 'utf\u00e98']:
    case('codec_names', ['l.sql', '--encoding', enc], files={'l.sql': A} if enc.startswith('utf') else LATIN)
# Writing with a single-byte codec; mac-arabic writes a space as 0xA0.
for enc in ['cp437', 'cp1252', 'iso8859-15', 'koi8-r', 'mac_arabic', 'mac-roman', 'latin-1', 'ascii']:
    case('codec_names', ['a.sql', '--encoding', enc, '-k', 'upper', '-o', 'out.sql'], files={'a.sql': A},
         after=['out.sql'])
case('codec_names', ['l.sql', '--encoding', 'cp437', '--in-place', '-k', 'upper'], files=LATIN, after=['l.sql'])
case('codec_names', ['-', '--encoding', 'cp1252'], files={}, stdin=b"select '\x80\x9f'")

# Normal runs, as a check on the cases above.
case('plain', ['c.sql'])
case('plain', ['c.sql', '-r', '-k', 'upper', '-i', 'upper', '-s', '--strip-comments'])
case('plain', ['c.sql', '-r', '--indent_width', '4', '--wrap_after', '5', '--comma_first', 'x', '--compact', 'x'])
case('plain', ['c.sql', '-r', '--comma_first', '', '--compact='])
case('plain', ['c.sql', '-l', 'php', '-r'])
case('plain', ['-'], files={}, stdin=C.encode())
case('plain', ['-', '-r', '-o', 'out.sql'], files={}, stdin=C.encode(), after=['out.sql'])
case('plain', ['missing.sql'], stderr_prefix='[ERROR] Failed to read missing.sql: ')
case('plain', ['a.sql', '-o', 'no/such/dir.sql'], stderr_prefix='[ERROR] Failed to open no/such/dir.sql: ')
case('plain', ['missing.sql', 'a.sql', '--in-place', '-k', 'upper'], after=['a.sql'],
     stderr_prefix='[ERROR] Failed to read missing.sql: ')


def text(raw):
    """Captured output as text. Python's text streams write the platform's
    line ending; the fixture has `\\n`."""
    return raw.decode('utf-8').replace(os.linesep, '\n')


def run(c):
    env = dict(os.environ, COLUMNS='80', PYTHONIOENCODING='utf-8')
    env['PYTHONPATH'] = os.pathsep.join(p for p in [os.path.dirname(os.path.dirname(sqlparse.__file__)),
                                                    env.get('PYTHONPATH')] if p)
    with tempfile.TemporaryDirectory() as tmp:
        for name, content in c['files'].items():
            with open(os.path.join(tmp, name), 'wb') as fh:
                fh.write(content)
        proc = subprocess.run([sys.executable, '-m', 'sqlparse', *c['args']], cwd=tmp, env=env,
                              input=c['stdin'] or b'', capture_output=True)
        stderr = text(proc.stderr)
        assert 'Traceback' not in stderr, (c['args'], stderr)
        after = {}
        for name in c['after']:
            path = os.path.join(tmp, name)
            after[name] = None
            if os.path.exists(path):
                with open(path, 'rb') as fh:
                    # Written through a text file: `\n` became os.linesep.
                    after[name] = fh.read().replace(os.linesep.encode(), b'\n').hex()
    result = dict(group=c['group'], args=c['args'], files={k: v.hex() for k, v in c['files'].items()},
                  stdin=None if c['stdin'] is None else c['stdin'].hex(),
                  code=proc.returncode, stdout=text(proc.stdout))
    if c['stderr_prefix'] is None:
        result['stderr'] = stderr
    else:
        assert stderr.startswith(c['stderr_prefix']), (c['args'], stderr)
        result['stderr_prefix'] = c['stderr_prefix']
    result['after'] = after
    return result


def main():
    with ThreadPoolExecutor(8) as pool:
        results = list(pool.map(run, CASES))
    fixture = {
        'python': '.'.join(map(str, sys.version_info[:2])),
        'sqlparse': sqlparse.__version__,
        'cases': results,
    }
    with open(OUT, 'w', newline='\n', encoding='utf-8') as fh:
        json.dump(fixture, fh, ensure_ascii=True, indent=1)
        fh.write('\n')
    groups = {}
    for r in results:
        groups[r['group']] = groups.get(r['group'], 0) + 1
    print(len(results), 'cases:', ', '.join(f'{g} {n}' for g, n in groups.items()))


main()
