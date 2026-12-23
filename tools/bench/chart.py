"""Draw the README's speed card from docs/bench_results.json.

Usage: python tools/bench/chart.py
Writes docs/speed-light.svg and docs/speed-dark.svg: the median time to
reindent dump_500.sql (500 INSERT statements) in Python and in Rust. The
lines fill in at the speed that was measured, unless the reader has
asked for reduced motion.
"""
import json
import os

DOCS = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'docs')
INPUT, OP = 'dump_500.sql', 'format_reindent'
THEMES = {
    'light': {'slab': '#f1f1f0', 'card': '#ffffff', 'text': '#171717', 'muted': '#737373',
              'empty': '#e6e6e5', 'python': '#171717', 'rust': '#e2571e'},
    'dark': {'slab': '#1a1a1a', 'card': '#262626', 'text': '#f2f2f2', 'muted': '#a3a3a3',
             'empty': '#3a3a3a', 'python': '#f2f2f2', 'rust': '#f47230'},
}
W, H = 840, 384
CARD_X, CARD_Y, CARD_W, CARD_H = 140, 40, 560, 304
LEFT, RIGHT = CARD_X + 28, CARD_X + CARD_W - 28
TICKS = 72  # Python's time fills all of them
START_MS = 500  # a pause before the lines start to fill
FONT = "Inter, -apple-system, 'Segoe UI', Roboto, Helvetica, Arial, sans-serif"


def row(y, name, ms, per_tick, colour, theme):
    """A label, a time, and a strip of lines, one for each `per_tick` ms."""
    pitch = (RIGHT - LEFT + 3) / TICKS
    filled = max(1, round(ms / per_tick))
    out = [f'<text x="{LEFT}" y="{y}" fill="{theme["text"]}">{name}</text>',
           f'<text x="{RIGHT}" y="{y}" text-anchor="end" fill="{theme["muted"]}">{ms:.0f} ms</text>']
    for i in range(TICKS):
        x = LEFT + i * pitch
        shape = f'x="{x:.1f}" y="{y + 12}" width="4" height="24" rx="2"'
        if i >= filled:
            out.append(f'<rect {shape} fill="{theme["empty"]}"/>')
        else:
            delay = START_MS + (i + 1) * per_tick
            out.append(f'<rect {shape} fill="{colour}" class="t" style="animation-delay:{delay:.0f}ms"/>')
    return out


def main():
    with open(os.path.join(DOCS, 'bench_results.json'), encoding='utf-8') as fh:
        rows = json.load(fh)['results']
    data = next(r for r in rows if r['input'] == INPUT and r['op'] == OP)
    python, rust, speedup = data['python_secs'] * 1e3, data['rust_secs'] * 1e3, round(data['speedup'])
    per_tick = python / TICKS
    label = (f'Time to reindent 500 INSERT statements. Python sqlparse takes {python:.0f} ms '
             f'and sqlparse-rs takes {rust:.0f} ms, which is {speedup} times faster.')
    for name, theme in THEMES.items():
        parts = [
            f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" height="{H}" '
            f'role="img" aria-label="{label}" font-family="{FONT}" font-size="15">',
            '<style>.t{animation:on .08s linear backwards}@keyframes on{from{opacity:0}}'
            '@media (prefers-reduced-motion:reduce){.t{animation:none}}</style>',
            f'<rect width="{W}" height="{H}" rx="28" fill="{theme["slab"]}"/>',
            f'<rect x="{CARD_X}" y="{CARD_Y}" width="{CARD_W}" height="{CARD_H}" rx="22" fill="{theme["card"]}"/>',
            f'<text x="{LEFT}" y="{CARD_Y + 42}" font-size="16" font-weight="500" fill="{theme["text"]}">'
            'Reindent 500 INSERT statements</text>',
            f'<text x="{LEFT}" y="{CARD_Y + 94}" font-size="42" font-weight="500" letter-spacing="-1.2" '
            f'fill="{theme["text"]}">{speedup}x<tspan dx="10" font-size="16" font-weight="400" letter-spacing="0" '
            f'fill="{theme["muted"]}">faster than Python</tspan></text>',
            *row(CARD_Y + 144, 'Python sqlparse', python, per_tick, theme['python'], theme),
            *row(CARD_Y + 210, 'sqlparse-rs', rust, per_tick, theme['rust'], theme),
            f'<text x="{LEFT}" y="{CARD_Y + 277}" font-size="13" fill="{theme["muted"]}">'
            f'Each line is {per_tick:.0f} ms. Median of 5 runs on one laptop.</text>',
            '</svg>\n',
        ]
        with open(os.path.join(DOCS, f'speed-{name}.svg'), 'w', encoding='utf-8', newline='\n') as fh:
            fh.write('\n'.join(parts))
    print(label)


if __name__ == '__main__':
    main()
