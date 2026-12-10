# JS minifier architecture: cross-engine comparison and lessons for shave

Written 2026-12-07 from the 6 engine studies beside this file. Each study pins
its source (oxc `crates_v0.161.0`, swc-next `d6ede62ac93d`, SWC 1.x
`0d9e9a7e2595`, terser `bd270d079070`, esbuild `f6058f8364fe`, Bun
`547abca5136a`) and cites `path:line` for every claim. Citations here are
repeated from those files; open the engine file for the context. Speed lives
in [js-bench.md](js-bench.md), which this file doesn't cover.

Two facts about the sources change how to read them:

- Bun's minifier is no longer Zig. Main has 0 `.zig` files; the parser,
  printer and renamer are Rust in `src/ast`, `src/js_parser` and
  `src/js_printer`, an esbuild port by way of the old Zig (42 "from esbuild"
  comments, Zig leftovers like `src/js_printer/lib.rs:1552`). Treat Bun as a
  second, Rust-shaped reading of esbuild.
- swc-next is a rewrite with a different core idea from SWC 1.x (flat AST,
  one analysis), so the two get separate files.

The dialect, as measured 2026-12-07 over the site's 27 client scripts: 0
`with`, `eval`, `Function()`, `Proxy`, getters, setters, classes, generators
or labels; `arguments` 2x, `this` 4x; 1,294 `var` declarations; 343 dynamic
`a[b]` reads; 7 `window.Lens*` names crossing files. The scripts load as
classic `defer` scripts (`nav.js` on 46 pages, `quiz.js` on 38, one module,
`.webmcp/bridge.js`), so a top-level `var` is a global another script can read.

## Comparison by layer

### Lexer

| Engine   | Dispatch                                       | Token                                                               | Regex vs `/`                                                      | Template `}`                         | Fast paths                                                                  |
| -------- | ---------------------------------------------- | ------------------------------------------------------------------- | ----------------------------------------------------------------- | ------------------------------------ | --------------------------------------------------------------------------- |
| oxc      | byte table                                     | 16 B `u128`, no value; escaped values in a side map keyed by offset | parser asks for re-lex (`cursor.rs:301-312`)                      | parser asks                          | SIMD crate exists but the parser's lexer doesn't use the standalone one     |
| swc-next | 256-entry class table                          | 16 B, no value (`token.rs:528-560`)                                 | parser asks (`parser.rs:10040`)                                   | parser asks                          | `memchr` for strings, templates, comments; per-arch ident cache (662 lines) |
| SWC 1.x  | 256-entry fn table (`table.rs:23-62`)          | 1-byte kind + side-slot payload                                     | parser asks (`expr.rs:3330-3341`)                                 | parser asks (`state.rs:455-461`)     | per-first-letter keyword matchers                                           |
| terser   | `Set` per char class                           | eager decoded object                                                | previous-token flag (`lib/parse.js:405-409`) plus 1 forced re-lex | brace stack (`lib/parse.js:658-676`) | none                                                                        |
| esbuild  | `switch` on rune, `step()` per rune            | kind + lazily decoded text                                          | parser calls `ScanRegExp`                                         | parser rescans                       | ASCII fast path in strings                                                  |
| Bun      | one `match` on first byte (`lexer.rs:192-207`) | ordered `u8` enum, range compares (`lexer_tables.rs:134-147`)       | parser asks                                                       | parser asks                          | SIMD only for comments and 4 KB+ strings                                    |

Five of 6 engines let the parser decide regex vs division. Terser alone
guesses from the previous token, and it still needs a forced re-lex.

### Parser and AST memory

