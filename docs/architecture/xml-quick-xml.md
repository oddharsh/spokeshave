# quick-xml: how the XML pull reader is built

Source: github.com/tafia/quick-xml at `10d7cdad13b69c4464e76d442cb4b277c597dcd1`
(commit date 2026-12-05, `Cargo.toml` says 0.42.0). Clone at
`~/noodling/arch-study/quick-xml`. Every path below is relative to that root.
Claims I didn't check in code carry **(unverified)**.

quick-xml is a tokenizer with a writer bolted on. There's no tree and no
transform layer: the reader hands out one `Event` per call, borrowing from the
input when it can, and the writer prints events back. Everything a minifier
does would sit between the two. That makes it the right study for shave's
tokenize and print layers, and a non-study for transforms.

Timings and bytes come from the shared bench (warm, in-process, 30 runs,
median summed over the site's 13 SVGs and 5 XML files); the full tables are in
[nonjs-bench.md](nonjs-bench.md).

## Size by layer

`wc -l`, Rust, inline unit tests included.

| Layer                         | Files                                                    | Lines       |
| ----------------------------- | -------------------------------------------------------- | ----------- |
| Reader core and state machine | `src/reader/mod.rs`, `state.rs`                          | 2,241 + 384 |
| Borrowed and buffered sources | `src/reader/slice_reader.rs`, `buffered_reader.rs`       | 443 + 619   |
| Namespaces                    | `src/reader/ns_reader.rs`, `src/name.rs`                 | 770 + 2,159 |
| Markup scanners               | `src/parser/{element,comment,pi,dtd}.rs`                 | 775         |
| Events                        | `src/events/mod.rs`                                      | 2,132       |
| Attributes                    | `src/events/attributes.rs`                               | 3,172       |
| Escapes and entity tables     | `src/escape.rs`                                          | 3,497       |
| Encodings                     | `src/encoding.rs`                                        | 1,349       |
| Writer                        | `src/writer.rs`                                          | 732         |
| Async (tokio)                 | `src/reader/async_tokio.rs`, `src/writer/async_tokio.rs` | 597 + 647   |
| serde                         | `src/de/*.rs`, `src/se/*.rs`                             | 15,606      |
| Integration tests             | `tests/*.rs`                                             | 21,147      |
| Fuzz targets                  | `fuzz/fuzz_targets/*.rs`                                 | 289         |

The part shave would need (reader core, the slice source, markup scanners,
events, writer) is about 6,700 lines. serde is more than twice that.

Measured: tokenize to events 0.035 ms on the SVGs and 0.050 ms on the XML
(about 900 and 830 MB/s); tokenize plus write 0.040 and 0.071 ms. The round
trip was byte-identical on all 18 files.

## 1. Tokenize

**State machine.** `ParseState` has 6 states: `Init`, `InsideRef`,
`InsideMarkup`, `InsideText`, `InsideEmpty`, `Done` (`src/reader/mod.rs:596-627`).
`read_event_impl` is a `loop { match state }` that returns one event per call
(`src/reader/mod.rs:281-409`).

**One body for sync and async.** The loop is a `macro_rules!` that takes an
optional `$await` token and splices `$(.$await)?` after every I/O call
(`src/reader/mod.rs:286`, `:296`, `:311`). The tokio reader reuses the same
macro instead of a second copy.

**Sources behind a trait.** `XmlSource<'r, B>` abstracts the input: read text,
read a reference, read markup with a `Parser`, read `<!...>`, skip whitespace,
peek a byte (`src/reader/mod.rs:1087-1174`). Two impls matter:

- `&[u8]` with `B = ()` (`src/reader/slice_reader.rs:250`). Events borrow the
  input for `'a`, so `Reader::from_str(s).read_event()` returns
  `Event<'a>` with zero copies (`src/reader/slice_reader.rs:27`, `:75`).
- `BufRead` with `B = &mut Vec<u8>` (`src/reader/buffered_reader.rs:60-100`).
  Bytes up to the next delimiter get appended to the caller's buffer, and
  events borrow that buffer (`read_event_into`, `:411`).

**Dispatch is memchr, everywhere.** No byte-class tables; each scan asks memchr
for the few bytes that can end it:

- Text: `memchr2(b'<', b'&')` (`src/reader/slice_reader.rs:273`,
  `buffered_reader.rs:72`).
- After `&`: `memchr3(b';', b'&', b'<')` (`src/reader/slice_reader.rs:317`).
- Inside a tag: `memchr3_iter(b'>', b'\'', b'"')` with a 3-state quote machine
  so a `>` inside a quoted value doesn't end the tag
  (`src/parser/element.rs:45-73`).
- Comments and CDATA: `memchr_iter(b'>')`, then check the 2 bytes before it for
  `--` or `]]`, including the case where the terminator splits across 2 buffer
  refills (`src/reader/mod.rs:1204-1248`).
- After `<`, one `peek_one` picks the path: `!` for bang markup, `/` for an end
  tag, `?` for a PI, else a start tag (`src/reader/mod.rs:440-500`).

Whitespace is a 4-byte `matches!` (`src/utils.rs:314-316`).

**UTF-8 is checked per event.** Since 0.42 events wrap `&str`, so every
slice goes through `std::str::from_utf8` (`src/reader/slice_reader.rs:283`,
`:292`; `Changelog.md:192-226`). The comment at
`src/reader/slice_reader.rs:246-249` admits the cost: input from `from_str` is
already valid, but the impl is shared with `from_reader`, so it validates
twice.

## 2. Events (the only "parse" layer)

**Memory model.** `Event<'i>` has 11 variants, each wrapping a `Bytes*` struct
over `Cow<'i, str>` (`src/events/mod.rs:1988-2009`). `into_owned()` detaches
from the input; `borrow()` reborrows (`:2017`, `:2035`).

**Lazy everything.** A start tag is one slice plus `name_len`
(`src/events/mod.rs:101-105`, built in `src/reader/state.rs:316-358`).
Attributes aren't parsed until someone calls `attributes()`
(`src/events/mod.rs:273`), and then they come from an iterator that walks the
slice byte by byte (`src/events/attributes.rs:438`, `:1143-1200`). The
duplicate check is a linear scan up to 32 attributes, then a hash set
(`src/events/attributes.rs:902`, `:1055-1080`).

**No unescaping on the hot path.** Text comes out raw. An entity becomes its
own `Event::GeneralRef` with the name between `&` and `;`
(`src/reader/mod.rs:313-317`); decoding happens only if the caller asks
(`unescape_value`, `src/events/attributes.rs:270`).

**End-name checks without allocation per tag.** Open tag names go into one
`String`, with start offsets in a `Vec<usize>` (`src/reader/state.rs:48-53`,
`:339-355`). An end tag compares against the last slice and truncates
(`:227-246`). That's the whole element stack.

**Config.** `trim_text(true)` sets `trim_text_start` and `trim_text_end`
(`src/reader/mod.rs:249-252`). Start trimming skips whitespace before reading
text (`:351-353`); end trimming is an `rposition` over the slice
(`src/reader/state.rs:65-77`). Empty text at EOF turns into `Eof`
(`src/reader/mod.rs:381-389`), which is how the 12 trailing newlines in the SVGs
vanished: that's the entire 12 B `trim_text` saved. The XML feeds saved 0
because they have no whitespace between elements. Other knobs:
`expand_empty_elements`, `check_end_names`, `check_comments`,
`allow_dangling_amp`, `allow_unmatched_ends` (`src/reader/mod.rs:52-222`).

## 3. Transform

None. quick-xml has no tree, no visitor, and no rewrite hooks. A caller that
wants to drop or change something does it between `read_event` and
`write_event`. Namespace resolution (`NsReader`, `src/reader/ns_reader.rs:21`)
is the only layer that keeps state across events beyond the tag stack.

## 4. Print

**`write_event` is a match that copies bytes.** Each variant writes a fixed
prefix, the event's slice, and a fixed suffix (`src/writer.rs:258-311`,
`:314-325`). Text is written as-is (`:283-286`), which is why the round trip is
byte-identical: the reader never unescaped it, so the writer never
re-escapes it.

