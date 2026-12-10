# The site's html-minify.ts: how the minifier shave ports is built

Source: aadhar.sh at `551fa07fe298e00f33ba12821542a78b3251649e` (commit date
2026-12-07), file `tools/lib/html-minify.ts`, 571 lines. Checkout at
`~/noodling/site/.claude/worktrees/inspiring-ishizaka-33fbde`. Every path below
is relative to that root. Claims I didn't check in code carry **(unverified)**.

This is the minifier the site ships today. It replaced `@minify-html/node`
0.18.1 on 2026-10-07 (`a45c73ad`, PR 1232) and was rewritten from regexes to a
char-code scanner the same week (`4cf470b1`, PR 1250). It copies the old
minify-html config's choices on purpose, so most of its design is "do what
minify-html did, in fewer moving parts." `crates/shave_html_minifier` is
already a byte-for-byte port of it.

## Headline numbers

Warm, in-process, 30 iterations, median over 74 pages (4,718,065 B). Tables
and method in `nonjs-bench.md`.

| Run                                    | Median  | Throughput |
| -------------------------------------- | ------- | ---------- |
| `html-minify.ts` in Bun                | 29.4 ms | 160 MB/s   |
| minify-html 0.18.1, the site's old Cfg | 32.6 ms | 145 MB/s   |

Output: 4,427,000 B raw and 1,061,875 B brotli q11, so the HTML layer saves
6.2% raw and 2.2% brotli on its own. The shipped pages are 3,846,751 and
923,646 (18.5% and 15.0% under the input) because the build also runs Oxc and
Lightning CSS on inline blocks and mangles class names site-wide. The two
minifiers agree byte for byte on 73 of 74 pages; the 74th is /garage/horizon,
below.

## Size by layer

`wc -l` by section of the one file.

| Layer                                             | Lines | Range                           |
| ------------------------------------------------- | ----- | ------------------------------- |
| Header (the rules, the reasons, the measurements) | 46    | `tools/lib/html-minify.ts:1-46` |
| Tag and entity tables                             | 168   | `:48-215`                       |
| Scanner: start tags, attributes, raw end tags     | 97    | `:216-312`                      |
| Driver: stack, held end tag, whitespace join      | 166   | `:314-479`                      |
| References                                        | 17    | `:485-501`                      |
| Attributes                                        | 69    | `:503-571`                      |

Tests: `tools/tests/contract-the-html-minifier-keeps-what-the-page-means.test.ts`
(79 lines) and `tools/tests/contract-the-minifier-keeps-every-page-meaning.test.ts`
(247 lines).

## 1. Tokenize

**Dispatch.** A hand loop over UTF-16 char codes. Text runs end at
`src.indexOf("<", i)` (`tools/lib/html-minify.ts:365-371`). At a `<`, one
`charCodeAt` decides between `<!`, `</` plus a letter, and `<` plus a letter
(`:372-410`). Anything else makes the `<` text on its own (`:450-452`). Each
branch is one alternative of the regex it replaced, in that regex's order
(`:216-220`), which is how the rewrite kept byte parity.

**Classes.** Small arrow functions: `isWs` copies JavaScript's
`\s`, so NBSP and U+2028 count as whitespace inside tags (`:223-234`), while
text collapse uses only `[ \t\n\r\f]` (`:319`). `isAttrName` and `isBare` mirror
two regex classes (`:238-241`).

**Attributes.** Parsed once per tag into module-level parallel arrays reused
across tags, "so the hot path allocates no objects" (`:243-249`, `:252-298`). A
quoted value ends at `indexOf` of its quote (`:275-280`). A tag that doesn't fit
the grammar returns -1 and its `<` becomes text (`:277`, `:284`, `:297`).

**Raw text.** `script`, `style`, `textarea`, `title`, `xmp` and `plaintext` copy
through to their end tag (`:50`), found by `indexOf("</")` and a
case-folding compare (`:301-312`). A raw element with no end tag runs to the end
of the document (`:435-443`). The regex version looped forever on that input,
and a child-process test with a 5 s deadline holds the fix
(`tools/tests/contract-the-html-minifier-keeps-what-the-page-means.test.ts:50-64`).

**Memory.** JS strings and `slice`. Whether Bun's JavaScriptCore shares the
parent buffer for each substring or copies it, I didn't check
**(unverified)**.

## 2. Parse and tree build

There's no tree. A stack of open tag names (`tools/lib/html-minify.ts:324`) and
a counter of open `pre`, `textarea` and `code` elements (`:325-336`) carry all
the context. The output is an array of tokens, each `{ s, kind, tag, parent }`,
built with one constructor so the engine sees one object shape (`:314-317`).

An end tag closes every element above its match on the stack, and a stray one
is dropped (`:391-409`). A start tag that the spec says closes the open element
(`<li>` inside `<li>`, a block inside `<p>`) pops it with an empty end-tag token
(`:419-425`). `/>` means self-closing only inside an open `svg` or `math`
(`:426-427`). That's the whole tree-construction model: no adoption agency, no
foster parenting, no implied `<tbody>`.

## 3. Transform

Rewrites happen in one pass over the source as tokens are made, then one pass
over the tokens that settles whitespace.

**End-tag omission: the held token.** An end tag goes into the output at once,
but is "held" (`tools/lib/html-minify.ts:337-343`). The next start tag, text or
parent end decides it: `settle(next)` empties the held token's bytes if
`OMIT_BEFORE[tag](next)` allows it, or, at the parent's end, if the tag is in
`OMIT_AT_END` (`:344-352`). `</p>` at a parent's end stays inside `a`, `audio`,
`del`, `ins`, `map`, `noscript` and `video` (`:174`, `:349`). The tables are 12
"before" rules and 11 "at end" tags (`:159-174`). One token of lookahead and
the top of the stack replace minify-html's sibling bookkeeping.

