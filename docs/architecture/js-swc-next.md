# swc-next: how it's built

Source: `github.com/swc-project/swc-next`, local clone at `~/noodling/swc-next`, branch `main` at
`d6ede62ac93d64607d89048b92beb6fa19300e9a` (2026-12-07). All paths below are relative to that root.
SWC 1.x comparisons cite `~/noodling/arch-study/swc` at `0d9e9a7e2`, prefixed `swc1:`.

swc-next is a ground-up rewrite of SWC "built around a flat, ESTree-based AST" (`README.md:16`),
meant to merge back as SWC's next major version (`README.md:49`). Its Rust API is "still in a very
early stage" (`README.md:22`). Much of it is ported: AST, parser and semantic analysis from Yuku
(`README.md:104`), the printer from esbuild (`README.md:107`), arena hash collections and
conformance tooling from Oxc (`README.md:106`). The flat-AST idea comes from Zig and rowan
(`README.md:105`). The one design doc with content is `website/docs/docs/architecture/flat-ast.md`;
`architecture/ffi.md` is a `TODO` stub (`website/docs/docs/architecture/ffi.md:7`), and the
minifier docs page still says mangling isn't implemented (`website/docs/docs/api/components/minifier.md:8`),
which the code has since overtaken (`crates/swc_ecma_minifier/src/mangle.rs:1-14`).

## Size by layer

Non-test lines (`wc -l` up to the first top-level `#[cfg(test)]`), measured 2026-12-07.

| Layer               | Crate / files                                                            | Lines  |
| ------------------- | ------------------------------------------------------------------------ | ------ |
| Arena + collections | `swc_allocator` (bumpalo wrapper, index vecs, WTF-8)                     | 7,498  |
| SIMD shim           | `swc_simd`                                                               | 1,215  |
| AST, hand-written   | `swc_ecma_ast` minus `generated/` (incl. 8,512 of JS FFI codecs)         | 15,561 |
| AST, generated      | `swc_ecma_ast/src/generated/` (visitor alone 45,513)                     | 82,961 |
| Lexer               | `lexer.rs` 2,475, `lexer/scan_ident*` 662, `token.rs` 637, `number*` 699 | ~4,500 |
| Parser              | `parser.rs` (JS + TS + JSX)                                              | 15,162 |
| Semantic            | `swc_ecma_semantic` (TS-only files 2,703; regex validator 2,038)         | 16,617 |
| Compressor          | `compress.rs` 2,340 + `compress/` 11,009                                 | 13,349 |
| Mangler             | `mangle.rs` 630, `mangle_props.rs` 1,980 (+ 9,339-line `builtins.txt`)   | 2,610  |
| Minifier glue       | `options.rs` 537, `dynamic.rs` 97, `id_set.rs` 127, `lib.rs` 86          | 847    |
| Printer             | `swc_ecma_codegen` (`printer.rs` 5,589, `sourcemap.rs` 795)              | 6,753  |
| JS bridge           | `swc_bridge` 631 + `swc_bridge_macros` 1,062                             | 1,693  |

For scale, the SWC 1.x minifier crate's `src/` is about 42,000 lines (`swc1: crates/swc_ecma_minifier/src`,
`find | xargs cat | wc -l`, tests included, so rough).

## What the bridge is for

`swc_bridge` is the transport between Rust and the npm packages. One `#[bridge]` attribute expands
to NAPI-RS on native targets and to a custom ABI on `wasm32-unknown-unknown`
(`crates/swc_bridge/src/lib.rs:1-35`, `crates/swc_bridge/Cargo.toml` deps `napi`, `napi-derive`).
Its ABI is explicitly unversioned (`crates/swc_bridge/src/lib.rs:3-5`). Paired with the AST codecs in
`crates/swc_ecma_ast/src/ffi/` and `ffi2/` (8,512 lines), it's what lets the README promise "fast AST
round trips between Rust and JavaScript" for JS plugins (`README.md:19`). Shave has no JS plugin
story, so all of it is skippable.

## 1. Lexer

