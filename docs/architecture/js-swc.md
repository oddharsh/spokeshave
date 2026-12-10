# SWC 1.x minifier, layer by layer

Source: github.com/swc-project/swc at `0d9e9a7e25956a3a337f82ec32a8f1ad6860aa18` (2026-12-07), shallow clone at `~/noodling/arch-study/swc`. Every path below is relative to that root. Read 2026-12-07. Nothing was built or run; claims marked **(unverified)** are inferred, not read.

SWC's minifier is a Rust port of terser's compressor and mangler, sitting on SWC's general compiler stack: a hand-written lexer and parser, a `Box`-based AST, a hygiene system built on `(Atom, SyntaxContext)` pairs, and a codegen crate shared with the transpiler. The port is visible in the option names (`crates/swc_ecma_minifier/src/option/mod.rs:213` links terser's compress-options page) and in the structure of the optimizer ("similar to `node.optimize` of terser", `crates/swc_ecma_minifier/src/compress/optimize/mod.rs:61`).

## Pipeline and code size

The `swc` crate's minify path runs, in order (`crates/swc/src/lib.rs:1138-1158`):

1. `paren_remover` strips `ParenExpr` nodes.
2. `resolver(unresolved_mark, top_level_mark)` stamps every identifier with a `SyntaxContext`.
3. `swc_ecma_minifier::optimize` (`crates/swc_ecma_minifier/src/lib.rs:92-228`): global defs, `info_marker` (comments to marks), DCE, the compressor loop, DCE again, `postcompress`, one more pure pass with `join_vars`, mangle names, mangle props, merge exports.
4. `hygiene()` only when the mangler is off (it already renames).
5. `fixer` puts parentheses back where precedence needs them.
6. `Emitter` prints.

| Layer                              | Path                                                                                           | Lines (no tests/fixtures) |
| ---------------------------------- | ---------------------------------------------------------------------------------------------- | ------------------------- |
| Lexer                              | `crates/swc_ecma_parser/src/lexer`                                                             | 5,437                     |
| Parser (incl. 5,513 TS, 680 JSX)   | `crates/swc_ecma_parser/src/parser`                                                            | 24,303                    |
| AST (incl. 1,322 TS, 332 JSX)      | `crates/swc_ecma_ast/src`                                                                      | 8,623                     |
| Hygiene core (Mark, SyntaxContext) | `crates/swc_common/src/syntax_pos/hygiene.rs`                                                  | 487                       |
| Comments store                     | `crates/swc_common/src/comments.rs`                                                            | 689                       |
| Atoms (`hstr` + wrapper)           | `crates/hstr/src`, `crates/swc_atoms/src`                                                      | 3,828 + 678               |
| Resolver                           | `crates/swc_ecma_transforms_base/src/resolver`                                                 | 2,723                     |
| Usage analyzer + `ProgramData`     | `crates/swc_ecma_minifier/src/usage_analyzer`, `program_data.rs`                               | 2,891 + 817               |
| Compressor: `optimize/`            | `crates/swc_ecma_minifier/src/compress/optimize`                                               | 18,012                    |
| Compressor: `pure/`                | `crates/swc_ecma_minifier/src/compress/pure`                                                   | 12,695                    |
| External DCE (tree shaker)         | `crates/swc_ecma_transforms_optimization/src/simplify/dce/mod.rs`                              | 1,663                     |
| Shared side-effect and eval utils  | `crates/swc_ecma_utils/src`                                                                    | 6,850                     |
| Mangler (minifier glue + renamer)  | `crates/swc_ecma_minifier/src/pass/mangle_names`, `crates/swc_ecma_transforms_base/src/rename` | 525 + 2,570               |
| Property mangler + DOM/JS lists    | `crates/swc_ecma_minifier/src/pass/mangle_props.rs`, `src/lists/*.json`                        | 223 + 8,088 (JSON)        |
| Options (incl. terser shim)        | `crates/swc_ecma_minifier/src/option`                                                          | 1,215                     |
| Fixer (parens)                     | `crates/swc_ecma_transforms_base/src/fixer.rs`                                                 | 2,283                     |
| Codegen (incl. 1,470 TS)           | `crates/swc_ecma_codegen/src`                                                                  | 10,481                    |

The whole minifier crate is 41,387 lines of Rust outside tests. JS-only parsing plus the minifier stack is roughly 110k lines before you count `swc_ecma_utils` and `swc_ecma_visit`.

`crates/swc_ecma_lexer` (23,453 lines) is a separate, older crate: `swc_ecma_parser`'s `Cargo.toml` no longer depends on it, and the parser carries its own lexer in `crates/swc_ecma_parser/src/lexer`. Everything below reads the parser's copy.

## 1. Lexer

