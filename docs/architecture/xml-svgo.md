# svgo: how the SVG minifier is built

Source: github.com/svg/svgo at `8b555c50e2e53be34d99afa1db61c6be5d9d1311`
(commit date 2026-12-06, `package.json` says 4.1.0). Clone at
`~/noodling/arch-study/svgo`. Every path below is relative to that root, except
`sax.js`, which is sax 1.6.1 from `~/noodling/arch-study/bench-nonjs/js/node_modules/sax/lib/sax.js`.
Claims I didn't check in code carry **(unverified)**.

svgo is a tree rewriter with a plugin bus. A third-party SAX parser builds a
plain-object tree, 34 preset plugins each walk that tree once (several walk it
again inside), and a string-concatenating printer writes it back. Nearly all of
the cost and nearly all of the risk live in the plugins, so most of this doc is
about them.

Timings and bytes come from the shared bench (warm, in-process, 30 runs,
median summed over the site's 13 SVGs); the full tables are in
[nonjs-bench.md](nonjs-bench.md).

## Size by layer

`wc -l`, JS only, comments included.

| Layer                  | Files                                                     | Lines         |
| ---------------------- | --------------------------------------------------------- | ------------- |
| Tokenizer (dependency) | `sax.js`                                                  | 1,866         |
| Tree build             | `lib/parser.js`, `lib/xast.js`                            | 208 + 56      |
| Plugin bus             | `lib/svgo.js`, `lib/svgo/plugins.js`, `lib/util/visit.js` | 143 + 71 + 36 |
| Style cascade          | `lib/style.js`, `lib/svgo/css-select-adapter.js`          | 347 + 103     |
| Path grammar           | `lib/path.js`                                             | 366           |
| Path math              | `plugins/_path.js`, `plugins/_transforms.js`              | 829 + 754     |
| Spec tables            | `plugins/_collections.js`                                 | 2,455         |
| The 34 preset plugins  | `plugins/<name>.js`                                       | 5,520         |
| All 58 plugin files    | `plugins/*.js`                                            | 12,187        |
| Printer                | `lib/stringifier.js`                                      | 298           |

Measured cost by layer: parse 1.39 ms, 34 plugin passes 9.16 ms, stringify
0.23 ms. The plugins are 85% of the run.

## 1. Tokenize

**Dispatch.** sax is a per-character state machine. `write()` pulls one
character with `charAt(chunk, i++)` and switches on `parser.state`
(`sax.js:1207-1225`). Text gets a tight inner loop that stops at `<` or `&`
(`sax.js:1238-1253`), but it's still one `charAt` per character, with no
`indexOf` jump and no byte table.

**Config.** Strict, `xmlns: true` (namespace resolution on every tag), and
`position: true` (`lib/parser.js:64-72`), so every character also bumps
`position`, `line`, and `column` (`sax.js:1215-1223`) to feed the caret-style
error excerpt (`lib/parser.js:25-60`).

**A swallowed error.** `onerror` rethrows unless the message contains
"Unexpected end" (`lib/parser.js:192-204`). A truncated file parses to a
partial tree and minifies without complaint.

## 2. Parse and tree build

**Memory model.** The tree is xast: plain JS objects with `type`, `name`,
`attributes` (a string-keyed object), and `children` arrays
(`lib/parser.js:140-152`). Every attribute value is a fresh JS string. No
parent pointers live on nodes; plugins that need parents rebuild a `Map`
(`lib/style.js:233-238`).

**Whitespace decided at parse time.** Text outside `textElems` is trimmed and
dropped if empty; text inside `text`, `tspan`, `title`, `pre` and friends is
kept verbatim (`lib/parser.js:164-186`, `plugins/_collections.js:112`).
Comments are trimmed (`lib/parser.js:124-131`).

**DOCTYPE entities** get a regex pass over the internal subset and are fed back
into sax (`lib/parser.js:62`, `:104-121`). Streaming stops at the parser: SAX
events exist only to build xast.

## 3. Transform

**The bus.** `invokePlugins` loops the plugin list; each plugin's `fn(ast,
params, info)` returns a visitor, and `visit` walks the whole tree with it
(`lib/svgo/plugins.js:21-32`). The preset is itself a plugin that recurses into
`invokePlugins` (`lib/svgo/plugins.js:40-70`). So 34 plugins means at least 34
full walks.

**More walks hide inside.** 9 of the preset's plugins call
`collectStylesheet`, which does its own full `visit` to build the parent map
and gather `<style>` rules (`lib/style.js:229-262`). `removeHiddenElems` runs a
whole extra walk eagerly before returning its visitor
(`plugins/removeHiddenElems.js:134-160`). My count is about 44 walks per pass
**(unverified: I counted call sites, not runtime walks)**.

**The walker.** Recursive, enter/exit callbacks per node type, `visitSkip` to
prune (`lib/util/visit.js:8-36`). Before descending into an element it checks
`parentNode.children.includes(node)` (`lib/util/visit.js:26`), a linear scan
per element, so a wide flat parent costs O(n²). Detaching is a `filter` that
copies the sibling array (`lib/xast.js:53-56`).

**Where the time goes.** `removeHiddenElems` (23%) and
`removeUselessStrokeAndFill` (13%) top the profile, and neither changes a byte
on the site (the ablation drops zero-delta plugins, `bench.ts:228`). Both call
`computeStyle` per element (`plugins/removeHiddenElems.js:142`, `:365`,
`plugins/removeUselessStrokeAndFill.js:59`, `:68`). `computeStyle` walks every
ancestor and, at each, re-runs `computeOwnStyle`, which loops all stylesheet
rules through css-select `matches` (`lib/style.js:136-170`, `:276-294`). No
memo, so cost is elements times depth times rules.

**Multipass.** `optimize` reparses and reruns the whole plugin list up to 10
times, stopping when the output stops shrinking (`lib/svgo.js:88`, `:95-127`).
It reparses from the printed string each pass (`lib/svgo.js:97`), so state
never carries over. The bench ran a single pass (the default).

**Ordering dependencies** are implicit in the array (`plugins/preset-default.js:39-74`).
The ones I could see in code:

- `convertShapeToPath` runs after `cleanupNumericValues` because it bails on
  `100%` and other units it can't compute (`plugins/convertShapeToPath.js:44-49`).
- `convertPathData` runs after `convertShapeToPath` and `collapseGroups`, so the
  shapes it gets are already paths, and before `mergePaths`, which concatenates
  their data (`plugins/preset-default.js:60-69`).
- `convertPathData` inlines `applyTransforms` before its own visit
  (`plugins/convertPathData.js:120-130`), so transforms fold into `d` before
  `convertTransform` sees what's left.
- `cleanupIds` runs early, before `removeUselessDefs` and `removeHiddenElems`
  can delete referencing nodes (`plugins/preset-default.js:50-58`).
- A parsed-path cache rides on the node as `path.pathJS` (`plugins/_path.js:34-37`,
  `:194`), so a later plugin reads an earlier one's numbers without reparsing.

**The spec table.** `plugins/_collections.js` encodes the SVG 1.1 content model:
per-element allowed children, attributes, defaults, and deprecated sets
(`plugins/_collections.js:419`, the `svg` entry at `:1776-1820`).
`removeUnknownsAndDefaults` flattens it into 3 Maps at module load
(`plugins/removeUnknownsAndDefaults.js:38-93`) and deletes unknown attributes and
any attribute equal to its default, unless the element has an `id` or a parent
style could make the default matter (`:186-219`).

**The id mangler.** `cleanupIds` collects ids and every reference (`url(#x)`,
`href="#x"`, SMIL `begin="x.end"`) in one walk (`plugins/cleanupIds.js:183-203`,
`lib/svgo/tools.js:10-12`, `:264-285`), then on root exit renames referenced ids
to `a`, `b`, ... `Z`, `aa` in first-reference order (`plugins/cleanupIds.js:16-69`,
`:94-122`, `:219-255`) and deletes every id nothing in the file references
(`:257-263`). It bails on any non-empty `<style>` or script (`:160-166`). Names
go out in Map insertion order, with no frequency sort.

