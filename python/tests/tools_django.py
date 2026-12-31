"""Like tools_plugin.py, for projects that use Django's own test runner.

    python python/tests/tools_django.py tests
"""
import sys

import tools_plugin  # First, so that Rust is in place before anything imports sqlparse.
from django.core.management import execute_from_command_line
from django.test.runner import DiscoverRunner


class Runner(DiscoverRunner):
    def run_suite(self, suite, **kwargs):
        result = super().run_suite(suite, **kwargs)
        bad = {str(test): "failed" for test, _ in result.failures + result.errors}
        skipped = {str(test): "skipped" for test, _ in result.skipped}
        tools_plugin.results.update({**self.names, **skipped, **bad})
        tools_plugin.pytest_sessionfinish()
        return result

    def build_suite(self, *args, **kwargs):
        suite = super().build_suite(*args, **kwargs)
        # The suite drops its tests as it runs them.
        self.names = {str(test): "passed" for test in suite}
        return suite


if __name__ == "__main__":
    execute_from_command_line(["django", "test", "--testrunner", "tools_django.Runner", *sys.argv[1:]])