| Engine   | Memory                                                 | Node size                                                                                                | Spans            | Comments                                                                                        |
| -------- | ------------------------------------------------------ | -------------------------------------------------------------------------------------------------------- | ---------------- | ----------------------------------------------------------------------------------------------- |
| oxc      | arena, boxed enum variants                             | 16 B per enum, `size_of` asserts (`oxc_ast/src/lib.rs:108-124`)                                          | `u32` start/end  | off-tree list with `attached_to`, `@__PURE__` becomes a bool on the call (`comment.rs:184-221`) |
| swc-next | flat struct-of-arrays node table, `u32` handles        | 18 B per node, asserted (`assert_layout.rs:7-23`)                                                        | `(u32, u32)`     | one sorted array, `/*!` found by text at print time                                             |
| SWC 1.x  | `Box` per node                                         | asserts commented out (`expr.rs:174`)                                                                    | 8 B `u32` pair   | `CommentsBuffer` with checkpoints; `@__PURE__` recovered later by a 353-line `info_marker`      |
| terser   | GC objects, class per node (`lib/ast.js`, 3,529 lines) | n/a                                                                                                      | token objects    | attached to tokens; `/*!` rule `lib/output.js:182-188`                                          |
| esbuild  | interface + pointer structs                            | n/a                                                                                                      | `u32` start only | collected for legal comments                                                                    |
| Bun      | 3-layer allocator stack                                | 16 B `Expr`, asserted (`expr.rs:1402-1404`) with a packed 4-byte-aligned thin pointer (`nodes.rs:28-33`) | `u32` start      | as esbuild                                                                                      |

Every engine parses in one pass. The work after that splits: esbuild and Bun
bind and simplify in one more visit; oxc, swc-next and SWC run separate
semantic and compress phases; terser recomputes scope inside every compress
pass.

### Scope analysis

| Engine   | When                               | Symbol table                                                                                                | Stays correct under mutation by                                                                                                                                                |
| -------- | ---------------------------------- | ----------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| oxc      | separate pass                      | struct-of-arrays, `NonMaxU32` ids, references resolved at the end by walking parents (`builder.rs:736-785`) | incremental `PassChanges` journal plus 3 debug guards (`compression_pass.rs:76-140`, `299-347`), about 600 lines; rebuilds before mangling (`oxc_minifier/src/lib.rs:180-186`) |
| swc-next | separate pass                      | `Copy` records in id-indexed vecs, CSR use index                                                            | never mutated during analysis: decide first, then apply once                                                                                                                   |
| SWC 1.x  | resolver pass, then analyzer       | no ids: `(Atom, SyntaxContext)` with global `Mark` tables behind a `Mutex` (`hygiene.rs:319-323`)           | re-analyze every pass (`compress/mod.rs:182`); inlining re-marks every copy (`inline.rs:889-900`)                                                                              |
| terser   | per pass                           | `SymbolDef` objects on nodes                                                                                | rebuild from scratch each pass (`lib/compress/index.js:446-471`), hand-patched within a pass (`lib/compress/inline.js:247-273`)                                                |
| esbuild  | declare in parse, resolve in visit | flat `[]Symbol`, `Ref{u32,u32}`                                                                             | `recordUsage` / `ignoreUsage` counters (`js_parser.go:1727-1766`), which its own comment calls an estimate (`ast.go:545-550`)                                                  |
| Bun      | as esbuild                         | array of structs, `Symbol` asserted at 48 B (`symbol.rs:166`)                                               | as esbuild (`p.rs:6355-6371`)                                                                                                                                                  |

Cost of `with` and direct `eval` support: swc-next 97 lines (`dynamic.rs`)
plus checks; terser about 25 `pinned()` checks; esbuild about 150 lines of
pinning (estimate); Bun 37 sites; SWC 45 check sites; oxc 272 lines that
mention eval and no `with` support at all (`ASSUMPTIONS.md:33-67`).

### Compressor