**Byte-table dispatch.** `BYTE_HANDLERS: [ByteHandler; 256]` maps the first byte to a `fn(&mut Lexer) -> LexResult<Token>` (`crates/swc_ecma_parser/src/lexer/table.rs:19-40`), credited to ratel (`table.rs:1-5`). Lowercase letters get per-letter handlers (`L_A` through `L_Z`) that match the identifier text against only that letter's keywords (`table.rs:58-62`); uppercase and `_`/`$` go to `IDN`, which skips the keyword check (`table.rs:56`). All bytes `0x80..=0xFF` go to `UNI` (`table.rs:299`).

**Batched byte search, no SIMD.** `byte_search!` scans 32 bytes per batch against a 256-entry `bool` table aligned to 64 bytes (`crates/swc_ecma_parser/src/lexer/search.rs:4-9`), "inspired by OXC". The table constructor asserts at compile time that a match can only stop on a UTF-8 boundary (`search.rs:11-35`). It's a scalar unrolled loop; I found no `memchr` or `std::simd` in the lexer. Used for line comments, strings, templates, identifiers (`crates/swc_ecma_parser/src/lexer/mod.rs:540, 759, 867, 2266, 2365`).

**Token representation.** `Token` is a fieldless `#[repr(u8)]` enum (`crates/swc_ecma_parser/src/lexer/token.rs:30-32`). The parser's buffered token is `TokenAndSpan { token, had_line_break, span }` (`token.rs:870-875`), which works out to 12 bytes **(unverified, from field sizes)**. Payloads live off to the side in one slot on the lexer state, `token_value: Option<TokenValue>` (`crates/swc_ecma_parser/src/lexer/state.rs:51`), and only the one-token lookahead carries its own copy (`NextTokenAndSpan`, `token.rs:889-892`). `TokenValue` holds `Word(Atom)`, `Str(Wtf8Atom)`, `Template(..)`, `Num(f64)`, `BigInt(Box<..>)` and `Regex(BytePos)` (`token.rs:15-28`). So numbers and strings are decoded eagerly at lex time; regex bodies are kept as a position and sliced later.

**Regex vs division and templates: the parser drives re-lexing.** The lexer never guesses. When the parser sees `/` or `/=` where an expression may start, it calls `set_next_regexp(Some(start))` and bumps, and the lexer re-reads from `start` as a regex (`crates/swc_ecma_parser/src/parser/expr.rs:3330-3341`, `crates/swc_ecma_parser/src/lexer/state.rs:143-145`). Templates work the same way: `}` lexes as `RBrace`, and `parse_tpl_element` asks for `rescan_template_token`, which resets the input to the brace and scans a template chunk (`crates/swc_ecma_parser/src/parser/expr.rs:887-890`, `crates/swc_ecma_parser/src/lexer/state.rs:455-461`). JSX and TS `>` get their own rescans (`state.rs:279-301`).

**Comments** are buffered during lexing into `CommentsBuffer { comments, pending_leading }` with checkpoints for backtracking (`crates/swc_ecma_parser/src/lexer/comments_buffer.rs:1-40`), then flushed into the shared store, which only happens if the caller passed one (`crates/swc_ecma_parser/src/lexer/mod.rs:333`).

## 2. Parser and AST memory

**Heap `Box`, no arena.** Nodes are ordinary owned structs; recursive edges are `Box<Expr>` (`BinExpr { span, op, left: Box<Expr>, right: Box<Expr> }`, `crates/swc_ecma_ast/src/expr.rs:799-808`). `Expr` is an enum of inline structs with about 40 variants including TS and JSX (`expr.rs:31-170`). The repo has a generational arena crate, `crates/swc_arena`, but no ECMAScript crate depends on it (only its own `Cargo.toml` names it).

**Size asserts are switched off.** `// assert_eq_size!(Expr, [u8; 80]);` and `// assert_eq_size!(Stmt, [u8; 56]);` are commented out (`crates/swc_ecma_ast/src/expr.rs:174`, `crates/swc_ecma_ast/src/stmt.rs:171`). Live asserts exist only below the AST: `Span` is 8 bytes (`crates/swc_common/src/syntax_pos.rs:1599`), parser `Error` is pointer-sized (`crates/swc_ecma_parser/src/error.rs:823`), `Atom` is 8 bytes (doc test at `crates/hstr/src/lib.rs:62-68`).

**Spans** are `Span { lo: BytePos, hi: BytePos }` with `BytePos(u32)` (`crates/swc_common/src/syntax_pos.rs:37-42, 1054`). Byte offsets into a `SourceMap` that concatenates files; line/col is computed only when a source map is printed.

**Identifiers** are `Ident { span, ctxt: SyntaxContext, sym: Atom, optional: bool }` (`crates/swc_ecma_ast/src/ident.rs:160-171`), about 24 bytes **(unverified)**. The binding key everywhere downstream is `pub type Id = (Atom, SyntaxContext)` (`ident.rs:510`).

**Atoms** (`hstr`): an 8-byte tagged pointer (`crates/hstr/src/lib.rs:108-112`). Strings up to 7 bytes are stored inline in the word (`crates/hstr/src/tagged_value.rs:37`, `crates/hstr/src/dynamic.rs:172`); longer ones go into a `ThinArc` with a precomputed hash (`dynamic.rs:240-241`) in a thread-local global store that is never freed by default (`dynamic.rs:100-108`, `lib.rs:100-106`). Equality is pointer equality within a store (`lib.rs:72-80`).