**Pull model, driven by the parser.** The `Lexer` lives inside the `Parser` (`crates/swc_ecma_parser/src/parser.rs:1222`)
and hands out one token per call (`crates/swc_ecma_parser/src/lexer.rs:194`). A token vector is
built only when the config asks for one (`lexer.rs:137-141`); the minifier path uses
`NoTokenParserConfig` (`crates/swc_ecma_minifier/tests/support/mod.rs:121-131`).

**Token is a 16-byte scalar.** `Token(NonZeroU128)` packs tag (bits 0..32), flags (32..40),
start (64..96) and end (96..128) (`crates/swc_ecma_parser/src/token.rs:528-560`). Flags are 4 bits:
line terminator before, invalid escape, escaped, lone surrogates (`token.rs:516-521`). The tag
itself carries bitflags and a 5-bit precedence (`token.rs:9-44`, `token.rs:268-274`), so binary
operator parsing reads precedence straight off the token. No value is stored: text is
`&source[start..end]` (`token.rs:603`).

**Byte-table dispatch with a hot/cold split.** `try_next_token` skips one space or a line feed plus
indentation (`lexer.rs:252-277`), then looks up `FAST_CLASS[byte]` (`lexer.rs:286`, table at
`lexer.rs:2013-2024`). Single-byte punctuation and identifiers are handled inline; digits, dots,
operators, quotes and slashes go to a `#[cold]` inner function so "the jump table [stays] out of
the hot code" (`lexer.rs:298-365`). Anything the fast path can't finish falls back to the full
scanner, which leaves the cursor unchanged on failure (`lexer.rs:268-270`).

**SIMD and memchr.** Strings scan with a 4-needle SIMD `memchr4` for quote, `\`, `\n`, `\r`
(`lexer.rs:411`, `lexer.rs:858`). Templates use `memchr3` for `\`, backtick, `$` (`lexer.rs:929`).
Block-comment ends are found 16 bytes at a time with `u8x16` compares (`lexer.rs:2079-2093`), and
indentation runs likewise (`lexer.rs:628-629`). On NEON and Wasm SIMD128, identifiers use a cached
pair of 64-byte stop-bit masks ported from Yuku (`crates/swc_ecma_parser/src/lexer/scan_ident.rs:1-24`,
`lexer/scan_ident/blocks.rs:1-26`); x86 gets its own path (`scan_ident.rs:6-7`). The SIMD types
come from `swc_simd`, a stable-Rust copy of the `std::simd` subset (`crates/swc_simd/README.md`).

**Keywords by perfect hash.** Keywords are packed into a `u64` + `u32` little-endian word with
overlapping loads, multiplied by a constant, and the top 8 bits index a 256-slot table built at
compile time, which `assert!`s there's no collision (`lexer.rs:2380-2470`).

**Re-lexing is explicit.** The lexer always emits `/` or `/=`; when the parser wants a primary
expression it calls `re_scan_as_regex(token.start())` (`parser.rs:10034-10040`, `lexer.rs:1637`).
A template's `}` is lexed as a plain brace and the parser calls `re_scan_template_continuation`
(`parser.rs:10115-10117`, `lexer.rs:1561-1574`). `>` and `<` re-scans exist for TS generics and
JSX (`lexer.rs:1576-1588`). All rescans go through `rewind_to(position)` (`lexer.rs:1555-1559`).

**Values decode lazily, or not at all.** A string literal without escapes stores its value as a
source range minus quotes; only escaped strings decode into the AST string pool
(`parser.rs:1942-1949`). Numbers are parsed to `f64` at parse time (`parser.rs:9994-9998`), with
the raw lexeme kept beside it (`crates/swc_ecma_ast/src/ast/js.rs:629-637`).

## 2. Parser and AST memory

**Flat, struct-of-arrays AST in a bumpalo arena.** `Ast` owns a node table, an `extra_data`
column of 4-byte units, and a string pool (`crates/swc_ecma_ast/src/lib.rs:75-94`). The node table
is a `multi_index_vec!` with four columns: `span: Span` (8 bytes), `kind: NodeKind` (1),
`flags: u8` (1), `data: NodePayload` (8) (`lib.rs:96-104`). That's 18 bytes per node. The arena is
`bumpalo` (`crates/swc_allocator/Cargo.toml`, deps). The design doc's table says 16-byte payloads
and lists no `flags` column (`website/docs/docs/architecture/flat-ast.md:33-37`); the code is the
truth here:

```rust
assert!(size_of::<NodeId>() == size_of::<u32>());
assert!(size_of::<SubRange<()>>() == 8);
assert!(size_of::<NodePayload>() == 8);
assert!(size_of::<Expr>() == size_of::<NodeId>());
```

(`crates/swc_ecma_ast/src/assert_layout.rs:7-23`)

**Typed handles are bare `u32`s.** `#[ast]` turns `struct Program { ... }` into
`struct Program(NodeId)` (`flat-ast.md:66-79`). Enums like `Expr` and `Stmt` carry no
discriminant; the kind is read from the `kind` column (`flat-ast.md:81`). Handles aren't tied to
their AST, and misuse is UB (`README.md:59`, `lib.rs:60-74`).

