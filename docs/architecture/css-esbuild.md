# esbuild: how the CSS minifier is built

Source: github.com/evanw/esbuild at `f6058f8364fe7ab91ca57a83e02577ed74c9cae4`
(commit date 2026-08-09, `version.txt` says 0.28.2). Shallow clone at
`~/noodling/arch-study/esbuild`. Every path below is relative to that root,
except `main.js`, which is the npm package at
`~/noodling/arch-study/bench-nonjs/js/node_modules/esbuild/lib/main.js`.
Claims I didn't check in code carry **(unverified)**.

esbuild's CSS side copies the shape of its JS side (see `js-esbuild.md`): lex
the whole file into an array, parse with an index into it, run the minifier
inside the parser as each block closes, print into one byte slice. Values stay
token lists. Only a handful of properties (colors, box sides, border radius,
fonts, transforms, gradients) get parsed past tokens, and only to rewrite them.

## Size by layer

`wc -l`, non-test Go only.

| Layer                                 | Files                                                             | Lines             |
| ------------------------------------- | ----------------------------------------------------------------- | ----------------- |
| Lexer                                 | `internal/css_lexer/css_lexer.go`                                 | 1,083             |
| Parser: rules, at-rules, declarations | `internal/css_parser/css_parser.go`                               | 2,529             |
| Selectors, media queries, nesting     | `css_parser_selector.go`, `css_parser_media.go`, `css_nesting.go` | 1,030 + 412 + 511 |
| Declaration rewrites (14 files)       | `internal/css_parser/css_decls*.go`                               | 4,198             |
| of which colors and gradients         | `css_decls_color.go`, `css_decls_gradient.go`                     | 938 + 1,038       |
| Color space math                      | `internal/css_parser/css_color_spaces.go`                         | 620               |
| `calc()` reduction                    | `internal/css_parser/css_reduce_calc.go`                          | 605               |
| AST                                   | `internal/css_ast/css_ast.go`                                     | 1,580             |
| Known-property table                  | `internal/css_ast/css_decl_table.go`                              | 698               |
| Printer                               | `internal/css_printer/css_printer.go`                             | 1,323             |

About 14,600 lines in all, a quarter of Lightning's.

## Headline numbers

Warm, in-process from Bun, 30 iterations, summed over the 9 site stylesheets.
esbuild doesn't resolve `@custom-media`, so it got the sheets pre-resolved by
Lightning at `minify: false` (82,892 B). Total 7.040 ms (p10 6.090, p90
9.642), 11.8 MB/s. Output 69,978 B raw, 16,642 B brotli 11: 1,052 B smaller raw
than Lightning, 88 B larger after brotli. Full tables in `nonjs-bench.md`.

That 7.040 ms covers more than Go's parse. `transformSync` in Node-style runtimes
hands the call to a worker thread (`main.js:2194-2198`, `:2395`), and the
worker talks to a long-lived Go child process spawned with `--service`
(`main.js:2272`) over its stdin and stdout pipes. Without worker threads it
falls back to `execFileSync` of a fresh Go process per call (`main.js:2363-2388`).
Each call pays a thread hop, serialization, and a pipe round trip. I didn't
split IPC from compute, so the Go-side cost is **(unverified)**; whether Bun
takes the worker path is also **(unverified)**, though it ships `worker_threads`.

## 1. Lexer

**Whole-file array up front.** `Tokenize` loops `next()` to EOF and appends
every token to a `[]Token` (`internal/css_lexer/css_lexer.go:207-253`). The
parser then indexes into that slice (`internal/css_parser/css_parser.go:122-140`).
No streaming, and free lookahead.

