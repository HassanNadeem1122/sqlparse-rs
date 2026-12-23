"""Paired benchmark driver.

One pass takes, for every (input, operation), a Python sample and then a
Rust sample that runs for the same length of time. After `rounds` passes
the speedup is the median of the per-pass ratios.

Why not just compare best times? On a laptop the CPU clock moves around,
and Windows slows long-running background processes on battery. Earlier
versions of this script timed Python in one long process, or for seconds
against 0.3 s of Rust, and reported speedups two to three times too high.
So now:

* both sides run in a fresh process that warms up and then times itself,
  so start-up is not counted;
* both opt out of Windows power throttling;
* both samples of a pair run equally long, back to back;
* passes are minutes apart, so a slow spell spoils one ratio in the
  median instead of a whole row.

Usage: python tools/bench/run_all.py <rust bench exe> [rounds] > results.json
"""
import json
import os
import platform
import statistics
import subprocess
import sys
import time

import sqlparse

HERE = os.path.dirname(os.path.abspath(__file__))
INPUTS = os.path.join(HERE, 'inputs')
BUDGET = 0.3  # seconds of looping per sample (at least one call)

OPS = {
    'tokenize': lambda s: list(sqlparse.lexer.tokenize(s)),
    'split': lambda s: sqlparse.split(s),
    'parse': lambda s: sqlparse.parse(s),
    'format': lambda s: sqlparse.format(s),
    'format_reindent': lambda s: sqlparse.format(s, reindent=True, keyword_case='upper'),
}


def python_child(name, op):
    """Time one Python sample in this process and print it as JSON."""
    # newline='' keeps the bytes as they are; the Rust side reads them raw.
    with open(os.path.join(INPUTS, name), encoding='utf-8', newline='') as fh:
        text = fh.read()
    fn = OPS[op]
    fn('select 1')  # warm-up: builds the lexer
    error = None

    def run():
        nonlocal error
        try:
            fn(text)
        except sqlparse.exceptions.SQLParseError as e:
            error = str(e)

    t0 = time.perf_counter()
    run()
    secs = time.perf_counter() - t0
    if secs < BUDGET:
        loops = max(1, int(BUDGET / max(secs, 1e-6)))
        t0 = time.perf_counter()
        for _ in range(loops):
            run()
        secs = (time.perf_counter() - t0) / loops
    print(json.dumps({'chars': len(text), 'secs': secs, 'error': error}))


def disable_power_throttling(proc):
    """Opt a child process out of Windows power throttling (EcoQoS)."""
    if sys.platform != 'win32':
        return
    import ctypes
    from ctypes import wintypes

    class State(ctypes.Structure):
        _fields_ = [('Version', wintypes.ULONG), ('ControlMask', wintypes.ULONG),
                    ('StateMask', wintypes.ULONG)]

    process_power_throttling = 4
    execution_speed = 1
    state = State(1, execution_speed, 0)  # control it, and switch it off
    ok = ctypes.windll.kernel32.SetProcessInformation(
        wintypes.HANDLE(int(proc._handle)), process_power_throttling,
        ctypes.byref(state), ctypes.sizeof(state))
    # A child that has already exited can't be changed; that is harmless.
    if not ok and proc.poll() is None:
        raise ctypes.WinError()


def run_child(cmd):
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    disable_power_throttling(proc)
    out, _ = proc.communicate()
    if proc.returncode:
        raise RuntimeError(f'{cmd} exited with {proc.returncode}')
    return json.loads(out)


def command_output(cmd):
    try:
        return subprocess.run(cmd, capture_output=True, text=True, check=True).stdout.strip()
    except (OSError, subprocess.CalledProcessError):
        return None


def machine():
    """CPU, OS and (on Windows) whether the machine is on mains power."""
    info = {'os': platform.platform(), 'cpu': platform.processor()}
    if sys.platform == 'win32':
        info['cpu'] = command_output(['powershell', '-NoProfile', '-Command',
                                      '(Get-CimInstance Win32_Processor).Name']) or info['cpu']
        status = command_output(['powershell', '-NoProfile', '-Command',
                                 '(Get-CimInstance Win32_Battery).BatteryStatus'])
        info['power'] = {'1': 'battery', '2': 'mains'}.get(status, 'unknown')
    return info


def main():
    rust = sys.argv[1]
    rounds = int(sys.argv[2]) if len(sys.argv) > 2 else 5
    cells = [(name, op) for name in sorted(os.listdir(INPUTS)) for op in OPS]
    pairs = {cell: [] for cell in cells}
    for n in range(rounds):
        for name, op in cells:
            py = run_child([sys.executable, __file__, '--python-child', name, op])
            budget = max(BUDGET, py['secs'])
            rs = run_child([rust, name, op, str(budget), '1'])['results'][0]
            pairs[name, op].append((py, rs))
        print(f'pass {n + 1}/{rounds} done', file=sys.stderr, flush=True)

    results = []
    for (name, op), samples in pairs.items():
        ratios = sorted(py['secs'] / rs['secs'] for py, rs in samples)
        py, rs = samples[0]
        results.append({
            'input': name, 'op': op, 'chars': py['chars'],
            'python_secs': statistics.median(p['secs'] for p, _ in samples),
            'rust_secs': statistics.median(r['secs'] for _, r in samples),
            'speedup': statistics.median(ratios), 'speedup_min': ratios[0], 'speedup_max': ratios[-1],
            'python_error': py['error'], 'rust_error': rs['error'],
            # Every pass, in order, so the medians above can be recomputed.
            'python_samples': [p['secs'] for p, _ in samples],
            'rust_samples': [r['secs'] for _, r in samples],
        })
    meta = {'sqlparse': sqlparse.__version__, 'python': sys.version.split()[0], 'rounds': rounds,
            'machine': machine(), 'rustc': command_output(['rustc', '--version']),
            'commit': command_output(['git', '-C', HERE, 'rev-parse', '--short', 'HEAD'])}
    json.dump({'meta': meta, 'results': results}, sys.stdout, indent=1)


if __name__ == '__main__':
    if sys.argv[1] == '--python-child':
        python_child(*sys.argv[2:4])
    else:
        main()