**Decisions it leaves to you.** Empty tags print as `<x/>`, or `<x />` with
`add_space_before_slash_in_empty_elements` (`src/writer.rs:274-282`).
Indentation is opt-in (`new_with_indent`, `:134-140`). Attribute quoting is
whatever the input slice had, since a `BytesStart` prints its raw buffer.
Escaping is 3 explicit functions the caller picks: `escape` (adds `'` and
`"`), `partial_escape` (text-safe: `< > & \r`), and `minimal_escape`
(`src/escape.rs:136-178`).

## 5. Parallelism

None. A reader is a single sequential cursor. Async exists behind the
`async-tokio` feature (`Cargo.toml:83`) for streaming sockets, which doesn't
apply to 18 files read whole.

## 6. Tests and correctness machinery

- **Integration tests** split by concern: reader config, errors, DTD,
  namespaces, references, writer, indentation, serde (`tests/*.rs`), plus 19
  real documents in `tests/documents/` (RSS, LibreOffice, RPM metadata,
  HTML5). `tests/roundtrip.rs` has 22 read-then-write cases.
- **3 fuzz targets.** `fuzz_target_1` reads with `trim_text` and
  `expand_empty_elements`, writes every event, and pokes every accessor
  (`fuzz/fuzz_targets/fuzz_target_1.rs:14-60`). `fuzz_chunked_reader` takes the
  first input byte as a `BufReader` capacity from 1 to 255, so terminators land
  on every chunk boundary (`fuzz/fuzz_targets/fuzz_chunked_reader.rs:23-40`).
  `structured_roundtrip` drives the writer from `arbitrary` and reads the output
  back with both readers (`fuzz/fuzz_targets/structured_roundtrip.rs:10-40`,
  `:85-100`). All 3 check for panics and errors only. None asserts that
  read-then-write reproduces the input.