## 4. Path data

The pipeline per `<path>`: `path2js` parses to commands
(`plugins/_path.js:32-44`), `convertToRelative` rewrites everything relative
(`plugins/convertPathData.js:186`, `:230`), `filters` applies the curve and
shorthand rewrites (`:188`, `:397`), `convertToMixed` picks absolute or relative
per segment (`:194-196`, `:954-1030`), and `js2path` prints (`:216`,
`plugins/_path.js:192-201`).

**Precision.** `floatPrecision` defaults to 3 (`plugins/convertPathData.js:86`).
`strongRound` rounds to 3 places, then tries 2 and keeps the shorter number if
the error stays under 10^-3 (`:1101-1114`). Relative coordinates carry the
rounding error forward so the absolute positions don't drift
(`:598-625`; the comment's example turns `l .25 3 .25 2` into `l .3 3 .2 2`).

**Relative vs absolute.** For each segment it rounds both forms, prints both
with `cleanupOutData`, and takes absolute only if strictly shorter
(`plugins/convertPathData.js:996-1023`). One guard keeps relative when absolute
saves exactly 1 byte that the relative form would get back by dropping a space
before a negative or `.5` (`:1009-1018`).

**Minimal separators** (`lib/path.js:269-296`):

- No space before the first argument, or before a negative number (the minus
  separates).
- No space before `.5` when the previous number wasn't an integer (`1.5.5`
  parses as 2 numbers).