**Comments** are kept outside the tree, keyed by position: `SingleThreadedComments { leading, trailing }`, each an `Rc<RefCell<FxHashMap<BytePos, Vec<Comment>>>>` (`crates/swc_common/src/comments.rs:411-419`), with `Comment { kind, span, text: Atom }` (`comments.rs:634-639`). Leading comments hang off a node's `span.lo`. `has_flag(lo, "PURE")` matches `@__PURE__` and `#__PURE__` (`comments.rs:90-92, 548`). Because the compressor moves and rebuilds nodes, the minifier converts annotations into hygiene marks before compressing: `info_marker` applies `marks.pure` or `marks.noinline` to a `CallExpr`'s `ctxt` (`crates/swc_ecma_minifier/src/metadata/mod.rs:100-125`), and reads `#__NO_SIDE_EFFECTS__` on function decls (`metadata/mod.rs:205-252`). Legal comments (`@lic`, `@preserve`, `@copyright`, `@cc_on`, `/*!`) are filtered after minification, copied from terser's rule (`crates/swc_compiler_base/src/lib.rs:515-522`).

**Passes.** Parse builds the AST directly; `reparse_expr_as_pat` converts cover grammar to patterns for arrows and destructuring (`crates/swc_ecma_parser/src/parser/pat.rs:211`). Deep recursion is guarded with `stacker::maybe_grow` (`crates/swc_ecma_parser/src/parser/stmt.rs:728`). Everything after parsing is a separate visitor pass over the tree.

## 3. Scope analysis: Marks, SyntaxContext and three analyzers

This is the part of SWC most unlike terser or a typical symbol table, so it gets the long treatment.

### The hygiene model

SWC borrowed rustc's macro hygiene. A **`Mark(u32)`** is a fresh id with a parent (`crates/swc_common/src/syntax_pos/hygiene.rs:93-99`). `Mark::fresh(parent)` pushes `MarkData { parent }` onto a global `Vec` behind a `Mutex` (`hygiene.rs:136-150`, `crates/swc_common/src/syntax_pos.rs:94-100`). A **`SyntaxContext(u32)`** is an index into an interned chain of marks: `SyntaxContextData { outer_mark, prev_ctxt }` (`hygiene.rs:35, 86-89`). `ctxt.apply_mark(m)` looks up `(ctxt, m)` in a global `FxHashMap` and allocates a new context id on a miss (`hygiene.rs:382-405`); `outer()` returns the last mark applied (`hygiene.rs:467`). `has_mark` walks the chain (`hygiene.rs:346-368`). All of this lives in `GLOBALS`, a scoped thread-local, and every lookup takes a `Mutex` (`hygiene.rs:319-323`).

So a binding's identity is its name plus a 4-byte context id. Two `Ident`s refer to the same variable exactly when `(sym, ctxt)` match. There's no symbol table index on the node and no pointer to a declaration.

### The resolver (one pass, before minification)

`resolver` walks a clean AST (all contexts empty) and assigns contexts (`crates/swc_ecma_transforms_base/src/resolver/mod.rs:16-135` is the doc comment, `136` the entry). Each function or block scope gets `Mark::fresh(top_level_mark)` (`resolver/mod.rs:284-292`); the scope's `SyntaxContext` is materialized lazily, only when something is declared in it (`resolver/mod.rs:205-213`). Scopes are a parent-linked chain on the Rust stack, each with `declared_symbols: FxHashMap<Atom, DeclKind>` (`resolver/mod.rs:171-190`).

Hoisting is a two-phase walk per statement list: a `Hoister` sub-visitor first declares `var` and function names into the enclosing function scope, skipping `let`/`const` inside blocks (`in_block`), then the normal walk resolves references (`resolver/mod.rs:1195-1214, 1296-1325, 1792-1826`). A reference walks up the chain with `scope_for_ref` and copies the declaring scope's context into the reference's `ctxt` (`resolver/mod.rs:367-424`); a declaration stamps the current scope's context (`modify`, `resolver/mod.rs:427-446`). An unresolved name gets `unresolved_mark`, which is how later passes recognize globals. `undefined`, `NaN` and `Infinity` declared at script top level still resolve as globals (`resolver/mod.rs:403-409`).

TDZ isn't modeled: `let` is hoisted to its block and the minifier states in `crates/swc_ecma_minifier/AGENTS.md:39-40` that TDZ violations are assumed absent. The resolver has no `eval` or `with` logic at all; that falls to the consumers.

### The usage analyzer (re-run every compressor pass)

