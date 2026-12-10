# shave_names

The whole-site name table: names that more than one file can see, renamed
across every file at once.

Today it holds CSS custom properties, a port of the site's
`tools/lib/mangle-custom-properties.ts` and the build step that calls it
(`tools/build.ts`, step 5c). Class names and ids come once shave has its own JS
parser and scope analysis, since `classes.ts` traces class names through JS
bindings ([design.md](../../docs/architecture/design.md)).

```rust
let renamed = shave_names::custom_properties::rename(files, &shell, 80)?;
```

`files` is the staged tree (path and text), `shell` the files whose names are
ranked first, and 80 the fewest renames that counts as a working scan. The
result holds the rewritten files, the map in planning order, and the pruned
definitions. Any refusal is a `Diagnostic`: a name built at runtime, pruning
that changed what dangles, too few renames, or a dangling set that changed in
the rewrite.

## How it matches the TS

The TS states its patterns as regular expressions; `src/scan.rs` replaces each
with a hand-written scanner that keeps the regex's semantics (every start tried
left to right, resume after a match), including two that are easy to miss:
JavaScript's `\s` (it has U+FEFF and lacks U+0085), and the backtracking that
lets `setProperty( "--x")` count as dynamic. FNV-1a runs over UTF-16 units, as
`charCodeAt` does.

## Checks

- `cargo test -p shave_names`: literal cases whose expected values the TS
  computed, including one that pins a TS quirk (a BEM selector such as
  `.tab--active:hover` reads as a definition of `--active` and is renamed).
- `bun tasks/names/diff.ts <dump-dir> [variants] [seed]`: the differential
  against the TS on the real staged tree, seeded subsets of it, and synthetic
  trees aimed at the regex edges, with 3 planted-mutation controls. Get the
  dump with `tasks/names/dump-preload.ts` (its header has the command).

On the final code, 2026-12-07, seeds 6 and 7: 0 differences over the real
tree (242 files, 6.4 MB), 400 seeded subsets and 10,000 synthetic trees, 4,539
of which both sides refused for the same reason. All 3 planted mutations are
caught. Timed back to back at load average about 14: the TS 41.0 ms median,
this crate 8.2 ms on 1 thread and 2.6 ms on 14.

## Speed

Every match starts on a known byte, so each scanner jumps with memchr (`-`, `(`,
or the word `Property`), and each file is scanned once into byte ranges that
are reused until its text changes. Those two steps took one thread from 134 ms
to 8.6 ms (min of 20); the TS is the bar at about 41 ms.
