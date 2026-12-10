# Lessons for shave from the non-JS engines

What shave's CSS, HTML, JSON and SVG/XML crates should take from the engines
studied in the sibling docs, what they should leave, and where output bytes
actually come from. Numbers are from [nonjs-bench.md](nonjs-bench.md) (measured
2026-12-07 on the site corpus); code claims cite the per-engine docs, which
carry the `path:line` evidence. Claims I didn't check in code carry
**(unverified)**.

## The budget, before any design

Summed over the whole corpus, the non-JS work is small and lopsided:

| Kind            | Input       | Fastest full minify measured  | Brotli saved by the best engine           |
| --------------- | ----------- | ----------------------------- | ----------------------------------------- |
| HTML (74 pages) | 4,718,065 B | site html-minify.ts, 28.7 ms  | 24,303 B from the HTML layer alone (2.2%) |
| JSON (226)      | 1,872,666 B | sonic-rs parse+print, 1.48 ms | 0 B: every file is already compact        |
| CSS (9)         | 131,923 B   | Lightning, 1.9 ms             | 19,728 B (54%)                            |
| SVG (13)        | 31,567 B    | svgo, 9.8 ms                  | 457 B (5.2%)                              |
| XML (5)         | 41,380 B    | quick-xml round-trip, 0.07 ms | 0 B from whitespace                       |

So HTML is where speed work pays, CSS and inline blocks are where bytes are,
and JSON and XML are validators that should cost almost nothing.

## Cross-cutting lessons

1. **Borrow ranges into the input; write untouched spans back as slices.**
   lol_html does this and passes all 74 pages through byte-identical in 2.2 ms
   (2.1 GB/s), 10x faster than html5ever's tokenizer alone (22.6 ms). Its tag
   scanner runs the same grammar as the full lexer with empty actions
   ([html-lol-html.md](html-lol-html.md)). cssparser allocates only on an
   escape, and the site's CSS has 0 backslashes
   ([css-lightningcss.md](css-lightningcss.md)). in serde_json only 115 of the
   corpus's 22,521 strings and 32,575 keys need a copy ([json-serde-json.md](json-serde-json.md)).
2. **One function owns every separator decision.** css-tree's token-pair table
   is the cleanest shape ([css-csso.md](css-csso.md)); Lightning scatters the
   decision and leaks bytes (below). svgo has two path separator functions that
   don't agree by construction ([xml-svgo.md](xml-svgo.md)).
3. **Keep source order unless an oracle approves the move.** Order is a byte
   lever under brotli: simd-json's hash map scrambles keys in the 10 files with
   an object over 32 keys and costs +11,132 B brotli for identical values
   ([json-simd-json.md](json-simd-json.md)). Lightning's shorthand handlers
   reorder declarations as a side effect ([css-lightningcss.md](css-lightningcss.md)).
4. **Measure bytes after brotli, per transform.** Raw-byte wins can lose:
   svgo's `convertShapeToPath` saves 326 B raw and costs 52 B brotli;
   `mergePaths` saves 252 raw and costs 7 brotli. Why brotli punishes them is
   **(unverified)**; the ablation numbers are measured.