- Arc flags lose their trailing space only with `noSpaceAfterFlags`, default
  off for compatibility with non-browser parsers (`lib/path.js:259-262`,
  `plugins/convertPathData.js:94`).

**Leading zeros.** `removeLeadingZero` slices `0.5` to `.5` and `-0.5` to
`-.5` off `Number.toString()` (`lib/svgo/tools.js:134-145`).

**Implicit commands.** The printer drops a repeated command letter, and folds
`M` followed by `L` into one `M` with more pairs (`lib/path.js:317-334`).

**Two separator implementations.** The length comparison uses
`cleanupOutData` (`lib/svgo/tools.js:78-118`); the output uses `stringifyArgs`
(`lib/path.js:269`). They agree today but nothing ties them together.

## 5. Print

**Decisions.** Always double quotes, escaping `& " < >` in values
(`lib/stringifier.js:41-42`, `:270-283`). Empty elements become `<x/>`
(`:201-210`). Attributes print in object insertion order (`:272`), so order is
whatever the source plus `sortAttrs` left. Pretty mode exists but stays off
by default (`:44`, `:83-92`).

Printing is recursive string concatenation (`lib/stringifier.js:106-132`,
`:251-262`).

**Parallelism.** None in the library: `optimize` is synchronous and
single-file. The CLI fans files out with `Promise.all` (`lib/svgo/coa.js:264`)
on one thread **(unverified that it never uses workers)**. Only the regression
suite uses worker pools (`test/regression/compare.js:23-25`).

## 6. Tests and correctness machinery

- **Plugin fixtures.** 381 `test/plugins/<plugin>.<n>.svg.txt` files, each
  `input @@@ expected @@@ params` (`test/plugins/_index.test.js:28-36`). Each
  runs twice and must match both times, which makes every fixture an
  idempotence check (`:37-50`).
- **Regression suite.** Downloads `svgo-test-suite.tar.gz`
  (`test/regression/extract.js:94`), optimizes each file, renders original and
  optimized in Playwright Chromium (`test/regression/compare.js:6`), and diffs
  pixels with pixelmatch, failing above 3 pixels for images 16 wide or less and
  4 otherwise (`test/regression/compare-worker.js:41-50`). 139 files sit on an
  expected-mismatch list (`test/regression/lists/expect-mismatch.txt`). The
  suite is the W3C SVG 1.1 test suite plus extras **(unverified: I didn't
  extract the tarball)**.

## 7. What svgo does to the site

**Raw wins brotli punishes.**

- `convertShapeToPath` off adds 326 raw and saves 52 brotli. It converts
  rects without `rx` (`plugins/convertShapeToPath.js:33-64`): on the site, 7 in
  the sprite, 5 in `serendipity.svg`, 1 in `bimi.svg` (probed with a script).
  `<rect width="480" height="480" fill="url(#a)"/>` becomes
  `<path fill="url(#a)" d="M0 0h480v480H0z"/>`. The sprite keeps 47 other
  rects, so the converted ones break a `<rect width="..." height="..." x=`
  run brotli was copying for a few bits and replace it with unique coordinate
  digits **(unverified: inferred, not traced in the brotli stream)**.
- `mergePaths` off adds 252 raw and saves 7 brotli. It concatenates sibling
  paths with identical attributes into one `d`
  (`plugins/mergePaths.js:117-157`), taking the sprite from 59 paths to 47. The
  dropped `"/><path fill="#fff" d="` repeats cost brotli almost nothing, and
  splicing each subpath onto a different neighbor breaks long matches between
  icons that repeat the same shapes **(unverified, same caveat)**.

