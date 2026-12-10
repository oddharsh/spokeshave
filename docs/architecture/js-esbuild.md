# esbuild: how the JS minifier is built

Source: github.com/evanw/esbuild at `f6058f8364fe7ab91ca57a83e02577ed74c9cae4`
(commit date 2026-08-09, `version.txt` says 0.28.2). Shallow clone at
`~/noodling/arch-study/esbuild`. Every path below is relative to that root.
Claims I didn't check in code carry **(unverified)**.

esbuild is a bundler first and a minifier second. The minifier is three flags
(`MinifySyntax`, `MinifyWhitespace`, `MinifyIdentifiers`) threaded through the
same parser, printer and linker the bundler uses. That shapes everything below:
the compressor lives inside the parser's second pass, and the mangler lives in
the linker.

## Size by layer

`wc -l`, non-test Go only.

| Layer                                   | Files                                            | Lines               |
| --------------------------------------- | ------------------------------------------------ | ------------------- |
| Lexer                                   | `internal/js_lexer/js_lexer.go`, `tables.go`     | 2,665 + 382 = 3,047 |
| Parser + visit + compressor             | `internal/js_parser/js_parser.go`                | 18,846              |
| Lowering (older targets)                | `js_parser_lower.go`, `js_parser_lower_class.go` | 2,152 + 2,600       |
| TypeScript                              | `internal/js_parser/ts_parser.go`                | 2,086               |
| AST types                               | `internal/js_ast/js_ast.go`                      | 1,860               |
| Side effects, folding, if-mangling      | `internal/js_ast/js_ast_helpers.go`              | 3,016               |
| Identifier tables (generated)           | `internal/js_ast/unicode.go`, `js_ident.go`      | 2,065 + 247         |
| Shared AST (Ref, Symbol, name minifier) | `internal/ast/ast.go`                            | 827                 |
| Known globals for side effects          | `internal/config/globals.go`                     | 1,064               |
| Renamer                                 | `internal/renamer/renamer.go`                    | 662                 |
| Printer                                 | `internal/js_printer/js_printer.go`              | 5,025               |

Inside `js_parser.go`, the compressor is spread across the visitor. The biggest
single chunks: `visitAndAppendStmt` at `internal/js_parser/js_parser.go:10393-11610`
(about 1,200 lines), `visitExprInOut` at `:13552-15975` (about 2,400), and
`mangleStmts` at `:9156-9675` (about 520).

## The pass structure, in one paragraph

esbuild runs 3 full-AST passes total: (1) lex + parse + scope setup + symbol
declaration, (2) bind + constant fold + lower + mangle syntax, (3) print + source
map (`docs/architecture.md:42-50`). Hoisting runs between 1 and 2, once, over the
scope tree (`internal/js_parser/js_parser.go:18352`). Name assignment runs in
the linker after pass 2 (`internal/linker/linker.go:5370-5450`). There's no
fixed-point loop anywhere in the minifier. The author's stated reason: "optimal
inlining is recursive" and needs "multiple iterations or a worklist algorithm",
which esbuild's 3-pass design rules out (`CHANGELOG-2021.md:102-106`).

## 1. Lexer

**Dispatch.** A pull lexer: the parser calls `Next()` and reads one current
token out of the `Lexer` struct (`internal/js_lexer/js_lexer.go:241-292`,
`:999`). `Next()` is a Go `switch` on the current code point
(`:1010`), with no byte class table. `step()` decodes one UTF-8 rune per character with
`utf8.DecodeRuneInString` (`:2447-2468`). No SIMD, no memchr.

**Fast paths.** Identifiers get an ASCII byte loop before falling back to
rune-by-rune Unicode checks; the comment says this took a large `.d.ts` from
97 ms to 79 ms (`:1552-1596`). Keywords come from a Go `map[string]T` lookup on
the raw slice (`:162`, `:1592`). Strings scan once; if all ASCII and escape-free
they're widened to `[]uint16` immediately, else the raw text is kept and decoded
lazily (`:1451-1546`, `:382-393`). The laziness exists because tagged templates
may hold invalid escapes (`:255-259`).

