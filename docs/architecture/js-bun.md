# Bun's JS minifier: architecture study

Source: `github.com/oven-sh/bun` at `547abca5136afdc3dde8e9cdb17495e487646b04` (committed 2026-12-07), read from a blobless sparse shallow clone. Every path below is relative to the repo root. Line counts are `wc -l` and include in-file doc comments; the in-crate Rust tests are few enough (24 `#[test]` fns, all in `src/ast`) that they barely move them.

Another doc covers esbuild in depth. This one covers where Bun departs from it. When I compare to esbuild without a Bun citation, the esbuild half is from memory and marked **(unverified)** unless the Bun file itself says so.

## Provenance: Rust now, ported from Zig, which was ported from Go

The Zig files the brief names (`src/js_parser.zig`, `src/js_printer.zig`, `src/renamer.zig`) are gone. The tree has 0 `.zig` files. The parser, AST, and printer are 3 Rust crates:

| Crate                                                               | Path              | Lines  |
| ------------------------------------------------------------------- | ----------------- | ------ |
| `bun_ast` (nodes, symbols, scopes, stores, lexer tables, char freq) | `src/ast/`        | 17,885 |
| `bun_js_parser` (lexer, parse, visit, fold, side effects, lowering) | `src/js_parser/`  | 52,178 |
| `bun_js_printer` (printer, renamer)                                 | `src/js_printer/` | 9,544  |

No file says "port of" in its header, and the 70 `.rs` files contain the word "zig" 0 times. The Zig origin shows anyway, as translation residue:

- `src/js_printer/lib.rs:2496`: "`@setRuntimeSafety(false)` / `@setFloatMode(.optimized)` have no Rust equivalent" (Zig builtins).
- `src/js_printer/lib.rs:1552`: "`fn NewPrinter(...) type` → generic struct" (a Zig comptime type function).
- `src/ast/new_store.rs:27` and 11 other sites cite a `PORTING.md`; 7 sites cite `LIFETIMES.tsv` (e.g. `src/ast/ts.rs:128`); `src/js_printer/renamer.rs:22` mentions "Phase B"; `src/js_parser/fold.rs:11` mentions a "round-C draft" of `E.rs` with duplicated `impl` blocks.
- `src/bun_alloc/ast_alloc.rs:21` cites a path `src/js_parser/ast/Expr.rs:2178` that doesn't exist at this SHA, so the layout moved after translation.

The esbuild lineage is explicit: 42 mentions of esbuild. `src/ast/base.rs:107` is headed "original comment from esbuild"; `src/ast/symbol.rs:646` says "Equivalent to followSymbols in esbuild"; `src/js_parser/parser.rs:645` says the Expr/Binding/Stmt names "are directly copied from esbuild"; `src/js_parser/parser.rs:1897` is "Equivalent of esbuild's js_ast_helpers.ToInt32". Divergences are flagged as such (`src/js_parser/parse/parse_entry.rs:1914`, `src/ast/fold_string_addition.rs:49`, `src/js_parser/p.rs:6877`).

So the design is esbuild's, filtered through 2 translations. Most of what's Bun's own is memory layout and allocator work, plus perf notes from `perf-annotate`.

## 1. Lexer

`src/js_parser/lexer.rs` (3,564) plus `src/ast/lexer_tables.rs` (856). About 4,400 lines.

**Dispatch.** `next()` is one `match self.code_point` over a decoded `i32` code point (`src/js_parser/lexer.rs:1234-1800`), which LLVM lowers to a jump table (comment at `lexer.rs:790-791`). There's no 256-entry byte class table. `next_codepoint_with` has a 4-instruction ASCII fast path and an outlined multibyte tail (`lexer.rs:887-912`).

**Source slice in a register.** `next()` copies `self.contents` into a local and threads it by value into every hot sub-scanner. Their `perf-annotate` showed the field reload at 7.7% of `next()` samples (`lexer.rs:192-207`, `lexer.rs:1240-1244`). A cheap trick, worth copying.

**Identifiers.** ASCII identifier starts run a scalar `latin1_identifier_continue_length` loop, deliberately without SIMD "because the input will be very short" (`lexer.rs:1715-1735`, `lexer.rs:3394-3409`). Keywords resolve through a compile-time string map, `KEYWORDS.get` (`src/ast/lexer_tables.rs:151-153`).

