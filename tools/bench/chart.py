"""Draw the README's speed chart from docs/bench_results.json.

Usage: python tools/bench/chart.py
Writes docs/speed-light.svg and docs/speed-dark.svg: the median time to
reindent dump_500.sql (500 INSERT statements) in Python and in Rust.
"""
import json
import os

DOCS = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'docs')
INPUT, OP = 'dump_500.sql', 'format_reindent'
# surface, text, muted text, axis, Python bar, Rust bar
THEMES = {
    'light': ('#ffffff', '#191919', '#666666', '#c2c2c2', '#9c9c9c', '#257de0'),
    'dark': ('#191919', '#efefef', '#9c9c9c', '#474747', '#6e6e6e', '#338ced'),
}
LEFT, FULL = 150, 440  # where the bars start, and the length of the longer one


def bar(y, length, colour):
    """A bar with a square left end on the axis and a rounded right end."""
    r = min(4, length / 2)
    return (f'<path fill="{colour}" d="M{LEFT} {y}h{length - r:.1f}a{r:.1f} {r:.1f} 0 0 1 {r:.1f} {r:.1f}'
            f'v{24 - 2 * r:.1f}a{r:.1f} {r:.1f} 0 0 1 -{r:.1f} {r:.1f}H{LEFT}z"/>')


def main():
    with open(os.path.join(DOCS, 'bench_results.json'), encoding='utf-8') as fh:
        rows = json.load(fh)['results']
    row = next(r for r in rows if r['input'] == INPUT and r['op'] == OP)
    python, rust = row['python_secs'] * 1e3, row['rust_secs'] * 1e3
    title = 'Time to reindent 500 INSERT statements'
    label = (f'{title}: Python sqlparse {python:.0f} ms, sqlparse-rs {rust:.0f} ms, '
             f'{row["speedup"]:.0f} times faster.')
    for name, (surface, text, muted, axis, python_colour, rust_colour) in THEMES.items():
        parts = [
            f'<svg xmlns="http://www.w3.org/2000/svg" width="700" height="170" viewBox="0 0 700 170" '
            f'role="img" aria-label="{label}" '
            f'font-family="-apple-system, \'Segoe UI\', Helvetica, Arial, sans-serif" font-size="14">',
            f'<rect width="700" height="170" rx="6" fill="{surface}"/>',
            f'<text x="20" y="32" font-size="16" font-weight="600" fill="{text}">{title}</text>',
        ]
        for y, who, ms, colour in ((54, 'Python sqlparse', python, python_colour), (92, 'sqlparse-rs', rust, rust_colour)):
            length = FULL * ms / python
            note = f' ({row["speedup"]:.0f}x faster)' if who == 'sqlparse-rs' else ''
            parts += [f'<text x="{LEFT - 12}" y="{y + 17}" text-anchor="end" fill="{text}">{who}</text>',
                      bar(y, length, colour),
                      f'<text x="{LEFT + length + 10:.1f}" y="{y + 17}" fill="{text}">{ms:.0f} ms{note}</text>']
        parts += [f'<path stroke="{axis}" d="M{LEFT}.5 48v74"/>',
                  f'<text x="20" y="150" font-size="12" fill="{muted}">{row["chars"]:,} characters. '
                  'Median of 5 paired passes on one Windows laptop. Shorter is better.</text>', '</svg>\n']
        with open(os.path.join(DOCS, f'speed-{name}.svg'), 'w', encoding='utf-8', newline='\n') as fh:
            fh.write('\n'.join(parts))
    print(label)


if __name__ == '__main__':
    main()