**Payload layout is generated.** `ast_tools` fits each node's fields into the 8-byte payload or
spills the rest to `extra_data` via an `ExtraDataId` in the last 4 bytes, choosing the split that
needs fewest units (`flat-ast.md:39-45`, `flat-ast.md:85-89`). Every payload gets
`size_of`/`offset_of` asserts (`crates/swc_ecma_ast/src/generated/ast_payload.rs:1059-1066`). Lists
are `SubRange<T>`: two `u32`s into `extra_data` (`assert_layout.rs:12`, `crates/swc_ecma_ast/src/node_id/sub_range.rs:48-50`).
The cost of generation is 82,961 lines of generated Rust.

**Spans and strings are `(u32, u32)`.** `Span { start, end }` (`lib.rs:543-547`). `AstUtf8` and
`AstWtf8` are the same pair (`crates/swc_ecma_ast/src/strings.rs:3-40`); offsets below
`source.len()` point into the source and offsets above it into an arena `extra` buffer, with a
dedup map for added strings (`strings.rs:70-110`). WTF-8 exists so lone surrogates in strings
survive (`token.rs:520`).

**Comments are a flat sorted array.** `Comment { span, attached_to: u32, kind, position }`
(`crates/swc_ecma_ast/src/comment.rs:20-26`), stored in `Ast::attached_comments` and grouped into a
map only on request (`lib.rs:242-258`). `CommentMode::{None, Flat}` controls collection
(`parser.rs:31-35`). No comment kind is special in the AST: `@__PURE__` and legal comments are
recognized by text later, in the compressor and printer (see 4 and 6).

**One pass, with cover grammar and checkpoints.** The parser "writes directly into the flat,
ESTree-based AST" (`crates/swc_ecma_parser/README.md:3-4`). Arrow parameters and destructuring
use cover structs (`parser.rs:670-690`, `parser.rs:819-858`) with a change journal that `rewind`s
metadata on backtrack (`parser.rs:782-795`). Most speculation state is TypeScript
(`parser.rs:1238-1255`). Scratch buffers assemble lists before they're copied into `extra_data`
(`parser.rs:2053-2064`).

**Mutation keeps node IDs stable.** `set_data(old, new)` copies all four columns of `new` into
`old`'s slot (`lib.rs:165-185`); `replace_data` does the same and pops the temporary node off the
end (`lib.rs:187-219`). New lists append to `extra_data` (`lib.rs:225-236`), so the old range
becomes garbage. Nothing compacts the arena mid-minify **(unverified: no compaction call found by
grep in `crates/swc_ecma_minifier/src`)**. Keeping IDs stable is what lets the compressor key all
its decisions by `NodeId` (section 4).

## 3. Scope analysis

**A separate visitor pass after parsing.** `analyze` runs `SemanticBuilder` over the finished AST
(`crates/swc_ecma_semantic/src/lib.rs:812-829`). The builder pushes scopes and records declarations
and references as it walks (`crates/swc_ecma_semantic/src/builder.rs:1-2`, `builder.rs:872`);
`finish` binds Annex B functions and TS aliases (`builder.rs:103-113`); `finalize` resolves every
reference afterward (`crates/swc_ecma_semantic/src/binder.rs:4289-4330`). Resolving after the walk
is what makes `var` and function hoisting free: every declaration exists before any lookup.