**Ids are the biggest win, and part of it is a bug for this site.**
`cleanupIds` saves 1,108 raw and 291 brotli. But the sprite's 17 `<view
id="pin-...">` elements have no in-file reference, so svgo deletes their ids
(`plugins/cleanupIds.js:257-263`). `writing/colophon.html` links
`icons.d89aee66.svg#pin-garage`, `#pin-lwe` and `#pin-writing`, so svgo's
output breaks those links. That's 296 of the 1,108 raw bytes.

**A profile it breaks.** `removeDeprecatedAttrs` drops `version` from the root
`<svg>` because SVG 2 lists it as safe to remove
(`plugins/_collections.js:1811-1812`). In `bimi.svg` that's
` version="1.2"`, exactly the 14 B in the ablation, and BIMI's SVG Tiny PS
profile requires it **(unverified: from the BIMI spec, not checked here)**.

## What shave copies

- The path pipeline: parse, go relative, rewrite, choose absolute or relative
  per segment by printed length, print with the separator rules above. One
  separator function, used by both the chooser and the printer.
- `strongRound` with error carry, at precision 3, but compared against the
  site's coordinates (mostly 1 decimal, like `2.3` and `12.5`) so a no-op stays
  a no-op.
- The id collector's 3 reference forms, renaming in one walk. Rename by
  frequency and keep ids the site links to from outside the file.
- Default-attribute removal from a table, scoped to the 14 element names and
  36 attribute names the site uses.
- The fixture format and the run-twice idempotence check. The pixel diff
  regression is the right oracle for SVG; shave's `tasks/oracle/svg.ts` should
  render before and after, the way `compare.js` does.

## What shave skips

- sax and its per-character dispatch. A byte scanner with memchr for `<`
  covers the site (see [xml-quick-xml.md](xml-quick-xml.md)).
- The plugin bus. 34 walks plus 9 stylesheet walks for 13 small files is the
  cost; shave can do element-local rewrites in one walk, and the cross-element
  ones (ids, defs) in a second.
- Multipass. shave's rewrites should reach their fixed point in one pass, and
  the oracle can assert it.
- `computeStyle` and css-select. No `<style>` element exists, so the cascade
  is only attributes plus 22 identical `style="filter:drop-shadow(...)"`
  strings.
- `convertShapeToPath` and `mergePaths`, since they lose brotli bytes here, and
  `removeHiddenElems` and `removeUselessStrokeAndFill`, which cost 36% of the
  time and change nothing on the site.
- `removeDeprecatedAttrs` on the root, and any id deletion without a list of
  outside references.

## What the dialect lets shave drop

A census of the 13 files (`grep` over the built `.build/public` copies):

- Never appear: DOCTYPE, XML declaration, comments, CDATA, entities or
  character references, `<style>`, `<script>`, `<text>`, `<use>`,
  `<symbol>`, `xlink:`, `foreignObject`, single-quoted attributes, tabs, and
  exponent numbers. shave refuses each.
- Namespaces: only the default `xmlns` (13 times). Any prefixed name is a
  refusal.
- Elements: 14 names. `stop` 121, `rect` 100, `g` 86, `path` 82,
  `linearGradient` 43, `view` 17, `filter` 16, `feDropShadow` 16, `circle` 15,
  `svg` 13, `defs` 13, `ellipse` 6, `radialGradient` 3, `title` 1.
- Transforms: 21, only `translate(0 N)` and `rotate(+-45 16 16)`. Two forms to
  parse; anything else refuses.
- Inline styles: 22, all the same `filter:drop-shadow(...)` string. shave can
  pass it through byte-for-byte.
- Whitespace: none between elements. The 12 trailing newlines are the only
  whitespace to trim (the 12 B `trim_text` saved).
- Text: one `<title>aadhar.sh</title>` in `bimi.svg`, which must survive.

The inputs are already hand-tight: svgo's full preset takes 31,567 B to
28,757 B raw, 8,779 to 8,322 brotli. Put the 296 B of view ids back and the
safe svgo result is about 29,053 B raw, a 2,514 B (8%) cut. Ids, defaults, and
path data are nearly all of it.