**Token representation.** `T` is a `uint8` (`:29`). Token payload sits in lexer
fields: `Identifier MaybeSubstring` (string plus start index, `:236-239`),
`Number float64` (`:267`), the decoded or encoded string literal, and flags
like `HasNewlineBefore` and `HasCommentBefore` (`:282-283`). Nothing is
buffered; lookahead is done by copying the whole `Lexer` struct and restoring
it (`internal/js_parser/js_parser.go:2969-2987`).

**Re-lexing.** The parser drives every ambiguous case:

- Regex vs division: the lexer always emits `TSlash` or `TSlashEquals`; when the
  parser is in prefix position it calls `ScanRegExp()`, which rescans from the
  slash (`internal/js_parser/js_parser.go:3715-3719`,
  `internal/js_lexer/js_lexer.go:2034`).
- Templates: the lexer emits `TTemplateHead` on `${` (`:1499-1510`). After the
  parser reads the expression and sees `}`, it calls
  `RescanCloseBraceAsTemplateToken()`, which rewinds one byte and re-enters the
  string scanner with a flag (`:2434-2445`; caller
  `internal/js_parser/js_parser.go:5571`). No brace-depth stack in the lexer.
- JSX has its own entry points (`NextInsideJSXElement`, `NextJSXElementChild`,
  `internal/js_lexer/js_lexer.go:695-998`, about 300 lines).

**Comments.** `scanCommentText` scans every comment byte by byte for `#` or `@`
and sets bit flags `PureCommentBefore`, `KeyCommentBefore`,
`NoSideEffectsCommentBefore` on the next token (`:2584-2665`, flags `:296-302`).
Legal comments (`/*!`, `@license`, `@preserve`) go into a separate range list
(`:2586`, `:2658-2660`). All comment ranges are also kept so their characters
can be subtracted from the name-frequency histogram (`:2592`).

## 2. Parser and AST memory

**Allocation.** No arena. Every node is a Go heap pointer under the GC. `Expr`
and `Stmt` are 2-field structs, an interface plus a `Loc`
(`internal/js_ast/js_ast.go:446-453`, `:935-938`). On 64-bit that's a 16-byte
interface plus an `int32`, so 24 bytes with padding **(unverified: no size
assert exists in the code)**. The payloads are separate pointer structs like
`*EBinary` or `*ECall`; the empty interface method `isExpr()` exists only to
close the variant set (`:451-483`). Payload-free nodes share singletons such as
`EUndefinedShared` and `EThisShared` (`:570-578`).

**Spans.** One `int32` byte offset per node (`internal/logger/logger.go:175-178`).
No end offset; ranges get recomputed from source when an error needs one
(`internal/js_lexer/js_lexer.go:631`). The docs note this makes cross-file AST
merging incompatible with source maps (`docs/architecture.md:482`).

**Strings.** `EString.Value` is `[]uint16`, JS's own UTF-16
(`internal/js_ast/js_ast.go:834-840`). Template parts keep both cooked UTF-16
and raw text (`:842-856`). Regex literals are kept as the raw source string and
printed verbatim (`internal/js_parser/js_parser.go:3715-3719`).

**Comments in the AST.** Legal comments become `SComment` statements
(`internal/js_ast/js_ast.go:990-993`, built at
`internal/js_parser/js_parser.go:8512-8520`). `@__PURE__` becomes
`CanBeUnwrappedIfUnused = true` on the `ECall`/`ENew`
(`:4236-4256`). Ordinary expression comments go in a `map[Loc][]string` that's
only allocated when whitespace isn't minified (`:17797-17799`).

**Two passes, and why.** The source comment: binding in one pass is "pretty much
impossible" because of arrow-function grammar ambiguity
(`internal/js_parser/js_parser.go:18023-18026`). Parenthesized expressions are
parsed as expressions and converted to bindings once `=>` shows up
(`convertExprToBinding`, `:3399`). Pass 1 pushes scopes and records them in
`scopesInOrder`; pass 2 pops them off the front in the same order, panicking if
the location or kind disagrees (`:1169-1213`, `:8657-8675`). When pass 1 guesses
wrong it calls `popAndDiscardScope` or `popAndFlattenScope` (`:1272`, `:1291`).
A fun guard: scope locations must be strictly increasing (`:1184-1191`).