`analyze()` builds `ProgramData { vars: FxHashMap<Id, VarUsageInfo>, scopes, .. }` (`crates/swc_ecma_minifier/src/program_data.rs:22-48`). This is SWC's version of terser's `reduce_vars` bookkeeping. `VarUsageInfo` is a 28-bit flag word (`DECLARED`, `REASSIGNED`, `USED_ABOVE_DECL`, `IS_FN_LOCAL`, `EXECUTED_MULTIPLE_TIME`, `INDEXED_WITH_DYNAMIC_KEY`, `PURE_FN`, and so on, `program_data.rs:50-112`) plus counters (`ref_count`, `usage_count`, `assign_count`, `callee_count`, `property_mutation_count`), an inferred type, and a per-variable map of accessed string properties (`program_data.rs:122-150`). The layout is array-of-structs in a hash map keyed by `(Atom, SyntaxContext)`; no u32 symbol ids.

The analyzer recurses with `with_child`, which builds a child storage and merges it into the parent on exit (`crates/swc_ecma_minifier/src/usage_analyzer/analyzer/mod.rs:95-122`). That merge is where cross-scope facts such as `USED_IN_NON_CHILD_FN` get computed **(unverified detail)**.

**`with`, `eval`, `arguments`.** Per scope, a 5-bit `ScopeData` holds `HAS_WITH_STMT`, `HAS_EVAL_CALL`, `USED_ARGUMENTS`, `IS_FN`, `IS_ARROW` (`program_data.rs:114-120`). They're set by a name check: any call whose callee is an identifier named `eval` (`usage_analyzer/analyzer/mod.rs:633-637`), any `with` statement (`mod.rs:1689-1692`), any read of `arguments` (`mod.rs:157-160`). The compressor then bails on whole scopes: inlining, unused-var removal, IIFE inlining and sequence merging all check the flags (`crates/swc_ecma_minifier/src/compress/optimize/inline.rs:45-49`, `compress/optimize/unused.rs:127, 160, 614, 794`, `compress/optimize/iife.rs:167, 381, 519, 575`, `compress/optimize/sequences.rs:556, 690`). I count 45 lines mentioning eval/with flags and 36 mentioning `arguments` across `compress/` and the analyzer. The direct cost is small; the indirect cost is that every transform has to remember to ask.

### Staying correct while the AST mutates

SWC doesn't maintain the analysis incrementally. The compressor throws `ProgramData` away and calls `analyze()` again at the start of every optimizer pass (`crates/swc_ecma_minifier/src/compress/mod.rs:182`), plus once more for decl hoisting (`compress/mod.rs:91`) and once for property mangling (`crates/swc_ecma_minifier/src/pass/mangle_props.rs:139`). Within one pass, a few transforms patch counts by hand when they duplicate a reference (`compress/optimize/inline.rs:347, 728`, `compress/optimize/iife.rs:1079, 1128, 1160`); most rely on the next pass's fresh analysis.

Hygiene keeps duplicated code sound. When a function body is copied into a call site, `inline_ident` collects every binding the copy declares, makes a `Mark::new()`, and re-contexts those bindings so two copies never share `(sym, ctxt)` (`compress/optimize/inline.rs:889-900`). The comment says why: the renamer "relies on the fact no distinct var has same ctxt".

## 4. Compressor

### Pass structure and the "changed" flag

`Compressor::optimize_unit_repeatedly` (`crates/swc_ecma_minifier/src/compress/mod.rs:81-120`) runs an optional decl hoister, then loops: `changed = false; optimize_unit(); pass += 1; if !changed break` (`compress/mod.rs:105-112`). Each `optimize_unit` runs two visitors back to back (`compress/mod.rs:124-199`):

1. **`pure_optimizer`**: stateless local peepholes that need no usage data. `join_vars` is enabled only from pass 2 on (`compress/mod.rs:154-160`).
2. **`analyze` then `optimizer`**: the terser-style `node.optimize`, which reads `ProgramData` (`compress/mod.rs:182-197`).

The loop stops when neither visitor set `changed`, when `pass > passes` (`passes: 0` means unlimited, `compress/mod.rs:126`), or it panics with "Infinite loop detected" at pass 200 (`compress/mod.rs:136-143`). Default `passes` is 2 (`crates/swc_ecma_minifier/src/option/mod.rs:493-495`). Terser's default is 1 **(unverified, terser not read here)**.

"Changed" detection is manual: each transform writes `self.changed = true`, and I count 340 such sites under `compress/`. The `report_change!` macro next to them is only a debug log (`crates/swc_ecma_minifier/src/macros.rs:1-11`). No AST hashing or diffing. A transform that rewrites without setting the flag ends the loop early; one that sets it while making a no-op change loops until the cap.

Around the loop, `optimize()` runs SWC's own tree shaker before and after (`crates/swc_ecma_minifier/src/lib.rs:156, 165, 230-268`), itself a fixed point on `visitor.changed()` (`lib.rs:245-265`). That DCE is a separate crate with a variable-usage graph and Tarjan SCC to drop unused cycles (`crates/swc_ecma_transforms_optimization/src/simplify/dce/mod.rs:3, 80-136`). Terser has no equivalent standalone shaker; this is an SWC addition.