**SIMD.** SIMD scans go through `bun_highway`: line comments look for newline/non-ASCII/`#`/`@` (`lexer.rs:2065`), block comments for `*/` (`lexer.rs:3543`), and string literals for the quote or `\` (`lexer.rs:3547`). The string-literal SIMD skip only kicks in when 4,096+ bytes remain (`lexer.rs:801-822`).

**Tokens.** The token kind is a `#[repr(u8)] enum T` (`src/ast/lexer_tables.rs:4-6`), ordered so range checks replace sets. `is_assign` and `is_reserved_word` are 2 compares, and `TCloseBrace` sits next to EOF so "`}` or EOF" is 1 compare (`lexer_tables.rs:8-9`, `lexer_tables.rs:134-147`). The lexer is a cursor with one current token; its payload lives in fields (`identifier: &[u8]`, `number: f64`, `string_literal_raw`), with no token array (`lexer.rs:187-245`).

**Lazy values.** Strings are lazy. The lexer records `StringLiteralRaw::Ascii(raw)` or `NeedsDecode(raw)` (`lexer.rs:91-97`, `lexer.rs:864-868`). Decoding into UTF-8 or UTF-16 happens only when the parser calls `to_e_string` (`lexer.rs:2263-2300`). Numbers are decoded eagerly into `self.number` (`lexer.rs:2989`).

**Re-lexing.** The parser drives re-lexing, as in esbuild. The prefix parser calls `scan_reg_exp` when it sees `/` in expression position (`src/js_parser/parse/parse_prefix.rs:324`, `lexer.rs:2315`). After a template `${...}`, the parser calls `rescan_close_brace_as_template_token`, which rewinds 1 byte and lexes again with a flag (`lexer.rs:2917-2929`, `src/js_parser/parse/mod.rs:310`). Backtracking uses a `Copy` `LexerSnapshot` that stores the lengths of growable buffers and truncates on restore (`lexer.rs:140-182`, `lexer.rs:353-383`).

**Comments.** `scan_comment_text` keeps `/*!` legal comments (or all comments, if asked) in `comments_to_preserve_before` (`lexer.rs:1882-1937`). It sets `has_pure_comment_before` on `@__PURE__`/`#__PURE__` (`lexer.rs:2132-2135`). With `minify_identifiers` on, it also records every comment range so the char-frequency pass can subtract it (`lexer.rs:1887-1891`; turned on at `src/js_parser/parse/parse_entry.rs:395`). The same function scans for React eslint-disable pragmas (`lexer.rs:1900-1927`), which a site minifier doesn't need.

## 2. Parser and AST memory

Parse: `src/js_parser/parse/` (13,904, of which TS and JSX take 2,851), `p.rs` (9,890, shared parser state and helpers), `parser.rs` (1,916). AST types: `src/ast/` (17,885).

### Node layout: 16-byte `Expr`, enforced by const asserts

This is Bun's clearest improvement on esbuild's Go layout (an interface pointer plus a `Loc`). `Expr` is a `Loc` (`i32`) plus `Data`, a tagged union of `StoreRef<T>` thin pointers and small inline payloads:

```rust
const _: () = assert!(core::mem::size_of::<Data>() == 12); // Do not increase the size of Expr
const _: () = assert!(core::mem::align_of::<Data>() == 4);
const _: () = assert!(core::mem::size_of::<Expr>() == 16);
```

(`src/ast/expr.rs:1402-1404`; the full variant list is at `expr.rs:1335-1395`). The trick is alignment 4. `StoreRef<T>` is `#[repr(C, packed(4))] struct StoreRef<T>(NonNull<T>)` (`src/ast/nodes.rs:28-33`), so a 1-byte tag plus an 8-byte payload packs into 12 bytes. `Option<Expr>` niche-packs to 16 too (`expr.rs:1405-1411`). `Stmt` and `Binding` follow the same scheme: `B` is 12 and `Binding` is 16 (`src/ast/b.rs:54-56`).