**Deep nesting.** Binary expressions are visited and printed with a manual heap
stack (`binaryExprVisitor`) because Go's WebAssembly target can't grow the call
stack (`internal/js_parser/js_parser.go:16000-16028`,
`internal/js_printer/js_printer.go:3374`).

## 3. Scope analysis

**Where it lives.** Declaration happens in pass 1 (`declareSymbol`,
`internal/js_parser/js_parser.go:1479-1525`). Hoisting runs once over the whole
scope tree before pass 2 (`:18352`, recursive at `:1715`). Binding happens in
pass 2 via `findSymbol` (`:8682-8755`). No separate semantic crate.

**Symbol table.** One flat `[]ast.Symbol` per file (`:46`), appended by
`newSymbol` (`:1341-1352`). A `Ref` is two `uint32`s,
`{SourceIndex, InnerIndex}` (`internal/ast/ast.go:385-388`), so the bundler can
stack per-file arrays into an array-of-arrays (`docs/architecture.md:215`). The
`Symbol` struct is array-of-structs: original name, `Link` for merging,
`UseCountEstimate uint32`, `NestedScopeSlot`, `Flags uint16`, `Kind uint8`
(`internal/ast/ast.go:519-590`). `Index32` stores its value bit-flipped so the
zero value means "invalid" (`:237-239`).

**Scopes.** A pointer tree: `Parent *Scope`, `Children []*Scope`,
`Members map[string]ScopeMember` (`internal/js_ast/js_ast.go:1291-1321`). One Go
map per scope. Function-body scopes copy their argument members down so
redeclaration errors fire (`internal/js_parser/js_parser.go:1194-1207`).

**Hoisting.** `hoistSymbols` walks each hoisted `var` up through parents until
a scope `StopsHoisting()`. Collisions with an unbound global, another hoisted
var, or a function in a function scope merge silently by setting `Link`
(`:1670-1681`). Annex B sloppy-mode block functions get a second generated
symbol (`:1612-1646`). Merged symbols form a union-find chain the printer
follows (`docs/architecture.md:213`).

**Unbound names.** A reference that reaches the module scope without a match
allocates a `SymbolUnbound` symbol and registers it in the module scope
(`internal/js_parser/js_parser.go:8734-8741`). Unbound names become reserved
names for the mangler (`internal/renamer/renamer.go:26-46`).

**TDZ.** Deliberately ignored for side-effect analysis: the comment says proper
TDZ analysis "would have to be very conservative" and would block optimizations
in closures (`internal/js_ast/js_ast_helpers.go:2468-2471`). The const-inlining
prefix sidesteps it by only running before any other statement
(`internal/js_ast/js_ast.go:1316-1319`).

**`with` and direct `eval`.** Cheap, conservative pins:

- `findSymbol` sets `MustNotBeRenamed` on any name resolved through a `with`
  scope (`internal/js_parser/js_parser.go:8745-8750`); hoisting does the same
  for vars hoisted past `with` (`:1660-1662`).
- A direct `eval` call marks the current scope and every ancestor
  `ContainsDirectEval` (`:15411-15415`). `popScope` then pins every member
  (`:1216-1260`), single-use inlining is skipped in those scopes (`:9218`), and
  the renamer reserves names along the eval path
  (`internal/renamer/renamer.go:48-56`).
- `grep` counts 35 lines in `js_parser.go` that mention `DirectEval`,
  `ScopeWith`, `isInsideWithScope` or `"eval"`, plus 3 in the renamer and 2 in
  the printer. With and eval cost esbuild maybe 150 lines including comments.

**Staying correct while mutating.** Scope analysis never re-runs. esbuild keeps
one approximate counter per symbol: `recordUsage` increments
`UseCountEstimate` (skipped inside dead control flow), and every transform that
deletes a reference calls `ignoreUsage` to decrement it
(`internal/js_parser/js_parser.go:1727-1766`). The field's own comment calls it
"an estimate" that "may not be completely accurate due to oversights"
(`internal/ast/ast.go:545-550`). Single-use inlining trusts it (`:9246`).

## 4. Compressor

**No pass loop.** The compressor is the second half of pass 2. Each child is
visited, then the parent is simplified, so peepholes see already-simplified
children (bottom-up in one walk). `visitStmts` visits a block, then hands the
whole list to `mangleStmts` (`internal/js_parser/js_parser.go:9125-9153`).
Nothing is revisited, and no transform enables a second round.