### Terser mapping

| Terser concept                                                         | SWC location                                                                                                                      |
| ---------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `OPT(AST_*)` per-node optimize                                         | `compress/optimize/mod.rs` `VisitMut` (3,722 lines), `visit_mut_expr` at `:2064`                                                  |
| `reduce_vars` / `SymbolDef` stats                                      | `usage_analyzer/` + `program_data.rs`                                                                                             |
| `tighten_body`: `collapse_vars`, `sequences`, `join_vars`, `if_return` | `compress/optimize/sequences.rs` (2,919), `compress/optimize/if_return.rs`, `compress/pure/vars.rs`, `compress/pure/if_return.rs` |
| `drop_unused`                                                          | `compress/optimize/unused.rs` (1,971) plus external DCE                                                                           |
| `inline` levels 1 to 3                                                 | `compress/optimize/inline.rs`, `compress/optimize/iife.rs` (1,738); levels documented at `option/mod.rs:307-313`                  |
| `evaluate`, `unsafe_*`                                                 | `compress/pure/evaluate.rs`, `compress/optimize/evaluate.rs`, `compress/optimize/unsafes.rs`                                      |
| `hoist_props`                                                          | `Vars::hoisted_props`, `compress/optimize/mod.rs:256-257`, `compress/optimize/props.rs`                                           |
| `pure_funcs`, `@__PURE__`                                              | `metadata/mod.rs:100-140` turns them into `marks.pure`                                                                            |
| compress option JSON                                                   | `option/terser.rs:270` `into_config` maps terser keys onto `CompressOptions`                                                      |

Divergences I found in the code:

- **The pure/optimizer split.** Terser has one `optimize` per node. SWC peels off a context-free `Pure` visitor (`compress/pure/mod.rs:44-91`), which is what lets it run in parallel (section 7).
- **Re-analysis per pass** instead of terser's `reset_opt_flags` (there's a literal `// TODO: reset_opt_flags` at `compress/mod.rs:184`).
- **Missing terser features**: `wrap`, `enclose` and the `rename` pass are empty `TODO` blocks, the last gated off by `DISABLE_BUGGY_PASSES` (`lib.rs:86, 133-150`).
- **SWC-only passes**: `static_alias.rs` (640 lines, aliases repeated static method or global object reads behind `unsafe_hoist_*` options, `option/mod.rs:436-456`), `drop_console.rs`, `rest_params.rs`.
- **Behavior notes** where SWC copies terser on purpose ("I don't know why, but terser preserves this", `compress/optimize/unused.rs:58`; `compress/optimize/arguments.rs:15`; `compress/optimize/sequences.rs:227-236`).

### Inlining decisions

The optimizer stashes candidates in `Vars`: `lits` (cheap to clone, always inline), `lits_for_cmp`, `lits_for_array_access`, `simple_functions` (copy into callee position), `vars_for_inlining` (single-use moves) (`compress/optimize/mod.rs:250-277`). A var becomes a single-use move when it's declared, not reassigned or exported, assigned once, and referenced once (`compress/optimize/inline.rs:397-409`), with per-kind vetoes: regexes only when fn-local and not in a loop, `this` only when fn-local (`inline.rs:410-425`). Function copies use a size model: `cost_limit = 3 + 2 * params + body_cost` against `expr.size()` (`inline.rs:547-592`); arrow copies are capped at cost 8 (`inline.rs:304`). Substitution happens in `visit_mut_expr` on identifier leaves (`compress/optimize/mod.rs:2064-2088`).

### Side-effect model

`may_have_side_effects(expr, ExprCtx)` lives in `swc_ecma_utils` and recurses with a depth budget (`remaining_depth: 6`, set at `compress/optimize/mod.rs:79`; checked at `crates/swc_ecma_utils/src/lib.rs:3787-3790`). Reading an unresolved global counts as a side effect (it may throw `ReferenceError`) unless the name is one of 16 safe-listed globals such as `Math`, `Object`, `document` (`crates/swc_ecma_utils/src/lib.rs:3792-3819`); declared bindings are always pure to read. Member reads are impure by default: only `Math.x`, string-literal methods, and object or function literals without getters, setters, computed keys or `__proto__` pass (`lib.rs:3852-3935`). A curated list of globals with pure property access (`JSON`, `Math`, `setTimeout`, ...) sits in `crates/swc_ecma_minifier/src/usage_analyzer/util.rs:3-30`. `pure_getters` only appears in one compressor check (`compress/optimize/unused.rs:457`).

The world model is spelled out as a contract in `crates/swc_ecma_minifier/AGENTS.md:17-54`: `toString`/`valueOf` are pure, `undefined`/`NaN`/`Infinity` aren't redefined, no `arguments.callee`, no Proxy or `.watch()` on plain objects, no TDZ violations, arithmetic never throws. Review policy explicitly refuses extra logic for monkey-patched globals, direct `eval` bindings, and `with` name resolution (`AGENTS.md:56-72`). `pristine_globals` defaults on, `toplevel` and all `unsafe_*` off (`option/mod.rs:539-567`).

