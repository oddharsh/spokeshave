# shave: design, from the lessons

shave minifies every text asset aadhar.sh serves (JS, CSS, HTML, JSON, SVG,
XML) with code written for this site and no other. It reads only the site's own
files, so each crate refuses what the site doesn't use, and a refusal fails the
run. This doc picks one design per layer from the four studies beside it:
[js-bench.md](js-bench.md), [js-lessons.md](js-lessons.md),
[nonjs-bench.md](nonjs-bench.md) and [nonjs-lessons.md](nonjs-lessons.md).
Written 2026-12-07; every number below comes from those files or from the
oracle run on the same day.

## Where the bytes and the time go

Two measurements set the order of work.

- **Bytes come from names, not from compression.** In JS, compression takes
  51 to 75% of every engine's time and takes 1.6 to 2.4% off the bytes;
  mangling takes 8.5 to 8.9% off. In CSS the site's class and custom-property
  mangler is worth 727 B brotli, 4x the 166 B spread between Lightning, esbuild
  and csso. In SVG, id cleanup is 291 of svgo's 457 B. Every one of these is a
  cross-file decision: which names does anything outside this file see?
- **Time is already small.** oxc does all 27 scripts in 9.45 ms and swc-next
  in 6.97 ms on one thread; the HTML port does 74 pages in about 12 ms; the
  JSON corpus parses in under 1.5 ms. Speed work pays only on HTML, and there
  the lesson is to copy less (below), not to add threads.

So shave's one genuinely new part is a **whole-site name table** that every
language shares, and the per-language minifiers stay small.

## The bar

What the site ships today, brotli q11, from the same corpus:

| Kind | shave now | Site ships | Note                                                                                                                                                    |
| ---- | --------- | ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| JS   | stub      | 95,016     | committed picks after the brotli renamer                                                                                                                |
| CSS  | 15,556    | 15,451     | with custom properties renamed; 105 B behind, which is the site's class mangler (both sides without the deploy banner; see the 2026-12-07 update below) |
| HTML | parity    | parity     | byte-identical to html-minify.ts on the twins; inline blocks and class names not yet shaved                                                             |
| JSON | 490,420   | 490,420    | already compact; the job is validate and copy                                                                                                           |
| SVG  | 8,705     | 8,779      | -74                                                                                                                                                     |
| XML  | 5,359     | 5,635      | -276, nearly all sitemap comments                                                                                                                       |

## Pipeline

Three phases, already built in `crates/shave`:

1. **Analyze**, in parallel, one file per rayon task: parse, check the dialect,
   and report the names the file defines and the names it references from
   outside.
2. **Merge**, sequential: build the whole-site name table (below). This is the
   only step that sees every file.
3. **Minify**, in parallel: each file prints with the merged table in hand.

Parallelism stays at one file per task. The largest file (search-index.json,
750 KB) validates in 640 us, so splitting inside a file buys nothing measurable
(js-lessons, "Parallelism").

## Cross-cutting rules

These came up in more than one study, so every crate follows them.

1. **Borrow, don't copy.** Tokens are `u32` ranges into the input, and an
   untouched span is written back as a slice. lol_html passes all 74 pages
   through in 2.2 ms this way, 10x faster than html5ever's tokenizer alone. The
   XML crate's one slow file (icons.svg, 220 us for 17 KB) allocates a String
   per attribute; that's the first fix this rule asks for.
