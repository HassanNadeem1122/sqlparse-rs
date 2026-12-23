# Security

Please do not post the details of a vulnerability in a public issue. [Open an issue](https://github.com/HassanNadeem1122/sqlparse-rs/issues/new/choose) that says only that you have a security report, and you will get a private way to send it. This is a one-person project, so there is no promised response time.

Reports that help most: an input that crashes the process, hangs it, or uses far more memory than its size explains. Check first that you can reproduce it on the current `main`.

sqlparse-rs does not validate SQL and does not make it safe to run. Splitting or formatting a query is not protection against SQL injection.