Inline variants are `EIdentifier`, `ENumber` (an `f64` at align 4, `src/ast/e.rs:709-714`), `EBoolean`, `ENull`, `EUndefined`, `EThis`, and a few others. `EString` is heap: a slice plus a tiny rope for `+` folding (`e.rs:1575-1589`). Bun's own comment says a packed-union `EString` was tried and "did not improve benchmarks" (`e.rs:1576-1577`).

**`Ref` is 8 bytes with 3 spare user bits.** `Ref(u64)` packs a 31-bit source index and a 28-bit inner index. Bits 28 to 31 carry per-node flags, such as side-effect hints on `E::Identifier`, so `E::Identifier { ref_ }` stays at 8 bytes (`src/ast/lib.rs:175-200`, `expr.rs:1415`). esbuild's `EIdentifier` carries separate bool fields **(unverified)**.

**Spans.** A node holds only a start `Loc { start: i32 }` (`src/ast/lib.rs:502-504`). A `Range` is `Loc` plus `len: i32` (`lib.rs:1044-1047`), used only where a node needs it, such as `E::Dot::name_loc` (`e.rs:333`) and `close_paren_loc` (`e.rs:266`).

### Three allocators, layered

1. **Typed block stores for node payloads.** The `new_store!` macro (`src/ast/new_store.rs:34-280`) takes a type list and a count, computes the largest size and alignment at compile time, and builds a linked list of `align(16)` blocks of `LARGEST_SIZE * count * 2` bytes (`new_store.rs:95-101`). It bump-allocates inside a block and bulk-resets. A sealed trait makes it a compile error to allocate a type outside the list (`new_store.rs:9-23`, `new_store.rs:102-109`). The expression store lists 28 payload types with count 512 (`src/ast/expr.rs:2797-2831`); the statement store lists 29 with count 128 (`src/ast/stmt.rs:435-467`). Both sit behind bare `#[thread_local]` statics, with `Store::append` as the hot path (`new_store.rs:309-428`). An override pointer redirects allocations into an arena when one is installed (`new_store.rs:412-427`).
2. **A per-module mimalloc heap, recycled per thread.** `ASTMemoryAllocator` owns a `MimallocArena` (`mi_heap`). It parks a clean one in a 1-slot thread-local pool, so the next file skips `mi_heap_new` and first-touch page faults (`src/ast/ast_memory_allocator.rs:9-46`, `ast_memory_allocator.rs:79-118`).
3. **A no-free allocator for child vectors.** `ExprNodeList = Vec<Expr, AstAlloc>` (`src/ast/nodes.rs:510`). `AstAlloc` is a zero-sized `Allocator` whose `deallocate` is a no-op. Allocations up to a small threshold come from a 16 KB buffer inline in the state (`src/bun_alloc/ast_alloc.rs:1-40`). It exists because AST nodes are bulk-freed without `Drop`, which leaked the heap buffers of plain `Vec` fields (`ast_alloc.rs:3-9`).

This is more machinery than one-shot minification needs. Bun also runs the parser inside a long-lived runtime that transpiles modules on demand, so per-file reuse and leaks matter to it (`ast_memory_allocator.rs:17-21`). For a batch minifier, one `bumpalo` per file covers jobs 1 and 3, and job 2 is irrelevant.

### Passes

Bun keeps esbuild's two-pass design. The parse pass builds statements and the scope tree and declares symbols. `prepare_for_visit_pass` then hoists symbols (`src/js_parser/parse/parse_entry.rs:655`, `src/js_parser/p.rs:3349-3360`). The visit pass resolves identifiers, folds constants, and simplifies, one top-level "part" at a time (`p.rs:5223-5243`). The printer is a third walk. No pass loops to a fixed point; see section 4.

## 3. Scope analysis

**Scopes are found during parsing and re-entered during the visit.** The parse pass pushes scopes (`p.rs:3618`). The visit pass re-enters each one by matching its start `Loc` against the next unvisited child (`p.rs:3575-3579`). It `take()`s the child out of `children: AstVec<Option<&mut Scope>>` while visiting it, which satisfies the borrow checker (`p.rs:3588-3613`, `src/ast/scope.rs:319-321`). A mismatch panics with "Scope mismatch while visiting" (`p.rs:3598-3607`). esbuild uses a flat `scopesInOrder` list **(unverified)**; Bun's version costs a linear scan per scope.