**Whitespace.** Text collapses unless `sensitive > 0` (`:359`). A
whitespace-only run in a layout parent doesn't settle the held end tag, so
`</li> <li>` still omits (`:356-358`). The join pass then drops a lone space
whose parent is layout (`:471`) and trims one leading or trailing space at the
edge of a layout or content parent (`:469-475`). The header says this rule is
lossy in normal flow, and the site accepts it because its layouts are flex and
grid (`:14-17`).

**Attributes.** For each one: lowercase the name, decode references, collapse a
class's spacing, tighten a viewport's commas (`:546-551`). Drop it if the value
equals a per-tag default (`:505-513`, `:552`) or is empty on a drop-empty name
(`:121`, `:553-558`). A boolean loses its value only when it's empty or equal to
the name (`:559-560`), so `hidden="until-found"` survives. minify-html dropped
that value and broke the page's find-in-page demo in production (`:5-10`).

**References.** One regex replace over `&#123;`, `&#x1F;` and `&name;`
(`:490-501`). Names decode only if they're in a 36-entry table of what the
site's pages use (`:178-215`), so an unknown one stays as written. A decoded `<`
goes back to `&lt;`. A decoded `&` goes back to `&amp;` only when what follows
would start another reference, including the legacy names browsers read
without `;` (`:488-489`, `:497`).

## 4. Print

**Buffer.** `html += tok.s` over the token array (`tools/lib/html-minify.ts:462-478`).
JSC builds that as a rope **(unverified)**.

**Quoting.** Bare when the value has none of `\s " ' = < > \``; double when it
has no `"`; single otherwise, with `'`written as`&#39;` (`:537`, `:561-564`).
That's minify-html's answer on every page the site has, without encoding each
value three times.

**Order.** Quoted attributes first, then unquoted, each sorted by name
(`:539`, `:567`). The space before each attribute always prints (`:569`), so the
grouping buys no bytes here. It stays because csp-scan, link-integrity and
client-assets read that shape
(`tools/tests/contract-the-html-minifier-keeps-what-the-page-means.test.ts:66-72`).

**Self-closing.** Inside SVG, a space goes before `/>` only when the last
value is bare (`tools/lib/html-minify.ts:431`).

## Parallelism

None in the minifier. The build calls it once per page through a memo keyed on
the file's own SHA-256, so an unchanged page skips it (`tools/build.ts:1228`,
`:1328`). Whether those calls overlap across pages I didn't trace
**(unverified)**.

## Tests and correctness

Three layers, from narrow to wide.

1. **Pinned cases.** Seven tests pin the deliberate and narrow differences from
   minify-html: the until-found boolean, `<p>a <p>b` trimming, raw and
   sensitive bytes, malformed-markup shapes the regex era produced, the hang,
   attribute order, and the built horizon page
   (`tools/tests/contract-the-html-minifier-keeps-what-the-page-means.test.ts:12-79`).
2. **Meaning over every page.** Each built page's readable `.src.html` twin is
   minified and both are read into trees by a separate parser
   (`tools/lib/html-to-md.ts`). The trees must match, after normalizing the
   whitespace and attribute rewrites the minifier makes on purpose
   (`tools/tests/contract-the-minifier-keeps-every-page-meaning.test.ts:1-23`,
   `:209-219`). Those normalizer lists are copies of the minifier's, so a policy
   change fails until both move. A planted-mutation control proves it can fail:
   a glued word, a changed id, a lost end tag (`:223-235`). A third test fails
   when a page uses a named reference the reader can't decode (`:241-247`).
3. **Parity and differential fuzz.** The header and the PR 1250 commit message
   cite a parity test against minify-html with a planted-mutation control, a
   whole-build diff (0 of 138 built files differed), and a 200,000-fragment
   differential fuzz against the regex version that caught 3 planted mistakes
   (`tools/lib/html-minify.ts:32-45`). The parity harness lived in
   `buildoff/bespoke/test/html-parity.js`
   (`tools/tests/contract-the-minifier-keeps-every-page-meaning.test.ts:12-14`).
   Neither it nor the fuzz is in this tree, so I can't rerun either
   **(unverified)**.

The speed history is in the header: the regex version ran 1.85x slower than
minify-html, mostly from re-matching attributes and a sort comparator that
split strings, and the scanner fixed both (`tools/lib/html-minify.ts:36-42`).

## What shave copies

- The held end tag: decide omission when the next token arrives, using only the
  top of the stack. No tree, no sibling pass.
- A counter for whitespace-sensitive ancestors, so a text run never walks the
  stack.
- One attribute scan per tag into reused buffers, and one quoting rule picked
  from the value's bytes.
- The boolean rule that keeps a value naming another state.
- The test stack: pinned cases for every known difference, a meaning check over
  every page with a parser written apart, and a planted mutation that proves the
  check can fail.

## What shave skips

- The token array plus a join pass. A held end tag can wait as pending bytes,
  written or dropped at `settle`, and edge trimming needs only the previous
  and next token kinds, so one output `Vec` and one pass should do
  **(unverified: not built)**.
- JavaScript's `\s` inside tags. shave can refuse NBSP and U+2028 in tag
  context instead of matching them.
- The regex in `references`. A memchr for `&` and a match on the 36 names does
  the same job.

## What the dialect lets shave drop

- `xmp` and `plaintext` raw elements, and `/>` in MathML: the site has neither
  **(unverified: from the tables; I didn't scan the pages)**.
- Any entity outside the 36-name table; a new one fails the run, as the meaning
  test already demands.
- Malformed shapes the regex era happened to produce (`<a b="x"c>`, an
  unterminated comment): shave can refuse them, since no built page has them
  (the meaning test passes on every page).