**Statement-list peepholes** in `mangleStmts` (`:9156-9675`):

- Single-use inlining: if the previous statement is a `let`/`const` with one
  identifier whose use count is 1, try substituting the initializer into the
  current statement; loop while it succeeds (`:9218-9275`). It skips `var`
  "since those have function-level scope and we may not have visited all of
  their uses yet" (`:9231-9235`). Substitution walks the target expression
  left to right and stops at the first thing with side effects
  (`substituteSingleUseSymbolInExpr`, `:9735` onward).
- Merging adjacent `var`/`let` and expression statements into sequences,
  folding expressions into `return`/`throw`/`for` init, absorbing an expression
  into a following `if` or `switch` test (`:9192-9500`).
- `if (a) return; rest` into `if (!a) { rest }`, guarded against hoisted names
  the condition could see (`:9353-9395`).
- Dropping trailing `return`/`continue` and collapsing `if` chains of
  `return`/`throw` into nested ternaries (`:9517-9660`).

**If and ternary.** `mangleIf` folds constant tests, then turns statements into
`&&`, `||` and `?:` expressions (`internal/js_parser/js_parser.go:10246-10392`).
`MangleIfExpr` handles the expression side (`internal/js_ast/js_ast_helpers.go:2788`).

**Constant folding.** Kept small on purpose (`docs/architecture.md:92-105`).
`ShouldFoldBinaryOperatorWhenMinifying` only folds when output won't grow:
always equality, comparisons, bitwise, `>>`; addition only for integers up to
`0xFFFF_FFFF` (`internal/js_ast/js_ast_helpers.go:1140-1170`).

**Dead code.** A parser-wide `isControlFlowDead` flag flips after `return`,
`throw`, `break`, `continue` and in constant-false branches (sites at
`internal/js_parser/js_parser.go:10685`, `:10975`, `:11159`). Dead blocks drop
everything except hoisted `var` names and function declarations
(`shouldKeepStmtInDeadControlFlow`, `:8820-8860`; trimming at `:9130-9152`).
Uses inside dead code don't count toward `UseCountEstimate` (`:1730-1733`).

**Inlining, all of it.**

- Const prefix: `const` declarations with primitive values, at the start of a
  block, before anything with side effects, go into `constValues` and get
  substituted at use sites (`:10789-10808`, gate `isSafeForConstLocalPrefix`
  `:11818-11837`). Removal of the now-dead declaration waits until block end to
  rule out a later `eval` (`:9156-9180`).
- IIFEs with no args that return one expression get inlined (`maybeInlineIIFE`,
  `:11927`; `CHANGELOG-2023.md:522`).
- Empty and identity functions get inlined at call sites, one level deep, in the
  printer (`CHANGELOG-2021.md:58-106`).
- Cross-module const values and TS enums are folded late in the printer
  (`lateConstantFoldUnaryOrBinaryOrIfExpr`,
  `internal/js_printer/js_printer.go:1765`), which is how esbuild avoids a
  fourth pass (`CHANGELOG-2021.md:104`, `:260`).
- No reduce_vars, no collapse_vars across statements, no function inlining by
  cost model, no loop or escape analysis.

**Side-effect model** (`ExprCanBeRemovedIfUnused`,
`internal/js_ast/js_ast_helpers.go:2432` onward):

- Literals, functions, arrows, `this` are pure (`:2440-2442`).
- A bound identifier is pure; an unbound one isn't, since it may throw or hit a
  global getter (`:2450-2475`).
- `EDot` is impure unless the parser flagged it `CanBeRemovedIfUnused`
  (`:2444-2445`). That flag comes from defines and a 1,064-line table of known
  globals like `Math.PI` and `Array.isArray` (`internal/config/globals.go:29`,
  applied at `internal/js_parser/js_parser.go:13780-13785`, `:14305-14310`). So
  esbuild assumes property reads have getters, except on that list.
- `@__PURE__` calls drop to their arguments' side effects; `@__NO_SIDE_EFFECTS__`
  marks function declarations (`internal/js_lexer/js_lexer.go:2600-2630`).
- Known deliberate unsafety: `extends` a non-constructor is assumed not to
  throw, and the uglify harness skips those 3 tests (`scripts/uglify-tests.js:262-268`).
