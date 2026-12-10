# Bun (JavaScriptCore): how JSON.parse and JSON.stringify are built

Source: github.com/oven-sh/WebKit at `32300d4d274b67f5cd3b3f109da0f0589aff742f`
(commit date 2026-11-24). That's the commit `process.versions.webkit` reports
for Bun 1.4.6 on this machine; the oven-sh/WebKit default branch had moved on
to `dc3a5b47` (2026-12-07), so I checked out the older one. Blobless sparse
clone at `~/noodling/arch-study/webkit-jsc`, sparse set
`Source/JavaScriptCore/runtime`, `Source/WTF/wtf/dtoa`, `Source/WTF/wtf/text`.
`Source/WTF/wtf/dtoa.cpp` and `Source/WTF/wtf/zmij/zmij.h` sit outside the
sparse set; I read them with `git show HEAD:<path>`. Paths below are relative to
`Source/JavaScriptCore/runtime/` unless they start with `Source/`. I didn't
check which Bun binary ran the bench **(unverified that it was 1.4.6)**.
Claims I didn't check in code carry **(unverified)**.

Bun's `JSON.parse` and `JSON.stringify` are JavaScriptCore's, with Bun's
fork carrying its own additions (`USE(BUN_JSC_ADDITIONS)` blocks). Both
build or read real JS objects, so their costs include object shapes
(Structures), atomized property names and GC-managed strings. Nothing here
is a byte-in, byte-out pipeline.

## Headline numbers

Warm, in-process, 30 iterations, median summed over the 226 files (1,872,666
B). The bench reads each file into a JS string once, outside the timer
(`~/noodling/arch-study/bench-nonjs/js/bench.ts:25`, `:126-129`), so the UTF-8
decode and the final encode back to bytes aren't counted. The Rust engines
time bytes in and bytes out. Tables: [nonjs-bench.md](nonjs-bench.md).

| Layer            | ms   |
| ---------------- | ---- |
| `JSON.parse`     | 1.71 |
| `JSON.stringify` | 0.99 |

Every input file already equals `JSON.stringify(JSON.parse(x))` (226/226), so
on this corpus a compact reprint saves 0 bytes. Bun is the oracle the other
three engines are compared against.

## Size by layer

| Layer                                                  | Files                                                | Lines           |
| ------------------------------------------------------ | ---------------------------------------------------- | --------------- |
| Lexer + parser (one class)                             | `LiteralParser.cpp`, `LiteralParser.h`               | 3,036 + 391     |
| String and Structure cache                             | `JSONCache.h`, `JSONCache.cpp`, `JSONCacheInlines.h` | 348 + 167 + 691 |
| `JSON` object, stringify (general + fast), parse entry | `JSONObject.cpp`                                     | 4,247           |
| Escape table                                           | `Source/WTF/wtf/text/EscapedFormsForJSON.h`          | 54              |
| Number printing                                        | `Source/WTF/wtf/zmij/zmij.h`, `zmij.cc.h`            | 902 + 2,296     |

## 1. Tokenize

**Entry.** `jsonProtoFuncParse` takes the JS string and picks a parser by its
storage: `LiteralParser<Latin1Character>` for 8-bit strings and
`LiteralParser<char16_t>` for 16-bit ones (`JSONObject.cpp:4047-4082`). JSC
strings are Latin-1 or UTF-16 internally, so a file with any character above
U+00FF goes through the 16-bit parser **(unverified for how many of our 226
files that is)**. A third instantiation reads UTF-8 bytes directly
(`LiteralParser.h:238`), which `JSON.parse` on a string doesn't use.

**Dispatch.** A pull lexer with a 256-entry `tokenTypesOfLatin1Characters`
table (`LiteralParser.cpp:257`). Whitespace is a scalar loop over the same
table (`:777-780`, `:810-811`). `lex` switches on the table entry (`:801-830`).

**Strings.** `findUnsafeStringCharacter` uses WTF's portable `SIMD::find` to
locate the first quote, backslash or control byte (`LiteralParser.cpp:1167-1215`).
A second 256-entry table, `safeStringLatin1CharactersInStrictJSON`, covers
the scalar tail (`:517`). Escape-free strings become a substring or a cached
`JSString`; strings with escapes go through a string builder with escapes
decoded (`:1220-1248`, `:1443-1460`).

**Numbers.** `lexNumber` accumulates integer digits and returns an `int32`
token when there's no `.`/`e` and at most 9 digits (`LiteralParser.cpp:1683-1735`,
`ParseInt.h:41`). Everything else goes to an out-of-line `lexDouble`, which
calls `WTF::parseJSONDoubleFromDigits` and falls back to `parseJSONDouble`
(`:1740-1760`). `-0` stays a double (`:1724-1728`).

## 2. Parse and tree build

**Recursion with a fallback.** `parseRecursively` checks the native stack
pointer against a limit and switches to `parseIteratively` when it gets close
(`LiteralParser.cpp:2068-2072`).

**Objects reuse shapes.** Each object starts empty and grows by Structure
transitions. For the next key, the parser first checks whether an existing
transition from the current Structure adds a property with that exact name,
comparing against the source text in place (`LiteralParser.cpp:2179-2200`).
`JSONCache` keeps short strings (up to 27 characters), long strings up to
256, and transitions, in small fixed tables (`JSONCache.h:59-83`). Keys that
miss become atomized `Identifier`s (`LiteralParser.cpp:203-230`). Arrays are
collected on a value stack and materialized at the right size
(`:1998-2060`).

