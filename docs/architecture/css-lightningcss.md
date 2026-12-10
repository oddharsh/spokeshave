# Lightning CSS: how the CSS minifier is built

Source: github.com/parcel-bundler/lightningcss at `3833b5d38b9cc26c0a60e737c2ee541c4c5a2f18`
(commit date 2026-11-26, crate `1.0.0-alpha.72`, which is npm `1.33.0`, the
version aadhar.sh ships). Shallow clone at `~/noodling/arch-study/lightningcss`.
Paths without a prefix are relative to that root.

The tokenizer and the low-level parser are the `cssparser` crate 0.37.0
(servo/rust-cssparser), the version the bench's `Cargo.lock` resolves for
`lightningcss`. Paths prefixed `cssparser:` are relative to
`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/cssparser-0.37.0`.
Claims I didn't check in code carry **(unverified)**.

Lightning is a typed-value compiler that happens to minify. Every known
property parses into a Rust type, transforms run over those types, and the
printer serializes the types back out. That's why it can merge shorthands and
lower syntax for old browsers, and also why it's 60,000 lines.

## Size by layer

`wc -l`, non-test Rust only (inline `#[cfg(test)]` modules cut off).

| Layer                                          | Files                                                  | Lines         |
| ---------------------------------------------- | ------------------------------------------------------ | ------------- |
| Tokenizer                                      | `cssparser:src/tokenizer.rs`, `cow_rc_str.rs`          | 1,401 + 185   |
| Parser core (blocks, nesting, backtracking)    | `cssparser:src/parser.rs`, `rules_and_declarations.rs` | 1,179 + 540   |
| Serializer helpers                             | `cssparser:src/serializer.rs`                          | 592           |
| Rule and stylesheet parsers                    | `src/parser.rs`, `src/stylesheet.rs`                   | 1,196 + 430   |
| Rule types + rule-level minify                 | `src/rules/*.rs`                                       | 6,007         |
| Property types + shorthand handlers            | `src/properties/*.rs`                                  | 22,775        |
| Value types (color, calc, length, gradient...) | `src/values/*.rs`                                      | 12,166        |
| Selectors                                      | `src/selector.rs` + `selectors/*.rs`                   | 2,342 + 7,428 |
| Media queries                                  | `src/media_query.rs`                                   | 1,894         |
| Declarations + handler dispatch                | `src/declaration.rs`                                   | 746           |
| Browser compat + prefix data (generated)       | `src/compat.rs`, `src/prefixes.rs`                     | 6,011 + 2,307 |
| Printer                                        | `src/printer.rs`                                       | 442           |

`src/lib.rs` is 33,746 lines and 49 of them are code. The rest is the test
suite (see Tests).

## Headline numbers