- No `pure_getters` or `unsafe_*` knobs. The world model is fixed in code.

## 5. Mangler

The scheme is borrowed from Closure Compiler and documented at
`docs/architecture.md:484-579`. Code in `internal/renamer/renamer.go` (662 lines)
and `internal/ast/ast.go:723-827`.

**Slots first, names later.** Each symbol in a nested scope gets a `NestedScopeSlot`
index at parse end (`internal/js_parser/js_parser.go:18777`). The walk starts
every child scope at its parent's next slot, and siblings restart from the same
number (`internal/renamer/renamer.go:344-382`). So `function x(a,b){}` and
`function y(a,b,c){}` share slots 0 and 1, and the printed text repeats for
gzip. Slots never overlap an ancestor's, so a child name can't shadow a
captured outer name. That's the whole anti-shadowing story; there's no
interference graph. The cost: an outer name the inner scope never touches still
blocks its slot.

**Top level.** Module-scope symbols are excluded from nested slots
(`:314-342`) and get fresh slots after the maximum nested slot count, per output
chunk (`internal/linker/linker.go:5372-5376`, `renamer.go:235-258`).

**Frequency.** Per-slot counts accumulate across all files with atomic adds in
parallel (`renamer.go:189-226`, `linker.go:5384-5420`). Slots sort by count,
ties by slot index, and take names in order (`renamer.go:260-311`, `:395-399`).

**Alphabet.** `NumberToMinifiedName` is base-54 head, base-64 tail
(`internal/ast/ast.go:810-827`). The alphabet is reordered by a 64-bucket
character histogram of the source, minus comments, import paths and every name
that will be renamed (`ast.go:723-807`; histogram built at
`internal/js_parser/js_parser.go:18481-18530`). So the histogram describes the
input text before renaming.

**Reserved names.** Keywords, strict-mode reserved words, every unbound name,
and every `MustNotBeRenamed` name (`renamer.go:15-46`). Generated names that hit
one skip ahead (`:276-290`). Labels and `#private` names are separate slot
namespaces (`docs/architecture.md:579`).

**Properties.** Opt-in by regex (`--mangle-props`) with a reserve regex; each
matched name becomes a `SymbolMangledProp` symbol counted like any other
(`internal/js_parser/js_parser.go:2851-2882`), named in the linker
(`internal/linker/linker.go:352`). `/* @__KEY__ */` marks strings as keys
(`internal/js_lexer/js_lexer.go:2604-2606`).

**Non-minified.** `NumberRenamer` appends digits to avoid collisions
(`renamer.go:403-630`).

## 6. Printer

**Buffer.** A plain `js []byte` with `append` (`internal/js_printer/js_printer.go:286`,
`:312-321`). Output is produced per file and joined later (`docs/architecture.md:480`).

**Parens.** Precedence levels `js_ast.L` (`internal/js_ast/js_ast.go:28-51`)
and `OpTable` (`:177`). A binary expression wraps when
`level >= entry.Level`, with left and right levels set by associativity
(`internal/js_printer/js_printer.go:3398-3420`). Statement-start hazards (`{`,
`function`, `let [`) are tracked by remembering byte offsets like `stmtStart`
and `arrowExprStart` and checking `len(p.js) == stmtStart`
(`:293-296`, `:1881-1915`). That's a neat trick: no flags threaded through
every call, just "is the cursor still where the statement began".

**Spaces.** `printSpaceBeforeIdentifier` decodes the last rune of the buffer and
adds a space if it's an identifier char or a regex just ended (`:852-857`).
`printSpaceBeforeOperator` handles `+ +`, `- -`, `--` before `>`, and `<!--`
(`:817-835`). Integers record `needSpaceBeforeDot` (`:3573`).

**Semicolons.** Under minify, a statement end sets `needsSemicolon = true`
instead of printing (`:837-843`); the next statement prints it
(`printSemicolonIfNeeded`, `:845-850`), and `}` clears it (`:3783`). That gives
`{a();b()}` for free. The dangling-`else` case wraps in braces
(`wrapToAvoidAmbiguousElse`, `:3792`).

