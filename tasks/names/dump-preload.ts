// Preload for the site build that records step 5c's inputs without editing the
// site: the staged tree exactly as assertNoDynamicPropertyNames receives it, and
// the shell set planNames ranks by. Both land in $SHAVE_DUMP as JSON.
//
//   SHAVE_DUMP=/path/out bun --preload tasks/names/dump-preload.ts tools/build.ts
import { plugin } from "bun";
import { readFileSync } from "node:fs";

const out = process.env.SHAVE_DUMP;
if (!out)
  throw new Error("dump-preload: set SHAVE_DUMP to an output directory");

plugin({
  name: "shave-names-dump",
  setup(build) {
    build.onLoad({ filter: /mangle-custom-properties\.ts$/ }, ({ path }) => {
      const source = readFileSync(path, "utf8");
      const write = (file: string, value: string) =>
        `require("node:fs").writeFileSync(${JSON.stringify(`${out}/${file}`)}, JSON.stringify(${value}));`;
      const inputs =
        "export function assertNoDynamicPropertyNames(files: Map<string, string>): void {";
      const shell =
        "export function planNames(files: Map<string, string>, shellFiles?: ReadonlySet<string>): Map<string, string> {";
      if (!source.includes(inputs) || !source.includes(shell))
        throw new Error(
          "dump-preload: the renamer's signatures moved; update the hook",
        );
      const patched = source
        .replace(inputs, `${inputs} ${write("staged.json", "[...files]")}`)
        .replace(
          shell,
          `${shell} ${write("shell.json", "[...(shellFiles ?? [])]")}`,
        );
      return { contents: patched, loader: "ts" };
    });
  },
});