**12-byte tokens, zero copy.** A lexer token is a source `Range` (8 bytes), a
`UnitOffset` for dimensions, a kind byte and a flags byte, with no string
(`internal/css_lexer/css_lexer.go:125-133`). Text comes later from
`DecodedText`, which slices the source (`:135-171`). `decodeEscapesInToken`
scans for `\` or `\0` and returns the same substring when it finds neither
(`:997-1009`). Go substrings share the backing array, so escape-free text is
never copied.

**Dispatch.** `step()` decodes one rune per character with
`utf8.DecodeRuneInString` (`:256-257`), and `next()` is a `switch` on that
code point (`:279-285`). No byte table, no SIMD. Whitespace runs swallow any
comments inside them, so `a /* x */ b` yields one whitespace token
(`:315-327`).

## 2. Parse and tree build

**Rules.** `parseListOfRules` walks the token slice with a cursor
(`internal/css_parser/css_parser.go:366`). At-rule names go through a
`map[string]atRuleKind` (`:1052`, `:1201`), property names through
`KnownDeclarations`, a `map[string]D` keyed on the lowercased name
(`internal/css_ast/css_decl_table.go:344`, `css_parser.go:2472-2473`).

**Values are token trees with whitespace as flags.** `convertTokensHelper`
turns lexer tokens into `css_ast.Token`, which holds `Text string`, `Kind`,
and `Children *[]Token` for blocks and functions
(`internal/css_ast/css_ast.go:85-121`). Whitespace tokens disappear: each
sets `WhitespaceAfter` on the previous token and `WhitespaceBefore` on the
next (`css_parser.go:1876-1881`; flags at `css_ast.go:133-134`). The comment
says this lets rewrites pattern-match `rgb(r, g, b)` without handling every
whitespace placement.

**Where whitespace gets dropped.** After building a level, the parser strips
leading and trailing whitespace, then for every comma clears the space before
it and, under `minifyWhitespace`, the space after it
(`css_parser.go:2001-2031`). This runs on any value, including ones holding
`var()`. Two cases keep whitespace verbatim: a declaration whose name starts
with `--` (`css_parser.go:2437`, `:2460`), and a token list that starts
`--ident:`, as in `@supports (--foo: )` (`css_parser.go:1830-1847`). That's
the whole difference from Lightning on `clamp(4px, calc(...))`.

**Numbers stay text.** `mangleNumber` edits the string: trailing zeros, the
decimal point, the leading zero (`css_parser.go:2123-2135`). No float round
trip.

## 3. Transform

**Inside the parser, one block at a time.** When a declaration list hits `}`
or EOF, the parser calls `processDeclarations`, then `mangleRules` on the same
list (`css_parser.go:516-520`). Rule lists call `mangleRules` before returning
(`css_parser.go:497-499`). So the minifier is a bottom-up single walk fused
into parsing; no separate pass touches the tree afterward.

**Declarations.** `processDeclarations` runs one loop with trackers for
`margin`, `padding`, `inset` and `border-radius` alive across the loop
(`internal/css_parser/css_decls.go:84-92`), and a `switch decl.Key` per
declaration (`:122-145`). The box tracker resets when `!important` flips
(`css_decls_box.go:96-100`), compacts only when all 4 sides are present with
the same unit-safety class, and writes the shorthand into the slot of the 4th
side's declaration, blanking the other 3 (`css_decls_box.go:161-205`).
Blanked slots are compacted out at the end (`css_decls.go:409-418`).
Declarations never move past unrelated ones, unlike Lightning's handlers.

**Colors to hex, and whether it's lossless.** For 21 color properties with a
single-token value, and for `background`, each token goes through
`lowerAndMinifyColor` (`css_decls.go:172`, `:186-210`). Under `minifySyntax`
it parses the color and calls `tryToGenerateColor` (`css_decls_color.go:420-425`).
For `oklch()` and the other spaced colors, `tryToConvertToHexWithoutClipping`
converts to linear sRGB, gamma-encodes, and accepts only if every channel is
within half an 8-bit step of [0, 1] (`css_decls_color.go:847-855`). Then
`floatToByte` rounds each channel to the nearest of 256 levels and clamps
(`:804-812`), and the printer picks a color name, 3-digit or 6-digit hex
(`:876-890`). Out-of-gamut colors are left as written when the target supports
color functions (`css_decls.go:388-406`).

So it's **not lossless**. Each channel can shift by up to 0.5/255 in encoded
sRGB, and a color just outside the gamut (by less than half a step) gets
clamped. On an 8-bit sRGB display the pixel is the same
**(unverified: depends on how each browser rounds oklch)**; on a wide-gamut
display or inside a gradient, the original carried more precision.
The math wraps floats in `F64` to block compiler optimizations that break
determinism (`css_color_spaces.go:9-10`). On the corpus esbuild leaves 225
`oklch(` against Lightning's 334. The 225 left are custom properties (never
rewritten), multi-token values like `border`, and values with `var()` or
`calc()` inside, which `parseColor` can't read **(unverified per case)**.

**Rules.** `mangleRules` removes empty rules (keeping empty `@keyframes` and
named `@layer`, with the reasons in comments, `css_parser.go:588-630`), merges
adjacent rules with identical content into one selector list (`:673`), and
removes earlier exact-duplicate rules scanning back to front (`:705-706`,
`:742-749`). Top-level duplicates are removed by the linker, across files
(`internal/linker/linker.go:6224-6227`).

## 4. Print

**Buffer.** One `[]byte`, appended to by `print` (`internal/css_printer/css_printer.go:20-24`,
`:803-805`). Source maps are built only when asked, which the comment says
took a large file from 66 ms to 52 ms (`:83-88`). Identifiers that need no
escaping get a fast path that appends the slice directly, which took the same
file from 84 ms to 66 ms (`:1056-1066`).

**Separators come from the flags.** `printTokens` prints one space between two
tokens only if either side carries a whitespace flag (`:1163`, `:1193-1202`).
Since the parser already cleared the flags it judged removable, the printer
doesn't reason about token pairs itself.

**Media queries are printed from a typed AST.** Under minify, `@media` sets
`mqAfterIdentifier` instead of printing a space (`:358-375`), and a paren
condition prints `(` immediately, giving `@media(`. Binary operators print
`" "` before `and` only when not minifying, then `"and "`
(`:471-490`). `(hover:hover)and (pointer:fine)` follows: `)and` is safe to
join, while `and(` would lex as a function, so the space after stays. Plain
features print `:` without a space (`:493-507`).

## Parallelism

The bundler parses each file on its own goroutine (`internal/bundler/bundler.go:1634`).
A single `transform` call is one file, so one goroutine
**(unverified: I didn't trace the transform API path)**.

## Tests and correctness

- **Expectation tests:** `internal/css_parser/css_parser_test.go` (3,126
  lines, 1,932 `expectPrinted*` calls). `expectPrintedMangle` appends
  `[mangle]` to the test name and turns on `MinifySyntax`
  (`css_parser_test.go:83-86`). Printer and lexer have their own files.
- **Snapshot tests:** bundler CSS cases in
  `internal/bundler_tests/bundler_css_test.go` (2,653 lines) diff against
  `internal/bundler_tests/snapshots/snapshots_css.txt`.
- **Manual corpus:** `scripts/gradient-tests.css` for gradient lowering.
- **Fuzzing, WPT:** none for CSS. The only fuzzer in `scripts/` targets JS
  destructuring.

## What shave copies

- **Whole-file token array of ranges.** 12 bytes a token, no strings, slices
  on demand (`css_lexer.go:125-171`). At 158,869 B of input, the array fits in
  cache and gives free lookahead.
- **Whitespace as flags on neighbors.** Removing whitespace tokens makes
  rewrites pattern-match on meaning, and the printer's rule becomes one line.
- **Comma rule:** drop the space on both sides of a comma outside custom
  properties (`css_parser.go:2014-2031`). That's the cheapest byte win over
  Lightning on `var()`-heavy values.
- **Numbers as text** (`css_parser.go:2123`).
- **Shorthand collapse in place** (`css_decls_box.go:198`), so the output keeps
  source order and diffs read cleanly.
- **The media printer's joins:** no space after `@media` or before `and` when
  `)` precedes it (`css_printer.go:358-375`, `:471-490`).

## What shave skips

- **The JS-to-Go IPC.** A Rust crate called in-process pays none of it.
- **Rune decoding per character.** A byte loop with an ASCII table does the
  same work; the site's CSS is ASCII outside strings.
- **Lowering for old browsers:** the `unsupportedCSSFeatures` branches,
  prefix insertion (`css_decls.go:358-380`), clipped-color duplication.
- **Lossy color rewriting,** unless the owner signs off on it. shave can keep
  `oklch()` exact and still shorten its numbers. If it ever converts, the
  check should be "the hex parses back to the same 8-bit pixel and the source
  carried no more precision," and the oracle should know.

## What the dialect lets shave drop

- **Escape decoding:** 0 backslashes in the 9 sources; refuse `\`.
- **CSS modules, `composes`, local symbols, `@import` records:** unused.
- **Nesting:** 0 `&` in the sources, so `css_nesting.go` (511 lines) has no
  job.
- **The `--foo:` verbatim heuristic** for `@supports`: the 6 `@supports`
  rules can be checked against a fixed list of conditions instead.
- **Cross-file duplicate removal:** each stylesheet ships alone.
