# lol_html: how Cloudflare's streaming rewriter is built

Source: github.com/cloudflare/lol-html at `688644c3a38bf3a75ee0414860918c861938a363`
(commit date 2026-11-12, `Cargo.toml` says 3.0.4). The benchmark ran crate
3.0.3. Clone at `~/noodling/arch-study/lol-html`. Every path below is relative
to that root. Claims I didn't check in code carry **(unverified)**.

lol_html rewrites HTML as it streams through a Worker, with CSS selectors
choosing which elements a handler sees. It never builds a tree. Its central
trick is two tokenizers generated from one grammar: a full lexer, and a tag
scanner that only finds tag names. It runs the scanner until a selector might
care, and copies every byte it didn't touch straight from the input.

## Headline numbers

Warm, in-process, 30 iterations, median over 74 site pages (4,718,065 B).
Tables and method in `nonjs-bench.md`.

| Run                                       | Median  | Throughput |
| ----------------------------------------- | ------- | ---------- |
| Passthrough, no handlers                  | 2.2 ms  | 2.1 GB/s   |
| `element!("*")` and `text!("*")` handlers | 10.9 ms | 431 MB/s   |
| html5ever tokenizer alone (for scale)     | 22.4 ms | 210 MB/s   |
| minify-html (for scale)                   | 32.6 ms | 145 MB/s   |

The bench asserts passthrough output equals the input on every page
(`~/noodling/arch-study/bench-nonjs/src/main.rs:226-228`), and the handler
variant is at `:203-224`.

## Size by layer

`wc -l`, non-test Rust (lines before the first `#[cfg(test)]`, and without
`selectors_vm/tests.rs`).

| Layer                                 | Path                                   | Files | Lines |
| ------------------------------------- | -------------------------------------- | ----- | ----- |
| Shared grammar (state DSL + states)   | `src/parser/state_machine/**`          | 22    | 1,463 |
| Full lexer (actions, lexeme outlines) | `src/parser/lexer/**`                  | 5     | 782   |
| Tag scanner                           | `src/parser/tag_scanner/**`            | 3     | 334   |
| Tree-builder simulator                | `src/parser/tree_builder_simulator/**` | 3     | 973   |
| Parser switch                         | `src/parser/mod.rs`                    | 1     | 160   |
| Selector VM (parse, compile, run)     | `src/selectors_vm/**`                  | 9     | 2,308 |
| Dispatcher, stream buffer             | `src/transform_stream/**`              | 2     | 766   |
| Tokens and element API                | `src/rewritable_units/**`              | 17    | 3,627 |
| Rewriter, settings, handlers          | `src/rewriter/**`                      | 4     | 2,417 |
| Memory limiter, arena                 | `src/memory/**`                        | 4     | 235   |

## 1. Tokenize

**One grammar, two machines.** The states are written once in a macro DSL, in
`src/parser/state_machine/syntax/**`. A trait, `StateMachine`, expands every
state group as a default method (`src/parser/state_machine/mod.rs:155-167`).
`Lexer` and `TagScanner` both implement it, each with its own
`StateMachineActions`. So the scanner runs the same states as the lexer, and
the compiler inlines its empty actions away. The scanner's `emit_text`,
`finish_attr`, `start_attr`, `finish_attr_value` and every comment and doctype
action are no-ops (`src/parser/tag_scanner/actions.rs:85-108`). Its only real
work is marking where a tag starts, hashing the tag name, and asking for
feedback when the name ends (`:10-69`).

**State shape.** A state is a function pointer, and the loop just calls the
current one (`src/parser/state_machine/mod.rs:169-173`, `:202-213`). A state
body either matches one byte at a time (`src/parser/state_machine/syntax_dsl/state_body.rs:10-19`)
or, when written `memchr(b'x')`, jumps straight to the next `x`
(`:3-8`, using `consume_until` at `src/parser/state_machine/mod.rs:366-379`).
The data state is one memchr for `<` (`src/parser/state_machine/syntax/text/data.rs:1-9`),
and so are RCDATA, RAWTEXT and script data. Quoted attribute values are one
memchr for the closing quote (`src/parser/state_machine/syntax/tag/attributes.rs:39-47`),
and bogus comments one memchr for `>` (`syntax/comment.rs:3-6`).

