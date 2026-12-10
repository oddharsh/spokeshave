# oxc: how the JS minifier is built

Source: oxc tag `crates_v0.161.0`, commit `0601085d91bc88dc2427cac98de5947d074a9ca7`,
exported with `git archive` to `~/noodling/arch-study/oxc-v0.161.0`. Every path
below is relative to that root. Claims I didn't check in code carry **(unverified)**.

oxc is a toolchain of separate crates that share one arena AST: parser,
semantic, minifier (compressor), mangler, codegen. The minifier is a library
other tools (Rolldown, mainly) call into, so each layer is its own crate with
its own public API, and the layers talk through two shared structures: the
arena `Program` and a `Scoping` symbol table.

## Size by layer

`wc -l` over `.rs` files, excluding `tests/`, `tests.rs` and `generated/`
directories. Files with an inline `#[cfg(test)] mod` still count those lines,
so treat these as upper bounds.

| Layer                                                    | Path                                                             | Lines         |
| -------------------------------------------------------- | ---------------------------------------------------------------- | ------------- |
| Lexer (the one the parser uses)                          | `crates/oxc_parser/src/lexer/`                                   | 9,655         |
| Standalone SIMD lexer (incubating, unused by the parser) | `crates/oxc_lexer/src/`                                          | 16,031        |
| SIMD helpers for it                                      | `crates/oxc_simd/src/`                                           | 4,125         |
| Parser, JS only                                          | `crates/oxc_parser/src/` minus `lexer/`, `ts/`, `jsx/`           | 16,963        |
| Parser, TS + JSX                                         | `crates/oxc_parser/src/ts/`, `jsx/`                              | 3,943         |
| Arena allocator and arena collections                    | `crates/oxc_allocator/src/`                                      | 14,724        |
| AST, hand-written                                        | `crates/oxc_ast/src/` (`ast/js.rs` 2,982, `ast/ts.rs` 1,930)     | 13,782        |
| AST, generated (builders, derives, layout asserts)       | `crates/oxc_ast/src/generated/`                                  | 67,639        |
| Span, string types                                       | `crates/oxc_span/src/`, `crates/oxc_str/src/`                    | 2,142 + 3,301 |
| Semantic (scopes, symbols, references)                   | `crates/oxc_semantic/src/` (1,846 of it syntax checker)          | 11,774        |
| Ids, flags, keywords                                     | `crates/oxc_syntax/src/`                                         | 3,630         |
| Compressor, hand-written                                 | `crates/oxc_minifier/src/` (peephole 14,122, traverse ctx 5,298) | 22,973        |
| Compressor, generated traverse with ancestor stack       | `crates/oxc_minifier/src/generated/`                             | 26,952        |
| Side effects, constant eval                              | `crates/oxc_ecmascript/src/`                                     | 7,477         |
| Mangler                                                  | `crates/oxc_mangler/src/`                                        | 1,504         |
| Printer                                                  | `crates/oxc_codegen/src/` (1,060 of it source maps)              | 8,767         |

The hand-written core a minifier needs (parser lexer, JS parser, hand AST,
semantic, compressor, ecmascript, mangler, codegen) is about 93,000 lines. The
compressor alone is a quarter of that.

## The pass structure, in one paragraph

`Minifier::build` (`crates/oxc_minifier/src/lib.rs:142-193`) runs: optional
property mangling first (`lib.rs:153-159`), then a fresh `SemanticBuilder`
(`lib.rs:162`), then `Normalize` plus a fixed-point loop of peephole passes over
the whole program (`crates/oxc_minifier/src/compressor.rs:44-65`, `106-142`),
then a second fresh `SemanticBuilder` with AST nodes and a class table, which
the mangler consumes (`lib.rs:180-188`). The mangler never touches the AST: it
writes new names into `Scoping`, and codegen reads names out of `Scoping` as it
prints (`crates/oxc_codegen/src/lib.rs:1061-1082`). Parsing is one pass; scope
analysis is a separate visitor pass, run twice per minify.

## 1. Lexer

