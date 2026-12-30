"""Run a folder's unit tests, each class in a process of its own, a few at once.

They mostly wait for programs they start, so side by side they take a third of
the time. It is red unless every test that was found also ran and passed.
"""
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import os
import re
import subprocess
import sys
import time
import unittest


def tests(suite):
    for item in suite:
        if isinstance(item, unittest.TestSuite):
            yield from tests(item)
        else:
            yield item


def run(folder, module, name):
    start = time.monotonic()
    # Unbuffered, or what a test printed lands inside or after its failure.
    done = subprocess.run([sys.executable, "-B", "-u", "-m", "unittest", "discover", "-s", folder,
                           "-p", f"{module}.py", "-k", f"{module}.{name}.*"],
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    ran = re.findall(rb"^Ran (\d+) tests? in ", done.stdout, re.M)
    return done, int(ran[-1]) if ran else 0, time.monotonic() - start


def main(folder):
    """Whether anything was red."""
    loader = unittest.TestLoader()
    found = Counter((type(test).__module__, type(test).__qualname__)
                    for test in tests(loader.discover(str(folder))))
    # Why a module can't be imported. The loader puts a test in its place that
    # no process finds again, so it is red below.
    print(*loader.errors, sep="\n", flush=True)
    total, red, times = 0, 0, []
    with ThreadPoolExecutor(min(4, os.cpu_count() or 1)) as pool:
        results = pool.map(lambda test: run(str(folder), *test), found)
        for (test, count), (done, ran, took) in zip(found.items(), results):
            name = ".".join(test)
            total += ran
            times.append((took, name))
            if done.returncode or ran != count:
                red += 1
                sys.stdout.buffer.write(done.stdout)
                print(f"\nRed: {name}, which ran {ran} of {count} tests "
                      f"and ended with {done.returncode}.\n", flush=True)
    for took, name in sorted(times, reverse=True):
        print(f"{took:6.1f} s  {name}")
    print(f"{total} of {found.total()} tests ran, in {len(found)} classes, {red} red.")
    return not total or red > 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1]))