## 5. Mangler

**Who renames.** `mangle_names` first mangles labels and private names in one hook-based traversal (`crates/swc_ecma_minifier/src/pass/mangle_names/mod.rs:28-30`), then runs the generic hygiene renamer from `swc_ecma_transforms_base::rename` in mangle mode (`mangle_names/mod.rs:40-55`; `MANGLE = true`, `RESET_N = false`, `mod.rs:72-77`). The same renamer in normal mode is SWC's `hygiene()` pass, so the mangler and hygiene share one scope tree builder.

**Scope tree.** The renamer re-analyzes the final AST into a `Scope { kind, data, children: Vec<Scope> }` tree where each node has `all: FxHashSet<Id>` (every id used in this scope or below) and `queue: FxIndexSet<Id>` (bindings declared here, in encounter order) (`crates/swc_ecma_transforms_base/src/rename/analyzer/scope.rs:24-56`). `prepare_renaming` unions children's `all` into parents bottom-up (`scope.rs:99-115`).

**Assignment.** Per scope, a counter `n` starts at 0 and the scope walks its `queue` (`scope.rs:377-420`). For each binding it encodes `n` to a name, skips reserved words and names in `preserved_symbols` or `reserved_output_symbols`, and accepts the first name where `can_rename` holds: no _other_ id already given that name is in this scope's `all` set (`scope.rs:284-298`). The record of given names is a `ReverseMap`, a linked list of per-scope maps where `next()` pushes a child frame onto its parent (`crates/swc_ecma_transforms_base/src/rename/analyzer/reverse_map.rs:27-32`, `scope.rs:322`). Siblings each get a frame off the same parent, so they don't see each other's names and reuse `a`, `b`, `c` freely. A child also reuses a parent's name when the parent's binding isn't referenced in the child. That's the slot reuse terser gets from its own scope walk. There's no frequency sort of bindings: order is declaration order.

**Alphabet.** `CharFreq::compute` prints the whole program once with the minifying codegen into a byte histogram, then subtracts the bytes of every identifier that's about to be renamed (`crates/swc_ecma_minifier/src/util/base54.rs:202-233`). `compile` sorts the 64 chars `a-zA-Z0-9$_` by that frequency, letters before digits (`base54.rs:236-266`). `encode` is the base54 then base64 bijection terser uses, skipping reserved and strict-mode words (`base54.rs:287-327`).

**Top level, eval, preserved names.** `idents_to_preserve` keeps top-level bindings unless `toplevel` is on, plus `reserved` (`crates/swc_ecma_minifier/src/pass/mangle_names/preserver.rs:20-57`). If `contains_eval` finds `eval` or `with` (`crates/swc_ecma_transforms_base/src/rename/eval.rs:5-30`), top-level declarations aren't queued for renaming at all (`scope.rs:60-74`), and nested maps avoid names the top-level map gave out (`rename/mod.rs:262-268, 300-302`). A binding literally named `eval` is never renamed (`scope.rs:397`).

**Property mangling** collects every string property name in the program via `analyze(.., collect_property_atoms = true)`, marks names in `domprops.json` (7,771 lines) and `jsprops.json` as unmangleable, filters by `regex` and `reserved`, and assigns names from the same `Base54Chars`, skipping candidates that collide with existing property names (`crates/swc_ecma_minifier/src/pass/mangle_props.rs:15-28, 79-146`). One name per property atom program-wide; no per-object analysis.

**Cross-run cache.** `ExtraOptions::mangle_name_cache` lets a caller persist and reload the rename map (`mangle_names/mod.rs:32-38`), which is the only incrementality in the pipeline.

## 6. Printer

**Buffer.** `JsWriter<W: io::Write>` writes `&str` slices straight into any `Write` (`crates/swc_ecma_codegen/src/text_writer/basic_impl.rs:14-28, 88-110`); the minify entry passes a `Vec<u8>`. `Emitter { cfg, cm, comments, wr }` is generic over a `WriteJs` trait (`crates/swc_ecma_codegen/src/lib.rs:115-124`, `crates/swc_ecma_codegen/src/text_writer.rs:69-107`).

**Parens are a separate pass.** The codegen prints what's in the tree. `fixer` (2,283 lines) inserts `ParenExpr` where precedence or statement position needs it, comparing `op.precedence()` of parent and child (`crates/swc_ecma_transforms_base/src/fixer.rs:347-445`). The emitter keeps one tiny precedence check for non-finite numbers that print as `1/0` (`crates/swc_ecma_codegen/src/lib.rs:126-135`).

**Spaces** are decided from AST shape: for `in`/`instanceof` it asks whether the left operand `ends_with_alpha_num()`, and it forces a space only for the `-->` and `!=`/`>=` merge hazards (`crates/swc_ecma_codegen/src/lib.rs:370-410`, trait at `crates/swc_ecma_codegen/src/util.rs:9-30`).

