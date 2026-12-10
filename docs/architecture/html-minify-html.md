# minify-html: how the site's previous HTML minifier is built

Source: github.com/wilsonzlin/minify-html at `697c04ac49673ec6f981e7c47e1ad878f8e4f38d`
(commit date 2025-11-05, `minify-html/Cargo.toml` says 0.18.1). Clone at
`~/noodling/arch-study/minify-html`. Every path below is relative to that root.
Claims I didn't check in code carry **(unverified)**.

minify-html is a parse-then-print minifier. It builds a whole tree of owned
byte vectors, walks it once to settle whitespace and end tags, and prints as it
walks. The site ran it from 2026-09 to 2026-10-07 through `@minify-html/node`,
with inline CSS and JS minification off.

## Headline numbers

Warm, in-process, 30 iterations, median over the site's 74 pages
(4,718,065 B). The tables and method live in `nonjs-bench.md`.

| Run                                                        | Median  | Throughput |
| ---------------------------------------------------------- | ------- | ---------- |
| minify-html, the site's old Cfg (inline CSS/JS off)        | 32.6 ms | 145 MB/s   |
| minify-html, inline CSS/JS on (Lightning CSS + Oxc inside) | 89.4 ms | 53 MB/s    |
| site `html-minify.ts` in Bun, same rules                   | 29.4 ms | 160 MB/s   |

The old Cfg is `minify_html_cfg` in `~/noodling/arch-study/bench-nonjs/src/main.rs:93-112`.
Bytes: 4,718,065 raw and 1,086,178 brotli q11 go to 4,426,982 and 1,061,888
with the old Cfg. That's 6.2% raw and 2.2% brotli for the HTML layer alone.
With inline CSS/JS on it reaches 4,224,669 and 1,017,333 (10.5% and 6.3%) for
56.8 ms more. minify-html and the site's minifier agree byte for byte on 73 of
74 pages.

## Size by layer

`wc -l`, non-test Rust. The generated tables (`minify-html-common/src/gen/*.rs`)
are one-line `include!`s of files `minify-html-common/build.rs` writes.

| Layer                                    | Files                                                | Lines     |
| ---------------------------------------- | ---------------------------------------------------- | --------- |
| Parse (cursor + recursive descent)       | `minify-html/src/parse/*.rs`                         | 828       |
| AST                                      | `minify-html/src/ast/mod.rs`, `c14n.rs`              | 175 + 152 |
| Transform + print (one walk)             | `minify-html/src/minify/*.rs`                        | 971       |
| of which attribute values                | `minify-html/src/minify/attr.rs`                     | 462       |
| Entities                                 | `minify-html/src/entity/decode.rs`, `encode.rs`      | 165 + 70  |
| Spec tables (omission, whitespace, void) | `minify-html-common/src/spec/**`                     | 633       |
| Byte classes, trie, replacer             | `minify-html-common/src/whitespace.rs`, `pattern.rs` | 75 + 87   |
| Table generator                          | `minify-html-common/build.rs`                        | 554       |
| The older in-place variant               | `minify-html-onepass/src/**` (all files)             | 2,388     |

## 1. Tokenize

There's no token stream. The parser reads a byte cursor, `Code`, which holds
`&[u8]` plus a `next` index and four flags for the html/head/body start tags it
has seen (`minify-html/src/parse/mod.rs:22-31`). Checkpoints are just saved
indices (`:57-63`).

**Dispatch.** Each content run asks one Aho-Corasick automaton for the next
markup start (`minify-html/src/parse/content.rs:190`). The automaton holds `<`
followed by every tag-name byte, plus `</`, `<?`, `<!doctype`, `<!` and `<!--`,
case-insensitive, leftmost-longest (`:89-145`). Everything before the match is
text. Inside tags, each byte class is a `[bool; 256]` table indexed without a
bounds check (`minify-html-common/build.rs:319-333`), and the loops are plain
byte-at-a-time `while` (`minify-html/src/parse/mod.rs:123-158`). The only memchr
calls hunt `&` in entity code (`minify-html/src/entity/decode.rs:144`) and `>`
after a malformed `</` (`minify-html/src/parse/content.rs:240`).

