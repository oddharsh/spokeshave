# csso: how the CSS minifier is built

Source: github.com/css/csso at `221c9a7145721362ae98ef0313cef4f60dbfa65a`
(commit date 2023-02-15, `package.json` says 5.0.5). Shallow clone at
`~/noodling/arch-study/csso`. Paths without a prefix are relative to that
root. The installed `csso/lib` in the bench is identical to the clone's
(`diff -rq` prints nothing).

csso's tokenizer, parser, walker and generator are css-tree 2.2.1 (csso pins
`~2.2.0`). Paths prefixed `css-tree:` are relative to
`~/noodling/arch-study/bench-nonjs/js/node_modules/css-tree`, the installed
copy. Claims I didn't check in code carry **(unverified)**.

csso is a structural optimizer. css-tree parses CSS into a full object tree,
and csso runs 12 separate whole-tree walks over it: one to number blocks,
then clean, replace, 2 in restructure's prepare step, and 7 more restructure
steps. The restructure steps are what make
it different: they move declarations between rules to merge them.

## Size by layer

`wc -l`, non-test JS only.

| Layer                                                     | Files                                                              | Lines |
| --------------------------------------------------------- | ------------------------------------------------------------------ | ----- |
| Tokenizer + token stream                                  | `css-tree:lib/tokenizer/*.js`                                      | 1,397 |
| Parser core                                               | `css-tree:lib/parser/*.js`                                         | 462   |
| Node types (parse + generate per type, 44 files)          | `css-tree:lib/syntax/node/*.js`                                    | 2,400 |
| Generator                                                 | `css-tree:lib/generator/*.js`                                      | 376   |
| Walker                                                    | `css-tree:lib/walker/*.js`                                         | 291   |
| Lexer (value grammar matching, unused by csso's compress) | `css-tree:lib/lexer/*.js`                                          | 2,999 |
| Driver                                                    | `lib/compress.js`, `index.js`, `syntax.js`, `usage.js`, `utils.js` | 460   |
| Clean                                                     | `lib/clean/*.js`                                                   | 252   |
| Replace                                                   | `lib/replace/**/*.js`                                              | 876   |
| Restructure                                               | `lib/restructure/**/*.js`                                          | 1,673 |

csso's own code is 3,266 lines. The value-grammar lexer is
**(unverified: unused by compress)**; I didn't trace every call.

## Headline numbers

Warm, in-process from Bun, 30 iterations, summed over the 9 site stylesheets.
csso doesn't resolve `@custom-media`, so it got the sheets pre-resolved by
Lightning at `minify: false` (82,892 B). Parse 2.119 ms, compress 9.058 ms,
generate 1.221 ms, total 12.944 ms (p10 11.355, p90 14.944), 6.4 MB/s.
Compress is 70% of the time. Output 69,004 B raw, 16,476 B brotli 11: the
smallest of the 3 engines, 2,026 B under Lightning raw and 78 B under it
after brotli. Full tables in `nonjs-bench.md`.

Restructure is where the bytes come from. Lightning's output has 518 rule
blocks and 1,536 declarations; csso's has 494 and 1,459.

## 1. Tokenizer (css-tree)

**Callback lexer over UTF-16 code units.** `tokenize(source, onToken)` reads
`source.charCodeAt` (`css-tree:lib/tokenizer/index.js:25-28`), switches on a
character category (`:259`), and calls `onToken(type, start, end)` per token
(`:503`). The category comes from a 128-entry array; anything at or above
0x80 counts as a name-start character (`css-tree:lib/tokenizer/char-code-definitions.js:189`,
`:205-206`).

**Packed typed arrays.** `TokenStream.setSource` keeps two `Uint32Array`s and
reuses them across parses (`css-tree:lib/tokenizer/TokenStream.js:42-43`). Each
token is `type << 24 | end` in one word (`:19`, `:83`), so a token costs 4
bytes and sources cap at 16 MiB. The second array stores, for each open
bracket, the index of its matching close, computed during tokenizing
(`:56-79`). Skipping a block is one lookup.

**Strings on demand.** Node values come from `substrToCursor`, a
`source.substring` at the moment a node needs text
(`css-tree:lib/parser/create.js:163`). JS strings are immutable, so the
substring is a copy or a rope slice depending on the engine
**(unverified)**.

## 2. Parse and tree build

**A full object tree.** Each node type is a module with `parse` and
`generate` (44 files in `css-tree:lib/syntax/node/`). Children live in
`List`, a doubly-linked list with a pooled cursor
(`css-tree:lib/utils/List.js:19-44`). Linked lists make csso's insert and
remove O(1) while walking, which the restructure steps lean on.

**Values parse by default; custom properties stay raw.** Defaults are
`parseValue: true`, `parseCustomProperty: false`
(`css-tree:lib/parser/create.js:90-93`). A `--name` declaration's value
becomes a `Raw` node holding the source string
(`css-tree:lib/syntax/node/Declaration.js:54-72`).

**Recovery.** `parseWithFallback` runs a parser and, on a throw, rewinds and
builds a `Raw` node instead (`css-tree:lib/parser/create.js:124-138`).

## 3. Transform

**Chunks, then 3 phases.** `compress` splits the stylesheet at `/*!` comments
and compresses each chunk on its own (`lib/compress.js:123-196`).
`compressChunk` numbers every block, then runs clean, replace, and, unless
`restructure: false`, restructure (`lib/compress.js:46-80`).

**Clean** is one leave-order walk with handlers per node type
(`lib/clean/index.js:10-28`). It drops empty declarations and trims custom
property values (`lib/clean/Declaration.js:3-13`), removes stray `Raw` nodes
in block lists (`lib/clean/Raw.js`), and removes empty rules
(`lib/clean/Rule.js:79-83`) and any at-rule with an empty block
(`lib/clean/Atrule.js:4-14`). That includes an empty `@keyframes`, which
esbuild keeps on purpose because empty keyframes still fire animation events.

**Replace** is one more leave walk (`lib/replace/index.js:11-31`). Numbers are
rewritten as strings with a regex (`0.120` to `.12`, `+1` to `1`), never as
floats (`lib/replace/Number.js:12-35`). Colors shorten `rgb()`, `rgba()`,
`hsl()`, `hsla()`, hex and names (`lib/replace/color.js:356-430`). There's
no `oklch` anywhere in `color.js`, which is why csso leaves 328 `oklch(` on the
corpus (Lightning: 334, esbuild: 225; the 6 fewer come from merged rules).

**Restructure** is 8 steps, each its own walk (`lib/restructure/index.js`):

1. **prepare:** gives every declaration an integer id by generating it to a
   string and interning the string in a `Map`
   (`lib/restructure/prepare/createDeclarationIndexer.js`). Each selector gets
   `compareMarker`, its specificity plus its type selector
   (`lib/restructure/prepare/processSelector.js:80-89`), and each rule a
   `pseudoSignature` (`:94`). Identity is the printed text.
2. **mergeAtrule:** a reverse walk over at-rules (`1-mergeAtrule.js:101-103`).
3. **initialMergeRuleset:** joins neighbors with equal selectors or equal
   declarations (`2-initialMergeRuleset.js:10-47`).
4. **disjoinRuleset:** splits `.a, .b {}` into one rule per selector, so later
   steps can work per selector (`3-disjoinRuleset.js:3-12`).
5. **restructShorthand:** folds longhands into shorthands
   (`4-restructShorthand.js:395-397`).
6. **restructBlock:** walks rules in reverse, keyed by selector, and deletes a
   declaration that a later rule with the same selector overrides, using a
   fingerprint of the property and its value kind (`6-restructBlock.js:220-308`).
7. **mergeRuleset:** joins forward neighbors by selector or by declarations
   (`7-mergeRuleset.js:16-86`).
8. **restructRuleset:** for each rule, scans earlier rules
   (`8-restructRuleset.js:26-34`) and moves shared declarations into whichever
   side saves bytes, or splits the shared set into a new rule
   (`:83-140`).

**The safety rule for moving things.** A rule may jump past another only if no
selector pair shares a `compareMarker` (`lib/restructure/utils.js:101-119`),
and only past at-rules whose contents are themselves safe to skip
(`:122-142`). The reasoning: two selectors with different specificity resolve
the same way whatever their order, so only equal-specificity pairs are pinned.

**The byte accountant.** Every merge in step 8 compares printed lengths:
merge up only if the selector list is shorter than the shared declarations
(`8-restructRuleset.js:96-111`), and create a new rule only if the shared
declarations outweigh the new selector list plus 2 braces (`:117-125`).
It's a size heuristic with no lookahead, so it can't trade one merge against
another.

**Cost.** Steps 6 and 8 compare each rule against earlier rules with
`list.prevUntil`, so the worst case is quadratic in rule count
**(unverified: I didn't measure the scan length on the corpus)**. Every
id is a full `generate` of its node, so the tree is printed many times before
the final print. Compress at 9.058 ms is about 7 times Lightning's whole parse.

## 4. Print (css-tree generator)

**Buffer.** One JS string, grown with `buffer += value`
(`css-tree:lib/generator/create.js:45-67`).

**Separators from a token-pair table.** Nodes print no spaces of their own; they emit
tokens, and before each token `tokenBefore` checks whether
`(prevType << 16 | nextType)` is in a `Set` of pairs that would re-lex wrong
if joined (`css-tree:lib/generator/token-before.js:150-177`). The base list
follows CSS Syntax serialization (`:39-42`); the default `safe` mode adds
pairs like `)` then ident (`:132-154`, `css-tree:lib/generator/create.js:55`).
`+` and `-` are checked by character, not type (`:165-170`).

That's why csso prints `@media (hover:hover) and (pointer:fine)`: both
`[AtKeyword, LeftParenthesis]` (`:139`) and `[RightParenthesis, Ident]`
(`:148`) are in the safe additions. esbuild shows `@media(` and `)and` re-lex
fine, so the safe mode costs up to 2 bytes per query. A quick run of
`csso.minify` from the bench directory prints:

```
@media (hover:hover) and (pointer:fine){a{width:clamp(4px,calc(var(--x)*2),9px);color:oklch(.5 .1 200)}}a,b{margin:0}
```

That input was `@media (hover: hover) and (pointer: fine){a{width:clamp(4px, calc(var(--x) * 2), 9px);color:oklch(0.5 0.1 200)}} a{margin:0} b{margin:0}`.
It also shows csso dropping the comma spaces inside a `var()` value, as
esbuild does, and merging `a` and `b`.

**Raw nodes re-tokenize.** `Raw.generate` runs the tokenizer over the stored
string and emits each token, whitespace included
(`css-tree:lib/syntax/node/Raw.js:39-41`), so custom property values keep
their inner spaces.

## Parallelism

None. Single-threaded JS, every phase sequential.

## Tests and correctness

- **Fixture pairs:** 403 `*.min.css` files beside their sources under
  `fixtures/compress/`, scanned by `test/fixture/compress.js:4-40`. A source
  can embed options as `compress.options({...})` (`:31-35`). Exact-string
  comparison.
- **Unit tests** for specificity, similar selectors, usage, source maps and
  cloning in `test/*.js`.
- **Fuzzing, WPT, spec suites:** none.

## What shave copies

- **The token-pair separator table** (`css-tree:lib/generator/token-before.js:150-177`).
  It's the right abstraction: the printer emits tokens, and one function owns
  every "does this pair need a space" answer. Use the spec table, and treat
  esbuild's extra joins as entries the oracle has to approve.
- **4-byte packed tokens and a precomputed bracket-match array**
  (`css-tree:lib/tokenizer/TokenStream.js:42-83`). In Rust that's a `Vec<u32>`
  of ends plus kinds, and block skipping is O(1).
- **Numbers as strings** (`lib/replace/Number.js:12-35`).
- **The restructure safety rule:** only equal-specificity selector pairs pin
  order (`lib/restructure/utils.js:101-119`). If shave merges rules, it
  starts from this rule and the oracle checks it.
- **Byte-counted merge decisions** (`8-restructRuleset.js:96-125`): merge only
  when the printed output shrinks.
- **Fixture pairs on disk,** matching the `tests/fixtures/<case>/` layout in
  `crates/AGENTS.md`.

## What shave skips

- **Interning by printed text.** csso generates every declaration and
  selector to get an id. shave can hash the token slice it already has.
- **A full object tree with linked lists.** shave's dialect parser can keep a
  flat token array and rule spans.
- **8 separate walks.** Most steps fit in one pass with a rule index; the
  quadratic `prevUntil` scans become hash lookups by declaration id.
- **Chunking at `/*!`:** the site has 0 such comments.
- **The `safe` generator mode's extra spaces,** once the oracle confirms the
  joined forms re-parse the same.

## What the dialect lets shave drop

- **Usage data and class scopes** (`lib/usage.js`): unused.
- **IE-era guards** in `6-restructBlock.js` (the `vm` unit, `rect()` forms,
  `DONT_MIX_VALUE`): the site targets current browsers.
- **Raw fallback on parse errors:** shave refuses CSS it can't parse instead
  of carrying it through.
- **`@keyframes` merge exceptions** for 2 `@keyframes` blocks: shave can skip
  restructuring inside them entirely.
- **Whole-stylesheet restructuring as a default:** with 518 rule blocks,
  csso's merges save 2,026 B raw but only 78 B after brotli, since brotli
  already shares the repeated text. shave can make restructuring opt-in and
  measure it per change.
