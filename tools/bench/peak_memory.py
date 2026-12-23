"""Report the peak memory of one benchmark operation.

Usage: python tools/bench/peak_memory.py <rust bench exe> <input substring> <operation>

Runs the bench example once on the matching file in tools/bench/inputs/
and prints the process's peak resident memory. To reproduce the figure in
the case study, build a 32 MB input first:

    python -c "s=open('tools/bench/inputs/dump_4000.sql').read(); open('tools/bench/inputs/zz_big.sql','w',newline='\\n').write(s*57)"
    python tools/bench/peak_memory.py target/release/examples/bench zz_big format

The peak includes the input text and the formatted output, which the
bench example holds in memory.
"""
import subprocess
import sys


def peak_bytes(cmd):
    proc = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if sys.platform == 'win32':
        import ctypes
        from ctypes import wintypes

        class Counters(ctypes.Structure):
            _fields_ = [('cb', wintypes.DWORD), ('PageFaultCount', wintypes.DWORD),
                        ('PeakWorkingSetSize', ctypes.c_size_t), ('WorkingSetSize', ctypes.c_size_t),
                        ('QuotaPeakPagedPoolUsage', ctypes.c_size_t), ('QuotaPagedPoolUsage', ctypes.c_size_t),
                        ('QuotaPeakNonPagedPoolUsage', ctypes.c_size_t), ('QuotaNonPagedPoolUsage', ctypes.c_size_t),
                        ('PagefileUsage', ctypes.c_size_t), ('PeakPagefileUsage', ctypes.c_size_t)]

        proc.wait()
        counters = Counters()
        counters.cb = ctypes.sizeof(counters)
        psapi = ctypes.WinDLL('psapi')
        psapi.GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.POINTER(Counters), wintypes.DWORD]
        if not psapi.GetProcessMemoryInfo(wintypes.HANDLE(int(proc._handle)), ctypes.byref(counters), counters.cb):
            raise ctypes.WinError()
        peak = counters.PeakWorkingSetSize
    else:
        import resource

        proc.wait()
        peak = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
        if sys.platform != 'darwin':
            peak *= 1024  # Linux reports kilobytes, macOS bytes
    if proc.returncode:
        raise SystemExit(f'{cmd} exited with {proc.returncode}')
    return peak


if __name__ == '__main__':
    exe, name, op = sys.argv[1:4]
    # A tiny time budget: one warm-up call and one timed call.
    print(f'{peak_bytes([exe, name, op, "0.01", "1"]) / 1e6:.0f} MB peak for {op} on {name}')
