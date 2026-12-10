# simd-json: how the JSON parser and printer are built

Source: github.com/simd-lite/simd-json at
`00a71f6a931f7f365c23d7fc8d1f84ad693304d3` (commit date 2026-10-27,
`Cargo.toml` says 0.19.0). Clone at `~/noodling/arch-study/simd-json`. Paths are
relative to that root unless they start with `registry/`, which means
`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/`. The object map is
`registry/halfbrown-0.4.0`, the printer lives in `registry/value-trait-0.12.3`.
The bench built the published 0.19.0 crate **(unverified that it equals this
checkout)**. Claims I didn't check in code carry **(unverified)**.

simd-json is a Rust port of simdjson's two-stage design. Stage 1 finds every
structural byte with SIMD and writes their offsets to a `Vec<u32>`. Stage 2
walks those offsets and writes a flat tape. A value tree is a third pass over
the tape. Strings are unescaped in place, so the input must be `&mut [u8]`.

## Headline numbers

Warm, in-process, 30 iterations, median summed over the 226 files (1,872,666
B). Tables: [nonjs-bench.md](nonjs-bench.md).

| Layer                            | ms   |
| -------------------------------- | ---- |
| copy input into a mutable buffer | 0.06 |
| parse to `BorrowedValue`         | 1.64 |
| print                            | 1.19 |

Value-equal to Bun on 226/226, byte-equal on only 216. The 10 that differ
change key order (`terms.json`, `openapi.json`, `images/histograms.json`,
`images/metadata.json` and 6 more), which costs +11,132 B of brotli over the
226 files. Section 2 has the cause.

## Size by layer

| Layer                             | Files                                              | Lines       |
| --------------------------------- | -------------------------------------------------- | ----------- |
| Stage 1, 5 backends (neon 242)    | `src/impls/*/stage1.rs`                            | 1,637       |
| Stage 1 driver, buffers, dispatch | `src/lib.rs`                                       | 1,362       |
| String unescape, per backend      | `src/impls/*/deser.rs`, `src/stringparse.rs`       | 1,150       |
| Number parsing                    | `src/numberparse*`                                 | 2,963       |
| Stage 2 tape                      | `src/stage2.rs`                                    | 772         |
| `BorrowedValue`                   | `src/value/borrowed.rs`, `src/value/borrowed/*.rs` | 1,801       |
| Object map                        | `registry/halfbrown-0.4.0/src/lib.rs`, `vecmap.rs` | 1,148 + 355 |
| Printer                           | `registry/value-trait-0.12.3/src/generator.rs`     | 935         |

## 1. Scan (stage 1)

**Buffers.** `Buffers` holds a string buffer, the structural index `Vec<u32>`,
the stage 2 stack and an aligned input buffer (`src/lib.rs:95-145`).
`fill_tape` copies the caller's input into that aligned buffer and pads it
with 64 spaces so SIMD loads never read past the end (`src/lib.rs:977-1011`).
So the bench's "copy" line is the first of two input copies; the second hides
inside "parse". Inputs over `u32::MAX` bytes are refused (`src/lib.rs:986-988`).

**Structural indexing.** `_find_structural_bits` walks 64-byte blocks
(`src/lib.rs:1120-1180`). Per block it: updates a SIMD UTF-8 validator; finds
odd-length backslash runs with carry across blocks
(`find_odd_backslash_sequences`, `src/lib.rs:301-323`); builds the in-string
mask as a prefix XOR of quote bits (`src/lib.rs:263-289`); classifies
structurals and whitespace; and flattens the set bits into offsets. On
aarch64 the prefix XOR is 6 shift-XOR steps (`src/impls/neon/stage1.rs:83-91`)
since NEON has no carry-less multiply path here. Classification is a
"shufti": two 16-entry nibble lookups with `vqtbl1q_u8`, ANDed, then tested
against a structural mask and a whitespace mask
(`src/impls/neon/stage1.rs:122-187`). `flatten_bits` pops bits into the index
vector (`:198`). Backend choice is compile-time on aarch64
(`src/lib.rs:892-898`) and runtime-detected on x86 through an `AtomicPtr`
(`src/lib.rs:754-800`).

**The native fallback** runs `core::str::from_utf8` over the whole input
first, because it has no chunked validator (`src/lib.rs:842-847`).

## 2. Parse and tree build

**Tape.** `build_tape` is a state machine over the structural offsets with an
explicit stack and a depth check (`src/stage2.rs:116-147`, `:328-348`). It
writes `Node::String(&str)`, `Node::Static`, and `Node::Object { len, count }`
/ `Node::Array { len, count }`, where `count` lets a reader skip a subtree
(`src/value/tape.rs:76-99`).

**Strings, in place.** `parse_str` loads 32 bytes, builds backslash and quote
bitmasks (`src/impls/neon/deser.rs:17-40`), and returns a slice of the input
if a quote comes before any backslash. With escapes, it decodes into the
string buffer, then copies the result back over the input at the string's
own offset and returns a slice of the input (`src/impls/neon/deser.rs:150-159`).
The decoded string is never longer than its escaped source, so it fits.

**Tree.** `BorrowDeserializer::parse` reads the tape and builds `Value`:
`String(Cow<str>)`, `Array(Box<Vec<Value>>)`, `Object(Box<Object>)`
(`src/value/borrowed.rs:83-89`, `:385-438`). The tape gives each container's
length, so arrays are written into an exact-capacity `Vec` without bounds
checks (`:404-417`).