**Memory.** Everything is copied out. Tag names are `copy_and_shift` into a new
`Vec<u8>` (`minify-html/src/parse/element.rs:29-36`), and `peek_tag_name` does
that copy, then rewinds, before every tag (`:38-43`, called from
`minify-html/src/parse/content.rs:206`). Text goes through `decode_entities`,
which always allocates a fresh `Vec` (`minify-html/src/entity/decode.rs:141-165`).
Attributes land in an `AHashMap<Vec<u8>, AttrVal>` per tag
(`minify-html/src/parse/element.rs:70-131`). That map is also why source
attribute order is lost.

**Raw text.** `<script>` and `<style>` bodies are found by an Aho-Corasick
search for `</script` (`minify-html/src/parse/script.rs:9-28`) and stored as
one `ScriptOrStyleContent` node. `<title>` and `<textarea>` become
`RcdataContent` (`minify-html/src/ast/mod.rs:93-97`).

## 2. Parse and tree build

Recursive descent: `parse_content` loops over children and calls
`parse_element`, which calls `parse_content` for the element's body
(`minify-html/src/parse/content.rs:171-273`, `element.rs:134-206`). The nesting
depth of the page is the Rust call depth, with no limit **(unverified: I found
no depth guard)**.

The tree rules are two table lookups keyed by `(grandparent, parent, name)`:
`can_omit_as_before` turns `<li>` inside an open `<li>` into an implied close
(`minify-html/src/parse/content.rs:209-212`), and `can_omit_as_last_node`
turns `</ul>` seen inside an `<li>` into one (`:216-219`). A stray end tag is
dropped (`:220-226`), and a second `<html>`, `<head>` or `<body>` is ignored
(`:42-87`). No adoption agency, no foster parenting, no active formatting list.

The AST is one enum, `NodeData`, with owned `Vec<u8>` in every variant and a
`next_sibling_element_name` field that the minify pass fills in
(`minify-html/src/ast/mod.rs:60-110`).

## 3. Transform

One recursive walk, `minify_content`, does every rewrite. It's two loops per
child list: the first settles whitespace and records each element's next
sibling name, the second prints (`minify-html/src/minify/content.rs:58-173`).

**Whitespace.** Each parent tag maps to three flags: `collapse`,
`destroy_whole` (drop a text node that's all whitespace) and `trim` (strip the
first and last text child) (`minify-html-common/src/spec/tag/whitespace.rs:5-59`).
Layout tags like `div`, `ul` and `table` get all three
(`:136-167`); formatting tags like `a` and `em` collapse only (`:101-120`);
`pre`, `code` and `textarea` keep everything (`:170-172`); the document root
destroys whole runs (`:41-45`). The `pre` flag inherits to descendants through
`descendant_of_pre` (`minify-html/src/minify/element.rs:117`), but `code`'s
doesn't: it only covers `code`'s direct children
(`minify-html-common/src/spec/tag/whitespace.rs:277-293`). The site's minifier
counts every open `code` instead, so `<code><b>a  b</b></code>` should differ
between the two **(unverified: not run)**.

**End-tag omission.** At print time an end tag goes when the next element
sibling, with only emptied text between, is in the tag's `followed_by` set, or
when this is the parent's last child and the rule allows it
(`minify-html/src/minify/element.rs:63-65`, `content.rs:81-94`). The rules are
17 entries from the spec's tag-omission section
(`minify-html-common/src/spec/tag/omission.rs:235-256`), with `</p>`'s
"unless parent is `a`, `audio`, `del` ..." list at `:117-128`. The `html` and
`head` start tags can go too, but the site kept them
(`minify-html/src/minify/element.rs:60-62`).

**Attributes.** `minify_attr` looks up a generated per-tag table for trim,
collapse, case-insensitivity, boolean-ness, redundant-if-empty and the default
value (`minify-html/src/minify/attr.rs:374-387`). It drops redundant values,
including a JS `type` on `<script>` (`:430-438`), and turns a boolean into a
bare name with no check on what the value said (`:440-442`). That last rule
turned `hidden="until-found"` into `hidden` on /garage/horizon, the one page
where the site's replacement differs on purpose.

**Entities.** Decoded once at parse, re-encoded once at print. Decoding walks a
generated trie, longest match wins, and honors the attribute-value rule that
`&amp` followed by `=` or an alphanumeric stays literal
(`minify-html/src/entity/decode.rs:81-139`). Encoding writes `&amp` only where
a bare `&` would start a reference (`minify-html/src/entity/encode.rs:37-62`),
then swaps any UTF-8 sequence that's longer than its entity for the entity
(`:68-69`). With `allow_optimal_entities` off, the site's setting, `<` in text
becomes `&lt;` (`minify-html/src/minify/content.rs:49-53`, `:161-169`).

