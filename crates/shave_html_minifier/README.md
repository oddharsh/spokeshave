# shave_html_minifier

The HTML minifier for aadhar.sh's own pages. It's a port of the site's
`tools/lib/html-minify.ts`, and with default `Options` its output is
byte-identical to that file's `minifyHtml` on all 77 corpus pages (site `93f9ec808`). The TS header gives the reason behind each rule; this file lists
them and says where the port differs.

```rust
pub fn minify(source: &str, options: &Options) -> Result<String, Vec<Diagnostic>>
```

## Rules (all from the TS)

- Comments go, except SSI comments (`<!--#...-->`). `<!DOCTYPE` lowercases.
- Whitespace collapses (`[ \t\n\r\f]+` to one space) outside `<pre>`, `<textarea>`
  and `<code>`. It's trimmed at the edges of layout and content elements, and beside block siblings
  except dialog. A whitespace-only run between a layout element's children (div, ul, table, nav,
  svg ...) goes entirely.
- Attributes lowercase, sort (quoted values first, then by name), and lose
  quotes they don't need. Empty `class`, `id`, `style`, `title`, `name`, `value`,
  `action`, meta `content` and non-script `src` go, as does any value equal to
  its default (`img loading=eager`, `button type=submit`, `script
type=text/javascript`, `style type=text/css` and `media=all`, `form
method=get`, `a target=_self`, `area shape=rect`).
- A boolean attribute loses only an empty or self-named value, so
  `hidden="until-found"` keeps its value (the bug minify-html shipped).
- A class's spacing collapses; a viewport's commas lose their spaces.
- End tags the spec lets a parser infer are omitted (`</p>` before a block,
  `</li>`, `</td>`, `</tr>`, `</option>`, `</body>`, `</html>` ...). `/>` stays only
  inside `<svg>` or `<math>`.
- Numeric references and the named ones in the table decode, except `<`, and
  `&` where a bare one would start another reference.
- `<script>` (JavaScript types only) and `<style>` bodies keep their bytes less
  outer whitespace. `<title>` and `<textarea>` decode references.

## Options

- `sort_by_name` keeps attribute order stable across changes in quoting.
  The [offline picker](../../docs/architecture/shave-picks.md) measures this
  together with start-tag omission.

- `inline`: a callback `&dyn Fn(InlineKind, &str) -> Result<String, Vec<Diagnostic>>`
  that gets every trimmed JavaScript `<script>` and `<style>` body. `None` (the
  default) passes them through, as the TS does. This is the seam for wiring in
  shave's CSS and JS crates; an error from it fails the page.
- `omit_head_body_start_tags` (bespoke, default off): drops an attribute-free
  `<head>` start tag when the next thing is an element, and an attribute-free
  `<body>` start tag when the next thing is an element the "after head"
  insertion mode wouldn't move into `<head>` (HTML spec 13.1.2.4). It saves 858 B
  raw and 195 B brotli q11 over the 74 pages, and Chrome's parser builds the same
  DOM for all 74 (`HTML_ORACLE=dom`). It's off by default so the driver stays at
  byte parity until the owner flips it.

## Refusals

Each is a construct where the TS output is a JavaScript accident, and the site
uses none of them:

- A numeric reference outside Unicode scalar values (`&#xD800;`, `&#1114112;`):
  the TS throws or writes a lone surrogate.
- A named reference spelling an `Object.prototype` property (`&toString;`): the
  TS's table lookup returns a function and stringifies it.
- A `<constructor>` element: same leak, in the end-tag omission table.
- A non-ASCII attribute name: the TS sorts names by UTF-16 code unit.

## Unsafe assumptions

- **Whitespace between a layout element's children is dropped.** In normal flow
  that's lossy (`<div><b>a</b> <b>b</b></div>` loses its space). The site's
  layouts are flex and grid, where that space never rendered; minify-html made
  the same call.
- Inline JS and CSS are already minified by the build (`transformInlineHtmlBlocks`),
  so only their outer whitespace goes.
- End-tag scanning for raw elements has no name boundary, as in the TS:
  `</scripts` closes a `<script>`.

## Testing

```sh
cargo test -p shave_html_minifier                       # fixtures + API
cargo build --release -p shave_html_minifier --examples
bun crates/shave_html_minifier/tests/differential.ts 100000 7   # vs the TS
cargo build --release -p shave --example site
./target/release/examples/site ~/noodling/shave-corpus/corpus.json <out-dir>
bun tasks/oracle.ts ~/noodling/shave-corpus/corpus.json <out-dir> html
# bespoke: write with the flag on, then check the DOM in Chrome
./target/release/examples/corpus ~/noodling/shave-corpus/corpus.json <out-dir> --omit-head-body
HTML_ORACLE=dom bun tasks/oracle.ts ~/noodling/shave-corpus/corpus.json <out-dir> html
./target/release/examples/bench ~/noodling/shave-corpus/corpus.json   # warm timing
```

- `tests/fixtures/` copies the cases of the site's
  `contract-the-html-minifier-keeps-what-the-page-means` test, plus a few rules
  and the bespoke flag (`options.json`).
- `tests/differential.ts` feeds seeded generated fragments to the crate (through
  `examples/minify_html.rs --nul`) and to the TS, and compares bytes. With `"tr"`
  planted out of the end-of-parent omission list, it flagged 891 of 20,000.
- `tasks/oracle/html.ts` never calls this crate. Bytes mode compares against
  `minifyHtml`; DOM mode parses reference and output with Chrome's `DOMParser`
  and compares every node. A dropped `hidden` value, a glued word, and a space
  put before an omitted `<body>` each fail it.

Speed on 2026-12-07, at load average 38 from other builds: 11.7 to 12.3 ms warm
for the 74 pages (4.7 MB) on one thread, against 28.5 to 31.6 ms for the TS
under Bun, run back to back.