- **Fuzz regressions** stay pinned as literal tests (`tests/fuzzing.rs`, e.g.
  `fuzz_53`, `fuzz_101`).
- **Cross-parser benchmarks** live in a separate crate, `compare/`, so the
  library's dev-dependencies stay small (`compare/README.md`).

## What shave copies

- The memchr-per-context scanner: `<`/`&` in text, `>`/`'`/`"` in tags with
  the quote state, `>` plus a 2-byte look-back for comments. That's the whole
  tokenizer for this dialect, and it ran at about 900 MB/s here.
- Borrowed events over `&str` with lazy attributes: a start tag is a slice and
  a name length until a transform asks for more.
- The single-`String` tag stack for end-name checks.
- Raw passthrough by default. Text, entities and attribute quotes print as
  read unless a rule rewrites them, so "no rule fired" means "byte-identical"
  and the oracle can assert that.
- From the fuzzers: the chunk-boundary trick doesn't apply (shave reads whole
  files), but the round-trip target is worth having with the assertion
  quick-xml left out: `print(tokenize(x)) == x` for every corpus file and for
  generated inputs inside the dialect.

## What shave skips

- The crate itself as a dependency. The useful core is about 6,700 lines
  dragging encodings, namespaces and serde features behind it; a dialect
  tokenizer is a few hundred.
- `BufRead` sources and the async macro. Inputs are 18 files totaling 72,947 B.
- Per-event UTF-8 validation. shave's entry point takes `&str`, so validity is
  already proven; slicing at ASCII delimiters keeps it.
- Encoding detection, `NsReader`, DTD parsing, and the HTML5 entity table
  behind `escape-html` (`src/escape.rs:975-1019`).
- `check_comments`, `allow_dangling_amp`, `allow_unmatched_ends` as runtime
  flags. In shave each is a refusal, fixed at compile time.

## What the dialect lets shave drop

From a census of the 5 feeds and sitemaps (`garage/feed.xml`, `lwe/feed.xml`,
`writing/feed.xml`, `sitemap.xml`, `sitemap-images.xml`):

- Never appear: DOCTYPE, CDATA, processing instructions other than the XML
  declaration, character references, `&amp;`, `&lt;`, `&gt;`, `&quot;`,
  single-quoted attributes, and whitespace between elements. shave refuses
  each.
- Appear, and set the job:
  - The XML declaration, once per file (5). Keep it: feed readers may expect it
    **(unverified)**.
  - 4 comments, all in `sitemap.xml`, 672 B: a 12-line block describing what's
    excluded, 2 `generated:lwe` markers, and `<!-- love, aadharsh -->`.
    Dropping them is the only real raw win in the XML; whether the last one
    stays is the owner's call.
  - `&apos;` 15 times, all in text content, never in attributes. `'` is legal
    in XML text, so each can print as `'` and save 5 B (75 B total).
  - 2 namespace prefixes, `atom:` and `image:`. Prefixes pass through as part
    of the name; shave needs no resolution.
- Element names: 19 in total, led by `image:loc` and `image:image` (165 each).

So shave's XML minifier is the quick-xml round trip plus 2 rules: drop
comments and unescape `&apos;` in text. Everything else is passthrough.