**Byte-table dispatch, yes.** `next_token_impl`
(`crates/oxc_parser/src/lexer/mod.rs:314-345`) skips at most one space, checks
a 256-entry table of single-byte tokens (`byte_handlers.rs:39-60`), and
otherwise jumps through a 256-entry function-pointer table `TOKEN_HANDLERS`
(`byte_handlers.rs:126`). The hot path is `#[inline(always)]` into every place
the parser advances. Handlers may read 2 bytes past the token start without a
bounds check (`mod.rs:84`).

**SIMD and memchr, in small doses.** Scans for the end of a string, comment or
identifier use `byte_search!` over a compile-time `SafeByteMatchTable`, in
batches of 16 bytes (`lexer/search.rs:9-60`); the table type statically proves
the search stops on a UTF-8 boundary. Block comments get real SIMD: a
`ChunkMatcher` trait with NEON, AVX2, SSE2, wasm `simd128` and SWAR
implementations that report every match in a chunk at once
(`lexer/comment.rs:346-405`). JSX text uses `memchr` (`lexer/jsx.rs:1`, `43`).

**Re-lexing is parser-driven.** The lexer always lexes `/` as division. When the
parser reaches a primary expression and sees `Slash` or `SlashEq`, it calls
`lexer.next_regex` (`crates/oxc_parser/src/cursor.rs:301`), which backs up 1 or
2 bytes and reads a regex (`lexer/regex.rs:19-30`). Templates work the same way:
`}` lexes as a brace, and the parser calls `next_template_substitution_tail`
when it closes a `${` (`cursor.rs:312`, `lexer/template.rs:340-345`). `>` is
always a single byte; `>=`, `>>` and friends are produced by `re_lex_right_angle`
(`byte_handlers.rs:44`, `lexer/punctuation.rs:90`), so TS generics don't need a
special lexer mode.

**Lookahead is checkpoint and rewind.** `checkpoint()` saves the source
position, error count, token count and trivia state; `rewind()` truncates them
(`lexer/mod.rs:232-256`). `peek_token` is checkpoint, lex, rewind
(`mod.rs:268-273`). There is no token ring buffer.

**Token representation: 16 bytes, values decoded lazily.** `Token(u128)` packs
start `u32`, end `u32`, kind `u8` and 3 bool flags (`is_on_new_line`,
`escaped`, `has_separator`), with 32 bits unused (`lexer/token.rs:9-54`). No
value is stored. The parser slices the source by span when it needs the text
(`lexer/string.rs:473-490`, via `cursor.rs:104`). Only tokens with escapes pay
for decoding: the decoded string goes in `escaped_strings: FxHashMap<u32, JSStr>`
keyed by token start, and the token's `escaped` bit says to look there
(`lexer/mod.rs:132-138`). Numbers are parsed from source text at parse time
(`crates/oxc_parser/src/js/expression.rs:472-475`). The `tokens` vec is only
filled when a config asks for it, preallocated to `source.len() + 1`
(`mod.rs:160-176`).

**The standalone lexer is a different design.** `crates/oxc_lexer` is a
pipelined, block-at-a-time SIMD lexer with no parser: stages `classify`,
`carve`, `coalesce`, `disambiguate` (`crates/oxc_lexer/src/pipeline/mod.rs:5-22`).
It answers regex-vs-division by walking tokens from a nearby anchor whose
parser state is certain, with step budgets (`pipeline/disambiguate/mod.rs:1-50`).
Output is struct-of-arrays: `kinds: Vec<TokenKind>`, `spans: Vec<Span>`, plus
lanes of decoded numbers, strings and cooked bytes (`crates/oxc_lexer/src/tokens.rs:10-60`).
The README claims UTF-8 validation at 0.15 cycles per byte
(`crates/oxc_lexer/README.md`) **(unverified)**. No crate in the minify path
depends on it; only `tasks/coverage` does, as a differential test against the
parser's lexer (`tasks/coverage/src/lexer_diff.rs:1-11`).

## 2. Parser and AST memory

**Arena: a bumpalo fork.** `crates/oxc_allocator/src/arena/mod.rs:1-4` says the
arena derives from bumpalo at commit `a47f6d6b`. Arena `Box` has no `Drop`, and
`Box::new_in` refuses to compile for a `Drop` type, so nothing in the AST owns
heap memory outside the arena (`crates/oxc_allocator/src/boxed.rs:22-35`).
Freeing an AST is dropping the allocator.

