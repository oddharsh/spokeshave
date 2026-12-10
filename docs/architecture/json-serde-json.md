# serde_json: how the JSON parser and printer are built

Source: github.com/serde-rs/json at `fb0e0849a5f39efdf2847519d762fd130ec9f290`
(commit date 2026-12-06, `Cargo.toml` says 1.0.157). Clone at
`~/noodling/arch-study/json`. Paths are relative to that root unless they name
a registry crate under `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/`
(written `registry/` below). The bench built the published 1.0.157 crate, so a
difference between it and this checkout is possible **(unverified)**. Claims I
didn't check in code carry **(unverified)**.

serde_json is a serde backend first. The parser is a `serde::Deserializer`
that calls visitor methods, and `Value` is one visitor among many. Nothing
in the parser knows it's building a tree, which is why the tree path is the
slowest of the four engines on our corpus.

## Headline numbers

Warm, in-process, 30 iterations, median summed over the 226 files (1,872,666
B), with `preserve_order` on. Tables: [nonjs-bench.md](nonjs-bench.md).

| Layer                   | ms   |
| ----------------------- | ---- |
| validate (`IgnoredAny`) | 1.05 |
| parse to `Value`        | 3.50 |
| print                   | 1.43 |

Output is byte-equal to Bun's `JSON.stringify(JSON.parse(x))` on 226/226 files.

## Size by layer

`wc -l`, non-test Rust.

| Layer                                          | Files                                           | Lines               |
| ---------------------------------------------- | ----------------------------------------------- | ------------------- |
| Scan (string scanning, escapes, positions)     | `src/read.rs`                                   | 1,170               |
| Parse (serde `Deserializer`, numbers)          | `src/de.rs`                                     | 2,834               |
| Correct float parsing (`float_roundtrip` only) | `src/lexical/*.rs`                              | 3,707               |
| Tree                                           | `src/value/*.rs`, `src/map.rs`, `src/number.rs` | 4,284 + 1,189 + 820 |
| Print                                          | `src/ser.rs`                                    | 2,285               |
| Float printing                                 | `registry/zmij-1.0.23/src/lib.rs`               | external            |

## 1. Scan

**Dispatch.** A pull parser over a byte slice. `deserialize_any` peeks one
byte and `match`es on it: `n`, `t`, `f`, `-`, digits, `"`, `[`, `{`
(`src/de.rs:1511-1560`). There's no byte class table on the parse side.
Whitespace is a 4-arm byte loop (`src/de.rs:255-266`).

**Strings.** `skip_to_escape` finds the next `"`, `\` or control byte. When
it must reject control bytes it runs a SWAR loop over `u64` chunks, a
variation on Mycroft's has-zero-byte trick, and the comment says it beat a
memchr2-plus-SWAR two-pass on their benchmarks (`src/read.rs:459-509`). When it
doesn't validate, it calls `memchr::memchr2` (`src/read.rs:470-473`). No
explicit SIMD.

**Borrowed vs owned.** `parse_str_bytes` returns `Reference::Borrowed` (a
slice of the input) when the string had no escape, and `Reference::Copied`
(a slice of a scratch `Vec`) when it did (`src/read.rs:521-560`). Unescaping
appends to scratch, never in place (`src/read.rs:953-975`). `\u` escapes go
through `push_wtf8_codepoint`, so a lone surrogate can survive into raw
bytes (`src/read.rs:1059-1100`).

**Depth.** A `u8` budget of 128 decremented per container
(`src/de.rs:63`, `:1484-1502`), unless `unbounded_depth` is on.

## 2. Parse and tree build

**Streaming vs tree.** Both. The `Deserializer` streams visitor calls, and
`Value` is a visitor that builds a tree (`src/value/de.rs:121-146`). The
validate path is `deserialize_ignored_any` calling `ignore_value`
(`src/de.rs:2028-2034`), an iterative loop with an explicit `enclosing`
stack (`src/de.rs:1102-1130`).

**Memory model.** Every string in a `Value` is an owned `String`:
`visit_str` copies even a borrowed slice (`src/value/de.rs:75-86`). Arrays
are `Vec<Value>`, objects `Map<String, Value>` (`src/value/mod.rs:142-175`).
No arena. On our corpus that's 32,575 keys plus 22,521 string values, so
about 55,000 small allocations per pass, and I think that's most of the gap
between 1.05 ms and 3.50 ms **(unverified, no profile)**.

**Key order.** `Map` is `BTreeMap` by default and `IndexMap` with
`preserve_order` (`src/map.rs:38-41`). With `std`, the `IndexMap` hasher is
`std::collections::hash_map::RandomState`, which is SipHash
(`src/map.rs:43-46`). So every key costs a SipHash on insert. `Map::insert`
forwards to `IndexMap::insert` (`src/map.rs:137-139`), which keeps the first
position of a duplicate key and overwrites its value; that matches
`JSON.parse` **(unverified for IndexMap internals)**. Without
`preserve_order`, `BTreeMap` sorts keys, which would break byte equality on
nearly every file here.

**Numbers.** `parse_integer` accumulates a `u64` and falls to `f64` only on
overflow (`src/de.rs:462-507`). The result is `N::PosInt(u64)`,
`N::NegInt(i64)` or `N::Float(f64)` (`src/number.rs:28-34`). `-0` becomes
`F64(-0.0)` (`src/de.rs:516-522`). Fractions and exponents go to
`f64_from_parts`. The default build multiplies or divides the significand by
a `POW10` table entry (`src/de.rs:639-675`), which isn't correctly rounded.
`float_roundtrip` swaps in the `lexical` port (`src/de.rs:624-635`,
`Cargo.toml:72-74`). The bench ran the default path and still matched Bun on
all 2,364 floats in the corpus, so none hit a rounding edge.

## 3. Print

**Buffer.** `to_vec` starts a `Vec` at 128 bytes and lets it double
(`src/ser.rs:2213-2217`). `to_string` wraps it with `from_utf8_unchecked`
(`src/ser.rs:2245-2254`).

**Escaping.** A 256-entry `ESCAPE` table maps each byte to 0 or its escape
letter (`src/ser.rs:2135-2166`). `format_escaped_str_contents` walks bytes,
flushes the unescaped run before each hit, and writes the escape
(`src/ser.rs:2079-2132`). It escapes `"`, `\` and 0x00 to 0x1F only, the same
set as `JSON.stringify`.

