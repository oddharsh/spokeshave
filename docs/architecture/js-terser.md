# terser: architecture study

Source: github.com/terser/terser at `bd270d079070403e398df8a3b6652de0ed4dcc20` (2026-11-20), `package.json` version 5.51.4. The copy bundled in spokeshave-rust's `node_modules/terser` is 5.51.2. All paths below are relative to the clone root. Line counts are `wc -l` on `lib/`, excluding tests.

terser is the maintained fork of UglifyJS 3. The design is UglifyJS's: one class per AST node, a GC-managed tree mutated in place, scope info rebuilt from scratch every pass, and a compressor that is a set of virtual `optimize` methods plus a handful of whole-scope analyses. Everything is plain JS objects; there's no arena, no ids for nodes, and no type-level separation between phases.

## Layer sizes

| Layer                                          | Files                                                   | Lines       |
| ---------------------------------------------- | ------------------------------------------------------- | ----------- |
| Lexer                                          | `lib/parse.js:182-1065`                                 | ~880        |
| Parser (incl. ~200 lines of TS type stripping) | `lib/parse.js:1066-4201`                                | ~3,130      |
| AST classes, walkers                           | `lib/ast.js`, `lib/transform.js`                        | 3,529 + 328 |
| Scope + name mangler                           | `lib/scope.js`                                          | 1,114       |
| Property mangler                               | `lib/propmangle.js` (+ `tools/domprops.js` data, 9,226) | 434         |
| Compressor                                     | `lib/compress/*.js` (12 files)                          | 10,841      |
| Size estimator (used by compressor)            | `lib/size.js`                                           | 515         |
| Printer + source maps                          | `lib/output.js`, `lib/sourcemap.js`                     | 2,617 + 150 |
| ESTree bridge                                  | `lib/mozilla-ast.js`                                    | 2,099       |
| Driver                                         | `lib/minify.js`                                         | 413         |

The compressor breaks down as `index.js` 4,133, `tighten-body.js` 1,531, `inference.js` 1,132, `reduce-vars.js` 864, `inline.js` 683, `native-objects.js` 538, `evaluate.js` 530, `drop-unused.js` 507, `drop-side-effect-free.js` 394, `common.js` 375, `global-defs.js` 92, `compressor-flags.js` 62.

## Pipeline

`minify` (`lib/minify.js:200-380`) runs, in order:

1. Parse each input file into the same `AST_Toplevel` by passing the previous toplevel back in as `options.parse.toplevel` (`lib/minify.js:222-226`). Multiple files become one program with one global scope.
2. A "rename" step that is dead code: `if (0 && options.rename)` with a comment pointing at UglifyJS2 issue 2794 (`lib/minify.js:252-258`).
3. `Compressor.compress` (`lib/compress/index.js:440-479`), which re-runs scope analysis every pass.
4. `figure_out_scope` again on the compressed tree, then `compute_char_frequency` and `mangle_names` (`lib/minify.js:270-275`).
5. Property mangling, a separate tree transform (`lib/minify.js:277-280`).
6. Before printing, it walks the tree and nulls out `variables`, `enclosed` and `parent_scope` on every scope "to save RAM" (`lib/minify.js:296-310`), then prints with `OutputStream` (`lib/minify.js:328`).

There's no per-file or per-function parallelism anywhere in the pipeline; the only thing reused across runs is `nameCache`, a map of global and property names to their mangled names (`lib/minify.js:53-66`, `lib/minify.js:163`, `lib/minify.js:184-185`).

## 1. Lexer

**Dispatch.** `next_token` (`lib/parse.js:893-956`) skips whitespace through a `Set` lookup per character (`WHITESPACE_CHARS`, `lib/parse.js:261`, `lib/parse.js:434-437`), then switches on `charCodeAt(0)` for the few characters that need special handling (quotes, `.`, `/`, `=`, `?`, backtick, `{`, `}`), and falls through to `Set` lookups for punctuation, operators and identifier starts (`lib/parse.js:917-951`). It's a switch plus hash-set tests on one-character strings, with no byte table and no SIMD. `peek()` and `next()` go through `get_full_char`, which builds a 1- or 2-code-unit string per character to handle surrogate pairs (`lib/parse.js:339`, `lib/parse.js:350-371`). `find`/`find_eol` use `indexOf` or a char loop (`lib/parse.js:381-395`), which is the closest it gets to memchr.