**Key order.** Keys are added in source order, except integer-like keys:
`parseIndex` sends `"0"`, `"42"` and so on to `putDirectIndex` (indexed
storage) instead of a named property (`LiteralParser.cpp:2429-2433`). JS
enumerates indexed properties first, in ascending order (ECMAScript
OrdinaryOwnPropertyKeys), so `JSON.stringify(JSON.parse('{"b":1,"2":2}'))` is
`{"2":2,"b":1}`. The corpus has 60 integer-like keys; since every file is a
fixed point, they already sit where JS puts them.

**Duplicate keys** overwrite the earlier value in place, keeping the first
position (standard `[[DefineOwnProperty]]` semantics) **(unverified in this
code path)**.

## 3. Print

**Two stringifiers.** `stringify` tries `FastStringifier` first, then falls
back to the general `Stringifier` (`JSONObject.cpp:3672-3706`, `:301`). The
fast one handles the common case: no replacer, plain objects whose properties
it can enumerate from the Structure (`:1962`), no `toJSON`. It records why it
bailed and remembers recent result sizes per VM to pick a static or dynamic
buffer next time (`:789`, `:3665-3682`).

**Buffer.** `FastStringifier` has a static mode with an 8,192-unit buffer and
a dynamic mode with 1,024 units inline that grows
(`JSONObject.cpp:805-806`). Strings of 64 or more units are walked in pieces,
escaping as they go; shorter ones are copied first and checked after
(`:811`, `:1534-1560`, `:1600-1622`). Latin-1 output is tried before UTF-16.

**Escaping.** `WTF::escapedFormsForJSON`, a 256-entry table "originally taken
from SpiderMonkey" (`Source/WTF/wtf/text/EscapedFormsForJSON.h:18-19`), gives
each byte's escape letter. It escapes `"`, `\` and 0x00 to 0x1F. In UTF-16
mode, unpaired surrogates force the escaping path (`JSONObject.cpp:1617-1618`),
since well-formed `JSON.stringify` writes them as `\uXXXX`.

**Numbers.** `int32` values print with `std::to_chars`
(`JSONObject.cpp:1788-1797`). Doubles print with `WTF::numberToShortestString`
(`:1829-1835`), which is `zmij::write` (`Source/WTF/wtf/dtoa.cpp:36-39`). That's
the same Schubfach-based zmij that serde_json and sonic-rs use, compiled with
`ZMIJ_ECMASCRIPT 1`: fixed notation for decimal exponents -6 to 20, exponents
like `1e-7` and `1e+21`, unsigned zero (`Source/WTF/wtf/zmij/zmij.h:52-58`,
`:252-254`). Bun's additions also print a double that holds an exact `int32`
through the integer path (`JSONObject.cpp:2193-2198`). The Rust crate
`zmij_ecma` exposes the same -6 to 20 window
(`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/zmij_ecma-1.0.23/src/write_ecma.rs:21`).

## 4. Parallelism

None. Both run on the JS thread and allocate on the GC heap.

## 5. Correctness machinery

**(unverified)** for all of it: WebKit's `JSTests/` and Bun's `test/` were
outside the sparse checkout. Two things are visible in the code. An AOT build
can check every fast-stringify result against the general stringifier
(`verifiesFastPathAnswers`, `JSONObject.cpp:3685-3688`). And the fast path
records a named failure reason before falling back (`:1197-1208`), so a
silent wrong answer would need both paths to agree on it.

## What shave copies

- **The output rules, exactly.** Escape set from
  `EscapedFormsForJSON.h:18-19`; numbers in the ECMAScript zmij window
  (`zmij.h:52-58`); integer-like keys first. These define byte equality with
  the site's own build.
- **The fast-path-with-oracle pattern.** A fast path that bails with a named
  reason, and a check mode that compares it to a slow path
  (`JSONObject.cpp:3672-3706`). shave's version: refuse anything outside the
  dialect, and let `tasks/oracle.ts` compare against Bun.
- **Output sizing from history.** JSC sizes the next buffer from recent
  results (`:3665-3682`). shave can do better: output length equals input
  length on this corpus, so allocate `input.len()` once.

## What shave skips

- Structures, transitions, `JSONCache`, atomized identifiers. They exist so
  that the parsed result is a fast JS object; shave never makes one.
- The Latin-1/UTF-16 split. shave reads UTF-8 bytes.
- The general `Stringifier`, `toJSON`, replacers, `space`, and the AOT path.

## What the dialect lets shave drop

- Key reordering. JS hoists integer-like keys, but the corpus is a fixed
  point, so source order is already JS order. shave can assert it instead of
  sorting: a cheap check that no integer-like key follows a named one.
- Number reformatting. Every number's text is already what zmij in
  ECMAScript mode would print; copy it.
- Lone surrogates. Refuse an unpaired `\uD800` to `\uDFFF`.
- Since the corpus is a fixed point and compact printing saves 0 bytes, the
  JSON crate's job is validation plus a byte copy. That reframes the work: the
  win from minifying the site's JSON is 0 bytes until shave changes something
  `JSON.stringify` wouldn't (key renaming, number shortening, dropping
  defaults), and each of those is a semantic change the oracle has to allow.
