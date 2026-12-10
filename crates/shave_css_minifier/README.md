# shave_css_minifier

Minifies aadhar.sh's own stylesheets: the readable `*.src.css` twins the
site's build writes beside each served sheet. It's a dialect minifier, so it
refuses any construct those sheets don't use instead of handling it, and a
refusal fails the run.

The input is the raw source, before the build's `@custom-media` expansion.
The site's build runs Lightning CSS 1.33 through `tools/lib/css-parse.ts`
with no `targets`, which expands custom media and otherwise ships syntax as
written, so the output here does the same and nothing more.

## Layout

- `src/parser/`: tokenizer (CSS Syntax Level 3, cut down) and a shallow
  parser. It splits into its own crate, `shave_css_parser`, once a second
  consumer needs it; it lives here now so no root `Cargo.toml` edit is needed.
- `src/value.rs`: one declaration value at a time.
- `src/fold.rs`: longhands folded into shorthands, per block.
- `src/minify.rs`: selectors, media and supports conditions, rule merging.

## Transforms

Token level, everywhere:

- Comments and whitespace go. A space stays only where the grammar reads it:
  the descendant combinator, between words, around `+`/`-` in `calc()`.
- Numbers lose `+`, leading and trailing zeros (`0.50` to `.5`, `15.00%` to
  `15%`). String surgery, so no float rounding.
- Strings print with `"` unless they hold one. The last `;` in a block goes.

Values (only where Lightning CSS types the value, see the first assumption):

- Zero lengths lose their unit at the top level (`0px` to `0`). Never inside
  a function, in `flex`, in custom properties, or in a descriptor other than a
  `<length>` `@property`'s `initial-value`.
- Colors: hex lowercased and shortened, `rgb()`/`rgba()` with literal
  channels to hex (alpha to the nearest 1/255, as Lightning ships it), and
  `transparent`/`white`/`black` to hex in properties that take colors.
- `font-weight` `bold`/`normal` to `700`/`400` (and `bold` in `font`).
- Defaults dropped: a zero spread and blur in `box-shadow`/`text-shadow`, a
  `180deg` or `to bottom` gradient direction, a `calc()` wrapping a whole
  `min()`/`max()`/`clamp()` argument, `*` spacing next to a number.
- Whole-value keywords: `flex: 0 0 auto` to `none` (and three more),
  `background: none|transparent` to `0 0`.

Blocks and rules:

- Longhand folds: four sides into `margin`, `padding`, `inset` or
  `border-color` (a shorthand followed by a side override folds too),
  `overflow-x`+`-y`, `row-gap`+`column-gap`, and `grid-row`+`grid-column`
  with line numbers into `grid-area`.
- Adjacent rules with the same selector join into one block; adjacent rules
  with the same block join into one selector list. Empty rules and groups go.
- `::before`, `::after`, `::first-line`, `::first-letter` print with one
  colon. Attribute values that are idents lose their quotes.
- `@media`: `(--name)` expands from the site's `@custom-media` definitions,
  and `min-`/`max-width`/`height` become ranges (`(width>=1024px)`).
- Keyframe selectors: `from` to `0%`, `100%` to `to`.

Beyond Lightning CSS: spaces beside `,` and `/` go inside values that hold
`var()`, and inside custom properties, where Lightning keeps the source's
spacing. That's the whole margin today (see Testing).

## Refusals

Escapes anywhere (strings included), numbers with exponents, CDO/CDC,
unterminated strings, comments and blocks, bad `url()`, statement at-rules
(`@import`, `@charset`, `@custom-media` inside a sheet), any at-rule but
`@media`, `@supports`, `@starting-style`, `@keyframes` and `@property`,
nested style rules, empty declaration values, a stray `!`, and an undefined
custom media name. None of the 9 corpus sheets hits one.

## Unsafe assumptions

- A value holding `var()` or `env()` keeps its tokens: only spacing, number
  spelling and hex/`rgb()` colors change, the same as Lightning CSS. Any other
  rewrite there would be a change the oracle can't confirm.
- Custom property values drop spaces beside `,` and `/`. That changes what
  `getPropertyValue()` returns; the site's one reader
  (`src/pages/garage/horizon.html`, `--ink` and `--row-alt`, trimmed) reads
  colors, which keep their text.
- Selector lists join only when every pseudo in both is on a list every
  evergreen engine parses, because one unknown pseudo drops a whole list.
- `SITE_CUSTOM_MEDIA` is a copy of the site's `src/styles/custom-media.css`
  (2026-12-07). The oracle's reference expands from the live file, so a drift
  fails the oracle.

## Testing

- `cargo test -p shave_css_minifier`: unit tests for the tokenizer, parser
  refusals, values and folds, plus `tests/fixtures/<case>/{input,output}.css`
  (10 cases, outputs checked by hand).
- The oracle, `tasks/oracle/css.ts`, normalizes the source and our output
  through the site's own `parseCss(..., { minify: true })` and compares token
  streams, ignoring only spacing beside separators and number spelling. Run
  it with the commands in `crates/AGENTS.md` and `css` as the kind.

Measured 2026-12-07 on the 9 corpus sheets: 16,504 B brotli against
Lightning's 16,554 (-50, -0.3%), 70,913 B raw against 71,025 (-112).
Declined, with numbers: sorting declarations by property group (+2 B brotli,
and it breaks the oracle's order check), and merging same-query `@media`
blocks across other rules (-341 B raw but -4 B brotli, with luna.css 18 B
worse, so not worth the cascade proof it needs).