**Semicolons.** `omit_trailing_semi` wraps the writer: `write_semi` only records a pending semicolon, any later token commits it, and a closing punct that passes `commit_pending_semi = false` drops it (`crates/swc_ecma_codegen/src/text_writer/semicolon.rs:1-12, 64-81`). That's how `;}` becomes `}` without the emitter knowing.

**Numbers** go through `swc_ecma_utils::number::minify_number` (`crates/swc_ecma_codegen/src/lit.rs:9, 386-397`): integers at or above 10,000,000 print as hex unless they end in `000` (`crates/swc_ecma_utils/src/number.rs:221-245`); otherwise Rust's `f64::to_string` (shortest round-trip), with `0.` stripped to `.`, more than 2 leading fraction zeros turned into `e-N`, and 3 or more trailing zeros into `eN` (`number.rs:247-286`).

**Strings** pick the quote that appears less often in the value and escape the other (`get_quoted_utf16`, `crates/swc_ecma_codegen/src/lit.rs:545-620`). **Regex** prints `/` + stored pattern + `/` + flags, escaping only for `ascii_only` or inline-script output (`lit.rs:70-82`). **Templates** print from `raw`, decoding escapes where it's safe (`crates/swc_ecma_codegen/src/lib.rs:1249-1330`, `crates/swc_ecma_codegen/src/template.rs`).

**Source maps** cost a `Vec<(BytePos, LineCol)>` push per token plus line and column tracking inside the writer, only when `srcmap` is `Some` (`basic_impl.rs:22-24, 84-86`).

## 7. Parallelism and incrementality

- **`Pure` runs children in parallel** above a threshold of `cpu_count() * multiplier` nodes via a `maybe_par` helper (`crates/swc_ecma_minifier/src/compress/pure/mod.rs:356-373`), backed by the `par_iter` crate under the `concurrent` feature (`crates/swc_ecma_minifier/src/util/mod.rs:459-490`). Thresholds: `HEAVY_TASK_PARALLELS = cpus * 8`, `LIGHT_TASK_PARALLELS = cpus * 100` (`crates/swc_ecma_minifier/src/lib.rs:88-90`).
- **The optimizer is sequential** because it holds `&mut ProgramData`. Only its read-only finalizer and replacer sweeps use `maybe_par` (`crates/swc_ecma_minifier/src/compress/optimize/util.rs:808, 875-947`) and the `use asm` scan (`compress/optimize/mod.rs:410-421`).
- **The renamer parallelizes child scopes** when the total rename queue exceeds 1,024 ids (`crates/swc_ecma_transforms_base/src/rename/mod.rs:274-283`, `analyzer/scope.rs:331-358`).
- The global `Mutex` around hygiene data (`crates/swc_common/src/syntax_pos/hygiene.rs:319-323`) is contended by any parallel code that applies marks **(unverified whether it shows up in profiles)**.
- Across runs: only `mangle_name_cache` (section 5). No AST or analysis cache.

## 8. Correctness machinery

| Suite                                 | Where                                                            | Size                                                                                                        | Check                                                                       |
| ------------------------------------- | ---------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- |
| SWC fixtures                          | `crates/swc_ecma_minifier/tests/fixture/**`                      | 975 `input.js`, 975 `output.js`, 308 `config.json`                                                          | golden output (`tests/compress.rs:327-329`)                                 |
| Ported terser compress tests          | `tests/terser/compress/**`                                       | 2,188 cases in 144 dirs; 1,735 listed in `tests/passing.txt`, 134 in `tests/postponed.txt`                  | output compared to `output.terser.js` (`tests/compress.rs:62-66, 663, 767`) |
| Exec tests                            | `tests/exec.rs`                                                  | 505 `#[test]`s                                                                                              | run input and output in Node, compare stdout (`tests/exec.rs:163-195`)      |
| Terser exec                           | `tests/terser_exec.rs`                                           | over the terser corpus                                                                                      | Node stdout with timeout (`tests/terser_exec.rs:66, 262-300`)               |
| Full / mangle / pass-1 / pass-default | `tests/full`, `tests/mangle`, `tests/pass-*`                     | 37 + 22 + more                                                                                              | golden output                                                               |
| Real libraries                        | `tests/projects`, `benches/full` (12 libs)                       |                                                                                                             | golden output (`tests/compress.rs:546-662`)                                 |
| Size snapshot                         | `tests/libs-size.snapshot.md`, `tests/projects-size.snapshot.md` | 12 libs: original, minified, gzip                                                                           | `bench_libs` compares the table (`tests/size.rs:29-38`)                     |
| Fuzzer                                | `crates/swc_ecma_minifier/fuzz/fuzz_targets/bug.rs` (113 lines)  | `Arbitrary` `Module`; skips inputs Node rejects, minifies, then requires the output to run without throwing | crash/throw only, no stdout diff                                            |
| Reducer                               | `crates/swc_ecma_minifier/scripts/reduce/reduce.sh`              | wraps `creduce`                                                                                             | manual                                                                      |