**Symbols are an array of structs.** `Symbol` is asserted at 48 bytes or less (`src/ast/symbol.rs:166`) and holds `original_name: &[u8]`, `link: Cell<Ref>` for union-find merging, `use_count_estimate: u32`, `nested_scope_slot: u32`, `kind`, and 8 bits of flags (`symbol.rs:8-95`). `namespace_alias` is boxed to save 24 bytes, because it's `None` for nearly every symbol (`symbol.rs:26-31`). The per-file table is `ArenaVec<Symbol>` (`symbol.rs:414`). The bundler's `Map` is a 2-level array indexed by source, then by symbol, chosen "because it doesn't involve a hash" (`symbol.rs:439-443`). Scope members are a name-to-`Member { ref_, loc }` map (`scope.rs:322`, `scope.rs:522-525`).

**`with` and direct `eval`.** When a scope that contains a direct `eval` pops, every member gets `must_not_be_renamed` (`p.rs:5008-5060`). At module scope that pinning happens only for CommonJS-wrapped bundles, since flat ESM top-levels "stay renameable (as in esbuild)" (`p.rs:8667-8690`). Inlined constants survive in a scope shadowed by `eval` (`src/js_parser/visit/mod.rs:1837-1842`). The reserved-name walk descends toward direct `eval` and `with` (`src/js_printer/renamer.rs:1490`). There are 37 sites that mention `contains_direct_eval`, `contains_with`, `SWith`, or `is_direct_eval` across the 3 crates. The cost is spread thin rather than concentrated.

**Staying correct while code changes.** No pass re-runs scope analysis after a mutation. The visitor keeps `use_count_estimate` current by hand: `record_usage` increments it, and `ignore_usage` decrements it when a transform drops a reference (`p.rs:1912`, `p.rs:6355-6371`, 22 call sites). The field's own doc admits it's "an estimate and may not be completely accurate" but "should always be non-zero when the symbol is used" (`symbol.rs:41-46`). Single-use inlining and dead-declaration removal both trust it (`visit/mod.rs:1913-1960`).

## 4. Compressor (`minify_syntax`)

Bun has no separate compressor. Simplification happens during the single visit pass, gated by option flags (`src/js_parser/parser.rs:187-212`):

| Flag                                                  | What it gates                                                       | Gate sites                                                          |
| ----------------------------------------------------- | ------------------------------------------------------------------- | ------------------------------------------------------------------- |
| `minify_syntax`                                       | peepholes in visit and fold, `!0` booleans and `1/0` in the printer | about 40 in the parser, plus printer sites                          |
| `dead_code_elimination` (default on, `parser.rs:308`) | dropping unreachable statements, `if` with a known test             | `visit/visit_stmt.rs:949`, `visit/mod.rs:1729`, `visit/mod.rs:1810` |
| `inlining`                                            | `const_values`: substituting `const` primitives at their uses       | `visit/mod.rs:655-711`, `p.rs:2107`                                 |
| `minify_identifiers`                                  | char freq, nested slots, renamer                                    | `p.rs:1772`, `p.rs:8912`                                            |
| `minify_whitespace`                                   | printer only                                                        | `src/js_printer/lib.rs:1856-1890`                                   |

`minify_syntax` or `inlining` also switches on `should_fold_typescript_constant_expressions` for the whole file. That flag drives `+`, `-`, and similar folds (`parse_entry.rs:643-647`, `visit/visit_binary.rs:317-360`).

**What exists, all local and one pass:**

