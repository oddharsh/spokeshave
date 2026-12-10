# shave_xml_minifier

Minifies aadhar.sh's own SVG (the icon sprite, the section favicons, the BIMI
logo) and XML (two sitemaps, three RSS feeds). It parses into a small tree and
prints it back.

## What it does

- Drops comments, inside elements and around the root. CDATA prints back
  verbatim, so a `<!--` inside it is left alone.
- Drops whitespace-only text only where it can't render: in an element that
  has element children, that isn't `text`, `tspan`, `textPath`, `title`,
  `desc`, `style`, `script` or a feed's `summary`, `content`, `description`,
  `subtitle`, `rights`, and that isn't under `xml:space="preserve"`.
- Writes references as raw characters where that is legal (`&apos;` to `'`,
  `&#233;` to `é`). Text escapes only `&`, `<`, and a `>` after `]]`.
  Attributes take whichever quote needs fewer escapes, and keep tab, newline
  and carriage return as references, since a literal one reads back as a space.
- Self-closes empty elements: `<stop></stop>` to `<stop/>`.
- Respells `d` on `<path>` with the fewest characters and the same numbers:
  `0.50` to `.5`, the separator before `-` and after a number with a `.`
  goes, and a repeated command letter goes where the grammar implies it
  (`M1 1L2 2` to `M1 1 2 2`). Numbers change as text, never through floats.
- Keeps the XML declaration as written. Dropping it would save 38 B raw a
  file, and the feed readers and crawlers that read these can't be tested here.

## What it refuses

Any DOCTYPE, processing instructions other than the leading declaration,
entities beyond the 5 predefined and numeric references, an encoding other
than UTF-8, a BOM, path data with exponents or a stray comma, `]]>` in text,
`--` in a comment, duplicate attributes, mismatched tags, and nesting past
256. No corpus file hits a refusal.

## Unsafe assumptions

- Comments carry nothing a reader needs. True for the site: generator banners,
  the sitemap's exclusion notes, and a signature.
- Ids, element names, attribute names and attribute order never change, so a
  symbol id or a `<view>` name the pages address can't move.
- A document whose root has `baseProfile="tiny-ps"` (bimi.svg) keeps its path
  data as authored, because BIMI validators check that profile. Everything
  else in it gets the same rules as any SVG.
- Namespaces aren't resolved. The whitespace and path rules match on local
  name, so `<foo:title>` is treated as a title.

## Testing

```sh
cargo test -p shave_xml_minifier
bun tasks/oracle.ts ~/noodling/shave-corpus/corpus.json <out-dir> svg xml
```

`tests/fixtures/<case>/input.{svg,xml}` and `output.*` pin the exact output,
and each output must minify to itself. `tasks/oracle/xml.ts` is a separate
strict reader in TypeScript that compares source and output trees, with path
data compared as numeric segments.