**Regex vs division.** The lexer keeps a `regex_allowed` flag, recomputed after every token from the token's type and value: after an operator other than `++`/`--`, after `return new delete throw else case yield await`, after `[{(,;:`, or after `=>` (`lib/parse.js:405-409`, `lib/parse.js:189`, `lib/parse.js:267`). Comments save and restore the flag (`lib/parse.js:696`, `lib/parse.js:707`). The parser can override the lexer: `handle_regexp` sees an operator token `/` or `/=` where a statement or expression begins and re-lexes from that point by calling `S.input(rest)` with a forced-regexp prefix (`lib/parse.js:1251-1256`, `lib/parse.js:893-895`). That's the only re-lexing.

**Templates.** The lexer counts braces in `brace_counter` and pushes the count on `template_braces` when a template's `${` opens (`lib/parse.js:658-676`). A `}` that brings the counter back to the saved value resumes template-character reading (`lib/parse.js:940-945`). Template tokens carry cooked `content`; the raw text goes into a module-level `Map` keyed by token (`TEMPLATE_RAWS`, `lib/parse.js:183`, `lib/parse.js:672`, `lib/parse.js:689`).

**Token representation.** `AST_Token` is a sealed class with 9 fields: `flags`, `type` (a string like `"name"`, `"punc"`, `"operator"`), `value`, `line`, `col`, `pos`, `comments_before`, `comments_after`, `file` (`lib/ast.js:98-111`). Newline-before, quote style and template-end are packed into the `flags` bits (`lib/ast.js:93-96`). Tokens record only a start position; a node's extent is its `start` and `end` tokens (`lib/ast.js:153-157`). Values decode eagerly: `read_string` unescapes into an array of chars and joins (`lib/parse.js:640-655`), and numbers become JS numbers via `parse_js_number` (`lib/parse.js:277-295`). The raw spelling of the most recent string or number sits in a single global `LATEST_RAW` (`lib/parse.js:182`, `lib/parse.js:653`), used for directive detection (`lib/parse.js:1265`). Keywords are classified after reading a word by `Set` lookups (`lib/parse.js:868-875`).

**Comments** are tokens too. They accumulate in `S.comments_before` and get attached to the next real token as `comments_before`, and the same array becomes the previous token's `comments_after` (`lib/parse.js:418-428`, `lib/parse.js:706`, `lib/parse.js:717`).

## 2. Parser and AST memory

**Parser.** Hand-written recursive descent in one pass, with a one-token lookahead (`S.peeked`, `lib/parse.js:1159-1171`). Binary expressions use a precedence table (`PRECEDENCE`, `lib/parse.js:1087-1110`) that the printer imports for parenthesization. Arrow parameters use a cover grammar: `params_or_seq_` parses a parenthesized list as expressions (`lib/parse.js:1986`), and `to_fun_args` converts it to parameters once `=>` appears (`lib/parse.js:2401`), so there's no backtracking. This checkout carries an `experimental_typescript` option that skips type syntax (`lib/parse.js:1134`, `lib/parse.js:3750-3940`).

**AST.** 134 node classes built by `DEFNODE(type, props, ctor, methods, base)` (`lib/ast.js:51-82`; `grep -c "= DEFNODE("` gives 134). Each class gets a prototype chain off its base, a `PROPS` list, and methods attached to the prototype. Every constructor sets `start`, `end`, its own props, and `flags = 0` (`lib/ast.js:153-157`). Nodes are ordinary GC'd JS objects; children are object fields and JS arrays (`body`, `args`, `definitions`). There's no arena, no node id, and no size assert, since none of that is expressible in JS.

Each node type defines `_walk` (pre-order with a `descend` callback, `lib/ast.js:3254-3264`) and `_children_backwards` for an explicit-stack `walk` (`lib/ast.js:3154-3170`). `TreeTransformer.transform` mutates in place: `descend` assigns each child field to `child.transform(tw)`, and a `before` or `after` hook can return a replacement node (`lib/transform.js:97-113`, `lib/transform.js:122-128`). That's the core of the UglifyJS model: the tree is a mutable object graph and every pass rewrites fields on it.