- Binary ops: constants move to the right side of equality checks (`visit_binary.rs:196-205`). `typeof x == 'undefined'` becomes `typeof x > 'u'` (`visit_binary.rs:271`); `x == void 0` becomes `x == null`; constant `||`, `&&`, and `??` short-circuit and mark the dead side (`visit_binary.rs:138-175`); comma operands lose side-effect-free left sides (`visit_binary.rs:217-260`); string `+` folds through a rope (`src/ast/fold_string_addition.rs:51`).
- Members: `a['b']` becomes `a.b` (`visit/visit_expr.rs:916`), `"foo"[2]` becomes `"o"` (`visit_expr.rs:1089`), array spreads of literals inline (`visit_expr.rs:1647`), and redundant `?.` is dropped (`src/js_parser/parse/parse_suffix.rs:135`).
- Known globals: `new Array(...)` and friends shrink to literals (`visit_expr.rs:2449-2460`, `src/ast/known_global.rs:85`).
- Ternaries fold only when the test is constant (`visit_expr.rs:1499-1590`). `!` simplifies via `maybe_simplify_not` (`visit_expr.rs:1280`, `src/ast/expr.rs:1169`).
- Statements: blocks with 1 statement unwrap (`p.rs:7764-7787`), an `if` with a constant test keeps one arm (`visit/visit_stmt.rs:1826-1932`), and an empty `if` with a removable test disappears (`visit_stmt.rs:1935-1963`).
- Single-use substitution, `let x = f(); return x.y` into `return f().y`, repeated until it fails. It skips `var` and top-level declarations (`visit/mod.rs:1913-1960`, `p.rs:2653-3162`).

**What esbuild has that Bun doesn't.** Bun has no `if` to `&&`/`||`/ternary rewrite and no `return`/`continue` jump threading. Both are marked TODO: "TODO: more if statement syntax minification" (`visit_stmt.rs:1935`) and "TODO: optimize jump" (`visit/mod.rs:2129`). esbuild's `mangleIf`, `mangleIfExpr` (`a ? b : b`, `!a ? b : c`), and its `mangleStmts` return folding cover these **(unverified, see the esbuild doc)**.

Bun does merge adjacent `var`s, adjacent expression statements via commas, `var f; f = 1` into `var f = 1`, and expression statements into a following `return` or `throw` (`visit/mod.rs:2031-2170`). Every one of those merges is gated on `runtime_merge_adjacent_expression_statements()`, which is `bundle && !is_library` (`src/js_parser/parse/parse_entry.rs:318-320`). The comment says the gate keeps line numbers stable for source maps (`visit/mod.rs:2024-2025`). So a non-bundled `--minify` run never merges statements.

**Side-effect model.** `scan/scan_side_effects.rs` (1,012) holds `simplify_unused_expr`, `to_boolean`, `to_number`, and `is_primitive_with_side_effects` (`scan_side_effects.rs:98-868`). Property reads are impure by default; an `E::Dot` is removable only with `can_be_removed_if_unused`, set from defines or known globals (`src/ast/e.rs:336-338`, `scan_side_effects.rs:165`). `@__PURE__` calls carry `can_be_unwrapped_if_unused`, which drops the call but keeps the arguments (`e.rs:268-276`). An unbound identifier is side-effect-free only when known (`p.rs:6134`). I found no `pure_getters` or `unsafe_*` options. Bun doesn't expose terser-style world assumptions.

**One oddity.** `string_to_equivalent_number_value` calls into JavaScriptCore (`JSC__jsToNumber`) to fold `+"..."` (`src/ast/expr.rs:2845-2862`), so the parser links against the JS engine.

## 5. Mangler (`minify_identifiers`)

`src/js_printer/renamer.rs` (1,498), the slot pass in `src/js_parser/lib.rs:618-730`, and `src/ast/char_freq.rs` (167). The algorithm is esbuild's `MinifyRenamer`, a near line-for-line port.