**Arena columns indexed by `u32` newtypes.** `Semantic` holds `ArenaIndexVec`s of scopes, symbols,
references and declarations, plus a CSR-style use index (`use_ids` + `use_ranges` per symbol) and a
per-node `node_semantic` back-link (`lib.rs:87-110`). `SymbolId` and `ReferenceId` are nonmax
`u32`s, `ScopeId` is `NonZeroU32` (`crates/swc_ecma_ast/src/semantic.rs:7-17`). Records are small
`Copy` structs:

- `Symbol { name: AstWtf8, flags: SymbolFlags(u32), declaration }` (`binder.rs:65-72`)
- `Declaration { node, symbol, scope, flags }`, one per declaring site (`binder.rs:84-97`)
- `Reference { name, scope, node, symbol: Option<SymbolId>, flags }` (`binder.rs:388-402`)
- `Scope { active, node, parent, hoist_target, function_body, kind, flags }` (`crates/swc_ecma_semantic/src/scope.rs:18-32`)

Resolution is three-valued: `Unresolved`, `Resolved(id)`, `Uncertain { candidate }`
(`binder.rs:575-585`); `Uncertain` comes from TS aliases.

**TDZ isn't modeled.** No `tdz` or "temporal dead zone" appears in the crate (grep). The compressor
compensates by treating every identifier read as possibly throwing (`crates/swc_ecma_minifier/src/compress/effects.rs:14-17`).

**`with` and `eval` cost about 100 lines in the minifier.** Semantic just opens a `With` scope with
no static bindings (`scope.rs:47-49`, `builder.rs:872`). The minifier's `DynamicScopes` marks every
scope enclosing a `with` or any reference named `eval` as visible, and in sloppy code marks the
`eval`'s hoist target and descendants as shadowed (`crates/swc_ecma_minifier/src/dynamic.rs:26-58`).
Bindings in visible scopes keep their names and declarations, and unresolved names in shadowed
scopes aren't replaced (`dynamic.rs:83-97`). The whole thing is 97 lines, plus `dynamic.contains`
and `dynamic.shadows` checks sprinkled through the build (`crates/swc_ecma_minifier/src/compress.rs:166`,
`compress.rs:271`, `compress.rs:411`).

**Staying correct under mutation: it doesn't try.** Semantic is never updated. "Recompute analysis
after AST changes" (`crates/swc_ecma_semantic/README.md:9-10`), and `Minifier::minify` says not to
reuse a pre-minify model (`crates/swc_ecma_minifier/src/lib.rs:62-64`). The minifier instead runs
analysis once and converts everything it needs into `NodeId`-keyed decisions before it mutates
(section 4).

**Most of the crate is TypeScript and early errors.** TS-only files (`binder/aliases.rs`,
`binder/member_facts.rs`, `binder/module_instance.rs`, `builder/ts.rs`) total 2,703 lines, a regex
early-error validator is 2,038 (`builder/regex.rs`), and `binder.rs` has 256 TS-mentioning lines
of its 4,943 (grep count).

## 4. Compressor

**One analysis, one mutating traversal, no pass loop.** This is the headline difference from 1.x.
`Minifier::minify` calls `compress::compress` once (`crates/swc_ecma_minifier/src/lib.rs:76-84`).
`Candidates::build` runs `analyze` once (`compress.rs:139-141`), builds `DynamicScopes`
(`compress.rs:145`), plans mangled names (`compress.rs:146-153`), then fills `NodeId`-keyed sets and
maps: globals to replace, unused declarations, inlined reads, moved functions, constant branches,
pure reads, renames (`compress.rs:61-108`). `compress` then does a single `traverse_mut_with`
(`compress.rs:480-520`). The crate doc says "semantic optimizations and mangling share one analysis
and one traversal" (`lib.rs:33-35`).

**The fixed point moves into the analysis.** Removing a declaration removes the reads in its
initializer, which can make other declarations unused. Instead of re-running passes,
`Reduction::build` iterates use counts "that ignore reads in removed code" to a fixed point, "so the
one traversal removes the whole chain" (`crates/swc_ecma_minifier/src/compress/reduce.rs:1-8`).
The inner loop alternates `decide_branches`, `remove_unused`, `update_moved` and `inline` until
nothing changes (`reduce.rs:669-700`), and an outer loop reruns it when trailing-parameter removal
makes a test constant (`reduce.rs:631-647`). Worklists are bounded by symbol count; I found no
explicit iteration cap.