Analysis results also live on nodes. Compressor flags such as `UNUSED`, `TRUTHY`, `SQUEEZED`, `OPTIMIZED` are bits in `node.flags` (`lib/compress/compressor-flags.js:44-62`), symbols get `thedef` pointing at a `SymbolDef`, and scopes get `variables`, `enclosed`, `parent_scope`, `uses_eval` and `cname` set on them (`lib/scope.js:540-548`).

**Annotations.** `/*#__PURE__*/`, `__INLINE__`, `__NOINLINE__`, `__KEY__` and `__MANGLE_PROP__` are found by regex over the start token's `comments_before`, scanned backwards, and stored as bits in the node's annotations field (`lib/parse.js:3357-3388`, `lib/ast.js:3372-3376`). A `WeakMap` counts comments that sat outside parentheses so `/*#__PURE__*/ (f())` and `(/*#__PURE__*/ f())` attach correctly (`lib/parse.js:1117-1122`, `lib/parse.js:2491-2493`). Legal comments are kept by the printer: the default `comments: "some"` keeps block comments matching `@preserve|@copyright|@lic|@cc_on|^\**!` (`lib/output.js:182-188`, `lib/output.js:325-326`).

## 3. Scope analysis

**When.** A separate method, `AST_Scope.figure_out_scope` (`lib/scope.js:204-525`), run after parsing and again at the start of every compress pass (`lib/compress/index.js:451`) and once more before mangling (`lib/minify.js:270`). It's 2 tree walks.

Pass 1 (`lib/scope.js:220-388`) builds scopes and declarations. Every block-scope node (`AST_Block`, loops, switch) gets a fresh `AST_Scope` hung off it as `node.block_scope` (`lib/scope.js:223-230`). `var` and function declarations go to the nearest defun scope, `let`/`const`/class to the block scope (`lib/scope.js:300-340`). Redeclaration errors are thrown here (`lib/scope.js:340-352`).

Pass 2 (`lib/scope.js:403-450`) resolves every `AST_SymbolRef` by walking `parent_scope` links with `Map.get` at each level (`find_variable`, `lib/scope.js:714-718`). Misses become globals on the toplevel (`def_global`, `lib/scope.js:527-538`). A ref named `eval` in call position marks every enclosing scope `uses_eval` (`lib/scope.js:416-421`); `arguments` resolving to a lambda sets `uses_arguments` (`lib/scope.js:426-428`).

**Symbol table layout.** `SymbolDef` is a sealed object with 20 fields: `name`, `orig` (array of declaring symbol nodes), `init`, `scope`, `references` (array of `SymbolRef` nodes), `global`, `export`, `mangled_name`, `undeclared`, plus compressor state (`fixed`, `single_use`, `escaped`, `assignments`, `replaced`, `recursive_refs`, `chained`, `direct_access`, `eliminated`, `should_replace`) (`lib/scope.js:127-150`). Ids are a global incrementing integer (`SymbolDef.next_id`, `lib/scope.js:194`) used as keys in `Map`s and in `safe_ids` objects. Each scope holds `variables: Map<name, SymbolDef>` and `enclosed: SymbolDef[]`, the defs from this or outer scopes referenced in this or inner scopes (`lib/scope.js:540-548`). `mark_enclosed` pushes a def onto `enclosed` of every scope from the reference up to the declaring scope, with `push_uniq` (a linear scan) (`lib/scope.js:699-707`).

**TDZ.** Not modelled as such. Block-scoped refs keep their block scope; others get rebased to the defun scope (`lib/scope.js:432-436`). reduce_vars treats a `let`/`const` read before its initializer as unsafe because its id isn't in `safe_ids` yet (`lib/compress/reduce-vars.js:137-148`, `lib/compress/reduce-vars.js:168-179`).

**with / eval.** Both set flags that propagate outward (`lib/scope.js:290-293`, `lib/scope.js:416-421`), and `pinned()` is `uses_eval || uses_with` (`lib/ast.js:621-623`). A pinned scope turns off most of the optimizer: no fixed values (`lib/compress/reduce-vars.js:125-130`), no `drop_unused` (`lib/compress/drop-unused.js:118`), no `collapse_vars` (`lib/compress/tighten-body.js:279-280`), and no mangling unless `mangle.eval` is set (`lib/scope.js:167`). The checks are cheap in code: about 25 lines across `lib/scope.js` and `lib/compress/` mention `pinned()`, `uses_eval` or `uses_with` (grep count).