| Engine   | Pass structure                                                                                                                                                                                   | Inlining rule                                                                                                                                                                                                | Property reads                                                                 |
| -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------ |
| oxc      | one bottom-up traversal per pass, rules by node kind in `exit_expression` (`peephole/mod.rs:535-668`), capped fixed point (`compressor.rs:106-142`), 2 passes on most libraries (`minsize.snap`) | single-use plus a 3-byte-string / small-int rule (`symbol_value.rs:132-146`)                                                                                                                                 | configurable; `None` mode ignores null/undefined throws (`expressions.rs:481`) |
| swc-next | one analysis that iterates decisions to a fixed point, then one apply traversal keyed by `NodeId` (`reduce.rs:1-8`, `compress.rs:480-530`)                                                       | `uses*cost > uses*name + name + cost + 2` with post-mangle name lengths (`reduce.rs:1248-1258`)                                                                                                              | always impure (`effects.rs:104`)                                               |
| SWC 1.x  | pure + optimizer visitors looped until no `changed` flag, panic at 200 (`compress/mod.rs:105-143`); `changed` set by hand at 340 sites                                                           | single-use plus cost model (`inline.rs:397-409`, `547-592`)                                                                                                                                                  | terser options                                                                 |
| terser   | `passes` loop (default 1), stops early when node count stops shrinking (`lib/compress/index.js:460-471`)                                                                                         | `reduce_vars` fixed/single_use (`reduce-vars.js:117-210`, `735-773`) plus size model (`inline.js:297-313`)                                                                                                   | 3 `pure_getters` modes, 9 `unsafe_*` switches                                  |
| esbuild  | one visit, no fixed point, by design (`CHANGELOG-2021.md:102-106`)                                                                                                                               | single-use `let`/`const` only; skips `var` (`js_parser.go:9231-9235`)                                                                                                                                        | `EDot` impure unless listed                                                    |
| Bun      | one visit, flag-gated                                                                                                                                                                            | as esbuild, refuses `var` (`visit/mod.rs:1945-1951`); `if` to `&&` and return folding still TODO (`visit_stmt.rs:1935`, `visit/mod.rs:2129`); statement merges only when bundling (`parse_entry.rs:318-320`) | as esbuild                                                                     |

### Mangler

All 6 engines do the same 3 things: per-scope numbering so sibling scopes
reuse names, a skip for names captured from outer scopes, and an alphabet
sorted by character frequency in the output. They differ in how they order
names and how much they can reuse at depth:

| Engine   | Reuse model                                                                                                                                          | Hot names get short names?                     | Logic size                                    |
| -------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------- | --------------------------------------------- |
| oxc      | liveness `BitSet` per slot over all scopes; lowest free slot, pre-order; marks from use scope up to binding scope (`oxc_mangler/src/lib.rs:620-898`) | yes, then source order within a length bucket  | about 400 lines for the dialect               |
| swc-next | slot coloring, names planned before compression                                                                                                      | yes                                            | 630 lines, about 300 without Annex B and eval |
| SWC 1.x  | per-scope counter plus parent-linked `ReverseMap` (`rename/analyzer/scope.rs:284-420`)                                                               | no, declaration order                          | about 650 lines                               |
| terser   | per-scope counter skipping `enclosed` (`lib/scope.js:741-775`)                                                                                       | no, declaration order (`lib/scope.js:880-939`) | about 40 lines core                           |
| esbuild  | nested scope starts at parent's next slot; siblings reuse (`renamer.go:344-382`)                                                                     | yes, slots sorted by use count                 | about 400 lines                               |
| Bun      | esbuild's, ported nearly line for line (`js_parser/lib.rs:624-727`, `renamer.rs:411-478`)                                                            | yes                                            | about 500 lines                               |

esbuild's and Bun's slots block names of outer variables an inner scope never
touches. oxc's liveness bitsets don't, so oxc can reuse more at depth.

### Printer

Every engine writes into a growable byte buffer (terser into a `Rope` of JS
strings) and uses the same 3 lazy tricks: a deferred semicolon, a space
inserted only when the last byte and next byte would glue into one token, and
quote choice by counting escapes. They differ on parens and numbers:

- Parens: oxc, esbuild and Bun parenthesize on the way out from a precedence
  level plus a small context bitset. SWC 1.x runs a separate 2,283-line
  `fixer` pass over the tree first.
- Numbers: oxc (`number_literal.rs:8-70`), SWC (`number.rs:221-287`, 67 lines),
  terser (`make_num`, `lib/output.js:2507-2528`) and esbuild all try several
  candidate spellings and keep the shortest. Bun prints integers with `itoa`,
  special-cases only `1e4` through `1e9`, and hands every other float to Rust
  `Display` (`js_printer/lib.rs:2494-2520`), so it never emits exponent form
  past `1e9` or below 1.

### Parallelism and caches

Nothing worth copying. swc-next has none; SWC's intra-file `maybe_par` never
fires below `cpus * 8` siblings; esbuild and Bun parallelize per file in the
bundler. For 27 scripts, a per-file thread pool (or none) is the whole design.