**Every enum is 16 bytes.** Each `Expression` variant is a boxed struct
(`crates/oxc_ast/src/ast/js.rs:82-102`), so the enum is a tag plus a pointer.
A test pins it:

```rust
assert_eq!(size_of::<ast::Statement>(), 16);
assert_eq!(size_of::<ast::Expression>(), 16);
```

(`crates/oxc_ast/src/lib.rs:108-124`, with the reasoning in the comment just
above). Generated layout asserts pin every struct, e.g. `Program` 144 bytes,
`IdentifierReference` 32, `ArrayExpression` 40 (`crates/oxc_ast/src/generated/assert_layouts.rs:13`, `36`, `66`).

**Node fields.** Every node carries `node_id: Cell<NodeId>` and `span: Span`.
`IdentifierReference` adds `name: Ident` and `reference_id: Cell<Option<ReferenceId>>`
(`js.rs:211-222`). `Span` is 2 `u32`s padded to 8-byte alignment
(`crates/oxc_span/src/span.rs:90-101`). `Ident` is a pointer plus a packed
`u32` length and `u32` precomputed hash, 16 bytes on 64-bit
(`crates/oxc_str/src/ident.rs:115-134`), so symbol table lookups never rehash.
Semantic ids (`NodeId`, `ScopeId`, `SymbolId`, `ReferenceId`) are `NonMaxU32`
newtypes, so `Option<Id>` is 4 bytes (`crates/oxc_syntax/src/semantic_id.rs:1-30`,
`crates/oxc_syntax/src/symbol.rs:10-17`). The parser's `AstBuilder` stamps node
ids from a counter as it builds (`crates/oxc_parser/src/ast_builder.rs:15-28`).

**Comments live off-tree.** `Program.comments: Vec<Comment>` (`js.rs:65`). Each
`Comment` stores its span, an `attached_to` source offset (the start of the
next token for leading comments, the end of the previous one for trailing), its
owner `node_id`, and a classified `content` (`crates/oxc_ast/src/ast/comment.rs:184-221`).
The lexer classifies at lex time into 14 kinds, among them `Legal` (`/*!`,
`@license`, `@preserve`), `Pure`, `PureNotApplied`, `NoSideEffects`,
`Webpack`, `Vite` (`comment.rs:61-123`, `crates/oxc_parser/src/lexer/trivia_builder.rs:217`,
`567`). A `@__PURE__` that lands before a call becomes `pure: bool` on
`CallExpression` / `NewExpression` (`js.rs:626`, `655`).

**One pass, no backtracking for arrows.** Parenthesized expressions and
`async (...)` parse once through cover grammars and get refined to parameters
if `=>` follows (`crates/oxc_parser/src/js/arrow.rs:1-40`). Lookahead elsewhere
uses `ParserImpl::lookahead`, which checkpoints and rewinds the lexer
(`cursor.rs:375-436`).

## 3. Scope analysis

**Separate pass.** `SemanticBuilder` is a `Visit` over the finished AST. It
first counts nodes, scopes, symbols and references with a cheap visitor and
preallocates everything; the comment credits that with up to 30%
(`crates/oxc_semantic/src/builder.rs:330-351`). Syntax checking is off by
default (`builder.rs:174`).

**Layout: struct-of-arrays.** `Scoping` holds a `SymbolTable` and `ScopeTable`,
each one allocation with one len and cap for several columns
(`crates/oxc_semantic/src/scoping.rs:51-77`). Symbols: span, flags, scope id,
declaration node id. Scopes: parent id, node id, flags. 2-D data (per-symbol
reference lists, per-scope binding maps, redeclarations) lives in an arena owned
by `Scoping` itself through `self_cell!`, so dropping it is one free
(`scoping.rs:200-260`, `345-370`). A `Reference` is node id, optional symbol id,
scope id, flags (`crates/oxc_syntax/src/reference.rs:253-266`).