**Staying correct while the compressor mutates.** It mostly doesn't try. Every pass rebuilds scopes (`figure_out_scope`) and rebuilds every def's `references` array from empty (`reset_def`, `lib/compress/reduce-vars.js:117-135`; refs pushed again at `lib/compress/reduce-vars.js:737`). Inside one pass, transforms patch what they must by hand: inlining a recursive function rewrites `thedef` and pushes references (`lib/compress/inline.js:247-262`), and moving a lambda into another scope calls `add_child_scope` to recompute `enclosed` along the ancestry (`lib/compress/inline.js:265-273`, `lib/scope.js:565-613`). Stale counts within a pass are tolerated because decisions taken from them are conservative and the next pass recomputes everything.

## 4. Compressor

**Pass structure.** `compress` loops `passes` times, default 1 (`lib/compress/index.js:259`, `lib/compress/index.js:446-472`). Each pass runs `figure_out_scope`, then `reset_opt_flags` (the reduce_vars walk), then one `transform` over the whole tree. With `passes > 1` it counts nodes after each pass and stops when the count fails to drop twice in a row (`lib/compress/index.js:460-471`). The fuzzer config pushes `passes: 1e6` to exercise that stop (`test/ufuzz.json`, entry with `"passes": 1e6`).

The transform's `before` hook (`lib/compress/index.js:481-509`) is the per-node driver: on a scope it first runs `hoist_properties` and `hoist_declarations`, then descends into children (twice, a historical artifact the comment calls out at `lib/compress/index.js:491-501`), then calls `node.optimize(compressor)`, then `drop_unused` on scopes, and sets `SQUEEZED` so the node isn't redone. `optimize` is a virtual method installed per node type by `def_optimize` (`lib/compress/index.js:519-528`) and memoized by the `OPTIMIZED` flag; `"use asm"` bails out.

Statement lists get their own inner fixed point: `tighten_body` runs dead-code removal, `if_return`, sequence joining, `join_vars` and `collapse_vars` up to 10 times until nothing changes (`lib/compress/tighten-body.js:228-253`).

**Local peepholes** are the `def_optimize` bodies in `index.js`: `AST_If` to `&&`/`||`/ternary (`lib/compress/index.js:1099`), `AST_Conditional` (`lib/compress/index.js:3230`), `AST_Binary` comparisons and boolean contexts (`lib/compress/index.js:2256`), `AST_Sub` to `AST_Dot` (`lib/compress/index.js:3580`), `AST_Call` builtins (`lib/compress/index.js:1693`), and so on. About 50 `def_optimize` sites live in that one file.

**Whole-scope analyses:**

- `reduce_vars` (`lib/compress/reduce-vars.js`): flow-sensitive "assigned exactly once before every read" tracking. `safe_ids` is an object whose prototype chain is the branch stack; `push` and `pop` create and drop a layer at every `if`, `?:`, `&&`, loop and lambda (`lib/compress/reduce-vars.js:156-166`, `lib/compress/reduce-vars.js:711-722`). `def.fixed` is one of `false` (unknown), a node, or a thunk that builds the value lazily (`lib/compress/reduce-vars.js:327-335`, `lib/scope.js:151-154`); compound assignments build a thunk producing `fixed op right`. IIFE parameters are treated as `var a = arg` (`lib/compress/reduce-vars.js:453-480`).
- `single_use` is set when a def has exactly one non-recursive reference, in the same loop nesting as its definition, and the value is a non-pinned lambda, a class, or a constant expression in the same scope (`ref_once`, `lib/compress/reduce-vars.js:205-210`; `lib/compress/reduce-vars.js:753-770`). The value `"m"` means single use but modified, which blocks reads (`lib/compress/reduce-vars.js:169`, `lib/compress/reduce-vars.js:765-768`). `escaped` records how deep a value leaks into containing expressions (`lib/compress/reduce-vars.js:228-277`).
- `collapse_vars` (`lib/compress/tighten-body.js:278-970`, about 690 lines): moves an assignment's value forward into its single later use, scanning statements with a `TreeTransformer` and stopping at anything that might read or write the candidate's lvalues or have side effects.
- `drop_unused` (`lib/compress/drop-unused.js:112`): mark-and-sweep of defs from an `in_use_ids` map per scope (`lib/compress/drop-unused.js:132-220`).
- `hoist_props` (`lib/compress/index.js:880`): splits a non-escaping object literal held in a var into one var per property.

