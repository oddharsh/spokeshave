// Preload for the site build that records the naming steps' inputs without
// editing the site: the staged tree exactly as assertNoDynamicPropertyNames
// receives it (5c), the shell set planNames ranks by, and the tree planRename
// receives (5e), which adds JSON and SVG. All land in $SHAVE_DUMP as JSON.
// The build memoizes 5e, so run it with the cache off or classes.json is missing.
//
//   BUILD_CACHE=0 SHAVE_DUMP=/path/out bun --preload tasks/names/dump-preload.ts tools/build.ts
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
    build.onLoad({ filter: /lib\/class-names\.ts$/ }, ({ path }) => {
      const source = readFileSync(path, "utf8");
      const plan =
        "export function planRename(staged: ReadonlyMap<string, string>, shellFiles: ReadonlySet<string>) {";
      if (!source.includes(plan))
        throw new Error("dump-preload: planRename moved; update the hook");
      const write = `require("node:fs").writeFileSync(${JSON.stringify(`${out}/classes.json`)}, JSON.stringify([...staged]));`;
      return {
        contents: source.replace(plan, `${plan} ${write}`),
        loader: "ts",
      };
    });
  },
});