**Resolution is deferred to the end.** Each identifier reference is pushed to a
flat `unresolved_references` list stamped with its scope (`builder.rs:704`).
After the whole visit, `resolve_all_references` walks each one up the parent
chain until a binding matches (`builder.rs:736-785`). Deferring makes forward
references and hoisting fall out: by the end, every binding exists. Function
parameters get an early partial resolution to emulate their separate
environment (`builder.rs:880-927`). `arguments` stops at the nearest ordinary
function and never resolves outward (`builder.rs:787-797`).

**Hoisting.** The binder declares a `var` into every scope between the
declaration and its var scope, caching in `hoisting_variables`
(`crates/oxc_semantic/src/binder.rs:56-135`). **TDZ is not modeled.** The
minifier assumes no TDZ violations instead
(`crates/oxc_minifier/docs/ASSUMPTIONS.md:59-67`).

**`with` is not handled at all.** It's a stated assumption that code never uses
it (`ASSUMPTIONS.md:33-42`). **Direct `eval`** sets `ScopeFlags::DirectEval`
on its scope (`builder.rs:2988`) and propagates it to every ancestor on scope
exit (`builder.rs:996-1005`). The mangler then keeps every name in such a
scope; the compressor guards transforms with `contains_direct_eval()`. In the
compressor and mangler that costs 256 + 16 lines that mention `eval`, across
13 compressor files (`grep -rn eval crates/oxc_minifier/src`, excluding
`generated/`).

**Staying correct while the compressor mutates.** The compressor does not
re-run semantic between passes. Every AST removal must go through
`replace_expression` / `drop_expression` / `drop_statement`, which run a
`DroppedSubtreeCollector` over the discarded subtree and mark its reference ids
in a per-pass `BitSet` (`crates/oxc_minifier/src/traverse_context/ecma_context.rs:438-442`,
`551-562`; `state.rs:34-55`). At pass end `flush_pass_changes` prunes those ids
from each symbol's reference list in one batch, so reference counts stay exact
(`compression_pass.rs:299-347`). If a pass dropped an `eval` call, a gated walk
re-derives the `DirectEval` flags (`compression_pass.rs:42-63`, `411-433`).
Debug builds check both directions: no pruned reference is still in the tree
(`compression_pass.rs:76-91`), and no live reference list names a node that's
gone (`compression_pass.rs:113-140`). The precondition is spelled out on
`build_with_scoping` (`compressor.rs:24-43`). The mangler sidesteps all of
this by building a fresh `Scoping` (`lib.rs:180-186`).

## 4. Compressor

**Fixed-point loop, capped.** `Normalize` runs once (while to for, const to
let, drop needless `"use strict"`; `compressor.rs:59-64`), then
`run_peephole_pass` repeats until no pass requests a revisit
(`compressor.rs:106-142`). With no `max_iterations` set, a debug assert fires
past 10 iterations and the loop stops (`compressor.rs:133-136`). Real inputs
converge fast: `tasks/minsize/minsize.snap` shows 2 iterations for react,
jquery, lodash, d3; 3 for three.js; 4 for typescript.js.

**One traversal per pass, every rule interleaved.** A pass is a single
`traverse_mut_with_ctx(&mut PeepholeOptimizations, ...)`
(`compression_pass.rs:382-400`). All rules fire bottom-up in `exit_*` hooks;
`exit_expression` matches on the node kind and runs its folds in a fixed order,
e.g. a `BinaryExpression` runs 10 rules in sequence (`peephole/mod.rs:535-668`).
The traverse is a generated copy with an ancestor stack, so a rule can ask
about its parent (`crates/oxc_minifier/src/minifier_traverse.rs:1-26`,
`generated/ancestor.rs`, 18,455 lines).

**Local peepholes** (most of the 14,122 lines): constant folding
(`fold_constants.rs`, 1,466), boolean-context minimization, if to `&&`/ternary
(`minimize_if_statement.rs`, `minimize_conditional_expression.rs`), syntax
substitution (`substitute_alternate_syntax.rs`, 2,136), known-method folding
(`replace_known_methods.rs`).

