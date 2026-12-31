from django.apps import AppConfig

from .._install import install_as_sqlparse


class SQLParseRustConfig(AppConfig):
    name = "sqlparse_rust.django"
    # The default label would be "django".
    label = "sqlparse_rust"
    verbose_name = "sqlparse in Rust"

    def ready(self):
        install_as_sqlparse()