**Tag names as integers.** `LocalNameHash` packs a name into a `u64`, 5 bits a
letter, so names up to 12 characters compare as one integer
(`src/html/local_name.rs:11`, `:55-80`). Any other character invalidates the
hash. Tag sets in the simulator and the selector VM compare these integers
**(unverified: I read the hash; I didn't read every compare site)**.

**Memory.** Zero-copy by construction. A lexeme is a borrowed input slice, a
`Range` and an outline (`src/parser/lexer/lexeme/mod.rs:9-15`). A start-tag
outline holds the name as a `Range` and attributes as ranges in a
`LimitedVec<AttributeOutline>` (`src/parser/lexer/lexeme/token_outline.rs:5-35`,
`src/parser/lexer/mod.rs:22`). Nothing is decoded or copied until a handler
asks. When a chunk ends mid-token, the unparsed tail goes into a preallocated
`Arena` and the next chunk is appended to it (`src/transform_stream/mod.rs:104-128`,
`src/memory/arena.rs:3-20`), and saved ranges are shifted by `align`
(`src/parser/tag_scanner/mod.rs:180-185`). Every buffer counts against a
memory limit (`src/memory/limited_vec.rs`).

## 2. Parse and tree build

No tree. HTML still needs one fact from the tree to tokenize: after `<script>`
or `<title>`, the tokenizer must switch text modes. The
`TreeBuilderSimulator` supplies that from a namespace stack and a few rules,
with no stack of open elements (`src/parser/tree_builder_simulator/mod.rs:1-13`).
Its answer is a `TreeBuilderFeedback`: switch text type, allow CDATA, or ask to
see the full lexeme first (`:23-31`).

Where the simulation can't be sure, inside `<select>` or after `<frameset>`, it
refuses: a text-mode tag there is a `ParsingAmbiguity` error. The module says
why: the ambiguity was once used to turn Cloudflare's own security features
into XSS gadgets (`src/parser/tree_builder_simulator/ambiguity_guard.rs:1-30`).
The test suite lists every input expected to bail out
(`tests/data/expected_bailouts.json`).

**The switch.** The parser holds both machines and a directive,
`WherePossibleScanForTagsOnly` or `Lex` (`src/parser/mod.rs:27-50`). When the
scanner finishes a tag name, it reports a hint to the dispatcher, which asks the
selector VM whether anything matches (`src/transform_stream/dispatcher.rs:498-534`).
If a handler wants this token, the scanner returns a bookmark at the tag's
start, and the parser resumes the lexer from there (`src/parser/tag_scanner/actions.rs:53-67`,
`src/parser/mod.rs:103-118`). The lexer hands control back the same way when
no capture flags remain (`src/transform_stream/dispatcher.rs:292-298`).

## 3. Transform

Handlers do the transforming. A `Settings` holds element, text, comment and document
handlers keyed by selector. Selectors compile to a program of instructions
(`src/selectors_vm/compiler.rs:205-330`), and the VM keeps its own stack of
element data for descendant and child combinators (`src/selectors_vm/stack.rs`).
With no selectors at all, the VM is `None` and start tags skip it entirely
(`src/rewriter/rewrite_controller.rs:142-157`).

## 4. Print

The printer is a cursor over the input, and output is the input in slices. The
dispatcher keeps `remaining_content_start`, the first input byte not yet
written, and flushes everything up to the current lexeme as one chunk
(`src/transform_stream/dispatcher.rs:105-117`, `:133-166`). A token a handler
saw but didn't change writes its original bytes back
(`src/rewritable_units/tokens/start_tag.rs:238-239`). Only a modified token is
serialized.

## Why passthrough is 10x faster than any full tokenizer

With no handlers, `initial_capture_flags` is empty, so the parser starts in the
scanner (`src/transform_stream/mod.rs:51-56`), and it never leaves, since no
hint ever returns flags (`src/transform_stream/dispatcher.rs:292-298`,
`src/rewriter/rewrite_controller.rs:154-156`). Per byte, that leaves:

1. Text: one memchr for `<`. No text token exists.
2. A tag: a byte loop over the name that updates a `u64`, a call into the
   simulator, and a call to the dispatcher that returns at once.
3. Attributes: a byte loop over names with empty actions, one memchr per quoted
   value. No outline is stored.
4. Output: one `handle_chunk` per input chunk, a slice of the input.

No allocation, no UTF-8 decode, no entity decode, no token struct, no sink call
per token. html5ever's tokenizer does all of those, char by char inside tags,
through `RefCell` fields and atom interning (see `html-html5ever.md`). That's
2.2 ms against 22.4.

The handler run shows what the lexer costs. A `*` selector matches every start
tag, so every tag hint returns flags and the parser drops into the lexer for
each one, and the text handler needs each text chunk decoded to `&str`
(`src/rewritable_units/text_decoder.rs:4-34`). 10.9 ms is still half of
html5ever's tokenizer alone **(unverified: I didn't profile the split between
lexing, the VM and text decoding)**.