2. **One function owns separators.** Each printer decides spaces, semicolons and
   quotes in one place, from a token-pair table (css-tree's shape), so two code
   paths can't disagree.
3. **Keep source order** unless an oracle approves the move: simd-json's key
   reordering cost +11,132 B brotli for identical values.
4. **Every transform is measured after brotli** and can be switched off. svgo's
   `convertShapeToPath` saves 326 B raw and costs 52 B brotli. The bench reports
   each transform's brotli delta, and a transform that doesn't pay is deleted.
5. **Every oracle has a planted-mutation control**, and every kind adds an
   idempotence check: minifying the output again changes nothing.

## The whole-site name table (`shave_names`, new)

One table, built in the merge phase, owns every name another file can see:

- CSS class names and custom properties, referenced from CSS, HTML `class`
  attributes and JS string literals. spokeshave's `src/classes.ts` already does
  this census across languages in TS; shave ports it.
- HTML and SVG ids, including the 16 sprite ids `writing/colophon.html` links in
  `icons.svg`. svgo's default `cleanupIds` deletes them; shave renames an id
  only when the table holds every reference.
- The 7 `window.Lens*` globals. Three hazards from the JS work: `lens.js` reads
  `window[t.island]` with keys from string literals, an HTML `id` becomes a
  `window` property, and the build's marker tripwire names them. The table
  renames one only if it can rewrite every one of those.

Names are assigned by reference count across the site, from an alphabet built
from the site's own output (lesson 1 in js-lessons), so the most-used name gets
the shortest spelling everywhere at once. A name the table can't fully account
for keeps its spelling; that's a refusal recorded in the report, never a guess.

## JS layers

From js-lessons, with the dialect cutting each one down. Size estimates come
from that doc and are estimates, not measurements.

- **Lexer** (about 1,200 lines): a 256-entry byte-class table, 16-byte tokens
  with no value, values decoded lazily, and parser-driven re-lex for `/` and
  `}`. No SIMD; memchr for strings and comments. Refuse JSX, TS, hashbang, HTML
  comments and legacy octal.
- **AST** (decision): an arena of enum nodes with a 16-byte `Expr`, as oxc and
  Bun do, plus a `u32` node id in each node so analysis results live in side
  tables keyed by id. That gets swc-next's main benefit (cheap per-node facts)
  without writing the parser against a flat table. The fact that would flip it:
  if the compressor ends up keeping more than about 3 per-node side tables,
  switch to swc-next's flat struct-of-arrays before the compressor grows.
- **Parser** (4,000 to 5,000 lines): about 30 `Expr`/`Stmt` variants. The
  dialect checker runs on the AST and refuses with, eval, Function, Proxy,
  getters and setters, classes, generators, labels, `arguments`, and block
  functions in scripts. The last one fails 2 site files (lens-tools.js:528,
  notepad.js:270), which get rewritten in the site; it's the Annex B trap behind
  site gotcha 121. `this` stays allowed, and no transform may turn a function
  that uses it into an arrow. The 19 fixtures in
  `crates/shave_ecma_dialect/tests/fixtures/` are this spec.
- **Scope** (800 to 1,200 lines): struct-of-arrays symbol tables with `u32` ids,
  built after parse, references resolved in one pass. No dynamic-scope path,
  because with and eval are refused. Top-level mangling is on: all 14 files
  that parse as classic scripts wrap their code and declare 0 top-level names
  (census, 2026-12-07). The 9 declared scripts containing `export` are refused
  until the site says how it serves them.
- **Printer** (1,500 to 2,000 lines): deferred semicolons, last-byte space
  checks, escape-counting quote choice, parens from a precedence level, and the
  shortest-candidate number printer. No source maps.
- **Mangler** (about 400 lines): oxc's slot liveness over the scope tree, names
  ranked by reference count, the site alphabet, and names picked before
  compression so inlining can count real lengths.
- **Compressor** (3,000 to 5,000 lines): analyze once, settle decisions to a
  fixed point, apply in one traversal (swc-next). Property reads are pure,
  except reads off null or undefined, which still throw; DOM reads like
  `offsetWidth` force layout, so "pure" means only that dropping an unused read
  can't change behavior. First passes: inline single-use `var` and functions
  (terser's `reduce_vars` model; one walk sees every use because nothing is
  dynamic), dead code, and esbuild's statement and `if` folds. Each pass ships
  only if it pays after brotli.

## Other kinds

- **CSS**: keep the crate. Next comes class and custom-property mangling through
  the name table, which closes the 677 B gap to what ships. Lightning's
  declaration reordering, which brotli likes on quiz and prose, gets measured
  as its own transform.
- **HTML**: keep the parity port as the base. 85% of what the build removes from
  HTML comes from inline CSS and JS plus the class mangler, so the next step
  wires `Options.inline` to shave's CSS and JS crates and the name table. Then
  rule 1: pass untouched spans through as slices.
- **JSON**: validate and copy. Keep the refusals (duplicate keys, lone
  surrogates); drop any printing work, since all 226 files are already compact.
- **SVG and XML**: keep. Never `convertShapeToPath` or `mergePaths` (they lose
  after brotli), never strip `version` from bimi.svg, and rename ids only
  through the name table.

## Order of work

1. `shave_names` plus the class and custom-property census, wired into CSS and
   HTML. This is the largest measured byte lever that doesn't wait on the JS
   parser.
2. HTML inline blocks through shave's CSS crate.
3. JS lexer, parser and dialect checker, checked by the 19 fixtures and a
   round-trip oracle: print(parse(x)) must pass the vm oracle on all 27 scripts.
4. JS scope, printer and mangler, then the `window.Lens*` rename through the
   name table. The target is 95,016 B.
5. Compressor passes, one at a time, each measured against the current best.

## Open

- How does the site serve the 9 declared scripts that contain `export`?
- Allocator: one `bumpalo` arena per file is a general-purpose crate, not
  another minifier's code. Use it, or write a 100-line arena?
- Timings in the studies were taken under load average 11 to 38. Rankings held
  across rounds; absolute numbers need a quiet rerun.

## Correction, 2026-12-07: what `shave_names` must copy from the site

Reading the site's two renamers (`tools/lib/mangle-custom-properties.ts`, 309
lines; `tools/lib/class-names.ts`, 147, over spokeshave's `src/classes.ts`,
1,810) changes two things above.