The infinite-loop panic at pass 200 (`compress/mod.rs:136-143`) and `debug_assert_valid` after each phase (`crates/swc_ecma_minifier/src/lib.rs:104, 130, 269`) are the in-code guards. I found no dedicated idempotency test (minify twice, compare); `tests/fixture/**/expected.repeat-stdout` (`tests/compress.rs:391`) looks like a repeated-run check **(unverified what it compares)**. No test262 run in the minifier crate.

## What shave could take

**Lexer**

- Copy: a 256-entry `fn` table plus per-first-letter keyword matchers, and parser-driven regex and `}`-in-template rescans (`table.rs:23-62`, `expr.rs:3330-3341`, `state.rs:455-461`). Parser-driven rescans cost about 60 lines and need no regex heuristic.
- Copy: the side-slot token payload; `Token` stays a byte and the hot loop moves 12 bytes.
- Skip: JSX and TS rescans, `CommentsBuffer` checkpoints. The dialect drops TS/JSX; with no backtracking parser, comments can go straight into a sorted `Vec<(u32, Comment)>`. Saves roughly 1,000 of 5,437 lines.

**Parser and AST**

- Copy: 8-byte `Span` of `u32` offsets and 8-byte interned atoms with inline short strings.
- Skip: per-node `Box`. 1,294 `var` decls across 27 scripts is small enough for an arena or index-based AST, which makes size asserts enforceable (SWC had to comment theirs out, `expr.rs:174`). Dropping TS/JSX/classes/generators removes about 7,500 parser lines and 1,650 AST lines from SWC's totals.
- Copy: turn `@__PURE__` into a node flag at parse time (SWC needs a 353-line `info_marker` to do it after the fact, `metadata/mod.rs`).

**Scope analysis**

- Skip SWC's hygiene model. Global marks behind a `Mutex`, `(Atom, u32)` hash keys everywhere, and a fresh `Mark::new()` per inlined copy (`inline.rs:895`) exist to make many independent transforms compose. A single-owner minifier can resolve once into `SymbolId(u32)` with struct-of-arrays usage counters. Expect about 800 lines in place of resolver plus analyzer (5,600).
- Copy the flag inventory, though: `VarUsageInfoFlags` (`program_data.rs:50-112`) is a good checklist of facts the optimizer needs.
- Dialect win: no `with`/`eval` means no `ScopeData` bail-outs and none of the 45 check sites; refuse both in the parser. Keep an `arguments` flag (it appears 2x on the site) to block param inlining, as SWC does at `inline.rs:64-72`.

**Compressor**

- Copy: the two-tier split. Context-free peepholes in one visitor, analysis-driven rewrites in another, looped to a fixed point with a hard cap (`compress/mod.rs:105-143`).
- Skip: hand-set `changed` flags at 340 sites. Derive "changed" from a node counter or an output-size hash so a missed flag can't stop the loop silently. Skip full re-analysis per pass if symbol ids make counter updates cheap.
- Copy: the written assumptions contract (`AGENTS.md:17-54`) as shave's README "unsafe assumptions" list, and the single-use plus cost-model inlining rule (`inline.rs:397-409, 547-592`). The site's 343 dynamic `a[b]` reads mean `INDEXED_WITH_DYNAMIC_KEY` matters for any property-hoisting pass. No classes, getters or generators removes about 300 compressor lines of special cases (114 class, 37 getter/setter, 23 generator mentions).

**Mangler**

- Copy: the scope-tree renamer with per-scope counters and a parent-linked `ReverseMap` (`scope.rs:284-420`, `reverse_map.rs:27-32`). It gets sibling reuse in about 500 lines. Consider sorting each scope's queue by reference count, which SWC skips.
- Copy: the char-frequency alphabet (print once, subtract renamed idents, sort), 130 lines (`base54.rs:202-266`).
- Dialect: top-level renaming is unsafe only for the 7 `window.Lens*` cross-file globals; keep a reserved list rather than SWC's eval-driven preserve logic. Skip property mangling with 8,000 lines of DOM lists unless measured.

**Printer**

- Copy: deferred-semicolon writer (`semicolon.rs`, 169 lines) and `minify_number` (`number.rs:221-287`, 67 lines).
- Skip: the separate 2,283-line fixer. A precedence-aware printer that parenthesizes on the way out is smaller (roughly 150 lines in shave) and can't drift from the tree.
- Skip source maps unless the site needs them; SWC pays a `Vec` push per token.

**Parallelism**

- Skip. 27 scripts in parallel per file beats SWC's intra-file `maybe_par` thresholds, which never trigger below `cpus * 8` siblings.

**Correctness**

- Copy: exec tests that diff Node stdout between input and output (`tests/exec.rs:163-195`) and the size snapshot table (`tests/size.rs`). shave's oracle already covers both; add SWC's pass-cap panic as an assertion.
- Take the fuzzer idea one step further than SWC: compare stdout, since SWC's fuzzer only checks that output doesn't throw (`fuzz_targets/bug.rs:75-87`).