5. **Mangling beats minification on bytes, and it's cross-file.** The shipped
   CSS (Lightning plus the site's class and custom-property mangler) is 15,827 B
   brotli against Lightning's 16,554: the mangler is worth 727 B, 4x the 166 B
   spread between Lightning, esbuild and csso. In SVG, `cleanupIds` is 291 of
   svgo's 457 B. Both need a whole-site view of which names are referenced from
   outside a file.
6. **Every check gets a control.** The timer saw a planted 2x (serde_json run
   twice: 2.29x; Bun JSON run twice: 1.83x; median of 3 rounds). The site's minifier test uses a
   planted mutation; lol_html checks its tokenizer mode switches against
   html5ever. shave's oracles already follow this; keep it per kind.

## CSS

**Copy.** esbuild's flat token array of ranges (12 B a token) with whitespace
stored as flags on neighbors, so the printer's space rule is one lookup
([css-esbuild.md](css-esbuild.md)). esbuild's comma rule: no space either side
of a comma outside custom properties. Numbers kept as text, edited as strings
(esbuild, csso), instead of Lightning's `f32` round-trip. Shorthand collapse in
place, where the last longhand was (esbuild), so source order holds. css-tree's
4-byte packed tokens plus a precomputed bracket-match array for O(1) block
skips.

**Skip.** Lightning's full typed value model for every property: parse is 1.31
of its 2.08 ms, and most of the type machinery serves targets and prefixing the
site never asks for. csso's restructure pass, unless an oracle proves each
merge; csso's compress phase, which holds it, is 73% of csso's time (9.0 of 12.3 ms), and it rewrote
`inset:0 auto auto 0` into the longer `inset:auto;top:0;left:0`. esbuild's
oklch-to-hex rewrite: it rounds to 8 bits a channel and accepts colors within
half a step outside sRGB, so it's lossy ([css-esbuild.md](css-esbuild.md)).

**Dialect drops.** Escapes, `@import`, vendor prefixes and downleveling
(the site ships modern syntax on purpose). `@custom-media` resolution is the
one transform the site needs that esbuild and csso don't do; both keep the
`(--name)` queries, which no browser parses.

**Where the bytes are.** Input 36,282 B brotli; Lightning 16,554; esbuild
16,642; csso 16,476; shipped 15,827. Past what all three engines agree on, the
levers are: the mangler (727 B), csso-style rule merging (csso ends 78 B under
Lightning and cuts 518 rule blocks to 494), and separators Lightning leaves in: 75 `, ` runs
inside `var()`-bearing values (it prints every whitespace token as one space)
and 30 `@media (` plus 12 `) and (` that esbuild prints as `@media(` and
`)and (`. Those separators are about 120 B raw; their brotli value is
**(unverified)**, probably tens of bytes.

## HTML

**Copy.** The site's own minifier's design: one pass, a stack of open
elements, the end tag held until the next token decides whether it can be
omitted, and a counter for whitespace-sensitive ancestors
([html-site-minifier.md](html-site-minifier.md)). It runs in Bun at 28.7 ms
against minify-html's 31.8 ms in Rust, and the two agree on 73 of 74 pages
(the 74th is the `hidden="until-found"` page minify-html breaks). Pair it with
lol_html's memchr-shaped states and range output: a Rust port of the site's
design with lol_html's lexer should land between lol_html's 2.2 ms
passthrough and its 10.9 ms full-handler run **(unverified: an estimate, not a
measurement)**. From minify-html, copy the whitespace model as three flags per
parent and the `followed_by` plus `is_last` omission table
([html-minify-html.md](html-minify-html.md)).

**Skip.** html5ever's tree builder and RcDom: 31.6 ms to build a tree shave
doesn't need, with `Rc<RefCell>` nodes. minify-html's copying of every
attribute name and value into a fresh `Vec`. Its inline CSS/JS path: it adds 60 ms over 74 pages and
ships its own pinned Oxc and Lightning, where shave has
its own crates.

**Dialect drops.** The tree-construction algorithm entirely (adoption agency,
foster parenting, implied tags); character-reference edge cases beyond the
site's set; `<plaintext>`, `<xmp>`, templates in `{{ }}` or `<% %>`; encoding
sniffing (UTF-8 only). Keep the one parser fact that can't be dropped: after
`script`, `style`, `title` and `textarea`, a `<` means nothing until the
matching end tag.

**Where the bytes are.** The HTML layer is a small share. Input 1,086,178 B
brotli; HTML-only minify 1,061,875 (-24,303); minify-html with its inline CSS
and JS 1,017,333 (-44,542 more); shipped 923,646. Of the 162,532 B the build
removes, 15% comes from HTML structure and 85% from inline `<style>` and
`<script>` blocks plus the site's mangler. shave's HTML crate should be fast and
exact, and hand inline blocks to the CSS and JS crates.

## JSON

**Copy.** Validate and copy. All 226 files equal `JSON.stringify(JSON.parse(x))`,
so the job is to prove that and emit the input: one padded copy then unchecked
inner loops (sonic-rs: 0.65 ms parse into a tree, faster than its own
bounds-checked validator at 0.98), and a scalar whitespace probe before any
SIMD ([json-sonic-rs.md](json-sonic-rs.md)). If shave ever prints, take Bun's
output rules exactly: JSC's escape set, numbers in the ECMAScript `zmij`
window, integer-like keys first ([json-bun-jsc.md](json-bun-jsc.md)).

**Skip.** Any hash map for objects (simd-json's halfbrown switches to a seeded
hashbrown above 32 keys, so its order can probably differ between runs). serde's
generic `Deserializer` machinery. simd-json's two-stage tape for a corpus this
small: copying all 1.87 MB takes 0.06 ms, so the parse cost is in stage 2.

**Dialect drops.** Whitespace (0 in the corpus), scientific notation (0),
integers past 30,796,029, surrogate repair. Refuse any of them and let the
oracle flag it.

**Where the bytes are.** Nowhere in the minifier: compact printing saves 0 B
on this corpus. JSON bytes live in schema and key choice upstream of shave.

## SVG and XML

**Copy.** svgo's path printer: strongRound with error carry, absolute vs
relative picked by printed length, and one separator rule (svgo's two must be
merged into one) ([xml-svgo.md](xml-svgo.md)). quick-xml's tokenizer: a
memchr per context, events carrying borrowed slices, and raw passthrough so a
file where no rule fires round-trips byte-identical (it does on all 18 files)
([xml-quick-xml.md](xml-quick-xml.md)).

**Skip.** svgo's plugin pipeline as a shape: 34 full-tree visits make up 85%
of its layered time (9.19 of 10.83 ms), and the two most expensive, `removeHiddenElems`
(23%) and `removeUselessStrokeAndFill` (13%), change 0 bytes on the corpus
because they recompute style at every ancestor. A single walk with the few
rules that pay is enough. Skip `convertShapeToPath` and `mergePaths`, which
lose under brotli.

**Dialect drops.** Text, foreign namespaces, CSS in `<style>` beyond what the
site writes, DOCTYPE, `enable-background`; see the svgo doc for the list read
off the 13 files.

**Correctness traps found.** svgo's default `cleanupIds` deletes the 17
`<view id="pin-...">` ids in the icon sprite, which
`writing/colophon.html` links as `icons.d89aee66.svg#pin-garage`; 296 of its
1,108 raw bytes come from breaking those links. `removeDeprecatedAttrs` strips
`version="1.2"` from `bimi.svg`, which BIMI's SVG Tiny PS profile expects
**(unverified: the BIMI requirement)**. shave's id rule needs the list of ids
referenced from other files.

**Where the bytes are.** SVG: 457 B brotli in total, 291 of it ids. XML: the
feeds and sitemaps have no inter-element whitespace, so the only wins are
dropping the 672 B of comments in `sitemap.xml` and printing the 15 `&apos;`
in text as `'` (75 B raw).

## What I couldn't study

- The site's 200,000-case HTML differential fuzz isn't in the tree, so it
  wasn't rerun; html5lib-tests submodules are empty in both clones.
- How esbuild's 7.0 ms CSS time splits between Go and its stdio IPC with the
  Bun process.
- cssparser's css-parsing-tests JSON isn't shipped in the crate.
- WebKit's and Bun's JSON test suites (outside the sparse checkout).
- Why brotli prefers svgo's output with `convertShapeToPath` off.