**Traversal order does the rest.** Children are rewritten before their parent's exit hook, so exit
rewrites see final children; rewrites return `ReplaceSkip` so nothing is visited twice
(`compress.rs:524-530`). Statement lists are compressed once on exit with one forward scan
(`compress/statements.rs:1-5`), `if` branches become expressions before their parent is rewritten
(`compress/conditionals.rs:1-5`), loops are rewritten on exit (`compress/loops.rs:1-5`). The
fixture test checks that a second compression run changes nothing (`crates/swc_ecma_minifier/tests/support/mod.rs:84-99`).

**Local peepholes vs global decisions.**

| Kind                         | Transforms                                                                                                                                                                  | Where decided                                                                                                      |
| ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| Peephole, on exit            | booleans/negation by printed length, comparisons, `typeof` vs `"undefined"`, `a["b"]` to `a.b`, loops, if/return, sequences, `new Error` to `Error`                         | `compress/booleans.rs:1-12`, `comparisons.rs:1-3`, `properties.rs:1`, `loops.rs`, `tails.rs:1-13`, `builtins.rs:1` |
| Per statement list           | sequences, join `var`s, `hoist_vars`                                                                                                                                        | `statements.rs:1-5`, `vars.rs:1-19`                                                                                |
| Whole program, pre-traversal | unused removal, constant inlining (`reduce_vars`), dead branches, single-use function moves (`reduce_funcs`), `collapse_vars`, IIFE param trimming, defines, `drop_console` | `reduce.rs`, `inline.rs:1-27`, `collapse.rs:1-26`, `parameters.rs:1-9`, `defines.rs:1-6`, `calls.rs:1-6`           |

`collapse_vars` is two-phase too: the analysis finds variables and reads, and the traversal moves
values on exit with a stack-based forward scan so chains collapse in one go (`collapse.rs:1-12`).
Nesting caps protect downstream parsers: 256 expressions for collapses (`collapse.rs:17-19`),
64 enclosing functions for moves (`inline.rs:10-12`).

**Inlining uses a byte-cost model that already knows mangled name lengths.** A constant is inlined
unless `uses * cost > uses * name + name + cost + 2` (`reduce.rs:1248-1258`), where `name` is the
binding's length after mangling, looked up from the rename plan (`compress.rs:361-368`). Mangling is
planned before compression for exactly this reason. Functions move only when referenced once, never
into loops (`inline.rs:1-12`, `options.rs:398-412`).

**Side-effect model is syntactic and conservative.** `may_have_side_effects` says literals, function
and arrow expressions, and objects/arrays of pure parts are pure; every identifier read, member
access, call, `delete`, spread, and any non-constant conversion is impure (`compress/effects.rs:10-107`).
There's no `pure_getters` option; a member read always counts as an effect (`effects.rs:104`).
A separate pass marks reads of initialized, never-removed, non-dynamic local symbols as pure
(`compress.rs:434-473`). `pure_funcs` matches callees by spelling, like terser (`options.rs:388-397`).

**`@__PURE__` only constrains placement.** The compressor reads the annotation
text from the comment array (`compress/collapse.rs:1631-1660`), but only to _keep_ a value in place,
because the printer emits each comment before the next node and moving the value would re-attach
the annotation to another call (`collapse.rs:20-26`, `inline.rs:17-19`). I found no code that drops
an unused `/*#__PURE__*/` call (grep for `PURE` in `crates/swc_ecma_minifier/src` hits only
`collapse.rs` and option docs).

**World assumptions are options.** `pristine_globals` (on by default) assumes standard global
constructors (`options.rs:377-384`); `global_defs` replaces `undefined`/`NaN`/`Infinity`
(`compress.rs:305-310`); `toplevel` (off) treats top-level bindings as local, which is only safe
when no other script reads them (`options.rs:434-440`). There are no `unsafe_*` flags. The
`arguments` object is found per function and blocks parameter and collapse rewrites
(`compress.rs:255-266`). Two size choices are measured against gzip rather than raw bytes: `while`
isn't turned into `for(;;)` because it compresses better (`compress/loops.rs:7-9`), and the mangle
alphabet follows output character frequency (section 5).