**Inlining.** Two entry points. `inline_into_symbolref` (`lib/compress/inline.js:168-319`) replaces a ref with its fixed value. Single-use lambdas and side-effect-free single-use values move wholesale (`lib/compress/inline.js:191-277`). For multi-use constants it evaluates the value and uses a size model: replace if `replace_size <= name_length + overhead`, where `overhead` amortizes the cost of keeping the declaration over the reference count (`lib/compress/inline.js:297-313`). `inline_into_call` (`lib/compress/inline.js:321-670`) only flattens bodies that reduce to one returned expression (optionally preceded by bare `var`s at level 3) into a sequence expression (`lib/compress/inline.js:400-450`, `lib/compress/inline.js:491-510`). `inline: true` means level 3 (`lib/compress/index.js:293`); levels 2 and 3 gate injecting args and vars into the caller's scope (`lib/compress/inline.js:581-584`). It refuses functions that use `arguments` or contain `this` (`lib/compress/inline.js:406`, `lib/compress/inline.js:417`).

Sizes come from `lib/size.js`, a 515-line estimator that sums a per-node `_size` without printing (`lib/size.js:93-110`). `evaluate` also uses it: an evaluated string longer than its source expression is thrown away (`lib/compress/evaluate.js:102-106`).

**Side-effect model.** Three virtual predicates per node type in `inference.js`: `has_side_effects` (`lib/compress/inference.js:361-521`), `may_throw` (`lib/compress/inference.js:523` onward), and `may_throw_on_access` (`lib/compress/inference.js:753-830`). A call is pure if `@__PURE__`-annotated, listed in `pure_funcs`, or a known native (`lib/compress/inference.js:378-386`). `pure_funcs` matches by printing the callee to a string and comparing (`lib/compress/index.js:294-300`). Native purity tables (`Math.*`, `Object.keys`, and similar) live in `lib/compress/native-objects.js:98-440`, filtered by `builtins_ecma` and loosened by `unsafe` (`lib/compress/native-objects.js:90-96`).

**pure_getters** decides whether `a.b` can throw or run a getter. Off: every access may throw (`lib/compress/inference.js:756-758`). The default is `"strict"` (`lib/compress/index.js:261`): access is safe only on things known non-nullish and getter-free, meaning literals, arrays, functions, object literals with no getter properties, and refs whose fixed value is one of those (`lib/compress/inference.js:765-829`). Any other `pure_getters` value makes every access safe except on `null`/`undefined` (`lib/compress/inference.js:761-768`, `is_strict` returns false).

**Assumptions about the world:**

- `toplevel` (off by default): without it, top-level defs count as `exposed`, so they get no fixed values and are never dropped (`lib/compress/index.js:353-360`, `lib/compress/reduce-vars.js:131`, `lib/compress/drop-unused.js:119-120`). It splits into `funcs` and `vars` (`lib/compress/index.js:321-328`).
- `unsafe_*` is a family of 9 opt-in switches beyond `unsafe` itself (`lib/compress/index.js:272-281`): `unsafe_comps` flips `<`/`<=` (`lib/compress/index.js:2446`), `unsafe_math` reassociates (`lib/compress/index.js:2667`), `unsafe_arrows` turns functions into arrows (`lib/compress/index.js:3876`), `unsafe_methods` turns `p: function(){}` into `p(){}` (`lib/compress/index.js:4059-4062`), `unsafe_Function` rewrites `new Function()` (`lib/compress/index.js:1968`), `unsafe_proto`, `unsafe_regexp`, `unsafe_symbols`, `unsafe_undefined`. Plain `unsafe` lets `evaluate` fold arrays, objects and method calls on host values (`lib/compress/evaluate.js:169-213`, `lib/compress/evaluate.js:521`).
- `evaluate` is a partial evaluator that runs real operations on the host JS engine (`lib/compress/evaluate.js:272-340`), with BigInt guards for the operators that would throw (`lib/compress/evaluate.js:293-300`).

