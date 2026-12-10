# shave_ecma_dialect

The JS dialect checker. `check(source, kind)` will parse one served script or
module, refuse every construct the site doesn't use, and report the global
names the file writes and reads, so the driver can find the names that cross
files. Today it's a stub that accepts everything: the owner ruled on
2026-12-07 that the shave crates carry no other minifier's code, so this crate
waits for shave's own parser. This README is the spec that parser has to meet,
and `tests/fixtures/` holds its cases.

## Refusals

Each one returns `Err` with a `Diagnostic` at the construct's span. A census
of the site's 27 client scripts on 2026-12-07 found 0 uses of each, except
where noted.

| Construct                                               | Why refuse                                                                                                                                                                                                                                          |
| ------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `with`                                                  | Makes every name inside dynamic, so no binding can be renamed.                                                                                                                                                                                      |
| `eval`, direct or indirect (`(0, eval)`, `window.eval`) | Reads and writes scopes by name at runtime.                                                                                                                                                                                                         |
| `Function(...)`, `new Function(...)`                    | Compiles code from strings, which sees globals by name.                                                                                                                                                                                             |
| `Proxy`, `Reflect`                                      | Turn property access into arbitrary code.                                                                                                                                                                                                           |
| Getters and setters (`get x() {}`, `set x(v) {}`)       | Turn a property read or write into a call, so dropping an unused read changes behavior.                                                                                                                                                             |
| `Object.defineProperty`                                 | Same hazard as getters, installed at runtime.                                                                                                                                                                                                       |
| Classes and `#private`                                  | Unused by the site. Refusing them keeps scope analysis to functions and blocks.                                                                                                                                                                     |
| Generators (`function*`, `yield`)                       | Unused.                                                                                                                                                                                                                                             |
| Labels                                                  | Unused.                                                                                                                                                                                                                                             |
| `.toString()` on a value known to be a function         | Exposes the source text, so any rewrite inside the function is observable.                                                                                                                                                                          |
| `arguments` as a reference                              | Recommended. The census counted 2, but both are object keys (`arguments: args`). An AST walk finds 0 real references, so no file fails.                                                                                                             |
| Block-level function declarations in scripts            | Recommended. Annex B hoisting is the trap behind site gotcha 121 (/lwe/fuse threw on click). 2 files fail: `lens-tools.js:528` (`addRow`) and `notepad.js:270` (`outside`), both fixable as `var f = function` or by hoisting to the function body. |
| `window[expr] = ...` with a non-literal key             | A computed global write can create any global, so cross-file renaming can't be proven safe.                                                                                                                                                         |

`this` stays allowed inside `function` bodies. All 4 references (in
`lens-tools.js`, lines 860 to 891) are event-listener receivers. The minifier
must never turn a function that reads `this` into an arrow. A top-level `this`
gets refused.

## Facts

- `global_writes` and `global_reads` hold `X` for `window.X`, `globalThis.X`,
  and `self.X`, only when `window`, `globalThis`, or `self` doesn't resolve to a
  local binding (`function f(self) { self.x }` records nothing).
- `window["X"]` with a string literal key counts as the named access `X`.
- `window[expr]` with a non-literal key is allowed as a read and marks the file
  as doing dynamic global reads. `lens.js` does this twice (`window[t.island]`),
  with keys from string literals like `island: "LensReader"`.

## Assumptions the cross-file rename will lean on

Only the 7 `window.Lens*` names cross files today. Renaming them is legal only
because the corpus is the whole program, and these hazards were found while
specifying it:

- `lens.js` names islands through string literals read by `window[t.island]`.
  Those literals must rename with the property, and only in files that do
  dynamic global reads.
- An HTML element with `id` or `name` equal to a short name becomes a
  `window` property, so `if (!window.A)` would see the element before the
  island loads. The chosen names must miss every `id` and `name` in the built
  pages. The 148 built pages hold 0 references to the 7 `Lens*` names.
- The site's build has a marker tripwire (`tools/lib/client-assets.ts`) that
  checks each island's output still contains `LensBrowser`, `LensReader` and
  so on. A rename removes those markers, so the tripwire has to move with it.
- The Worker (`src/worker/*.ts`) only uses `handleLens*` function names, never
  the island globals, so no server-rendered HTML reads them.

## Testing

`tests/fixtures/<case>/input.js` with `output.txt`: either `refused: <reason>`
or `accepted` plus the facts. There's one fixture per refusal and two accepts.
Once the parser lands, a test will run every fixture.

```sh
cargo test -p shave_ecma_dialect
```