## 5. Mangler

**Slots first, names second.** Each symbol takes "the lowest slot that no symbol of its scope and
no enclosed symbol uses" (`crates/swc_ecma_minifier/src/mangle.rs:228-231`). `Enclosing` tracks, per
scope, the outer mangled symbols referenced inside it, so an inner binding can't capture them
(`mangle.rs:176-183`). Sibling and nested scopes reuse slots freely otherwise (`mangle.rs:1-7`). A
`var` in a block also blocks the blocks it hoists through (`mangle.rs:209-221`), and Annex B block
functions avoid names at their hoist target (`mangle.rs:271-295`). Symbols take slots in declaration
order, so first parameters across functions share a name, "which compresses better" (`mangle.rs:259-260`).

**Frequency decides lengths, output text decides the alphabet.** Slots are sorted by use count and
the most-used get the shortest names (`mangle.rs:316-335`). The alphabet is the 54 first / 64 rest
identifier characters (`mangle.rs:50-52`) reordered by how often each byte occurs in the source,
minus the bytes of names being replaced (`mangle.rs:59-73`, `mangle.rs:104-138`). Large sources are
sampled: at most 256 blocks of 4 KiB (`mangle.rs:100-102`, `mangle.rs:111-114`).

**Reserved names.** A fixed keyword list plus `arguments` and `eval` (`mangle.rs:44-47`), the
user's `reserved` list, every unresolved global name (`mangle.rs:164-167`), and every kept name
(`mangle.rs:186-196`). Top-level names are kept unless `toplevel`; exports always are (`mangle.rs:12-13`).
Names are planned on the pre-compression reference counts, so a second run can pick different
names (`tests/support/mod.rs:84-85`).

**Applied in the compressor's traversal.** Plans are `nodes: Vec<u32>` (symbol per node id),
`slots: Vec<u32>`, `names: Vec<String>` (`mangle.rs:31-40`); the names become `AstUtf8`s up front
and are written as the traversal passes each node (`compress.rs:488-491`).

**Property mangling is terser-style and opt-in.** It plans names from every static property name,
keeps names read off undeclared globals and imports (tracked through aliases, destructuring, spreads
and class hierarchies), DOM/JS builtins from a 9,339-line list, and anything a `with` could see
(`crates/swc_ecma_minifier/src/mangle_props.rs:1-27`). It assumes no computed access
`a[name]` reaches a mangled property (`mangle_props.rs:25-27`).

## 6. Printer

**esbuild port, single `Vec<u8>`.** `Printer { js: Vec<u8>, ... }` with byte offsets that mark
statement, arrow, `for` init and `export default` starts for paren decisions (`crates/swc_ecma_codegen/src/printer.rs:117-146`).
Output becomes a `String` at the end (`printer.rs:397`). Options are small: `ascii_only`,
`inline_script`, `minify`, `number_format`, `source_map_path`, `comments` (`printer.rs:29-41`).

**Precedence enum shared with the parser.** `Precedence` has 23 levels from `Lowest` to `Primary`
(`crates/swc_ecma_ast/src/syntax.rs:156-180`); the lexer embeds the same value in token tags
(`token.rs:42`). Binary and logical chains print through an explicit heap stack to avoid native
stack overflow (`crates/swc_ecma_codegen/src/operator.rs:107-115`, `printer.rs:2543`).

**Spaces and semicolons are lazy.** In minify mode a statement sets `needs_semicolon` instead of
printing one, and the next statement or block close decides (`printer.rs:840-855`). A space goes
before an identifier only if the last byte is an identifier char, `\`, non-ASCII, or a recorded
token end that needs separation (`printer.rs:857-868`). Operator adjacency (`a - -b`) uses
`prev_op`/`prev_op_end` (`printer.rs:137-139`). Regex literals get a space after `/` so `//` can't
form (`printer.rs:2172-2185`).