**Numbers** (`printNonNegativeFloat`, `:3564-3700`): integers under 1000 go
through a fast int path; others use Go's shortest round-trip
`strconv.FormatFloat(v, 'g', -1, 64)` and then string surgery: strip `e+0`,
drop the leading `0.`, try `1e-3` forms, `1e3` for trailing zeros, and hex for
integers at or above 1e12 when shorter. `NaN` and `Infinity` print as `0/0` and
`1/0` under minify-syntax (`:484-547`).

**Strings.** `printQuotedUTF16` counts `'`, `"`, backticks and `${`, picks the
cheapest quote, and credits backticks for raw newlines when minifying
(`:1353-1397`).

**Regex and templates.** Regex is printed raw, with a space if the buffer ends
in `/` or `<` before `/script` (`:3049-3064`). Untagged templates print from
cooked UTF-16 and may collapse to a plain string under minify-syntax
(`:2956`, `:3002`).

**Source maps.** Every mapping call is gated on `AddSourceMappings`
(`:333-347`) and appends into a per-file VLQ chunk that's rebased when chunks
are joined (`docs/architecture.md:480`). The lexer counts newlines to
preallocate the line table, which it calls the top heap allocation
(`internal/js_lexer/js_lexer.go:2455-2465`).

**Printer-side compression.** The printer still simplifies unused expressions
and late-folds constants (`internal/js_printer/js_printer.go:1673`, `:1765`),
so it isn't a pure emitter.

## 7. Parallelism and incrementality

- One goroutine per file during scan and parse
  (`internal/bundler/bundler.go:1634`), one per file when generating chunk code
  (`internal/linker/linker.go:5612`). A single-file transform gets no intra-file
  parallelism **(unverified that the transform API skips the worklist; it goes
  through the same scan path)**.
- Nested-scope slot assignment is per file, so it runs in the parallel parse;
  only top-level slots are serial (`docs/architecture.md:539`,
  `internal/linker/linker.go:5422-5438`).
- `JSCache` keeps parsed ASTs keyed by path, reused when source and options
  match (`internal/cache/cache_ast.go:139-190`). The docs require ASTs to stay
  immutable across builds, enforced only by care (`docs/architecture.md:52`).

## 8. Correctness machinery

| Tool              | What it checks                                                                                                                                                                   | Where                                                         |
| ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- |
| Go unit tests     | 3,235 `expectPrinted*` calls, 525 of them `expectPrintedMangle`: exact output strings                                                                                            | `internal/js_parser/js_parser_test.go:62-99`                  |
| Printer tests     | 759 cases incl. number and quote output                                                                                                                                          | `internal/js_printer/js_printer_test.go`                      |
| Bundler snapshots | 120 DCE cases among about 950 snapshot tests in 14 text files                                                                                                                    | `internal/bundler_tests/snapshots/`                           |
| test262           | parse, reprint, reprint must be byte-identical (idempotency of the non-minified printer), then minify twice and require it to parse. It never runs minified output               | `scripts/test262.js:225-277`, `Makefile:698-713`              |
| UglifyJS suite    | runs uglify's own compress tests through esbuild with `minify: true`, executes output in uglify's sandbox and compares stdout; pinned uglify commit, explicit known-failure list | `scripts/uglify-tests.js:127`, `:232-275`, `Makefile:718-729` |
| Terser suite      | same idea, pinned terser commit, also reminifies                                                                                                                                 | `scripts/terser-tests.js:121`, `:292`, `Makefile:852-857`     |
| End-to-end        | 160 `minify` mentions among CLI build tests                                                                                                                                      | `scripts/end-to-end-tests.js`                                 |
| Fuzzer            | random destructuring patterns through lowering (`target: 'es6'`); it never enables minify                                                                                        | `scripts/destructuring-fuzzer.js:350-397`                     |

No Go `Fuzz*` targets exist under `internal/` (grep found none). No size-snapshot
tracking in repo that I found **(unverified: there may be an external
benchmark)**. The test harness prints with `NewNoOpRenamer`, so parser tests
check syntax mangling with names unminified (`js_parser_test.go:81-82`).

The uglify and terser harnesses are the closest thing to a differential oracle:
their tests carry `expect_stdout`, so esbuild borrows years of other people's
miscompile reports.

## What shave could take

**Lexer**