## Parallelism

One rewriter per stream, single-threaded. Handlers are `Send` boxes
(`src/transform_stream/dispatcher.rs:23`), so a rewriter can move between
threads **(unverified)**.

## Tests and correctness

- **html5lib tokenizer tests**, from a submodule at `tests/data/html5lib-tests`
  (`.gitmodules`; empty in this clone), run by
  `tests/harness/suites/html5lib_tests/mod.rs:84`.
- **Random chunk boundaries.** Each test input is split at a random chunk size
  (`tests/harness/input.rs:59-75`), so every resume-from-bookmark path gets hit.
- **Differential feedback tests against html5ever.** The tree-construction
  inputs (58 files from html5lib-tests `9329e64`) run through both; lol_html's
  simulated feedback must produce the tokens html5ever's real tree builder does
  (`tests/data/tree-construction/README.md`,
  `tests/harness/suites/html5lib_tests/feedback_tests/expected_tokens.rs:1-30`,
  `Cargo.toml:49` pins html5ever 0.39 as a dev dependency).
- **Selector tests**: 2,082 lines in `src/selectors_vm/tests.rs`, plus fixtures
  in `tests/fixtures/selector_matching.rs`.
- **Fuzzing**: `fuzz/fuzz_targets/fuzz_rewriter.rs` and `fuzz_c_api.rs`, with
  AFL and honggfuzz setups, a random selector and a random encoding per run
  (`fuzz/test_case/src/lib.rs:91-101`).

## What shave copies

- One grammar, two action sets. shave could write its HTML states once and
  instantiate a cheap "find tags" mode for pages or regions where nothing
  changes, such as long `<pre>` blocks.
- memchr-shaped states: a text run, a quoted value and a raw-text body are each
  one search.
- Ranges into the input instead of strings, and an output cursor that writes
  untouched spans as slices.
- Packing short tag names into an integer for every set-membership check.
- The differential test against a spec parser: shave's tokenizer can check its
  RAWTEXT and RCDATA switching against html5ever on the site's own pages.

## What shave skips

- Streaming and the arena. shave gets the whole page as one `&str`.
- The selector VM and handler machinery. shave's rules are fixed code.
- Encoding support through `encoding_rs`. Input is UTF-8.
- The memory limiter: the site's pages are a few hundred KB each.

## What the dialect lets shave drop

- The ambiguity guard's cases: refuse `<select>` holding a text-mode tag, and
  any `<frameset>`.
- CDATA outside foreign content, and doctype parsing beyond the one doctype the
  site writes.
- The bookmark-and-resume machinery that exists because a chunk can end
  mid-token.
- Most of a minifier's work can't be skipped the way passthrough skips it.
  Whitespace and entity rules touch every text run, so shave can't stay in a
  scan-only mode for text. What shave takes from the scanner is its per-byte
  budget **(unverified: a scan-only path for `<pre>` and inline blocks is the
  open question)**.