## 5. Mangler

**Name assignment.** Each scope keeps a counter `cname`, starting at -1 (`lib/scope.js:547`). `next_mangled` increments the scope's own counter, maps it through `nth_identifier.get`, and skips the candidate if it's a reserved word, in `reserved`, a short unmangleable name, or equal to the mangled (or kept) name of any def in `scope.enclosed` (`lib/scope.js:741-775`). Because every scope counts from 0, sibling scopes reuse the same short names, and a nested scope reuses outer names it doesn't capture. That's the whole reuse story: a per-scope counter plus a linear scan over `enclosed`. There's no interference graph or liveness coloring.

**Order.** `mangle_names` walks the tree and collects defs in declaration order (`lib/scope.js:880-928`), then mangles them in that order (`lib/scope.js:939`). The first-declared variable in a scope gets the shortest name regardless of how many times it's referenced.

**Alphabet by frequency.** `compute_char_frequency` prints the whole program once with a patched `print` that subtracts the characters of every mangleable name, so the count reflects only text that will survive (`lib/scope.js:1015-1048`). The alphabet is then sorted by that frequency, letters and `$_` first and digits after (`lib/scope.js:1063-1081`). `base54` draws the first character from 54 and later ones from 64 (`lib/scope.js:1082-1092`). The goal is gzip: mangled names reuse the output's most common bytes.

**Top level.** A global def is unmangleable unless `toplevel` is set (`lib/scope.js:164`). The toplevel's `next_mangled` also skips names already used in the name cache (`lib/scope.js:781-788`). Exports are never mangled (`MASK_EXPORT_DONT_MANGLE`, `lib/scope.js:116`, `lib/scope.js:165`). `arguments` is always reserved (`lib/scope.js:847-849`). Safari's `function x(x){}` strict-mode bug gets a special case (`lib/scope.js:790-805`), and so do catch parameters that redeclare a var (`lib/scope.js:196-202`).

**Printing.** Only declarations get `mangled_name`; refs print `def.mangled_name || def.name` at output time (`lib/output.js:2423`), so mangling never rewrites ref nodes.

**Properties.** `mangle_properties` is a separate 2-step transform: collect candidate names from dots, keys, `Object.defineProperty` strings, `in` operands and `__KEY__` strings, then rename (`lib/propmangle.js:216-330`). It reserves the 9,226-line DOM property list unless `builtins` is set (`lib/propmangle.js:79-118`), supports `regex`, `keep_quoted`, `reserved`, and a cross-run cache (`lib/propmangle.js:216-245`).

## 6. Printer

**Buffer.** A two-string `Rope`: appends go to `current`, which is folded into `committed` once it passes 8,000 characters (`lib/output.js:189-206`). `insertAt` exists so newlines can be inserted after the fact for `max_line_len` (`lib/output.js:207-219`, `lib/output.js:526`).

**Spaces and semicolons** are lazy. `space()` and `semicolon()` only set `might_need_space` and `might_need_semicolon` (`lib/output.js:636-640`, `lib/output.js:670-674`). The next `print` decides: a semicolon is dropped before `}` and kept before `( [ + * / - , . \`` (`lib/output.js:546`, `lib/output.js:566-593`), and a space is emitted only between two identifier chars, `/ /`, `+ +`or`- -` (`lib/output.js:595-606`). With `semicolons: false` it writes a newline instead where ASI is safe (`lib/output.js:574-588`).

**Parens.** Each node type gets a `needs_parens` method via `PARENS` (`lib/output.js:1015-1300`), asked from the generic print wrapper (`lib/output.js:995`). `AST_Binary` compares the parser's `PRECEDENCE` of parent and child, with the right-operand and `**` associativity cases and the `??` mixing rule (`lib/output.js:1120-1160`).

**Numbers.** `make_num` builds candidates (plain `toString`, leading `.` for `0.`, `e` instead of `e+`, hex for integers, exponent forms for leading and trailing zeros) and takes the shortest (`lib/output.js:2507-2528`). `keep_numbers` prints the raw source (`lib/output.js:2441-2447`).