**Key order, and why 10 files changed.** `Object` is
`halfbrown::HashMap<Cow<str>, Value, ObjectHasher>`
(`src/value/borrowed.rs:36`). halfbrown's `HashMap` is
`SizedHashMap<K, V, S, 32>` (`registry/halfbrown-0.4.0/src/lib.rs:62`), an enum
of a `VecMap` or a hashbrown map (`:93-96`). `with_capacity_and_hasher` picks
the hash map whenever capacity is over 32 (`:204-209`), and `insert` swaps a
full `VecMap` to a hash map at 32 entries (`:719-734`, `:678`). simd-json
passes the tape's exact key count as the capacity (`src/value/borrowed.rs:421`),
so any object with 33 or more keys lands in hashbrown from the start, and its
iteration order is hash order. Objects with 32 or fewer keys keep insertion
order.

I checked this against the corpus: exactly 10 files have an object with more
than 32 keys, and they're exactly the 10 that differ (`images/metadata.json`
has 159 such objects; the largest object anywhere has 660 keys).

It's worse than reordering. `ObjectHasher` is `halfbrown::DefaultHashBuilder`
unless `known-key` is on (`src/value.rs:77-82`), which is hashbrown's
`foldhash::fast::RandomState` (`registry/hashbrown-0.16.1/src/hasher.rs:1-17`).
foldhash seeds each hasher from the stack address and a thread-local counter
(`registry/foldhash-0.2.0/src/seed.rs:22-42`). So the order of a 33-key
object can change between runs, and the output bytes with it **(unverified
by rerunning; inferred from the seeding code)**.

**Duplicates.** For 32 or fewer keys, `parse_map` calls `insert_nocheck`
(`src/value/borrowed.rs:428-432`), whose safety contract says keys must be
unique (`registry/halfbrown-0.4.0/src/lib.rs:826-845`). A duplicate key stays as
two entries and prints twice; JS keeps one.

**Numbers.** `parse_number` reads 8 digits at a time with SWAR when it can
(`src/numberparse/correct.rs:61`, `:115-117`). Floats try Clinger's fast path
(exponent within ±22, significand up to 2^53), then an Eisel-Lemire 128-bit
multiply, then `str::parse::<f64>` (`src/numberparse/correct.rs:330-415`).
Correct rounding is the default; `approx-number-parsing` trades it away
(`Cargo.toml:73-75`).

## 3. Print

`to_string` serializes through serde into a `Vec` pre-sized to 512 bytes
(`src/serde/se.rs:19-37`), with value-trait's `BaseGenerator` doing the
writing. Strings go through a SIMD scan for bytes that need escaping, then a
256-entry `ESCAPED` table for the rest
(`registry/value-trait-0.12.3/src/generator.rs:31-48`, `:129-139`). The table
escapes `"`, `\` and 0x00 to 0x1F, like `JSON.stringify`.

Integers use `itoa` (`generator.rs:182-186`). Floats use `ryu`
(`generator.rs:168-176`). ryu's fixed window is `-5 < kk <= 16`
(`registry/ryu-1.0.23/src/pretty/mod.rs:77-93`), integral floats get `.0`, and
the exponent has no `+` (`:102-112`, `exponent.rs:5-11`). JS would print
`1e+21`, `100000000000000000` and `0.000001` where ryu prints `1e21`, `1e17`
and `1e-6`. The corpus has no number in those ranges.

## 4. Parallelism

None within a document. Stage 1 and stage 2 run back to back on one thread.

## 5. Correctness machinery

- `tests/jsonchecker.rs` runs the json.org checker files in `data/pass` (16)
  and `data/fail` (78).
- A proptest round-trips generated values and asserts equality
  (`src/tests.rs:292-320`). Map equality ignores order **(unverified)**, so
  this test can't see the key-order bug above.
- 3 fuzz targets (`fuzz/fuzz_targets/`); `real.rs` parses and prints but
  compares nothing. `fuzz.sh` runs each for 300 s.
- Miri is commented out: "we can't use miri any more, something broke"
  (`.github/workflows/nightly.yml:75`).
- CI tests each feature flag separately (`.github/workflows/tests.yml:37-85`).

## What shave copies

- The structural-index idea, as a measurement target only. The bench's whole
  corpus copies in 0.06 ms, so stage 1 has a lot of headroom.
- In-place unescape that writes the decoded bytes back over the source
  (`src/impls/neon/deser.rs:150-159`), if shave ever needs decoded strings.
- The tape's `count` field for skipping a subtree without walking it.
- Exact-capacity containers from a known child count.

## What shave skips

- halfbrown and every hash map. A printer that prints keys in source order
  needs a `Vec` of pairs. This is the one engine of the four whose output
  bytes depend on a random seed.
- The 5 SIMD backends and runtime dispatch. shave runs on one build machine.
- The second input copy into a padded buffer, unless a profile shows bounds
  checks matter.
- serde integration, `OwnedValue`, `LazyValue`, `known-key`.

## What the dialect lets shave drop

- Duplicate keys: refuse them, since `JSON.stringify` never writes one.
- Whitespace classification in stage 1: there is no whitespace outside
  strings, so the structural mask is the whole job.
- Number conversion: numbers are already shortest ECMAScript form, so copy
  the bytes after a grammar check.
- Escape decoding: 115 of about 55,000 strings and keys have an escape. shave
  can keep them escaped as written, since `JSON.stringify` would write the
  same escapes back.
