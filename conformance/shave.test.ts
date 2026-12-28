import { expect, test } from "bun:test";
import { engineVersions, runPipeline } from "../src/index.ts";
import {
  minifyCss,
  minifyHtml,
  minifyJs,
  minifyJson,
  minifyXml,
  renameCustomProperties,
  shaveVersion,
} from "../src/shave.ts";

test("shave WASM minifies JS, CSS, HTML, JSON, XML and custom properties", async () => {
  expect(shaveVersion()).toMatch(/^[0-9a-f]{16}$/);
  expect((await engineVersions()).shave).toBe(shaveVersion());

  expect(
    minifyJs("(() => { const total = 1 + 2; console.log(total); })();"),
  ).toBe("(()=>{let l=3;console.log(l)})();");
  expect(
    await runPipeline(["shave"], "export const value = 1 + 2;", {
      filename: "mod.js",
      kind: "module",
      toplevel: true,
    }),
  ).toBe("export const value=3;");
  expect(
    minifyJs(
      "let seen = false; btn.focus({ get focusVisible() { seen = true; return false; } });",
    ),
  ).toContain("get focusVisible()");

  expect(
    minifyCss(
      '.ph:nth-child(n+13) { content-visibility: auto; } .chip::before { content: "\\2713 "; } @container win (max-width: 560px) { .a { color: red; } } @scope (.a) to (.b) { p { color: red; } } @view-transition { navigation: auto; }',
    ),
  ).toBe(
    '.ph:nth-child(n+13){content-visibility:auto}.chip:before{content:"✓"}@container win (width<=560px){.a{color:red}}@scope(.a) to (.b){p{color:red}}@view-transition{navigation:auto}',
  );

  expect(minifyHtml("<div>  <p>Hello</p>  </div>")).toBe("<div><p>Hello</div>");
  expect(minifyJson('{\n  "a": 1,\n  "b": [2, 3]\n}')).toBe(
    '{"a":1,"b":[2,3]}',
  );
  expect(
    minifyXml("<svg><!-- note --><rect width='1' height='1'></rect></svg>"),
  ).toBe('<svg><rect width="1" height="1"/></svg>');

  const files = new Map<string, string>([
    [
      "public/luna.css",
      ":root{--alpha-one:1px;--unused-two:2px}.a{margin:var(--alpha-one)}",
    ],
  ]);
  const renamed = renameCustomProperties(
    files,
    new Set(["public/luna.css"]),
    1,
  );
  expect(renamed.dropped).toEqual(["--unused-two"]);
  expect(renamed.map.get("--alpha-one")).toBe("--a");
  expect(renamed.changed.get("public/luna.css")).toBe(
    ":root{--a:1px}.a{margin:var(--a)}",
  );
});

test("shave WASM surfaces diagnostics on refused inputs", () => {
  expect(() => minifyJs("with (o) {}")).toThrow(/shave\(js\)/);
  expect(() => minifyCss("@font-face { src: x }")).toThrow(/shave\(css\)/);
  expect(() => minifyJson("{bad}")).toThrow(/shave\(json\)/);
  expect(() => minifyXml("<svg><unclosed></svg>")).toThrow(/shave\(xml\)/);
});