- **Names come in two tiers, never one site-wide ranking.** Tier 1: names a
  hashed shell file (luna.css, nav.js...) defines, ranked by uses inside the
  shell files only. Tier 2: every other name, placed by an FNV-1a hash of the
  name into the two-character space. One site-wide ranking re-minted 311 files
  for a one-line page edit on 2026-09-24 (site gotcha 35). Cache stability
  outranks a byte or two per page.
- **The input is the staged tree, Worker source included.** The Worker's `.ts`
  builds markup with class names, so it's a census input that shave's corpus
  doesn't list yet. `tasks/corpus.ts` has to add it.

Build order for `shave_names`:

1. Custom properties first. They're lexical (no JS dataflow), worth 272 B
   brotli, and the site's TS is a reference to diff against. Port
   `planNames`, `pruneUnread`, `applyMangle`, `assertNoDynamicPropertyNames`
   and `assertIntegrity`. The oracle is byte-identical output to the TS on the
   same inputs, plus the dangling-set invariant.
2. Classes wait for the JS parser and scope analysis. `classes.ts` traces class
   names through JS bindings using terser's scope analysis, and a lexical
   stand-in would have to reserve far more names.
3. Ids after classes, with the same tier scheme.

## Update, 2026-12-07: custom properties built

`shave_names` now renames CSS custom properties, a port of step 5c that matches
the TS byte for byte (its README has the checks and numbers), and the driver
runs it as a fourth phase when given the staged tree. Three things changed in
how the rest of this doc reads.

- **The CSS gap was mostly a banner.** Every shipped sheet starts with a
  `/*! minified at deploy ... */` line, about 42 B brotli each (376 B over 9), which the CSS
  oracle already strips and the old 15,827 figure didn't. Without it, over the 9
  sheets in brotli q11: Lightning 16,554, shave 16,504; after custom properties
  the site 15,646 and shave 15,556; the shipped sheets, after class names too,
  15,451. Classes are the last 105 B.
- **The HTML corpus is already renamed.** The build writes the `.src.html`
  twins after steps 5c and 5e, so they hold short custom-property names
  (`about.src.html`: 162 short `var()` names, 0 long). The HTML port's parity is
  still sound, since both sides got the same input, but HTML byte figures
  measure a pre-mangled source, and HTML can't join the names phase until
  `tasks/corpus.ts` finds a pre-rename source for pages.
- **The JS stub refuses.** It returned its input as a success, which handed the
  names phase readable JS with comments; one comment in nav.js looks like a
  dynamic `setProperty` and failed the run. It now returns an error, so the 27
  scripts show as failed in the driver and in `tasks/oracle.ts js` until the
  parser lands. Their earlier oracle pass was the identity, which proves nothing.

Also found: the site's renamer reads a BEM selector such as `.tab--active:hover`
as a definition of `--active` and would rename the class. No name in today's
192-name map occurs glued to a bigger identifier, so nothing ships broken; the
port keeps the behavior so the differential stays exact, and a test pins it.