### Correctness machinery

| Engine   | Executes output?                                                  | Idempotency                | Fuzzing                                                                     | Size tracking                   |
| -------- | ----------------------------------------------------------------- | -------------------------- | --------------------------------------------------------------------------- | ------------------------------- |
| oxc      | only an unmangled Node run                                        | yes (`driver.rs:133-149`)  | no                                                                          | `minsize.snap` with pass counts |
| swc-next | no; 15% exact match on reused fixtures                            | re-minify stability        | no                                                                          | no                              |
| SWC 1.x  | yes, Node stdout diff (`tests/exec.rs:163-195`)                   | no                         | yes, but only checks the output doesn't throw (`fuzz_targets/bug.rs:75-87`) | `tests/size.rs`                 |
| terser   | yes, `expect_stdout` plus `reminify` (`test/compress.js:466-496`) | via reminify               | `ufuzz` with `log_suspects` bisection (`test/ufuzz.js:1032-1080`)           | no                              |
| esbuild  | runs uglify/terser corpora, test262                               | test262 reprint must match | no                                                                          | no                              |
| Bun      | `run: { stdout }` bundler tests                                   | no                         | no                                                                          | no                              |

## Lessons for shave

The top 5 first, then every layer.

### 1. Copy the mangler from oxc, and plan names before compressing

The mangler is where the engines agree most and where the bytes are cheapest.
oxc's liveness-bitset coloring is the best reuse model of the 6 and fits in
about 400 lines once eval, keep_names, CommonJS and private members are gone
(`oxc_mangler/src/lib.rs:620-898`). Two cheap upgrades on top: rank slots by
reference count including declarations (terser and SWC don't rank at all), and
compute the character alphabet from the site's own output instead of oxc's
fixed string (`base54.rs:30`); terser and SWC both compute one per file
(`lib/scope.js:1015-1092`, `base54.rs:202-266`). Then follow swc-next and
pick names before compressing, so the inliner's cost formula can use real
name lengths (`reduce.rs:1248-1258`).

Dialect: 1 name namespace instead of esbuild's 4 (no labels, private names or
JSX), and no eval-driven preserve logic. Top level is the one real decision:
the scripts are classic `defer` scripts, so top-level `var`s stay unmangled
unless shave proves a name is never read by another file or wraps the file.
The 7 `window.Lens*` names are property accesses and safe either way.

### 2. Inline single-use `var`, which esbuild and Bun can't

esbuild and Bun both skip `var` in single-use substitution, because hoisted
uses may not have been visited yet (`js_parser.go:9231-9235`,
`visit/mod.rs:1945-1951`). The site has 1,294 `var` declarations, so that
limit lands on most of shave's input. terser's `reduce_vars` is the model that
handles `var`: a def's value is unknown, a node, or a lazy thunk; a branch
stack tracks assigned-before-read; single-use means one reference at the same
loop depth (`reduce-vars.js:117-210`, `735-773`, 864 lines of JS). With no
`eval` or `with`, every use is visible after one full walk of the function,
so shave can run the sweep after the walk. Budget 150 to 200 lines for the
sweep and about 500 for a Rust `reduce_vars` with bitset branch stacks
(estimate). Keep terser's `arguments` rule: a function that reads `arguments`
keeps its params unfixed and uninlined (`reduce-vars.js:125-130`).

### 3. Analyze once, decide to a fixed point, apply once

Three designs exist for keeping scope facts true while the tree changes:
rebuild every pass (terser, SWC), patch counters by hand (esbuild, Bun, oxc's
journal), or never mutate during analysis (swc-next). The hand-patched
counters drift; esbuild's own comment calls them an estimate (`ast.go:545-550`),
and oxc spends about 600 lines plus 3 debug guards keeping its journal honest.
swc-next's shape iterates the decisions (unused chains, inlined constants,
dead branches) inside the analysis, then applies them in one bottom-up
traversal keyed by node id (`reduce.rs:1-8`, `compress.rs:480-530`). A second
run finds nothing, which doubles as an idempotency test.

