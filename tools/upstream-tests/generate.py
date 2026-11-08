#!/usr/bin/env python3
"""Clone pinned upstream bodies, changing ONLY candidate bindings/test names.

Generated source retains upstream copyright. Original assertions, loop bounds,
fixtures and C reference paths are included verbatim and remain reviewable.
"""
import re
import sys
from pathlib import Path


def notice(source):
    return source[:source.index("*/") + 2] + "\n/* Generated with Rust candidate bindings; original assertions retained. */"


def extract(source, pattern):
    # Ignore braces in comments/literals while retaining source offsets.
    lexical = re.sub(r'//[^\n]*|/\*[\s\S]*?\*/|"(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\])*\'',
                     lambda m: " " * len(m[0]), source)
    match = re.search(pattern, lexical, re.M)
    if not match:
        raise ValueError(f"Missing upstream body {pattern}")
    start = lexical.index("{", match.start())
    depth = 1
    end = start + 1
    while depth:
        depth += (lexical[end] == "{") - (lexical[end] == "}")
        end += 1
    return source[match.start():end]


def function(source, name):
    return extract(source, r"^static (?:int32_t|void) " + re.escape(name) + r"\(")


def test(source, suite, name, bindings):
    body = extract(source, r"^TEST\(" + re.escape(suite) + r",\s*" + re.escape(name) + r"\)")
    body = body.replace(f"TEST({suite}, {name})", f"TEST({suite}, Rust_{name})", 1)
    for old, new in bindings.items():
        body = re.sub(r"\b" + re.escape(old) + r"\b", new, body)
    start = body.index("{") + 1
    return body[:start] + "\nXS_RUST_CHECK(\n" + body[start:-1] + "\n);\n}"


def search(reference, output):
    source = (reference / "tests/UnitTests/TestReateControl.cc").read_text(encoding="utf-8-sig")
    text = [notice(source), '#include "TestReateControl.cc"', '#include "rust-kernels.h"', '''
        struct RustSearch {
            void* handle = nullptr;
            ~RustSearch() { xs_rust_search_free(handle); }
            RustSearch() = default;
            RustSearch(const RustSearch&) = delete;
            RustSearch& operator=(const RustSearch&) = delete;
        };
        static void rust_search_init(RustSearch* s, uint32_t b, uint32_t e, uint8_t below, uint32_t step) {
            xs_rust_search_free(s->handle);
            s->handle = xs_rust_search_new(b, e, below, step);
        }
        static BinarySearchResult rust_search_next(RustSearch* s, BinarySearchStep step, uint32_t* index) {
            return static_cast<BinarySearchResult>(xs_rust_search_next(s->handle, step, index));
        }''']
    bindings = {"BinarySearch_t": "RustSearch", "binary_search_init": "rust_search_init",
                "binary_search_next_step": "rust_search_next", "Test_next_step_full": "rust_full_search"}
    helper = function(source, "Test_next_step_full")
    for old, new in bindings.items():
        helper = re.sub(r"\b" + old + r"\b", new, helper)
    text.append(helper)
    for name in ("EqualSimple", "NotEqualBiggerSimple", "NotEqualBiggerInvalidSimple", "NotEqualSmallerSimple",
                 "NotEqualSmallerInvalidSimple", "EqualFull", "NotEqualSmallerFull", "NotEqualBiggerFull"):
        text.append(test(source, "RateControl", name, bindings))
    output.write_text("\n\n".join(text) + "\n")


def bitstream(reference, output):
    source = (reference / "tests/UnitTests/TestBitstreamReadWrite.cc").read_text(encoding="utf-8-sig")
    text = [notice(source), '#include "TestBitstreamReadWrite.cc"', '#include "rust-kernels.h"', '''
        static uint8_t rust_read4(bitstream_reader_t* r) {
            return xs_rust_read4(r->mem, r->size, &r->offset, &r->bits_used);
        }
        static void rust_update_bits(bitstream_writer_t* w, uint32_t offset, uint32_t value, uint8_t n) {
            xs_rust_update_bits(w->mem, w->size, offset, value, n);
        }''']
    for name, bindings in (("read_4_bits", {"read_4_bits": "rust_read4"}),
                           ("update_N_bits", {"update_N_bits": "rust_update_bits"})):
        text.append(test(source, "BitstreamReadWrite", name, bindings))
    output.write_text("\n\n".join(text) + "\n")


def decoder(reference, output):
    source = (reference / "tests/UnitTests/TestDecoder.cc").read_text(encoding="utf-8-sig")
    text = [notice(source),
            '#include "TestDecoder.cc"', '#include "rust-kernels.h"',
            '''static int32_t rust_test_decode_frame_lp(uint64_t, uint32_t lp,
                const uint8_t* a, size_t an, const uint8_t* b, size_t bn) {
                return xs_rust_decode_pair(a, an, b, bn, lp);
            }
            static int32_t rust_test_decode_frame_simple(const uint8_t* a, size_t an,
                const uint8_t* b, size_t bn) {
                return xs_rust_decode_pair(a, an, b, bn, 1);
            }''']
    simple = function(source, "test_bitstream_simple")
    for name in ("test_bitstream_simple", "test_decode_frame_simple"):
        simple = re.sub(r"\b" + name + r"\b", "rust_" + name, simple)
    text.append(simple)
    for name in ("test_decode_frame", "test_bitstream_full"):
        body = function(source, name)
        for old in ("test_decode_frame_lp", "test_decode_frame", "test_bitstream_full"):
            body = re.sub(r"\b" + old + r"\b", "rust_" + old, body)
        text.append(body)
    names = re.findall(r"^static void (Test_Bitstream_\w+)\(", source, re.M)
    if len(names) != 10:
        raise ValueError(f"Expected 10 upstream decoder mutation helpers, got {names}")
    for name in names:
        body = function(source, name)
        body = re.sub(r"\btest_bitstream_full\b", "rust_test_bitstream_full", body)
        body = re.sub(r"\btest_bitstream_simple\b", "rust_test_bitstream_simple", body)
        body = re.sub(r"\b" + name + r"\b", "rust_" + name, body)
        text.append(body)
        text.append(f'TEST(Decoder, Rust_{name[5:]}) {{ XS_RUST_CHECK(rust_{name}(0)); }}')
    output.write_text("\n\n".join(text) + "\n")


if __name__ == "__main__":
    root, output = Path(sys.argv[1]), Path(sys.argv[2])
    decoder(root, output / "RustDecoder.cc")
    search(root, output / "RustSearch.cc")
    bitstream(root, output / "RustBitstream.cc")