**Statement-list analyses**: `minimize_statements` (2,134 lines) joins vars,
merges expression statements into sequences, folds `return`/`throw` into
sequences, and runs esbuild's single-use substitution, which moves a
declaration's initializer into its only use when nothing between them could
observe the reorder (`peephole/minimize_statements.rs:1448-1470`, citing
esbuild's `substituteSingleUseSymbolInExpr`). It also inlines a single-use
function declaration into the assignment that uses it (`minimize_statements.rs:463-484`).

**Whole-program analysis, small and targeted.** Dead declarations go by
reference count. Cycles of dead functions (`function a(){b()} function b(){a()}`)
need reachability, which `symbol_liveness` adds as a candidate graph rebuilt
after each flush (`symbol_liveness/mod.rs:1-40`).

**Inlining model is a size heuristic, no cost model.** A `const`-like binding
with a known constant inlines if it has 1 read, or if the value is an integer in
`[-99, 999]`, a string of 3 bytes or fewer, a boolean, `null` or `undefined`
(`symbol_value.rs:132-146`). There's no general function inliner; the roadmap
lists it as future work (`crates/oxc_minifier/docs/ROADMAP.md:26`).

**Side-effect model** lives in `oxc_ecmascript` as traits:
`MayHaveSideEffects` over a `MayHaveSideEffectsContext`
(`crates/oxc_ecmascript/src/side_effects/mod.rs:25-30`, `context.rs:15-59`).
The context answers `is_global_reference`, `annotations()`,
`manual_pure_functions`, `property_read_side_effects`,
`property_write_side_effects`, `unknown_global_side_effects`. A property read is
pure only if the object is a known global with a known property (`Math.PI`), a
known 3-level chain (`Object.prototype.hasOwnProperty`), or `.length` on an
array or string, unless the option says all reads are pure
(`side_effects/expressions.rs:473-515`). The known-globals list is ported from
Rolldown and Rollup (`ASSUMPTIONS.md:120-129`, `known_globals.rs`, 619 lines).

**World assumptions are written down.** 296 lines of `ASSUMPTIONS.md`: no
monkey-patched built-ins, no `document.all`, no `with`, pure coercion methods,
no TDZ violations, eval-declared vars stay inside the eval, known globals exist,
`Function.prototype.toString` isn't relied on (`ASSUMPTIONS.md:7-190`). Options
are terser-shaped and few (`crates/oxc_minifier/src/options.rs:8-56`): target,
`drop_console`, `join_vars`, `sequences`, `unused`, `keep_names`, `treeshake`,
`max_iterations`.

## 5. Mangler

This is the cleanest layer in oxc and the one most worth studying. It's a
5-stage pipeline over `Scoping`, each stage a typed value
(`crates/oxc_mangler/src/lib.rs:395-424`).

**Stage 1, constraints** (`lib.rs:544-607`). A symbol is a candidate unless it's
in the root scope and top-level mangling is off (default off for scripts, on
for modules and CommonJS, `lib.rs:63-67`), or it's exported, or its scope has
direct eval, or its name is reserved, `arguments`, a CommonJS wrapper name, or
kept by `keep_names` (`lib.rs:596-607`).

**Stage 2, slot assignment: greedy coloring by scope-tree liveness**
(`lib.rs:620-792`). A slot is an integer; 2 symbols share a slot only when their
live ranges never overlap. Each slot has a `BitSet` over all scopes recording
where it's live (`lib.rs:637`). The algorithm walks scopes in id order, which is
pre-order, so parents come before children (`lib.rs:646`):

1. Collect the scope's candidate bindings and sort them by `SymbolId`, which is
   declaration order (`lib.rs:658-670`).
2. Reusable slots are existing slots whose bitset lacks this scope, taken
   lowest-first, then fresh slots for the rest (`lib.rs:675-701`).
3. For each symbol, mark its slot live from every use scope (references,
   redeclarations, the declaring node's scope, and for catch parameters the
   catch body) walking up toward the binding scope, stopping at the binding
   scope or any of its ancestors, or at a scope already marked
   (`lib.rs:705-768`). The early stop on an already-marked scope is what keeps
   this near-linear, and a debug assert checks the marked chain is contiguous.

Siblings never share within one scope (the zip of bindings to distinct slots),
but a function's locals reuse an outer slot whose symbol is never used inside
that function. That's esbuild's #2614 trick, credited in the doc comment
(`lib.rs:172-226`). A named function expression whose name a body `var`
shadows gets its shadower's slot (`lib.rs:770-787`).

**Stage 3, ranking** (`lib.rs:797-813`). Each slot's frequency is the sum of
resolved reference counts of its symbols. Declarations don't count. Sort
descending.

**Stage 4, names** (`lib.rs:827-862`). Generate `base54(0), base54(1), ...`,
skipping keywords, kept names, any name still referenced as an unresolved global,
root bindings that won't be renamed, and eval-visible names. The alphabet is a
fixed string ordered by measured character frequency across a benchmark corpus,
digits last (`base54.rs:9-31`); the first character draws from 54, later ones
from 64 (`base54.rs:46-70`).

**Stage 5, apply** (`lib.rs:870-898`). Names come shortest first; for each
length bucket, take that many hottest slots, then hand the names out in slot
order (source order) so neighbors get similar names, which gzip likes. The
comment credits Closure's `RenameVars`. Names land in `Scoping` via
`set_symbol_names`, never in the AST (`crates/oxc_semantic/src/scoping.rs:452`).

**Labels** get names by nesting depth: siblings reuse, nested chains differ
(`crates/oxc_mangler/src/labels.rs:1-17`). **Private class members** get a
per-class counter that skips names used by enclosing classes (`lib.rs:426-470`).
**Property mangling** is a separate 1,011-line module in the minifier with a
collect, assign, rewrite split so bundlers can share one mapping across files
(`crates/oxc_minifier/src/property_mangler.rs:1-9`), and an assumption that
mangled names are never read dynamically (`ASSUMPTIONS.md:192`).

The memory cost: one `BitSet` of `scopes_len` bits per slot, so slots times
scopes bits. For a file with 2,000 scopes and 500 slots that's 125 KB, fine.

## 6. Printer

**Buffer**: `CodeBuffer` wraps a `Vec<u8>` with a UTF-8 invariant
(`crates/oxc_data_structures/src/code_buffer.rs:49-56`). Codegen state is a
handful of byte offsets, not tokens (`crates/oxc_codegen/src/lib.rs:120-180`).

**Parens**: esbuild's scheme. `GenExpr::gen_expr(p, precedence, ctx)`
(`gen.rs:35-43`), where `Precedence` is an ordered enum
(`crates/oxc_syntax/src/precedence.rs:18`) and `Context` is a `u8` bitset with
`FORBID_IN`, `FORBID_CALL`, `TAGGED_TEMPLATE` (`context.rs:14-30`). Each node
calls `p.wrap(precedence >= X, ...)` (41 sites in `gen.rs`). Binary and logical
chains print with an explicit stack to avoid recursion, ported from esbuild
(`binary_expr_visitor.rs:1-3`).

**Spaces and semicolons are lazy.** `print_space_before_identifier` emits a
space only if the last byte is an identifier byte (a 256-entry table) or a
recorded offset says one is forced (`lib.rs:71`, `717-724`). In minify mode a
statement end sets `needs_semicolon` instead of printing `;`, and the next
statement prints it only if needed, so `}` closes a block with no trailing
semicolon (`lib.rs:809-823`). `need_space_before_dot` records where an integer
ended so `1 .toString()` keeps its space (`lib.rs:1137-1144`).

**Numbers**: integers under 1,000 print via `itoa`; others go through
`zmij_ecma` (shortest round-trip), drop a leading `0.` and `e+`, and try
`.00012` to `12e-5` and `12000` to `12e3`, keeping the shorter
(`crates/oxc_ecmascript/src/number_literal.rs:8-70`). I didn't find a hex
candidate in that function **(unverified that hex is never chosen)**.

**Strings**: in minify mode the opening quote is deferred until the first byte
that needs escaping, so strings with no quotes are scanned once
(`str.rs:49-65`). Then it counts `'`, `"`, and for template-eligible strings
`` ` `` and `${`, and picks the cheapest, ties going backtick, double, single
(`str.rs:259-300`).

**Regex and templates** print raw. A regex after `/` or before `script` after
`<` gets a space (`gen.rs:1522-1544`); templates print quasis raw
(`gen.rs:2407-2427`).

**Source maps** are behind a `sourcemap` Cargo feature; every
`add_source_mapping` call is a no-op stub without it (`lib.rs:1151-1259`). The
builder is 1,060 lines (`sourcemap_builder.rs`). Legal comments have 5 modes:
none, inline, end of file, linked, external (`options.rs:150`, `170-182`).

## 7. Parallelism and incrementality

None inside the pipeline. No crate in the minify path depends on rayon (only
`crates/oxc_linter/Cargo.toml` does). One file is one sequential run. Reuse
across files is memory only: `Mangler::new_with_temp_allocator` takes an arena
you reset between files (`crates/oxc_mangler/src/lib.rs:254-302`), and
`oxc_allocator` has an `AllocatorPool` behind a feature
(`crates/oxc_allocator/src/pool/`). `Mangler::with_stats` lets a caller pass the
first semantic pass's counts to skip the second count walk
(`lib.rs:311-319`; used at `crates/oxc_minifier/src/lib.rs:182-184`). Nothing
is cached across runs.

## 8. Correctness machinery

- **Unit fixtures**: `crates/oxc_minifier/tests/` holds 23,698 lines in 51
  files: 6,183 `test(input, expected)` and 1,183 `test_same` calls in 814
  `#[test]` fns, plus option variants (`grep -c` over `tests/`). The expected
  side is also parsed and printed, so whitespace never matters
  (`tests/mod.rs:33-40`). An iteration-count variant asserts the pass count and
  idempotency together (`tests/mod.rs:58-80`). There's a file of esbuild's own
  cases (`tests/peephole/esbuild.rs`).
- **test262 and Babel idempotency**: `cargo coverage` minifies every non-negative
  strict test262 file with `CompressOptions::smallest()`, prints, re-runs, and
  demands byte-identical output (`tasks/coverage/src/tools.rs:654-685`,
  `driver.rs:133-149`). Snapshot: 45,222/45,226 pass, 1,869/1,869 Babel
  (`tasks/coverage/snapshots/minifier_test262.snap`, `minifier_babel.snap`).
  This checks stability, not meaning.
- **Runtime**: a separate run executes minified test262 in Node and diffs the
  verdict, 17,430/18,403 passing; most failures are Annex B and eval-env cases
  the assumptions exclude (`tasks/coverage/snapshots/runtime.snap`,
  `tasks/coverage/src/runtime/mod.rs:385-422`). That run passes `mangle: None`.
- **Size snapshot**: `cargo minsize` writes exact byte and gzip counts for 12
  libraries next to esbuild's, plus iteration counts, so any size change shows
  in review (`tasks/minsize/README.md`, `minsize.snap`).
- **Incremental-scoping guards** in debug builds, described in section 3: the
  whole test and coverage corpus doubles as a detector for drop sites that
  bypass the helpers.
- **Lexer differential**: `lexer_diff.rs` runs the SIMD lexer on each CPU feature
  set against the parser's lexer as oracle (`lexer_test262.snap`: 52,300/52,308).
- **No fuzzer** in the tree (`find . -iname '*fuzz*'` is empty) and no reducer.

## What shave could take

**Lexer**

- Copy: the 16-byte packed token with no value, plus a side map of decoded
  strings keyed by start offset for the rare escaped token
  (`lexer/token.rs:9-54`, `lexer/mod.rs:132-138`). The 27 site scripts are
  mostly ASCII without escapes, so almost every token is a span.
- Copy: parser-driven re-lex for `/` and `}` (`cursor.rs:301-312`). It's about
  130 lines and has no heuristics to get wrong.
- Skip: the standalone SIMD lexer and `oxc_simd` (20,000 lines) and the
  multi-ISA comment matchers. At 50 Mbps and 27 small files, scan speed won't
  show; a byte table and `memchr` cover it. Dialect saves the TS re-lex paths
  and JSX lexing, about 200 lines.

**Parser and AST**

- Copy: arena AST with boxed variants so every enum is 16 bytes, guarded by
  `size_of` asserts in a test (`oxc_ast/src/lib.rs:108-124`). Cheap to write,
  and it keeps node size an explicit decision.
- Copy: comments off-tree with an `attached_to` offset and a lex-time
  classification, so `/*!` survives and `@__PURE__` becomes a bool on the call
  (`comment.rs:184-221`).
- Drop: TS, JSX, classes, generators, labels, `with`. That's 3,943 parser
  lines, `ast/ts.rs` (1,930), and most of the 67,639 generated lines, which
  shave won't generate anyway. A hand AST for the dialect is maybe 1,500 lines.

**Scope analysis**

- Copy: struct-of-arrays tables with `NonMaxU32` ids and deferred resolution
  (one flat list, walk up the parent chain at the end; `builder.rs:736-785`).
  Hoisting and forward references fall out for free, which matters with 1,294
  `var` declarations.
- Skip: the incremental `PassChanges` journal and its 3 debug guards
  (roughly 600 lines across `compression_pass.rs`, `state.rs`,
  `dropped_subtree_collector.rs`). For 27 small files, rebuilding scoping after
  each pass costs microseconds and can't go stale. oxc rebuilds before the
  mangler anyway.
- Dialect drops: `DirectEval` propagation and every eval guard (272 lines that
  mention eval), the class table, Annex B and parameter-environment workarounds
  (`builder.rs:880-927`). Keep the `arguments` rule (`builder.rs:787-797`), since
  the site uses `arguments` twice.

**Compressor**

- Copy: one bottom-up traversal per pass with rules dispatched by node kind in
  `exit_expression` (`peephole/mod.rs:535-668`), and a capped fixed-point loop
  driven by a "changed" flag. Expect 2 passes (`minsize.snap`).
- Copy: the written assumptions file (`ASSUMPTIONS.md`). shave's version is
  shorter and stronger: no getters, setters or Proxy on the site means
  `property_read_side_effects = None` is true there, which frees the 343
  computed reads. Reads off `null`/`undefined` still throw, so keep a nullish
  check that oxc's `None` mode skips (`expressions.rs:481`).
- Start with: constant folding, boolean context, if to `&&`/ternary, join vars,
  sequences, and esbuild's single-use substitution (`minimize_statements.rs:1448`).
  oxc's 3-byte-string / small-integer inline rule (`symbol_value.rs:132-146`) is
  a 15-line heuristic worth copying as is. Skip `symbol_liveness` (668 lines)
  until dead function cycles show up in the site, and the class, private
  member, import/export and generator rules (several thousand lines).

**Mangler**

- Copy the whole algorithm: liveness bitsets per slot over the scope tree,
  greedy lowest-free-slot assignment in pre-order, frequency ranking, then
  source-order handout within a length bucket (`lib.rs:620-898`). Without eval,
  keep_names, CommonJS and private members, the core is about 400 lines.
- Change: count declarations in slot frequency, and consider a per-corpus
  character alphabet (terser computes one per file) instead of oxc's fixed
  string (`base54.rs:30`). Measure both against gzip and brotli on the site.
- Decide top level once: the `window.Lens*` globals are property writes, so
  they never collide with mangled bindings, but whether top-level `var`s are
  manglable depends on whether the scripts run as classic scripts (oxc
  defaults to off for scripts, `lib.rs:63-67`).

**Printer**

- Copy: esbuild/oxc precedence plus a `u8` context bitset, lazy semicolons,
  space-before-identifier by last byte, deferred quote choice, and the number
  shortener (`lib.rs:717-823`, `str.rs:49-300`, `number_literal.rs:8-70`). About
  2,500 lines for the dialect.
- Skip: source maps (1,060 lines plus every mapping call), legal-comment modes
  beyond inline, TS and JSX printing.

**Correctness**

- Copy: `test(input, expected)` with both sides normalized through
  parse-and-print, and the idempotency check (print, reminify, compare;
  `driver.rs:133-149`). Copy the size snapshot with iteration counts.
- Add what oxc lacks: a differential run that executes original and minified
  site scripts and compares behavior. oxc's idempotency suite proves stability,
  and only its unmangled Node runtime run checks meaning.