1. **Character frequency.** Histogram the whole source over the 64 identifier characters. Subtract comment ranges, import paths, and each renamable symbol's name multiplied by its use count (`src/js_parser/p.rs:1771-1825`). Bun's own addition is the counting loop: texts of 1,024+ bytes use 4 round-robin 256-entry tables, so runs of one byte don't serialize on a store-to-load chain (`char_freq.rs:28-37`, `char_freq.rs:97-126`). `compile()` sorts by descending count and builds a head alphabet (no digits) and a tail alphabet (`char_freq.rs:44-95`).
2. **Nested-scope slots** (graph coloring by declaration order, Closure's heuristic, `src/ast/symbol.rs:64-68`). Top-level symbols are temporarily marked valid so hoisted `var`s don't take nested slots. Each scope's members are sorted by symbol index, then numbered from the parent's counter, so sibling scopes reuse slots 0, 1, 2. Per-namespace slot counts merge with max (`lib.rs:624-727`). This runs at parse time, per file (`p.rs:8912-8913`).
3. **Top-level symbols** get slots ordered by `StableSymbolCount`: count descending, then source index, then symbol index (`renamer.rs:480-507`, `src/js_printer/lib.rs:7593-7631`).
4. **Naming.** Within each namespace (default, label, private), slots sort by count descending and take names in order. Reserved names are skipped for the default namespace, keywords for labels, and lowercase-initial names for JSX components; private names get a `#` prefix (`renamer.rs:411-478`). Slot names of 15 bytes or less are stored inline as `TinyString` (`renamer.rs:131-208`).

**Reserved names.** The reserved set holds keywords, strict-mode reserved words, `Promise`, `Require`, `NaN`, `Infinity`, `undefined`, `exports`/`module` for CJS (`renamer.rs:1403-1440`), and every unbound or pinned name in the scope tree (`renamer.rs:1460-1490`). `$` is added for issue 14586 (`renamer.rs:236`). Shadowing of captured names is avoided structurally: a child scope continues numbering from the parent's slot counter, so a nested name never collides with any ancestor's slot.

**Non-bundled minify renames top-level names too.** `print_ast` pins only the module, exports, and require refs plus named exports (`lib.rs:7565-7580`). It then gives every top-level declared symbol a slot (`lib.rs:7610-7628`). For a classic script whose top-level `var`s are read by another file, I didn't find what keeps them stable outside these 3 crates **(unverified)**. shave's 7 `window.Lens*` globals are properties, so they're safe either way.

**Property mangling.** The printer honors a `mangled_props` map (`lib.rs:1340`, `lib.rs:1847-1849`). The char-frequency pass still has "TODO: mangledProps" (`p.rs:1822`), so mangled property names don't feed the alphabet.

## 6. Printer

`src/js_printer/lib.rs` (7,988).

- **Monomorphized.** `Printer<'a, W, const ASCII_ONLY, const IS_BUN_PLATFORM, const IS_JSON, const GENERATE_SOURCE_MAP>` (`lib.rs:1552-1560`) compiles source-map support out when it's off. 134 lines mention `GENERATE_SOURCE_MAP` or `add_source_mapping`. Source-map line tables are preallocated from the lexer's newline count, which they call "the #1 highest allocation in the heap profile" (`src/js_parser/lexer.rs:917-922`, `lib.rs:7540-7543`).
- **Buffer.** `BufferWriter { buffer: MutableString, written_len }`, a growable byte vector with a watermark (`lib.rs:7317-7325`, `lib.rs:7455`). `prev_char()` and `written()` drive the token-gluing checks.
- **Parens.** A `Level` precedence enum plus an operator table (`src/ast/op.rs:155`, `op.rs:279`), passed down as `print_expr(expr, level, flags)` (`lib.rs:3151`). Flags such as `ForbidCall` handle `new (f())` (`lib.rs:2620`).
- **Spaces and semicolons.** `print_space`, `print_newline`, and `print_equals` turn into no-ops under `minify_whitespace` (`lib.rs:1856-1888`). Semicolons are deferred: `print_semicolon_after_statement` sets `needs_semicolon`, and the next statement emits it, so the last statement in a block drops it (`lib.rs:1868-1879`). `print_space_before_operator` checks whether `prev_op_end` equals the current position, to avoid `+ +` becoming `++` and `<!--` (`lib.rs:4447-4470`). `print_space_before_identifier` checks the previous character and the end of the last regex (`lib.rs:2005-2008`).
- **Numbers.** This is weaker than esbuild. Exact integers below 2^52 print with `itoa`, except exactly `10_000` through `1_000_000_000`, which print as `1e4` to `1e9` (`lib.rs:2494-2516`, `src/bun_core/fmt.rs:3422-3431`). Everything else goes through Rust's `f64` `Display`, which "never [uses] scientific notation" (`lib.rs:2518-2520`). So `0.5` prints as `0.5`, not `.5`; `123000000` prints all 9 digits; `1e-7` prints as `0.0000001`; and `1e21` prints 22 digits. esbuild tries shortest-of-several forms and strips the leading `0` **(unverified)**. Negative numbers get `(-1)` wrapping at prefix level (`lib.rs:6840-6848`). `Infinity` prints as `1/0` under `minify_syntax` (`lib.rs:6820-6829`); booleans print as `!0`/`!1` (`lib.rs:3944-3951`).
- **Strings.** `best_quote_char_for_string` counts `'`, `"`, and `` ` `` (plus `${`) over the first 1,024 characters and picks the cheapest. Backticks win only on a strict improvement (`lib.rs:885-923`).
- **Regex.** Printed from source text, with a space if the previous character is `/`. On the Bun platform, non-ASCII characters become escapes (`lib.rs:4579-4610`).

## 7. Parallelism and incrementality

- Each file parses on one thread. The thread-local stores and arena pool are per thread (`src/ast/new_store.rs:309-330`, `src/ast/ast_memory_allocator.rs:33-34`), and `StoreRef` is marked `Send`/`Sync` only so it can sit in static tables (`src/ast/nodes.rs:35-38`). Files run in parallel inside the bundler. `Symbol::chunk_index` is an `AtomicU32` because linker workers write it concurrently (`src/ast/symbol.rs:48-62`).
- I found no per-function parallelism and no persistent cache in these crates. Reuse means warm memory (recycled `mi_heap`s), not cached results. Bun's runtime transpiler cache lives elsewhere **(unverified)**.

## 8. Correctness machinery

- **In-crate tests.** 24 `#[test]` fns, all in `src/ast` (lexer tables, known globals, store reuse, for example `src/ast/new_store.rs:437`). The parser and printer crates have 0.
- **Bundler suite in TypeScript.** `test/bundler/bundler_minify.test.ts` (2,116 lines) has 62 `itBundled` cases, each with input files, flags, `expectFile(...).toContain(...)` checks, and a `run: { stdout }` that executes the output (for example lines 8-21). The esbuild-ported suites at `test/bundler/esbuild/` include `default.test.ts` (267 cases, 41 `todo: true`) and `dce.test.ts` (118 cases, 18 `todo: true`). `test/bundler/transpiler/transpiler.test.js` carries a snapshot file. Running the output is the oracle, which is the right instinct.
- **Not found.** No test262 run for the parser (the only `test262.py` is under `test/aot/shell/`). No parser fuzzer in these crates; the tree's fuzzers target JavaScriptCore (`src/runtime/cli/fuzzilli_command.rs`), compression (`scripts/fuzz-compression/`), and code splitting (`scripts/splitting-fuzz.ts`). No idempotency check and no size-snapshot tracking.
- **Runtime self-checks.** The scope-mismatch panic (`src/js_parser/p.rs:3598-3607`), `debug_assert!(!is_visited || self.has_visited_child_scopes())` (`p.rs:5064`), and a stack-depth guard before recursive walks (`p.rs:3354-3360`).

## Size by layer (what a reader of Bun has to hold)

| Layer                 | Files                                                       | Lines                        |
| --------------------- | ----------------------------------------------------------- | ---------------------------- |
| Lexer                 | `lexer.rs`, `lexer_tables.rs`                               | 4,420                        |
| Parser (JS only)      | `parse/` minus TS/JSX, part of `p.rs`                       | about 11,000 + part of 9,890 |
| AST types and stores  | `src/ast/` minus TS, server components, runtime, loader     | about 16,700                 |
| Visit and compress    | `visit/` 8,387, `fold.rs` 912, `scan_side_effects.rs` 1,012 | about 10,300                 |
| Mangler               | `renamer.rs`, slot pass, `char_freq.rs`                     | about 1,780                  |
| Printer               | `js_printer/lib.rs`                                         | 7,988                        |
| Skipped by this study | `lower/` 5,243, React compiler host, REPL, defines, TS, JSX | 10,000+                      |

## What shave could take

**Lexer**

- Copy: dispatch on the first byte with one `match`, keep the source slice in a local passed by value (`lexer.rs:192-207`), and decode strings lazily, with escape decoding only on demand (`lexer.rs:91-97`). About 1,200 lines for the site's ES subset.
- Copy: an ordered `u8` token enum so classifiers are range compares (`lexer_tables.rs:134-147`).
- Drop: JSX, TS, pragmas, eslint scanning, legacy octal, hashbang, `\u` escapes in identifiers (if no site script has them; refuse instead). Skip SIMD until a profile says otherwise. Bun itself only uses it for comments and 4 KB+ strings. That saves about 2,500 lines against Bun's lexer.

**Parser and AST**

- Copy: a 16-byte `Expr` with a size assert, using `#[repr(packed(4))]` thin pointers so tag plus pointer fits in 12 bytes (`expr.rs:1402-1404`, `nodes.rs:28-33`), and inline `f64`/identifier payloads. Flag bits in the spare bits of the symbol id are a cheap win (`lib.rs:185-200`).
- Skip: the 3-allocator stack. One `bumpalo::Bump` per file holds nodes and child `Vec`s; Bun needed the rest because it runs inside a long-lived runtime (`ast_alloc.rs:3-9`). That saves about 1,400 lines (`new_store.rs`, `ast_memory_allocator.rs`, `ast_alloc.rs`).
- Dialect: no classes, getters/setters, generators, or labels means no class/property-kind variants, no `yield`, no label scopes, and no decorator lowering. Expect around 30 `Expr`/`Stmt` variants against Bun's 54/38.

**Scope analysis**

- Copy: an array of structs with u32 ids, a 48-byte-or-smaller `Symbol` asserted at compile time (`symbol.rs:166`), and the two-pass shape: declare in parse, resolve in visit.
- Change: record scopes in a flat pre-order `Vec` during parse and walk it by index during the visit, instead of Bun's `take()` from children by `Loc` (`p.rs:3575-3596`). That's simpler and has no linear scan.
- Dialect: no `with` or `eval` means none of the 37 eval/with sites; refuse at parse time instead. Count `arguments` and `this` (2x and 4x on the site) as a function-level flag that pins parameters, which costs about 20 lines.

**Compressor**

- Copy: the use-count bookkeeping model (`record_usage`/`ignore_usage`, `p.rs:6355-6371`) and single-use substitution with its "keep going until failure" loop (`visit/mod.rs:1913-1960`). Unlike Bun, run statement merging unconditionally, since shave has no source-map line-stability constraint (`parse_entry.rs:318-320`).
- Build what Bun lacks: `if` to `&&`/ternary and return folding (`visit_stmt.rs:1935`, `visit/mod.rs:2129`). Compare against esbuild for these.
- Skip: `const_values` macro and define plumbing, the `JSC__jsToNumber` call (`expr.rs:2845`), and TS enum folding. With 1,294 `var` declarations, single-use inlining has to handle `var` safely; Bun refuses it (`visit/mod.rs:1945-1951`) because hoisted uses may not have been visited yet. A dialect pass that knows every use after one full walk could lift that, at roughly +150 lines.

**Mangler**

- Copy wholesale: char frequency minus comments and names, nested slot coloring with max-merge (`lib.rs:624-727`), and frequency-ordered naming per namespace (`renamer.rs:411-478`). About 500 lines covers it.
- Copy: the 4-table histogram (`char_freq.rs:97-126`). About 30 lines.
- Dialect: no labels and no private names means 1 namespace instead of 3. Keep top-level names when the input is a classic script that shares globals, since Bun's non-bundled path renames them (`lib.rs:7610-7628`).

**Printer**

- Copy: deferred semicolons (`lib.rs:1868-1879`), `prev_op_end`/`prev_num_end`/`prev_reg_exp_end` position checks for token gluing (`lib.rs:4447-4470`), and cost-based quote choice (`lib.rs:885-923`).
- Don't copy: number printing. Emit the shortest of `itoa`, `.5`-style fractions, and `NeM`/`N.MeK` forms, because Bun's `Display` path misses `.5` and every exponent past `1e9` (`lib.rs:2494-2520`).
- Skip: source maps, the JSON and Bun-platform const generics, and UTF-16 strings if every site string is valid UTF-8. A dialect printer should fit in about 1,500 lines against Bun's 7,988.

**Testing**

- Copy Bun's run-the-output oracle (`run: { stdout }` in `bundler_minify.test.ts`); shave already has one in `tasks/oracle.ts`.
- Add what Bun lacks: an idempotency check (`minify(minify(x)) == minify(x)`) and per-script byte snapshots.