**Integers** print with `itoa` (`src/ser.rs:1571`). **Floats** print with
`zmij`, a Schubfach-based shortest round-trip printer
(`src/ser.rs:1716-1722`, `registry/zmij-1.0.23/src/lib.rs:1-15`).

**What differs from JS number formatting.** zmij's f64 fixed-notation window
is decimal exponent -5 to 15 (`registry/zmij-1.0.23/src/lib.rs:320`, "Upstream
uses -4..=15"). ECMAScript's is -6 to 20. zmij writes integral floats with a
trailing `.0` (`:1622-1631`) and exponents as `e+N`/`e-N` (`:1675-1678`).
So `1e16` prints `1e+16` where JS prints `10000000000000000`, `0.000001` prints
`1e-6` where JS prints `0.000001`, and `-0.0` probably prints `-0.0` where JS
prints `0` **(unverified)**. The corpus has 0 numbers in those ranges and 0 in scientific form, which
is why output matched. The `zmij_ecma` crate in the registry switches the
window to -6 to 20 (`registry/zmij_ecma-1.0.23/src/write_ecma.rs:21`, `:142-143`).

## 4. Parallelism

None. One document, one thread. shave's parallelism belongs across the 226
files **(unverified that it pays, at 3 to 5 ms total)**.

## 5. Correctness machinery

- 94 `#[test]` functions in `tests/test.rs`, plus 5 regression files in
  `tests/regression/`. No JSONTestSuite in tree (searched for it, found none).
- One fuzz target, `fuzz/fuzz_targets/from_slice.rs`, parses arbitrary bytes
  to `Value` with no oracle. CI only runs `cargo fuzz check`, which builds it
  (`.github/workflows/ci.yml:141-149`).
- Miri runs the test suite twice, default and with every feature on
  (`.github/workflows/ci.yml:93-116`).

## What shave copies

- The borrow-or-copy string result (`src/read.rs:521-560`). Of 22,521
  strings and 32,575 keys, 115 contain an escape, so nearly every string can
  stay a slice of the input.
- The 256-entry escape table and run-flush loop (`src/ser.rs:2079-2166`).
  About 60 lines.
- The integer-first number path (`src/de.rs:462-528`): every integer in the
  corpus fits in `i32` (max magnitude 30,796,029), so a `u64` accumulator
  never overflows.
- `itoa` for integers.

## What shave skips

- `Value` with owned strings and SipHash maps. A minifier that prints what it
  parsed needs neither a hash nor an owned key.
- The serde visitor layer. shave has one consumer, the printer.
- `lexical`'s 3,707 lines. Use `zmij_ecma` for printing and a correctly
  rounded parser (or no float parse at all, below).
- `IoRead`, `raw_value`, `arbitrary_precision`, the depth flag.

## What the dialect lets shave drop

- Whitespace handling beyond one byte loop: every input already equals
  `JSON.stringify` output, so there's no whitespace outside strings.
- Float parse and reprint. The corpus is a `JSON.stringify` fixed point, so a
  number's source text is already its shortest ECMAScript form. shave can
  validate the number's grammar and copy the bytes. That removes the
  rounding risk in `f64_from_parts` entirely.
- Key ordering logic. Copy keys in source order. Duplicates can't occur in
  `JSON.stringify` output, so refuse them instead of resolving them.
- Lone-surrogate handling: refuse `\uD800` to `\uDFFF` unpaired. The corpus
  has 2 `\u` escapes in total.
