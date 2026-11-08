"""Retain C logger assertions while using the caller's durable scratch path."""
from pathlib import Path
import sys


def generate(reference, output):
    source = (reference / "tests/UnitTests/TestSvtLog.cc").read_text()
    old = '    char path[] = "/tmp/svt_jxs_log_test_XXXXXX";'
    replacement = '''    const char* scratch = std::getenv("TMPDIR");
    ASSERT_NE(scratch, nullptr);
    const std::string pattern = std::string(scratch) + "/svt_jxs_log_test_XXXXXX";
    std::vector<char> storage(pattern.begin(), pattern.end());
    storage.push_back('\\0');
    char* path = storage.data();'''
    if source.count(old) != 1:
        raise ValueError("Original logger scratch setup changed; review the fixture")
    text = '#include <cstdlib>\n#line 1 "' + str(reference / "tests/UnitTests/TestSvtLog.cc") + '"\n'
    (output / "CLogControl.cc").write_text(text + source.replace(old, replacement))


if __name__ == "__main__":
    generate(*map(Path, sys.argv[1:]))