**Strings.** `make_string` escapes control chars, counts `"` and `'` while escaping, and picks the quote with fewer escapes by default (`lib/output.js:422-464`). `inline_script` escapes `</script` (`lib/output.js:467-470`). Regexes print their source with the same `</script` guard (`lib/output.js:2459-2470`).

**Source maps.** When enabled, every `print` with a pending mapping token pushes a `{token, name, line, col}` record (`lib/output.js:608-616`), fed to `@jridgewell/source-map` (`lib/sourcemap.js:46`). The cost is one object per mapped token and position tracking (`current_line`, `current_col`) on every append.

## 7. Parallelism and incrementality

None in the library. `minify` is async only to allow async source-map work; the core is a single synchronous pipeline (`lib/minify.js:380-400`). No AST or analysis is cached across runs. `nameCache` keeps mangled names stable across separately minified files (`lib/minify.js:53-66`, `lib/scope.js:173-190`).

Within a run, the "incrementality" is the opposite of incremental: each compress pass throws away scopes and reference lists and rebuilds them (section 3).

## 8. Correctness machinery

- **Fixture suite.** 171 files in `test/compress/`, about 2,682 top-level test blocks (`grep -c '^[a-zA-Z_0-9]*: *{'`), 1,320 of them with `expect_stdout`. A fixture is JS parsed by terser itself: a label holding `options = {...}`, `input: {...}`, and one of `expect`, `expect_exact`, `expect_error` or `expect_stdout` (`test/compress/arguments.js:1-30`, `test/compress.js:599-660`).
- **What the runner checks** (`test/compress.js:306-500`): the input round-trips through ESTree (`to_mozilla_ast` then `from_mozilla_ast`) and prints identically (`test/compress.js:378-400`); the output reparses (`test/compress.js:455-465`); with `expect_stdout`, input and output both run in a `vm` sandbox and their stdout must match (`test/compress.js:466-494`, `test/sandbox.js:1`); and `reminify` re-runs the original input under every option set in `test/ufuzz.json` and checks stdout again (`test/compress.js:496`, `test/compress.js:692-720`). That last step turns every behavioral fixture into a cross-option differential test.
- **Mocha.** 39 files, 268 `it(` cases in `test/mocha/`, covering the API, CLI, comments, source maps, the ESTree bridge against acorn (`test/mocha/spidermonkey.js:4-10`), and that `minify` doesn't mutate its input (`test/mocha/no-mutate-input.js`).
- **Fuzzer.** `test/ufuzz.js` (1,190 lines) generates random programs to a recursion depth of 12 (`test/ufuzz.js:14-15`, `test/ufuzz.js:379-420`), runs original and minified in the sandbox, and on a mismatch `log_suspects` flips each compress option one at a time to name the culprit (`test/ufuzz.js:1032-1080`).
- **Mutation testing.** `test/mutation.sh` flips `if (` conditions in `lib/compress` one at a time and checks some test fails (`test/mutation.sh:1-10`).
- **Size tracking.** `test/benchmark.js` fetches real libraries and reports minified and gzipped sizes (`test/benchmark.js:38-71`). There's no checked-in size snapshot.
- **No test262.** No file under `test/`, `lib/` or `bin/` mentions test262 (grep, 2026-12-07).

## What shave could take

**Lexer**

- Copy the regex decision as a lexer flag derived from the previous token (`lib/parse.js:405-409`) plus one parser-forced re-lex (`lib/parse.js:1251-1256`). It's about 20 lines and covers every case shave's corpus has.
- Copy the template brace stack (`lib/parse.js:658-676`, `lib/parse.js:940-945`), about 30 lines. Skip the `Set`-per-char dispatch and `get_full_char` strings; a 256-entry byte table in Rust is smaller and faster.
- Skip eager decoding and the global `LATEST_RAW`. Store a span and decode lazily, which keeps raw spelling for free. Dropping HTML comments, shebang, octal escapes and the TS stripping saves roughly 300 lines of terser's 880 + 200.

**Parser and AST**