Measured warm, in-process, 30 iterations, summed over the site's 9 stylesheets
(158,869 B with the site's custom-media definitions appended). Rust crate:
parse 1.327 ms, minify 0.484 ms, print 0.301 ms, total 2.111 ms (p10 1.943,
p90 2.370), 75.3 MB/s. The npm build through Node-API: 1.995 ms total. Output:
71,030 B raw, 16,554 B brotli 11, byte-identical between the crate and npm on
9 of 9 files. Parse is 63% of the time. Full tables in `nonjs-bench.md`.

## 1. Tokenizer (cssparser)

**Dispatch.** A pull tokenizer. `next_token` reads one byte and hands it to
`match_byte!` (`cssparser:src/tokenizer.rs:553-558`). In 0.37.0 that macro is
a plain `match` (`cssparser:src/lib.rs:108-116`). The older proc-macro version built a
256-entry case table (`cssparser-macros-0.6.1/lib.rs:159-183`, same registry
dir); 0.37.0 leaves it to rustc. No SIMD, no memchr.
Names scan ASCII bytes in a match loop and handle UTF-8 lead and continuation
bytes inline (`cssparser:src/tokenizer.rs:919-944`).

**Memory model: borrowed until an escape.** Tokens carry `CowRcStr<'a>`
(`cssparser:src/tokenizer.rs:21-23`), which is a borrowed `&str` or an
`Rc<String>` packed into a pointer plus a length, with `usize::MAX` as the
owned tag (`cssparser:src/cow_rc_str.rs:11-23`). `consume_name` returns a
slice of the input until it meets `\` or `\0`, and only then copies the bytes
so far into a `Vec` and keeps building (`cssparser:src/tokenizer.rs:929-937`).
Escape-free CSS allocates nothing in the tokenizer.

**One-token cache, not a token array.** `ParserInput` holds a single
`cached_token` (`cssparser:src/parser.rs:230-236`). Lightning parses by trying
one grammar, failing, and rewinding: `state()`, `reset()` and `try_parse()`
(`cssparser:src/parser.rs:508`, `:548`, `:586`). The cache means re-reading
the token you just rewound to skips the tokenizer
(`cssparser:src/parser.rs:658-681`). Anything further back re-tokenizes
**(unverified: I didn't count how often that happens on the corpus)**.

**Streaming.** The tokenizer never materializes the whole stream; nested
blocks are parsed by `parse_nested_block`, which runs a closure with a
sub-parser that stops at the matching close (`cssparser:src/parser.rs:783`).

## 2. Parse and tree build

**Top level.** `StyleSheet::parse_with` makes one `ParserInput`, wraps it in
cssparser's `StyleSheetParser`, and feeds `TopLevelRuleParser`
(`src/stylesheet.rs:155-195`). Rules land in `CssRuleList`, a `Vec<CssRule>`.

**Declarations become types.** `parse_declaration` turns the name into a
`PropertyId` (`src/declaration.rs:518`), and splits `!important` declarations
into their own `Vec` at parse time (`src/declaration.rs:530-534`). The
`PropertyId` match is generated by `define_properties!`
(`src/properties/mod.rs:1202`) and uses `match_ignore_ascii_case!`
(`src/properties/mod.rs:273-274`). `Property::parse` tries the property's
typed parser and requires it to consume all input (`src/properties/mod.rs:700-711`).

**The fallback is the important part.** When the typed parser fails, it
rewinds and stores an `Unparsed` property: a `TokenList` with the known
property id (`src/properties/mod.rs:719-724`). The comment says it would
ideally only do this when `var()` or `env()` appears, but it errs on the safe
side. Every non-custom declaration on the site whose value uses `var()` takes this
path (the 9 sources hold 509 `var(` occurrences; `--name` declarations go to
`CustomProperty` instead, `src/properties/mod.rs:715`).

**Strings.** Lightning's own `CowArcStr` is the same packed borrowed-or-owned
trick with `Arc` instead of `Rc` (`src/values/string.rs:38-41`), so the tree
can cross threads. Numbers are `f32` (`src/values/number.rs:95`), so every
number round-trips through a float.

## 3. Transform

**One recursive walk, with per-block handlers.** `StyleSheet::minify` builds
one `DeclarationHandler` for normal and one for important declarations, then
calls `rules.minify` (`src/stylesheet.rs:235-276`). It pre-scans top-level
`@custom-media` into a `HashMap` first, since a rule may reference one defined
later (`src/stylesheet.rs:242-254`).

**Shorthand handlers, and why declarations move.** `DeclarationBlock::minify`
offers every declaration to the handler chain, important ones first
(`src/declaration.rs:237-262`). The chain is 27 handlers OR'd together, one per
property family: background, border, margin, font, transition and so on
(`src/declaration.rs:542-610`). A handler that claims a declaration keeps it in
its own fields; a declaration nobody claims is cloned straight into the output
list (`src/declaration.rs:250-252`). At the end, `finalize` flushes every
handler in a fixed order (`src/declaration.rs:713-746`).

So output order is: unclaimed declarations in source order, interleaved with
whatever a handler flushed early, then each family in handler order. The margin
handler shows the pattern: it stores each side, flushes early only when the
category flips between logical and physical (`src/properties/margin_padding.rs:187-232`),
and on flush emits `margin` if all 4 sides are present, else the longhands
(`src/properties/margin_padding.rs:297-330`). That's the reordering seen on the
corpus. It's cascade-safe because within one block, only the last declaration
of a property counts.

**Rule-level passes inside the same walk.** `CssRuleList::minify` drains the
list (`src/rules/mod.rs:600-614`). It merges a style rule into the previous
one when the selectors are equal (append declarations, re-run the handlers) or
the declarations are equal (union the selectors) (`src/rules/mod.rs:1034-1090`),
then keeps folding backwards while merges succeed (`src/rules/mod.rs:780-800`).
It removes an earlier rule whose selectors and property set a later rule fully
overrides, by hashing a `StyleRuleKey` and marking the old slot `Ignored` so
indices stay valid (`src/rules/mod.rs:846-871`). It only ever looks at the
immediately preceding rule for merges, so it can't do csso's cross-rule
restructuring.

**Allocation.** Handlers clone what they store (`self.$key = Some($val.clone())`,
`src/properties/margin_padding.rs:204`), and the block is rebuilt with
`mem::take` (`src/declaration.rs:258-261`). The transform is copy-heavy by
design; 0.484 ms of the 2.111 ms total.

## 4. Print

**Buffer.** `to_css` writes into one `String` through `std::fmt::Write`,
starting at capacity 1 (`src/stylesheet.rs:281`). Every `write_str` also
counts UTF-16 length for source-map columns, minified or not
(`src/printer.rs:143-147`).

**Separators are per-call, decided by the caller.** `whitespace()` and
`newline()` are no-ops under minify (`src/printer.rs:184-215`), and
`delim(c, ws_before)` wraps a char with optional `whitespace()` calls
(`src/printer.rs:194-201`). Anything written with `write_char(' ')` or a literal
`" and "` is printed regardless. There's no token-pair table: each type's
`to_css` knows what it needs.

**Why `var()` values keep comma spaces.** An `Unparsed` value prints its
`TokenList` token by token (`src/properties/custom.rs:489-557`). A whitespace
token prints as exactly one space under minify, never zero
(`src/properties/custom.rs:892-898`). The only whitespace removal is at parse:
`TokenList::parse` drops one leading and one trailing whitespace token when
there are 2 or more tokens (`src/properties/custom.rs:299-313`). Nothing looks
at neighbors, so `clamp(4px, calc(...))` keeps both spaces. On the corpus,
`background:linear-gradient(180deg, var(--pic-g0), var(--pic-g1))` ships with
its 2 spaces.

**Why `@media (hover:hover) and (pointer:fine)`.** The at-rule writes
`"@media "` with a hard space (`src/rules/media.rs:60`). Conditions joined by
an operator go through `operation_to_css`, which writes `' '`, the operator,
`' '` with `write_char`, so minify can't drop them
(`src/media_query.rs:837-847`). The type form writes `" and "` the same way
(`src/media_query.rs:452`). esbuild saves 2 bytes per query here.

**Numbers.** Printed from `f32` through cssparser's serializer, then the
leading `0` is trimmed for magnitudes under 1 (`src/values/number.rs:123-135`,
`src/values/length.rs:513-537`).

## Parallelism

None on the minify path. `rayon` is an optional dependency behind the
`bundler` feature (`Cargo.toml:39`, `:82`), and nothing outside
`src/bundler.rs` uses it.

## Tests and correctness

- **Inline expectation tests:** `src/lib.rs` holds the suite, with 1,897
  `minify_test(source, expected)` call sites and helpers at
  `src/lib.rs:77-180`. Exact-string, one case per call.
- **WPT:** `wpt/` adapts Web Platform Tests property-value cases (24,344
  cases from 902 pages per `wpt/README.md`) and checks them against a
  reviewed `baseline.json` in CI (`.github/workflows/wpt.yml`). New or changed
  failures fail the job. An optional mode checks results in real Chrome.
- **cssparser** runs the shared `css-parsing-tests` JSON suite
  (`cssparser:src/tests.rs:111-155`). The JSON isn't shipped in the crate, so
  I couldn't read the cases **(unverified)**.
- **Benchmarks:** `benches/` plus a CodSpeed workflow
  (`.github/workflows/codspeed.yml`).
- **Fuzzing:** none. No fuzz target or config in the repo.

## What shave copies

- **Borrowed slices with an escape hatch.** Tokens point into the input and
  only allocate on `\` or `\0` (`cssparser:src/tokenizer.rs:929-937`). The
  site has 0 backslashes in its CSS, so shave can borrow everything.
- **Handlers that own a property family.** One struct per family that absorbs
  longhands and emits the shortest legal form at a flush point
  (`src/properties/margin_padding.rs:297-330`). Copy the shape; keep source
  order unless the oracle approves the move.
- **Mark-don't-shift removal.** Replacing a dropped rule with `Ignored` keeps
  every stored index valid (`src/rules/mod.rs:860-866`).
- **Exact-string expectation tests,** one case per input, the way
  `minify_test` does it.

## What shave skips

- **Typed parsing of every property.** 22,775 lines of property types exist to
  lower syntax for old targets and to merge shorthands. shave targets one
  browser floor and can treat most values as token lists.
- **The parse-fail-rewind loop.** `try_parse` over a one-token cache is
  flexible, and it's also why parse is 63% of Lightning's time. A dialect
  parser knows which grammar comes next.
- **`f32` numbers.** Keep numbers as source text and edit the text, the way
  esbuild and csso do.
- **Source-map column counting on every write** (`src/printer.rs:143-147`).
- **Literal spaces in the printer.** shave should decide separators from the
  two neighboring tokens, so `var()` values and media operators lose the
  spaces Lightning keeps.

## What the dialect lets shave drop

- **Escapes and non-ASCII identifiers:** 0 backslashes in the 9 sources, and
  the 3 non-ASCII characters outside comments sit in strings. Refuse `\` in
  identifiers outright.
- **Vendor prefixes and the compat tables** (`src/compat.rs`,
  `src/prefixes.rs`, 8,318 lines): the site sets one target.
- **CSS modules, `@import`, nesting and `@container`:** 0 uses each.
- **`@custom-media` ordering:** the site defines them in one file
  (`src/styles/custom-media.css`), so shave can resolve them in one
  pre-pass the way `src/stylesheet.rs:242-254` does, and refuse a reference
  it hasn't seen.
- **Unparsed fallback for unknown properties:** shave can refuse a property it
  doesn't know instead of carrying a generic path.
