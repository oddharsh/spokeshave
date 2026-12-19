import { expect, test } from "bun:test";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spokeshave } from "../src/bun-plugin.ts";
import { ENGINES, minify, runPipeline } from "../src/index.ts";
import type { Pipeline } from "../src/index.ts";
import { compare, WORLDS } from "../src/oracle.ts";

// A guard-then-wire island, the shape aadhar.sh's nav.js has.
const island = `(() => {
  if (window.__booted) return;
  window.__booted = true;
  document.addEventListener("click", (e) => {
    if (e.target.closest(".start")) document.body.classList.toggle("open");
  });
  window.Island = { version: 3, open: () => document.body.classList.add("open") };
})();`;

test("the oracle passes a file against itself", async () => {
  expect(
    await compare(
      { code: island, kind: "script" },
      { code: island, kind: "script" },
    ),
  ).toMatchObject({ kind: "same" });
});

test("the oracle catches a flipped flag", async () => {
  const flipped = island.replace(
    "window.__booted = true",
    "window.__booted = false",
  );
  expect(
    await compare(
      { code: island, kind: "script" },
      { code: flipped, kind: "script" },
    ),
  ).toMatchObject({
    kind: "different",
    world: "fresh-window",
    source: "set window.__booted=true",
  });
});

test("the oracle catches a bug inside a callback it has to fire", async () => {
  const wrong = island.replace(`toggle("open")`, `toggle("shut")`);
  expect(
    await compare(
      { code: island, kind: "script" },
      { code: wrong, kind: "script" },
    ),
  ).toMatchObject({ kind: "different" });
});

// aadhar.sh's nav-pipes.js finishes on its own, but the old 500 ms limit counted
// wall time, so on a loaded machine it cut a step off and the trace ended
// wherever that fell. The sleep stands in for the load, and costs the same on
// any machine.
test("the oracle lets a slow callback finish", async () => {
  const slow = {
    code: `window.addEventListener("load", () => {
      window.tick = 1;
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 700);
      window.tick = 2;
    });`,
    kind: "script",
  } as const;
  // The listener call, its fire, 2 ticks, its return, and the globals line.
  expect(await compare(slow, slow, 1, WORLDS.slice(0, 1))).toEqual({
    kind: "same",
    effects: 6,
  });
});

test("the oracle stops a loop that calls stubs forever at the same effect every run", async () => {
  const forever = {
    code: "for (;;) document.body.append(1);",
    kind: "script",
  } as const;
  expect(await compare(forever, forever, 1, WORLDS.slice(0, 1))).toEqual({
    kind: "same",
    effects: 60_001,
  });
}, 30_000);

test("a hang is a failed source or a different candidate, never an effect they share", async () => {
  const fine = { code: "window.ready = 1;", kind: "script" } as const;
  const hangs = {
    code: "window.ready = 1; for (;;);",
    kind: "script",
  } as const;
  const inCallback = {
    code: 'window.ready = 1; window.addEventListener("load", () => { for (;;); });',
    kind: "script",
  } as const;
  expect(await compare(hangs, hangs, 1, undefined, 100)).toEqual({
    kind: "source-failed",
    world: "deep",
    reason: "the top level was still running after 100 ms",
  });
  expect(await compare(inCallback, inCallback, 1, undefined, 100)).toEqual({
    kind: "source-failed",
    world: "deep",
    reason: "window.addEventListener@0#arg1 was still running after 100 ms",
  });
  expect(await compare(fine, hangs, 1, undefined, 100)).toEqual({
    kind: "different",
    world: "deep",
    at: 1,
    source: "globals ",
    candidate: "hang the top level",
  });
});

// A promise settles on the microtask queue, so its answer is in the trace
// whatever the machine is doing; one nothing settles doesn't stall the run.
test("the oracle records how a callback's promise settles", async () => {
  const on = (body: string) =>
    ({
      code: `window.addEventListener("load", async () => { ${body} });`,
      kind: "script",
    }) as const;
  const awaits = "for (let i = 0; i < 50; i++) await i;";
  expect(
    await compare(on(`${awaits} return 1;`), on(`${awaits} return 2;`)),
  ).toMatchObject({ source: "resolve 1", candidate: "resolve 2" });
  expect(
    await compare(
      on("await new Promise(() => {}); return 1;"),
      on("await new Promise(() => {}); return 2;"),
    ),
  ).toMatchObject({ kind: "same" });
});

