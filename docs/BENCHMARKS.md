# Benchmark results

Python sqlparse 0.6.1 on Python 3.12.10 against this port, on an Intel i7-1185G7 laptop running Windows 11 on battery. Times are medians of 5 passes. Speedup is the median of the 5 paired ratios, so it can differ a little from the ratio of the two times. Range is the lowest and highest ratio; one of the passes hit a slow spell for Python, which is where the high ends come from. An asterisk means both implementations reject the input with the same error.

The `dump_4000.sql` speedups are probably too high. The [case study](CASE_STUDY.md#method) explains why, and describes the method.

| Input | Chars | Operation | Python | Rust | Speedup | Range |
|---|---:|---|---:|---:|---:|---:|
| `small.sql` | 68 | tokenize | 536 µs | 8 µs | 69x | 60-172x |
| `small.sql` | 68 | split | 871 µs | 21 µs | 35x | 33-108x |
| `small.sql` | 68 | parse | 2.4 ms | 61 µs | 38x | 27-91x |
| `small.sql` | 68 | format | 843 µs | 23 µs | 34x | 24-100x |
| `small.sql` | 68 | format_reindent | 3.6 ms | 71 µs | 41x | 36-110x |
| `dos_parens.sql` | 2,008 | tokenize | 53.8 ms | 311 µs | 170x | 130-499x |
| `dos_parens.sql` | 2,008 | split | 65.6 ms | 991 µs | 63x | 26-180x |
| `dos_parens.sql` | 2,008 | parse * | 84.3 ms | 4.9 ms | 17x | 17-65x |
| `dos_parens.sql` | 2,008 | format | 69.2 ms | 1.0 ms | 67x | 52-170x |
| `dos_parens.sql` | 2,008 | format_reindent * | 89.1 ms | 5.3 ms | 17x | 13-51x |
| `procedure.sql` | 3,065 | tokenize | 753 µs | 14 µs | 60x | 52-153x |
| `procedure.sql` | 3,065 | split | 1.1 ms | 30 µs | 30x | 29-95x |
| `procedure.sql` | 3,065 | parse | 2.2 ms | 56 µs | 40x | 33-100x |
| `procedure.sql` | 3,065 | format | 1.3 ms | 32 µs | 33x | 28-97x |
| `procedure.sql` | 3,065 | format_reindent | 3.1 ms | 80 µs | 38x | 25-95x |
| `huge_select.sql` | 9,434 | tokenize | 57.6 ms | 949 µs | 66x | 49-166x |
| `huge_select.sql` | 9,434 | split | 87.6 ms | 3.4 ms | 27x | 26-70x |
| `huge_select.sql` | 9,434 | parse | 250.8 ms | 6.8 ms | 33x | 30-99x |
| `huge_select.sql` | 9,434 | format | 91.5 ms | 3.1 ms | 24x | 23-68x |
| `huge_select.sql` | 9,434 | format_reindent | 324.2 ms | 9.5 ms | 30x | 23-92x |
| `dos_tuples.sql` | 12,385 | tokenize | 151.0 ms | 1.1 ms | 135x | 114-357x |
| `dos_tuples.sql` | 12,385 | split | 213.2 ms | 4.5 ms | 45x | 40-158x |
| `dos_tuples.sql` | 12,385 | parse | 534.2 ms | 11.4 ms | 47x | 40-129x |
| `dos_tuples.sql` | 12,385 | format | 191.7 ms | 3.7 ms | 47x | 31-136x |
| `dos_tuples.sql` | 12,385 | format_reindent | 743.0 ms | 75.4 ms | 9x | 9-31x |
| `dos_case.sql` | 13,905 | tokenize | 77.3 ms | 1.1 ms | 68x | 62-189x |
| `dos_case.sql` | 13,905 | split | 111.7 ms | 4.0 ms | 27x | 19-81x |
| `dos_case.sql` | 13,905 | parse * | 170.2 ms | 10.7 ms | 15x | 13-43x |
| `dos_case.sql` | 13,905 | format | 132.4 ms | 4.8 ms | 26x | 20-71x |
| `dos_case.sql` | 13,905 | format_reindent * | 163.1 ms | 9.7 ms | 16x | 10-53x |
| `dos_quotes.sql` | 40,000 | tokenize | 13.0 ms | 63 µs | 207x | 183-344x |
| `dos_quotes.sql` | 40,000 | split | 12.7 ms | 268 µs | 47x | 37-94x |
| `dos_quotes.sql` | 40,000 | parse | 12.2 ms | 242 µs | 50x | 45-161x |
| `dos_quotes.sql` | 40,000 | format | 50.1 ms | 430 µs | 118x | 92-206x |
| `dos_quotes.sql` | 40,000 | format_reindent | 43.1 ms | 540 µs | 80x | 58-177x |
| `dump_500.sql` | 69,531 | tokenize | 467.3 ms | 6.3 ms | 74x | 55-173x |
| `dump_500.sql` | 69,531 | split | 552.8 ms | 15.8 ms | 34x | 32-97x |
| `dump_500.sql` | 69,531 | parse | 1.59 s | 42.3 ms | 36x | 32-105x |
| `dump_500.sql` | 69,531 | format | 460.7 ms | 11.5 ms | 37x | 33-84x |
| `dump_500.sql` | 69,531 | format_reindent | 1.63 s | 43.2 ms | 43x | 31-94x |
| `analytics.sql` | 123,571 | tokenize | 802.3 ms | 14.2 ms | 56x | 49-153x |
| `analytics.sql` | 123,571 | split | 1.15 s | 32.1 ms | 31x | 28-82x |
| `analytics.sql` | 123,571 | parse | 3.75 s | 97.4 ms | 33x | 28-78x |
| `analytics.sql` | 123,571 | format | 1.14 s | 33.2 ms | 30x | 27-88x |
| `analytics.sql` | 123,571 | format_reindent | 5.43 s | 116.3 ms | 40x | 25-91x |
| `dos_wide.sql` | 138,907 | tokenize | 982.7 ms | 14.6 ms | 63x | 61-170x |
| `dos_wide.sql` | 138,907 | split | 1.16 s | 30.2 ms | 38x | 36-93x |
| `dos_wide.sql` | 138,907 | parse * | 1.17 s | 27.3 ms | 41x | 34-121x |
| `dos_wide.sql` | 138,907 | format | 1.14 s | 30.6 ms | 37x | 32-109x |
| `dos_wide.sql` | 138,907 | format_reindent * | 1.20 s | 27.1 ms | 43x | 35-109x |
| `dump_4000.sql` | 563,173 | tokenize | 3.91 s | 49.9 ms | 74x | 65-209x |
| `dump_4000.sql` | 563,173 | split | 6.38 s | 124.5 ms | 50x | 34-89x |
| `dump_4000.sql` | 563,173 | parse | 20.80 s | 339.1 ms | 60x | 36-101x |
| `dump_4000.sql` | 563,173 | format | 6.20 s | 125.4 ms | 53x | 34-95x |
| `dump_4000.sql` | 563,173 | format_reindent | 24.52 s | 355.9 ms | 63x | 52-100x |

Raw data: [bench_results.json](bench_results.json). To regenerate, see [Reproducing the checks](../README.md#reproducing-the-checks).
