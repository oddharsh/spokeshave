# sonic-rs: how the JSON parser and printer are built

Source: github.com/cloudwego/sonic-rs at
`cec949bef7d4d81cd785fe727f41723fdeb20e53` (commit date 2026-11-19,
`Cargo.toml` says 0.5.12). Clone at `~/noodling/arch-study/sonic-rs`. Paths are
relative to that root; `sonic-simd/` and `sonic-number/` are workspace crates
inside it, published to the registry as `sonic-simd-0.1.4` and
`sonic-number-0.1.3`. `registry/` means
`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/`. The bench built the
published 0.5.12 crate **(unverified that it equals this checkout)**. Claims I
didn't check in code carry **(unverified)**.

sonic-rs keeps serde's API but routes its own `Value` around serde. A
`Value` parse copies the input once into a padded buffer, unescapes strings
in place, and builds 16-byte nodes in a bump arena. It's the fastest parser
and printer of the four on our corpus.

## Headline numbers

Warm, in-process, 30 iterations, median summed over the 226 files (1,872,666
B). Tables: [nonjs-bench.md](nonjs-bench.md).

| Layer                   | ms   |
| ----------------------- | ---- |
| validate (`IgnoredAny`) | 0.98 |
| parse to `Value`        | 0.67 |
| print                   | 0.85 |

Output is byte-equal to Bun on 226/226 files.

## Size by layer

| Layer                                         | Files                                    | Lines         |
| --------------------------------------------- | ---------------------------------------- | ------------- |
| Scan, parse, skip                             | `src/parser.rs`                          | 2,216         |
| String unescape and escape                    | `src/util/string.rs`                     | 709           |
| SIMD wrappers (NEON, AVX2, AVX-512, fallback) | `sonic-simd/src/*.rs`                    | 2,438         |
| Number parsing                                | `sonic-number/src/*.rs`                  | 1,473         |
| `Value` DOM                                   | `src/value/*.rs` (`node.rs` alone 2,405) | 8,983         |
| serde glue                                    | `src/serde/de.rs`, `src/serde/ser.rs`    | 1,444 + 1,547 |
| Number and string formatting                  | `src/format.rs`                          | 567           |

## 1. Scan

**Whitespace.** `skip_space` tries 2 bytes with a scalar check, since
compact and `": "` JSON rarely has more (`src/parser.rs:1401-1414`). Next it
reuses the last 64-byte non-space bitmap if the cursor is still inside it
(`:1416-1432`). Only then does it compute a new bitmap over 64 bytes
(`:1434-1448`). On aarch64 that bitmap is the simdjson nibble shufti
(`src/util/arch/aarch64.rs:49-75`). `docs/performance.md` explains the
bitmap reuse.

**Separators.** Arrays read the next 2 bytes as one `u16`; a `,` followed by
a non-space byte skips `skip_space` entirely (`src/parser.rs:466-478`).

**String ends.** `parse_string_inplace` loads 16-byte NEON blocks (32-byte
elsewhere) and computes quote, backslash and control-byte masks per block
(`src/util/string.rs:115-147`). If the first quote comes before any
backslash, the string ends there. Object keys get a scalar fast path first:
scan up to 24 bytes for `"`, bail on `\` or a byte under 0x20
(`src/parser.rs:381-410`). That's safe without bounds checks because of the
padding in section 2.

## 2. Parse and tree build

**How `Value` skips serde.** `Value::deserialize` calls
`deserialize_newtype_struct` with a private token
(`src/value/de.rs:74-82`). sonic-rs's `Deserializer` matches the token and
jumps to `deserialize_value` (`src/serde/de.rs:762-775`). From the start of
input that calls `parse_with_padding` (`src/serde/de.rs:399-436`), which:

1. copies the input into a `Vec` with `x"x` and 61 zero bytes appended
   (`src/value/node.rs:1465-1468`), so every inner loop can read 64 bytes
   past any position;
2. parses the DOM through a `DocumentVisitor` with no serde visitor calls
   (`:1471-1474`, `src/parser.rs:793-806`);
3. stores the padded buffer and a `bumpalo::Bump` in one `Arc<Shared>`
   (`src/value/node.rs:1460`, `:1479`; `src/value/shared.rs:9-12`).

**Memory model.** A `Value` is 16 bytes: a `u64` meta word and a `u64`
union of int, float, pointer or parent offset (`src/value/node.rs:141-144`,
`:179-182`, `:228-230`). The visitor pushes nodes onto a flat `NodeBuf`
sized to `json_len / 2 + 2` (`:1509-1510`). When a container closes, its
children are copied as one block into the bump arena and the scratch nodes
are truncated (`:1573-1609`). Strings are slices of the padded copy,
unescaped in place: the escape loop writes decoded bytes behind the read
cursor (`src/util/string.rs:148-200`).

**Key order.** An object is a slice of key/value pairs in source order. The
docs say `get` is O(n) and duplicate keys are kept
(`src/value/object.rs:25-45`). That's why output bytes match Bun.

**Numbers.** `parse_number_visit` calls the unchecked parser when padding is
present (`src/parser.rs:419-446`). `sonic-number` reads 8 and 16 digits at a
time with SWAR (`sonic-number/src/lib.rs:121-203`), returns `Unsigned`,
`Signed` or `Float`, and finishes floats with Eisel-Lemire
(`sonic-number/src/lib.rs:832-870`) plus a decimal fallback
(`sonic-number/src/decimal.rs`). `-0` parses to `Float(0.0)`, a positive zero
(`sonic-number/src/lib.rs:233-238`).