- Take: parser-driven re-lexing (`ScanRegExp` on prefix `/`, rescan `}` as a
  template continuation). It needs zero lexer state for braces and costs about
  25 lines. Take lazy string decoding with an ASCII fast path.
- Skip: the rune-at-a-time `step()`. In Rust a 256-entry byte class table over
  `&[u8]` is simpler and faster, and shave's inputs are ASCII-heavy.
- Dialect drops: JSX (about 300 lines), TS, hashbang, legacy octal and HTML
  comments. Refuse them. Roughly 600 of esbuild's 3,047 lexer lines don't apply.

**Parser and AST**

- Take: one `u32` start offset per node and no end offset. Take shared
  singletons for payload-free nodes; in Rust that's just enum variants with no
  data.
- Skip: interface-plus-pointer nodes. A Rust enum in a bumpalo arena or index
  vectors gives the same 2-pass flexibility without per-node heap allocations.
- Dialect drops: no classes means no `visitClass` and none of
  `js_parser_lower_class.go` (about 3,000 lines); no generators, getters or
  setters shrinks function and property parsing; no labels kills a slot
  namespace. No lowering at all (shave targets the site's own browsers), so
  `js_parser_lower.go` goes too. Roughly 9,000 of the 18,846 + 6,838 parser
  lines are TS, JSX, classes, lowering and bundler import plumbing **(unverified estimate)**.

**Scope analysis**

- Take: the flat symbol vector with `u32` ids, the parse-pass scope list
  replayed in pass 2 with a location assertion, and pin-on-sight for
  hazards. Take the `recordUsage` / `ignoreUsage` counter discipline, and
  harden it: make "a transform removed a reference without decrementing" a
  debug assertion (recount and compare), since esbuild admits the counts drift.
- Skip: one `HashMap<String, _>` per scope. Intern names to `u32` atoms first.
- Dialect drops: refuse `with` and direct `eval` at parse time, delete about 150
  lines of pinning, and gain a guarantee esbuild can't make. Keep Annex B block
  functions only if the site has any (sloppy-mode scripts with 1,294 `var`s
  might).

**Compressor**

- Take: the size-guarded fold list (`ShouldFoldBinaryOperatorWhenMinifying`)
  and the `mangleStmts` peephole catalog, as one bottom-up walk with no fixed
  point. That's esbuild's main lesson: one pass gets most of the bytes.
- Spend: esbuild only inlines single-use `let`/`const`, and the site is
  `var`-heavy. A shave that proves "no `eval`, no `with`, all uses seen" can
  inline single-use `var`s after the whole function is visited. Budget maybe
  200 lines for a post-function sweep. That's the one place shave should exceed
  esbuild.
- Take: the side-effect model where `EDot` is impure unless listed. With 343
  dynamic `a[b]` reads and no getters in the dialect, shave can go further and
  treat all property reads as pure, documented as a refusal-backed
  assumption.

**Mangler**

- Take: slot assignment by scope depth with sibling reuse, frequency sort, and
  the char-histogram alphabet. About 400 lines of renamer logic covers it, and
  it needs no interference graph.
- Consider: esbuild's slots block names of untouched outer variables. A
  reference-aware assignment (reuse an outer slot when the inner scope never
  references it) would win bytes at depth; measure on the 27 scripts first.
- Dialect drops: no labels, no private names, no JSX capital-letter rule, so 1
  namespace instead of 4. The 7 `window.Lens*` globals stay unmangled
  automatically because they're property accesses on `window`.

**Printer**

- Take: the `stmtStart` offset trick, lazy semicolons, last-byte space checks,
  the quote-cost counter, and the number surgery over a shortest round-trip
  float (Rust's `ryu` or `{}` formatting gives the shortest digits).
- Skip: printer-side late folding. It exists to dodge a fourth pass in a
  bundler; shave can fold in the compressor.
- Dialect drops: no source maps if the site doesn't ship them for these
  scripts, which removes the per-mapping branch.

**Correctness**

- Take: test262's reprint-must-be-identical check as a shave idempotency gate
  (`minify(minify(x)) == minify(x)` is a cheap property test).
- Take: the uglify/terser `expect_stdout` corpora as an execution oracle, after
  filtering to cases inside the dialect. That's free miscompile coverage.
- Add what esbuild lacks: a size snapshot per site script, and a real fuzzer
  over the dialect grammar.