// Pinned from a corpus run on 2026-12-19: 114 rejections nobody handled left
// the sandbox, and the run exited 1 after every file had its pick.
test("the oracle records a rejection nobody handles and keeps it in the sandbox", () => {
  const run = Bun.spawnSync([
    process.execPath,
    join(import.meta.dir, "fixtures/oracle-rejections.ts"),
  ]);
  expect(run.stderr.toString()).toBe("");
  expect(run.exitCode).toBe(0);
  const { verdicts, listeners } = JSON.parse(run.stdout.toString());
  expect(listeners).toBe(0);
  expect(verdicts).toEqual([
    { kind: "same", effects: 8 },
    {
      kind: "different",
      world: "deep",
      at: 0,
      source: "unhandled TypeError",
      candidate: "unhandled RangeError",
    },
    {
      kind: "different",
      world: "deep",
      at: 0,
      source: "unhandled TypeError",
      candidate: "globals ",
    },
    { kind: "same", effects: 4 },
    {
      kind: "different",
      world: "deep",
      at: 0,
      source: "unhandled TypeError",
      candidate: "unhandled RangeError",
    },
    {
      kind: "different",
      world: "deep",
      at: 0,
      source: "unhandled RangeError",
      candidate: "unhandled TypeError",
    },
  ]);
  const host = Bun.spawnSync([
    process.execPath,
    join(import.meta.dir, "fixtures/oracle-host-rejection.ts"),
  ]);
  expect(host.stderr.toString()).toContain("error: the host's own rejection");
  expect(host.stdout.toString()).toBe("");
  expect(host.exitCode).toBe(1);
  const handled = Bun.spawnSync([
    process.execPath,
    join(import.meta.dir, "fixtures/oracle-host-rejection.ts"),
    "listener",
  ]);
  expect(handled.stderr.toString()).toBe("");
  expect(handled.stdout.toString()).toBe("the host's timer\n");
  expect(handled.exitCode).toBe(0);
});

// Pinned from the first corpus run: Bun's bundler treats a classic script as a
// module and drops a top-level var that is really a global.
test("the oracle rejects a dropped global, and minify falls back from it", async () => {
  const source = "var SITE_VERSION = 7; window.ready = SITE_VERSION + 1;";
  const bun = await ENGINES.bun.run({
    filename: "a.js",
    code: source,
    kind: "script",
    declared: "script",
    toplevel: false,
  });
  expect(bun).not.toContain("SITE_VERSION");
  expect(
    await compare(
      { code: source, kind: "script" },
      { code: bun, kind: "script" },
    ),
  ).toMatchObject({ kind: "different" });
  const result = await minify(source, {
    filename: "a.js",
    kind: "script",
    pipelines: [["bun"], ["oxc"]],
  });
  expect(result.pipeline).toBe("oxc");
  expect(result.code).toContain("SITE_VERSION");
});

test("minify keeps the smallest passing candidate", async () => {
  const result = await minify(island, {
    filename: "island.js",
    kind: "script",
  });
  const passing = result.candidates.filter((c) => c.verdict.kind === "same");
  expect(passing.map((c) => c.pipeline)).toContain(result.pipeline);
  const chosen = result.candidates.find((c) => c.pipeline === result.pipeline)!;
  for (const c of result.candidates)
    if (c.brotli !== null && c.verdict.kind === "same")
      expect(chosen.brotli!).toBeLessThanOrEqual(c.brotli);
});

test("the Bun plugin minifies what Bun wrote, and it still runs", async () => {
  const dir = mkdtempSync(join(tmpdir(), "spokeshave-"));
  writeFileSync(
    join(dir, "entry.ts"),
    "export function area(width: number, height: number) { const product = width * height; return product; }\nexport const label = (n: number) => `area ${area(n, n)}`;\n",
  );
  const result = await Bun.build({
    entrypoints: [join(dir, "entry.ts")],
    outdir: join(dir, "dist"),
    minify: false,
    format: "esm",
    plugins: [spokeshave()],
  });
  expect(result.success).toBe(true);
  const out = readFileSync(join(dir, "dist", "entry.js"), "utf8");
  expect(out).not.toContain("product");
  const mod = await import(join(dir, "dist", "entry.js"));
  expect(mod.label(3)).toBe("area 9");
});

test("the Bun plugin refuses minify: true", async () => {
  const dir = mkdtempSync(join(tmpdir(), "spokeshave-"));
  writeFileSync(join(dir, "entry.ts"), "export const x = 1;\n");
  let message = "";
  try {
    await Bun.build({
      entrypoints: [join(dir, "entry.ts")],
      outdir: join(dir, "dist"),
      minify: true,
      plugins: [spokeshave()],
    });
  } catch (e) {
    message = String(e);
  }
  expect(message).toContain("set minify: false");
});

test("runPipeline replays a pick byte for byte", async () => {
  const options = { filename: "island.js", kind: "script" as const };
  const result = await minify(island, options);
  expect(
    await runPipeline(result.pipeline.split(">") as Pipeline, island, options),
  ).toBe(result.code);
});