**Depth.** The remaining depth is passed down the recursion as a `u8` so it
stays in a register (`src/parser.rs:801-805`, `:565-580`).

## Why parse to `Value` (0.67 ms) beats `IgnoredAny` (0.98 ms)

The validate path does less work on paper and still loses by 0.31 ms.
`deserialize_ignored_any` calls `skip_one(true)` (`src/serde/de.rs:914-920`),
which runs `skip_container_checked` over the unpadded input
(`src/parser.rs:1631-1676`, `:1265-1346`). The differences I can see:

- **Bounds checks.** The unpadded reader's `peek_n` returns `None` when fewer
  than `n` bytes remain, so each 32-byte string chunk is a checked slice
  (`src/reader.rs:210-213`). The padded reader returns the slice unchecked
  (`src/reader.rs:354-357`), and the DOM path's key scan, string scan and
  number parse all lean on that.
- **No separator fast path.** The checked skip calls `skip_space_peek` and
  then `skip_space` around every `,`, `:` and closing bracket
  (`src/parser.rs:1304-1344`). The DOM path's `u16` peek skips that for
  compact input, which is all of ours.
- **Heap parent stack.** The checked skip pushes containers onto a `Vec`
  (`src/parser.rs:1266-1272`); the DOM path recurses with depth in a register.
- **Full number grammar walk.** `skip_number` validates digit by digit
  (`src/parser.rs:1516-1629`) where the DOM path parses with SWAR.

I haven't profiled which of these dominates **(unverified)**. The point for
shave is the design: one copy into a padded buffer buys unchecked inner loops,
and that paid for the copy and the tree here.

## 3. Print

`to_vec` starts at 128 bytes (`src/serde/ser.rs:1451-1455`). Each string
reserves `len * 6 + 32 + 3` bytes up front, then `format_string` writes into
that space without further checks (`src/format.rs:257-270`,
`src/util/string.rs:552-553`). The SIMD mask flags `"`, `\` and bytes up to
0x1F (`src/util/string.rs:565-573`), and `QUOTE_TAB` gives each byte's escape
(`src/util/string.rs:205`, `:481-500`).

Integers use `itoa` (`src/format.rs:40-139`). Floats use `zmij`
(`src/format.rs:199-240`), with the same window as serde_json: fixed notation
for decimal exponent -5 to 15, `.0` on integral floats, `e+N` exponents
(`registry/zmij-1.0.23/src/lib.rs:320`, `:1622-1678`). The opt-in
`non_trailing_zero` feature strips `.0` (`Cargo.toml:58-60`). NaN and
infinity print `null` (`src/serde/ser.rs:189-194`).

## 4. Parallelism

None. One document, one thread.

## 5. Correctness machinery

- JSONTestSuite is vendored: 318 `test_parsing` files (95 `y_`, 188 `n_`,
  35 `i_`) and 22 `test_transform` files, run by `tests/json_test_suite.rs`.
- 7 fuzz targets (`fuzz/fuzz_targets/`), including a differential one:
  `sonic_rs_fuzz_data` parses with serde_json and sonic-rs, compares values,
  then re-parses sonic-rs's output with serde_json and compares again
  (`fuzz/src/lib.rs:493-503`). CI runs them via `scripts/fuzz.sh`
  (`.github/workflows/ci.yml:158-167`).
- Miri runs the lib tests with all features (`.github/workflows/ci.yml:107-119`).
  The DOM code carries miri-specific paths for pointer provenance
  (`src/value/node.rs:1461-1464`, `:1629-1633`).

## What shave copies

- **One padded copy, then unchecked loops.** 64 bytes of padding
  (`src/value/node.rs:1465-1468`) let the key scan, string scan and number
  parse drop bounds checks. This is the lesson with a number behind it:
  0.67 ms against 0.98 ms on the same crate.
- The 2-byte scalar whitespace probe before any SIMD
  (`src/parser.rs:1401-1414`). Our inputs have no whitespace, so the probe
  always wins on its first byte.
- The `u16` separator peek (`src/parser.rs:466-478`).
- The 24-byte scalar key scan (`src/parser.rs:381-410`): 31,908 of 32,575 keys
  in the corpus are 24 UTF-16 units or shorter (close to bytes, since 239 string
  values in the whole corpus have non-ASCII text).
- Reserve-then-write string escaping (`src/format.rs:257-270`).
- The differential fuzz target as a pattern: run shave and Bun over generated
  JSON and compare bytes.

## What shave skips

- The DOM. shave reads and writes in one pass, so it needs no `Value`, no
  `NodeBuf`, no bump arena, no `Arc<Shared>`.
- serde, `LazyValue`, `get_path`, raw numbers, UTF-8 lossy mode.
- The x86 and AVX-512 backends.

## What the dialect lets shave drop

- `skip_space`'s bitmap cache and SIMD path: no whitespace outside strings.
  Refuse any.
- Number conversion: copy the bytes after a grammar check, since every
  number is already shortest ECMAScript form.
- Escape decoding: the 115 strings with escapes can be copied as written.
- Duplicate keys: refuse them; `JSON.stringify` can't emit one.