- Copy the arrow cover grammar (`lib/parse.js:1986`, `lib/parse.js:2401`): no backtracking, no re-parse.
- Skip class-per-node with analysis results stored on nodes. terser's 3,529-line `ast.js` plus 328-line `transform.js` is mostly boilerplate a Rust enum plus a generated visitor replaces. Refusing classes, generators, getters/setters and labels cuts roughly 25 of the 134 node types (`AST_Class*`, `AST_Yield`, accessors, `AST_LabeledStatement`, `AST_With`).
- Copy the annotation scan (`lib/parse.js:3357-3388`) only if the site uses `@__PURE__`; otherwise keep just the `/*!` legal-comment rule (`lib/output.js:182-188`), about 10 lines.

**Scope**

- Copy the `enclosed` list idea (defs referenced from this or inner scopes, `lib/scope.js:699-707`); it's what makes per-scope name reuse safe and it's simple.
- Skip "rebuild everything each pass." Give symbols u32 ids and keep reference counts in a side table that transforms update, or run scope once and restrict the compressor to edits that keep counts valid. That trades terser's per-pass `figure_out_scope` cost for maybe 200 lines of bookkeeping.
- With no `with`/`eval`, drop `pinned()` entirely (about 25 checks) and treat any `with` or `eval(` as a refusal. `arguments` (2 uses) only needs terser's rule that a function using it keeps its params unfixed and uninlined (`lib/compress/reduce-vars.js:125-130`, `lib/compress/inline.js:406`).

**Compressor**

- Copy `reduce_vars`'s model: `fixed` as unknown, node, or lazy thunk, `safe_ids` as a branch stack, and `single_use` from one reference in the same loop depth (`lib/compress/reduce-vars.js:117-210`, `lib/compress/reduce-vars.js:735-773`). It's the engine behind most of terser's wins on `var`-heavy code like the site's 1,294 `var` decls, and it's 864 lines in JS; in Rust with a branch stack of bitsets it should be smaller.
- Copy the size-model inline rule (`lib/compress/inline.js:297-313`) and the "stop when node count stops shrinking" pass loop (`lib/compress/index.js:460-471`). Skip `collapse_vars` at first (690 lines, `lib/compress/tighten-body.js:278-970`) and measure what it buys on the 27 scripts before writing it.
- The dialect lets shave pick its world once instead of carrying 9 `unsafe_*` switches and 3 `pure_getters` modes: no getters means `pure_getters: true` semantics are sound for every property access except on null/undefined (`lib/compress/inference.js:761-768`), and the 7 `window.Lens*` globals are the only cross-file names, so `toplevel` can be on for everything else. That removes roughly 400 lines of option plumbing and the `unsafe` branches spread over `evaluate.js`, `inference.js` and `index.js`. The 343 computed reads `a[b]` still need `may_throw` on unknown `a`.

**Mangler**

- Copy the per-scope counter with an `enclosed` skip (`lib/scope.js:741-775`), about 40 lines, and the frequency-sorted alphabet (`lib/scope.js:1015-1092`) for gzip.
- Improve on terser's declaration-order assignment (`lib/scope.js:880-939`): sort each scope's defs by reference count before naming, a few lines, so hot vars get 1-char names. Slot coloring across sibling scopes comes free from per-scope counters.
- Skip property mangling (434 lines + 9,226-line DOM list) unless a measurement shows it pays on the site's own objects; its `reserved` list exists because terser can't know which properties are external, and shave can.

**Printer**

- Copy the lazy `might_need_space`/`might_need_semicolon` scheme (`lib/output.js:546-606`) and the `make_num` candidate list (`lib/output.js:2507-2528`); together about 90 lines.
- Copy fewer-escapes quote choice (`lib/output.js:422-464`). Skip the `Rope` (a `Vec<u8>` or `String` is the right buffer in Rust), beautify, `max_line_len`, `ie8` escapes and comment re-attachment, which together are a large share of the 2,617 lines. Skip source maps unless the site serves them.

**Tests**

- Copy the `expect_stdout` plus `reminify` pattern (`test/compress.js:466-496`, `test/compress.js:692-720`): run input and output, compare stdout, and re-run under every option set. For shave the corpus oracle already does this at site scale; fixtures should do it per case.
- Copy `log_suspects` option bisection (`test/ufuzz.js:1032-1080`) when a differential run fails; it's the cheapest way to point at a guilty transform.