For 27 small files, the fallback is also cheap: rebuild scoping after each
pass (microseconds per file, can't go stale). Either way, skip the journal.
If shave keeps a pass loop, derive "changed" from a node count or output hash
(terser's `lib/compress/index.js:460-471`) rather than SWC's 340 hand-set
flags, and assert a pass cap the way SWC panics at 200.

### 4. Write the world down once: no getters means property reads are pure

The engines spend real code on not knowing the world: terser has 3
`pure_getters` modes and 9 `unsafe_*` switches; swc-next treats every member
read as a side effect (`effects.rs:104`); esbuild treats `EDot` as impure
unless listed. The dialect has 0 getters, setters and `Proxy`, so one fixed
rule is sound: reading a property has no side effect unless the object may be
`null` or `undefined`. Keep that nullish check, which oxc's `None` mode drops
(`expressions.rs:481`), since the 343 `a[b]` reads still throw on a nullish
`a`. Every assumption goes in the crate README's unsafe-assumptions list, the
way oxc keeps `ASSUMPTIONS.md` and SWC keeps `AGENTS.md:17-54`, and each one
is backed by a refusal check that fails the run. That deletes roughly 400
lines of option plumbing compared with terser.

### 5. Prove meaning by running the output, then add what nobody has

Only SWC 1.x and terser execute minified output on every fixture
(`tests/exec.rs:163-195`, `test/compress.js:466-496`); swc-next checks only
text match (15%), and SWC's fuzzer checks only that output doesn't throw. The
cheap stack for shave: fixtures of input and hand-kept output, a
`minify(minify(x)) == minify(x)` property check (oxc `driver.rs:133-149`),
the corpus oracle in `tasks/oracle.ts` that runs the real site scripts, a
per-script byte snapshot with pass counts (oxc `minsize.snap`), and terser's
`log_suspects` bisection to name the guilty transform when the oracle fails
(`test/ufuzz.js:1032-1080`). The terser and uglify `expect_stdout` cases that
fit the dialect are free miscompile coverage.

### Lexer

- Copy: a 256-entry byte class table over `&[u8]`, a 16-byte token with no
  value, and lazy decoding into a side map keyed by offset (oxc
  `lexer/token.rs:9-54`, `lexer/mod.rs:132-138`). Site scripts are mostly
  ASCII without escapes, so nearly every token is a span.
- Copy: parser-driven re-lex for `/` and `}`, about 100 to 130 lines with no
  heuristic (oxc `cursor.rs:301-312`).
- Skip: SIMD. oxc's standalone SIMD lexer and `oxc_simd` are about 20,000
  lines, and swc-next's ident cache is 662. `memchr` for strings and comments
  covers 27 small files.
- Dialect drops: JSX, TS, hashbang, HTML comments, legacy octal. Refuse each.
  Expect about 1,200 lines total against oxc's 15,997 or esbuild's 3,047.

### Parser and AST

- Copy: an arena (one `bumpalo` per file) with a 16-byte `Expr`, enforced by
  a `size_of` assert in a test (oxc `lib.rs:108-124`, Bun `expr.rs:1402-1404`).
  SWC's per-node `Box` made its asserts unenforceable (`expr.rs:174`).
- Consider swc-next's flat struct-of-arrays table instead, because lesson 3's
  node-id-keyed bitsets and side tables are cheap only with stable `u32` ids.
  This is the one AST decision shave should make before writing the parser.
- Copy: comments off-tree in one sorted list, `/*!` kept, `@__PURE__` turned
  into a call flag at parse time (oxc `comment.rs:184-221`).
- Skip: Bun's 3-allocator stack (about 1,400 lines) and every generated AST
  (oxc 67,639 generated lines, swc-next about 83,000).
- Dialect drops: classes, generators, getters, setters, labels, `with`, TS,
  JSX. Expect about 30 `Expr`/`Stmt` variants against Bun's 54/38, roughly
  1,500 lines of AST and 4,000 to 5,000 of parser (estimates from the oxc and
  swc-next studies).

### Scope analysis

- Copy: struct-of-arrays tables with `u32` newtype ids, built after parse,
  with all references resolved in a final pass by walking parents (oxc
  `builder.rs:736-785`). Hoisting of 1,294 `var`s and forward references fall
  out for free.
- Copy: SWC's `VarUsageInfoFlags` (`program_data.rs:50-112`) as the checklist
  of facts the optimizer needs per symbol.
- Skip: SWC's hygiene marks (resolver plus analyzer, about 5,600 lines, about
  800 in shave's shape), oxc's incremental journal (about 600), and per-scope
  string hash maps (intern names to `u32` first).
- Dialect drops: every `with`/`eval` path listed in the comparison, replaced
  by one parse-time refusal; the class table; most Annex B. Keep a per-function
  flag for `arguments` (2x) and `this` (4x), about 20 lines.

### Compressor

- Copy: one bottom-up traversal with rules dispatched by node kind (oxc
  `peephole/mod.rs:535-668`), esbuild's size-guarded fold list and
  `mangleStmts` catalog, and oxc's 15-line small-value inline rule
  (`symbol_value.rs:132-146`).
- Build what Bun lacks and esbuild has: `if` to `&&`/ternary, return folding,
  and statement merging run unconditionally.
- Copy: swc-next's inline cost formula with post-mangle name lengths.
- Defer: terser's `collapse_vars` (690 lines, `tighten-body.js:278-970`) and
  oxc's `symbol_liveness` (668 lines) until the size snapshot shows a case
  they'd win.
- Skip: `pure_funcs`, `drop_console`, defines, TS enum folding, class and
  generator rules (oxc several thousand lines; SWC about 300 lines of special
  cases).

### Mangler

See lesson 1. Skip property mangling everywhere: terser's is 434 lines plus a
9,226-line DOM list, SWC's about 8,000 with lists, swc-next's about 2,000 plus
9,000. shave knows which properties are external, so a property pass would be
a different design, and only worth it after a measurement.

### Printer

- Copy: deferred semicolons, last-byte space checks, escape-counting quote
  choice (oxc `lib.rs:717-823`, `str.rs:49-300`; Bun `lib.rs:885-923`), and
  parens from a precedence level plus a `u8` context bitset.
- Copy: the shortest-candidate number printer (SWC `number.rs:221-287`, 67
  lines), fed by a shortest round-trip float formatter. Skip Bun's.
- Skip: SWC's separate `fixer` (2,283 lines), source maps (oxc 1,060 lines, a
  push per token in SWC), beautify and line-length options. Expect 1,500 to
  2,000 lines against Bun's 7,988 or oxc's 8,877.

### Parallelism

Skip. One thread per file at most.

## Rough size budget

| Layer        | shave estimate | Smallest engine equivalent                                 | Largest                              |
| ------------ | -------------- | ---------------------------------------------------------- | ------------------------------------ |
| Lexer        | 1,200          | esbuild 3,047                                              | oxc 15,997                           |
| AST + parser | 5,500 to 6,500 | esbuild 7,188 + about 9,000 in-dialect parser (unverified) | swc-next 99,606 AST + 26,924 parser  |
| Scope        | 800 to 1,200   | esbuild, inside the parser                                 | swc-next 16,950                      |
| Compressor   | 3,000 to 5,000 | esbuild, inside the parser                                 | oxc 50,195 (with tests)              |
| Mangler      | 400            | terser's core, about 40                                    | SWC about 650 plus property mangling |
| Printer      | 1,500 to 2,000 | esbuild 5,025                                              | oxc 8,877                            |

The shave column is an estimate from the engine studies, not a measurement.
The engine counts come from `wc -l` over each crate's non-test sources on
2026-12-07; oxc's compressor count includes its test files.

## Open questions

- Is any top-level `var` in a site script read by another script? The scripts
  load as classic `defer` scripts, so the answer decides whether top-level
  mangling is on. Bun's non-bundled path renames top-level names
  (`js_printer/lib.rs:7610-7628`), which shows the default isn't safe here.
- Flat struct-of-arrays AST (swc-next) or arena enum AST (oxc, Bun)? Lesson 3
  favors the flat table, and the parser is harder to write against it.
- Do any site scripts rely on Annex B block-function semantics? Sloppy-mode
  scripts with this many `var`s might. A refusal check would answer it.