**Numbers.** `zmij_ecma` produces the ECMAScript `Number::toString` form, then in-place rewrites
drop `+` from exponents, `0.5` to `.5`, `0.001` to `1e-3` when shorter, and `1.2e1` to `12`
(`printer.rs:3812-3880`). `NumberFormat` can force hex/octal/binary (`printer.rs:3673-3720`).
Integers that print as all digits record `need_space_before_dot` so `1..toString()` stays valid
(`printer.rs:3745-3752`).

**Strings.** Count `'` vs `"` and pick the cheaper quote; when minifying and backticks are allowed,
count backticks plus `${` and pick that if cheaper (`printer.rs:897-922`).

**Comments.** The printer walks the sorted comment array alongside output and prints every comment
whose end precedes the next node (`printer.rs:515-526`). With `preserve_all` off, only legal comments
(`/*!`, `//!`, `@license`, `@preserve`) survive (`printer.rs:5570-5585`); `#__PURE__`-style
annotations are normalized to `/* #__PURE__ */` (`printer.rs:545-557`).

**Source maps** are a `ChunkBuilder` fed one mapping per statement or name when enabled
(`printer.rs:413-429`, `crates/swc_ecma_codegen/src/sourcemap.rs:464-606`), about 800 lines.

## 7. Parallelism and incrementality

None. No `rayon`, threads, or `Arc` in the parser, minifier or codegen sources (grep). No cache or
cross-run reuse; each call allocates a fresh `Allocator` (`tests/support/mod.rs:120`). SWC 1.x by
contrast parallelizes inside the optimizer with `maybe_par!` (`swc1: crates/swc_ecma_minifier/src/compress/optimize/mod.rs:410`).

## 8. Correctness machinery

- **Test262 and friends** via `tasks/testsuite`: parser, AST round trip, transforms and minifier
  against pinned Test262, TypeScript, Babel, SWC, Prettier and terser fixtures (`tasks/testsuite/README.md:1-20`).
  Parser and codegen pass 91,995/91,995 Test262 positives (`tasks/testsuite/snapshots/parser_test262.snap:3`,
  `snapshots/codegen_test262.snap:3`).
- **Minifier conformance is exact-output diffing**, and it's low: 132/864 SWC fixtures and 248/1,577
  terser fixtures match the reference output, 0 panics (`snapshots/minifier_swc.snap:3-5`,
  `snapshots/minifier_terser.snap:3-5`). Mangled cases are skipped (`tasks/testsuite/README.md:17-19`).
  Nothing executes minified code.
- **Local fixtures:** 292 `input.js`/`output.js` cases with optional `options.json`
  (`crates/swc_ecma_minifier/tests/fixtures/`, `find -name input.js | wc -l`), each also checked for
  stability by re-minifying without mangling (`tests/support/mod.rs:72-106`). Inputs must pass parser
  and full semantic early-error checks first (`tests/support/mod.rs:133-146`).
- **Size tracking:** a CI workflow compares raw, gzip and Brotli sizes of the benchmark files between
  base and head and comments only when a size changes (`crates/swc_ecma_minifier/README.md:64-79`,
  `.github/workflows/minifier-size.yml`). The `minify` example reparses every output
  (`crates/swc_ecma_minifier/README.md:66-71`).
- **No fuzzers or reducers** in the tree (`find -name '*fuzz*'` outside `target/`: nothing).

## SWC 1.x, briefly

|               | SWC 1.x                                                                                                                                                  | swc-next                                                 |
| ------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| AST           | Boxed enum tree; `Ident { span, ctxt: SyntaxContext, sym: Atom }` (`swc1: crates/swc_ecma_ast/src/ident.rs:160-166`)                                     | Flat SoA, 18 B/node, `u32` handles                       |
| Scope         | hygiene marks via `SyntaxContext` + `ProgramData` usage analyzer                                                                                         | separate `Semantic` model with ids                       |
| Compress loop | `optimize_unit_repeatedly`: re-`analyze` and re-run pure + optimizer until unchanged, panic past 200 passes (`swc1: .../compress/mod.rs:84-140`, `:182`) | one analysis with an internal fixed point, one traversal |
| Mangle        | after compress, via the shared `renamer` transform (`swc1: .../pass/mangle_names/mod.rs:7`, `:40`)                                                       | planned before compress, applied in the same traversal   |
| Parallel      | `maybe_par!` in optimizer                                                                                                                                | none                                                     |
| Coverage      | full terser/SWC option surface                                                                                                                           | 15% exact match on those fixtures                        |