**Inline CSS and JS.** Off for the site. When on, each `<style>` goes through
Lightning CSS and each `<script>` through Oxc's parser, minifier and codegen,
and the result is kept only when it's shorter (`minify-html/src/minify/css.rs:9-37`,
`js.rs:23-75`). That's the 56.8 ms gap between the two runs above.

## 4. Print

The output is one `Vec<u8>` with capacity `src.len()`, shrunk at the end
(`minify-html/src/lib.rs:46`, `:56`). Printing is interleaved with the transform
walk, so the tree is consumed as it prints (`minify-html/src/minify/content.rs:127`
takes `nodes.into_iter()`).

**Quoting.** Every attribute value is encoded three ways, double, single and
unquoted, each through its own Aho-Corasick replacer, and the shortest wins,
with ties going double, then single, then unquoted
(`minify-html/src/minify/attr.rs:447-461`). The replacers know that an entity
needs its `;` only when a digit or `;` follows (`:21-41`), and that `>` in an
unquoted value is `&GT`, because `&gt` collides with names like `&gtcc;`
(`:110-116`).

**Separators.** Quoted attributes print first, then unquoted, each group sorted
by name "for determinism" (`minify-html/src/minify/element.rs:30-57`). The
grouping exists so the space after a closing quote can go, but only when
`allow_removing_spaces_between_attributes` is on (`:71-73`), and the site had it
off (`~/noodling/arch-study/bench-nonjs/src/main.rs:98`). A self-closing foreign
tag gets a space before `/` only when the last attribute is unquoted
(`minify-html/src/minify/element.rs:94-100`).

## Parallelism

None inside a document. The `minhtml` CLI runs one file per rayon task
(`minhtml/src/main.rs:169`).

## Tests and correctness

`minify-html-common/src/tests/mod.rs` holds a 494-line table of
input-to-output pairs shared by both crates, and `minify-html/src/tests/mod.rs:9-40`
runs them under each Cfg. There's no html5lib-tests suite, no WPT, and no fuzz
target in this checkout (I searched for all three). `bench/` compares against
other minifiers. The site proved it could drop minify-html with a whole-build byte diff that
lives on the site side (see `html-site-minifier.md`).

Where the time goes is a guess: a fresh `Vec` per tag name, text node,
attribute name and value, a hash map per tag, three encodes per attribute, and
an Aho-Corasick pass per text node **(unverified: not profiled)**.

## What shave copies

- The whitespace model as three flags per parent (`collapse`, `destroy_whole`,
  `trim`), looked up once per child list
  (`minify-html-common/src/spec/tag/whitespace.rs:5-9`).
- The tag-omission rule shape: a `followed_by` set plus an `is_last` rule with a
  parent exception list (`minify-html-common/src/spec/tag/omission.rs:7-28`).
- Quoted attributes before unquoted, each sorted by name. The site's readers
  (csp-scan, link-integrity) are tested against that order, so it's a contract
  now, whatever its byte value.
- The `&amp` rule: escape `&` only where it would start a reference.
- `[bool; 256]` class tables for tag and attribute bytes.

## What shave skips

- The owned-`Vec` AST and the hash map per tag. shave's input is a `&str` that
  outlives the run, so names and values can stay slices.
- `peek_tag_name`'s copy-then-rewind on every tag.
- Encoding every value three ways. One scan picks the quote: no forbidden byte
  means bare, no `"` means double, else single.
- Boolean collapse that ignores the value. A boolean loses only an empty or
  self-named value.
- Lightning CSS and Oxc inside the HTML pass. The site's build minifies inline
  blocks first, and shave takes an `inline` callback.

## What the dialect lets shave drop

- Template-syntax passthrough (`{{ }}`, `<% %>`), bangs, processing
  instructions, and the second-`<body>` dedup rules.
- The generated 2,231-entity trie. The site uses 36 named references, and a new
  one can fail the run.
- Full SVG and MathML whitespace tables: the site's SVG is a handful of shapes.
- Recursion. A stack of open element names does what `parse_content`'s call
  stack does here, with a depth the dialect can cap.
