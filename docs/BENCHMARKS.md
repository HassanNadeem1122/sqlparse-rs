# Benchmark results

Python sqlparse 0.6.1 on Python 3.12.10 against this port (the library and benchmark code of commit `56c1bbf`, rustc 1.100.1), on an 11th Gen Intel Core i7-1185G7 @ 3.00GHz laptop running Windows 11 on mains power.

Each pass takes a Python sample and then a Rust sample of the same length. Times are medians of 5 passes. Speedup is the median of the 5 paired ratios, so it can differ from the ratio of the two median times shown beside it; [bench_results.json](bench_results.json) holds every sample if you want to compute it another way. Range is the lowest and highest of the 5 ratios. An asterisk means both implementations reject the input with the same error.

The [case study](CASE_STUDY.md#method) describes the method and how it changed.

| Input | Chars | Operation | Python | Rust | Speedup | Range |
|---|---:|---|---:|---:|---:|---:|
| `small.sql` | 68 | tokenize | 340 µs | 7 µs | 52x | 38-65x |
| `small.sql` | 68 | split | 541 µs | 15 µs | 36x | 32-42x |
| `small.sql` | 68 | parse | 1.4 ms | 36 µs | 39x | 35-46x |
| `small.sql` | 68 | format | 487 µs | 15 µs | 33x | 32-39x |
| `small.sql` | 68 | format_reindent | 1.7 ms | 52 µs | 38x | 32-41x |
| `dos_parens.sql` | 2,008 | tokenize | 29.8 ms | 358 µs | 85x | 74-102x |
| `dos_parens.sql` | 2,008 | split | 38.6 ms | 673 µs | 51x | 43-64x |
| `dos_parens.sql` | 2,008 | parse * | 55.7 ms | 3.9 ms | 15x | 11-20x |
| `dos_parens.sql` | 2,008 | format | 39.5 ms | 694 µs | 55x | 48-70x |
| `dos_parens.sql` | 2,008 | format_reindent * | 48.9 ms | 3.3 ms | 15x | 11-17x |
| `procedure.sql` | 3,065 | tokenize | 477 µs | 10 µs | 51x | 44-54x |
| `procedure.sql` | 3,065 | split | 693 µs | 18 µs | 36x | 29-40x |
| `procedure.sql` | 3,065 | parse | 1.4 ms | 33 µs | 43x | 41-49x |
| `procedure.sql` | 3,065 | format | 721 µs | 23 µs | 32x | 27-38x |
| `procedure.sql` | 3,065 | format_reindent | 1.7 ms | 47 µs | 41x | 34-42x |
| `huge_select.sql` | 9,434 | tokenize | 36.5 ms | 698 µs | 51x | 44-56x |
| `huge_select.sql` | 9,434 | split | 48.7 ms | 2.0 ms | 28x | 22-29x |
| `huge_select.sql` | 9,434 | parse | 133.2 ms | 3.8 ms | 33x | 27-39x |
| `huge_select.sql` | 9,434 | format | 53.5 ms | 2.1 ms | 28x | 21-31x |
| `huge_select.sql` | 9,434 | format_reindent | 195.3 ms | 6.5 ms | 30x | 26-31x |
| `dos_tuples.sql` | 12,385 | tokenize | 104.0 ms | 1.2 ms | 74x | 69-96x |
| `dos_tuples.sql` | 12,385 | split | 108.6 ms | 2.4 ms | 46x | 38-53x |
| `dos_tuples.sql` | 12,385 | parse | 325.5 ms | 6.5 ms | 47x | 41-57x |
| `dos_tuples.sql` | 12,385 | format | 99.4 ms | 2.5 ms | 40x | 39-44x |
| `dos_tuples.sql` | 12,385 | format_reindent | 483.4 ms | 48.6 ms | 9x | 7-12x |
| `dos_case.sql` | 13,905 | tokenize | 52.1 ms | 953 µs | 54x | 47-71x |
| `dos_case.sql` | 13,905 | split | 65.1 ms | 2.9 ms | 24x | 22-27x |
| `dos_case.sql` | 13,905 | parse * | 99.7 ms | 7.2 ms | 14x | 12-23x |
| `dos_case.sql` | 13,905 | format | 73.8 ms | 2.8 ms | 25x | 15-26x |
| `dos_case.sql` | 13,905 | format_reindent * | 99.4 ms | 6.8 ms | 13x | 12-15x |
| `dos_quotes.sql` | 40,000 | tokenize | 8.2 ms | 38 µs | 237x | 214-280x |
| `dos_quotes.sql` | 40,000 | split | 8.1 ms | 133 µs | 68x | 51-89x |
| `dos_quotes.sql` | 40,000 | parse | 8.5 ms | 101 µs | 76x | 65-99x |
| `dos_quotes.sql` | 40,000 | format | 27.2 ms | 281 µs | 95x | 92-99x |
| `dos_quotes.sql` | 40,000 | format_reindent | 28.8 ms | 347 µs | 83x | 73-97x |
| `dump_500.sql` | 69,531 | tokenize | 219.0 ms | 4.0 ms | 54x | 51-57x |
| `dump_500.sql` | 69,531 | split | 284.1 ms | 8.8 ms | 34x | 26-40x |
| `dump_500.sql` | 69,531 | parse | 850.8 ms | 23.5 ms | 35x | 32-41x |
| `dump_500.sql` | 69,531 | format | 301.7 ms | 7.9 ms | 38x | 32-43x |
| `dump_500.sql` | 69,531 | format_reindent | 973.2 ms | 28.1 ms | 35x | 29-39x |
| `analytics.sql` | 123,571 | tokenize | 447.0 ms | 9.4 ms | 49x | 38-54x |
| `analytics.sql` | 123,571 | split | 595.0 ms | 19.1 ms | 32x | 29-36x |
| `analytics.sql` | 123,571 | parse | 1.92 s | 63.5 ms | 27x | 24-31x |
| `analytics.sql` | 123,571 | format | 656.6 ms | 18.7 ms | 35x | 32-37x |
| `analytics.sql` | 123,571 | format_reindent | 2.33 s | 80.5 ms | 30x | 27-31x |
| `dos_wide.sql` | 138,907 | tokenize | 533.0 ms | 9.8 ms | 51x | 49-54x |
| `dos_wide.sql` | 138,907 | split | 624.6 ms | 19.8 ms | 35x | 29-43x |
| `dos_wide.sql` | 138,907 | parse * | 699.1 ms | 17.1 ms | 38x | 35-41x |
| `dos_wide.sql` | 138,907 | format | 636.6 ms | 17.9 ms | 37x | 31-42x |
| `dos_wide.sql` | 138,907 | format_reindent * | 665.1 ms | 17.6 ms | 37x | 35-50x |
| `dump_4000.sql` | 563,173 | tokenize | 1.82 s | 35.7 ms | 54x | 45-55x |
| `dump_4000.sql` | 563,173 | split | 2.54 s | 66.9 ms | 41x | 31-42x |
| `dump_4000.sql` | 563,173 | parse | 9.60 s | 210.6 ms | 49x | 43-57x |
| `dump_4000.sql` | 563,173 | format | 2.58 s | 68.6 ms | 38x | 37-54x |
| `dump_4000.sql` | 563,173 | format_reindent | 12.55 s | 224.9 ms | 56x | 49-56x |

One row has a known flaw. For `procedure.sql`, the Rust side read the file with Windows line endings (3,136 characters) and the Python side with Unix ones (3,065), so Rust did about 2% more work there. `make_inputs.py` and `run_all.py` now give both sides the same bytes; the row has not been re-measured.

To regenerate, see [Reproducing the checks](../README.md#reproducing-the-checks).
