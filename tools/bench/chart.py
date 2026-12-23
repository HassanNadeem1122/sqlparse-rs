"""Draw the cards in the READMEs.

Usage: python tools/bench/chart.py
Each card is written to docs/ in a light and a dark version.

speed         time to reindent 500 INSERT statements, Python against Rust,
              from docs/bench_results.json
speed-python  the same job called from Python, from python/bench/results.json
compared      the inputs compared with Python, from docs/TESTING.md

The lines in the speed cards fill in at the speed that was measured,
unless the reader has asked for reduced motion.
"""
import json
import os

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..')
DOCS = os.path.join(ROOT, 'docs')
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


def write(name, label, body, style=''):
    """Write one card in both themes. `body(theme)` returns what goes on it."""
    for mode, theme in THEMES.items():
        parts = [
            f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" height="{H}" '
            f'role="img" aria-label="{label}" font-family="{FONT}" font-size="15">',
            style,
            f'<rect width="{W}" height="{H}" rx="28" fill="{theme["slab"]}"/>',
            f'<rect x="{CARD_X}" y="{CARD_Y}" width="{CARD_W}" height="{CARD_H}" rx="22" fill="{theme["card"]}"/>',
            *body(theme),
            '</svg>\n',
        ]
        with open(os.path.join(DOCS, f'{name}-{mode}.svg'), 'w', encoding='utf-8', newline='\n') as fh:
            fh.write('\n'.join(p for p in parts if p))
    print(f'{name}: {label}')


def heading(title, number, unit, theme):
    return [f'<text x="{LEFT}" y="{CARD_Y + 42}" font-size="16" font-weight="500" fill="{theme["text"]}">{title}</text>',
            f'<text x="{LEFT}" y="{CARD_Y + 94}" font-size="42" font-weight="500" letter-spacing="-1.2" '
            f'fill="{theme["text"]}">{number}<tspan dx="10" font-size="16" font-weight="400" letter-spacing="0" '
            f'fill="{theme["muted"]}">{unit}</tspan></text>']


def footnote(text, theme):
    return f'<text x="{LEFT}" y="{CARD_Y + 277}" font-size="13" fill="{theme["muted"]}">{text}</text>'


def speed_card(name, path, title, port, port_key, speedup, unit):
    """Python's time and the port's, one line for each 1/72 of Python's."""
    with open(path, encoding='utf-8') as fh:
        rows = json.load(fh)['results']
    data = next(r for r in rows if r['input'] == INPUT and r['op'] == OP)
    python, ours, times = data['python_secs'] * 1e3, data[port_key] * 1e3, round(speedup(data))
    per_tick = python / TICKS
    write(name,
          f'{title}. Python sqlparse takes {python:.0f} ms and {port} takes {ours:.0f} ms, '
          f'which is {times} times faster.',
          lambda theme: [
              *heading(title, f'{times}x', unit, theme),
              *row(CARD_Y + 144, 'Python sqlparse', python, per_tick, theme['python'], theme),
              *row(CARD_Y + 210, port, ours, per_tick, theme['rust'], theme),
              footnote(f'Each line is {per_tick:.0f} ms. Median of 5 runs on one laptop.', theme)],
          '<style>.t{animation:on .08s linear backwards}@keyframes on{from{opacity:0}}'
          '@media (prefers-reduced-motion:reduce){.t{animation:none}}</style>')


# From the table in docs/TESTING.md. 34 comparisons for each input.
COMPARED = [('Random strings', 12000, 'python'), ('Test queries', 4008, 'grey'), ('Real SQL files', 2513, 'rust')]
PER_SQUARE = 100


def compared_card():
    """One square for every 100 inputs, coloured by where they came from."""
    inputs = sum(n for _, n, _ in COMPARED)
    colours = [key for _, n, key in COMPARED for _ in range(round(n / PER_SQUARE))]
    columns, pitch = 36, (RIGHT - LEFT + 4) / 36

    def body(theme):
        fill = {**theme, 'grey': theme['muted']}
        out = heading('Same SQL through Python and Rust', '0', f'differences in {inputs * 34:,} comparisons', theme)
        for i, key in enumerate(colours):
            x, y = LEFT + (i % columns) * pitch, CARD_Y + 118 + (i // columns) * pitch
            out.append(f'<rect x="{x:.1f}" y="{y:.1f}" width="10" height="10" rx="3" fill="{fill[key]}"/>')
        x = LEFT
        for name, n, key in COMPARED:
            out.append(f'<rect x="{x}" y="{CARD_Y + 229}" width="10" height="10" rx="3" fill="{fill[key]}"/>')
            out.append(f'<text x="{x + 17}" y="{CARD_Y + 239}" font-size="14" fill="{theme["text"]}">{name}'
                       f'<tspan dx="6" fill="{theme["muted"]}">{n:,}</tspan></text>')
            x += 177
        return out + [footnote(f'Each square is {PER_SQUARE} inputs, compared 34 ways each.', theme)]

    write('compared', f'{inputs:,} inputs run through Python and Rust, compared 34 ways each. '
          f'0 differences in {inputs * 34:,} comparisons.', body)


def main():
    title = 'Reindent 500 INSERT statements'
    speed_card('speed', os.path.join(DOCS, 'bench_results.json'), title, 'sqlparse-rs', 'rust_secs',
               lambda r: r['speedup'], 'faster than Python')
    compared_card()
    bindings = os.path.join(ROOT, 'python', 'bench', 'results.json')
    if os.path.exists(bindings):
        speed_card('speed-python', bindings, title + ', called from Python', 'sqlparse-rust', 'bindings_secs',
                   lambda r: r['speedup']['median'], 'faster than sqlparse')


if __name__ == '__main__':
    main()
