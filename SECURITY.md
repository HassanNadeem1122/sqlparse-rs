# Security

Please report a vulnerability by email to [hassannadeem0103@gmail.com](mailto:hassannadeem0103@gmail.com), not in a public issue. Include the input or code that triggers it. This is a one-person project, so there is no promised response time.

Reports that help most: an input that crashes the process, hangs it, or uses far more memory than its size explains. Check first that you can reproduce it on the current `main`.

sqlparse-rs does not validate SQL and does not make it safe to run. Splitting or formatting a query is not protection against SQL injection.