## What shave could take

**Lexer**

- Copy the packed 16-byte token with no stored value and the "parser asks for a regex/template
  rescan" contract (`token.rs:528-560`, `parser.rs:10040`). It removes all regex-vs-division
  heuristics from the lexer for about 100 lines.
- Copy the 256-entry class table with a cold path, and `memchr`/`memchr3` for strings, templates and
  comments. Skip the per-arch SIMD identifier cache (662 lines) until a profile asks; the site's 27
  scripts are small.
- Drop JSX/TS rescans (`lexer.rs:1576-1636`) and HTML-like comments outright.

**Parser + AST**

- Take the flat SoA node table with `u32` handles and `(u32, u32)` spans/strings: it's what makes
  `NodeId`-keyed side tables (bitsets, `Vec<u32>`) cheap later. Hand-write it for the JS subset;
  the generated 83k lines and the FFI codecs are the cost of supporting TS, ESTree and JS plugins.
- Skip classes, generators, getters/setters, labels, `with`: each is a node kind, a payload, a
  visitor arm and a printer arm that never need to exist. The parser's TS/JSX functions alone are
  at least 3,545 of 15,162 lines; a refusing JS-only parser could plausibly land near 4,000 to 5,000.
- Keep comments as one sorted array with offsets and recognize `/*!` by text at print time, as here.

**Scope analysis**

- Copy the shape: build after parse, resolve all references in a final pass (hoisting falls out),
  `Symbol`/`Reference`/`Scope` as `Copy` records in id-indexed vecs, a CSR use index per symbol.
- Drop TS (2,703+ lines), the regex validator (2,038), Annex B (251), TDZ (they don't model it either)
  and `DynamicScopes` (97 lines plus every `dynamic.*` check): shave refuses `with`/`eval`, so the
  refusal check replaces the whole mechanism.
- Never update semantic incrementally; compute once, decide, then mutate.

**Compressor**

- The single most useful idea: run one analysis, iterate the _decisions_ to a fixed point in the
  analysis (unused chains, inlined constants, dead branches), then apply them in one bottom-up
  traversal keyed by `NodeId` (`reduce.rs:1-8`, `compress.rs:480-530`). It replaces 1.x's
  re-analyze-every-pass loop and gives a free idempotency test.
- Copy the inline cost formula with post-mangle name lengths (`reduce.rs:1255`) and the "printed
  length" negation choice. Skip `pure_funcs`, `drop_console`, defines, property-name shortening
  across `with`, Annex B, and `arguments` tracking beyond a refuse-or-bail check (2x on the site).
- With no getters/setters/Proxy on the site, shave can add a `pure_getters`-style assumption this
  engine refuses to make (`effects.rs:104`), so `a.b;` and member reads drop. That's an unsafe
  assumption worth stating in shave's README. With 343 `a[b]` reads, keep computed access impure.

**Mangler**

- Copy slot coloring (lowest slot not used by own scope or captured outer symbols) plus frequency
  sort and the output-frequency alphabet: 630 lines here, maybe 300 without Annex B and `eval`.
- Plan names before compression so the inliner knows name costs.
- Skip property mangling (2k lines plus a 9k-line builtins list). The 7 cross-file `window.Lens*`
  globals mean `toplevel` must stay off or those names go in `reserved`.

**Printer**

- Copy lazy semicolons, last-byte space rules, cheaper-quote selection and the number shortening
  rules (`printer.rs:840-868`, `897-922`, `3812-3880`). Use a shortest-roundtrip float formatter;
  this engine uses `zmij_ecma` for the ES `Number::toString` form.
- Skip TS/JSX printing (at least 1,653 of 5,589 lines) and source maps (795) unless the site needs
  them. A JS-subset printer at 1,500 to 2,000 lines seems realistic.

**Correctness**

- Copy the fixture layout (input, hand-kept output, optional options) and the re-minify stability
  check. Add what swc-next lacks: execute the minified site scripts in an oracle (shave's
  `tasks/oracle.ts` already does) and a size table per script per commit.
