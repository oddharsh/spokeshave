// Copy the corpus out of a built site so later runs read the same bytes, and
// lock each file's sha256. .build is disposable: the JS corpus vanished with a
// cleaned worktree between 2026-12-10 and 2026-12-15.
//
//   SITE=<built site> bun tasks/freeze.ts           write tasks/corpus and its lock
//   bun tasks/freeze.ts --check                     compare tasks/corpus with the lock
//
// Git holds the scripts. The other kinds (7 MB) stay local; build the site at
// the lock's site_commit and freeze again to get them back.
//
// Three sets. `tuned` is what tasks/corpus.ts lists, which shave was developed
// on. The distinct inline scripts in the staged pages were all held out
// until 2026-12-16, then split by page: `study` may be read for ideas, and
// `heldout` is only ever summed. The files all stay under `heldout/`.
//
// A refreeze keeps the membership of the corpus.json it replaces: a file listed
// before keeps its set, and a file it never listed is reported and left out, so
// no set grows without someone deciding it should. A content-hashed name
// (a/quiz-garage-av2.42525489.json) matches its successor with any hash. With
// no corpus.json, every file is admitted.
import { createHash } from "node:crypto";
import {
  existsSync,
  mkdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { Glob } from "bun";
import { isModule } from "./js/terser-internals.ts";

// A shorter inline script is mostly brotli framing.
const INLINE_BYTES_MIN = 512;
const DIR = join(import.meta.dir, "corpus");
const LOCK = join(DIR, "lock.json");
const REPO = join(import.meta.dir, "..");

type Locked = { file: string; sha256: string };
const sha256 = (text: string | Buffer) =>
  createHash("sha256").update(text).digest("hex");

// By a hash of the page, so nobody chooses, and scripts that share a page, and
// so share code, land on the same side.
const inlineSet = (page: string) =>
  Number.parseInt(sha256(page)[0]!, 16) % 2 === 0 ? "study" : "heldout";

const MANIFEST = join(DIR, "corpus.json");

// A file's identity across freezes. A content hash in a name drops out, and an
// inline script is its page plus its place among that page's frozen scripts,
// because a script added above it shifts its index (garage/av2-1.js became
// garage/av2-2.js at site c75c8e000). Takes rels in manifest order.
function identities(rels: string[]): string[] {
  const ranks = new Map<string, number>();
  return rels.map((rel) => {
    const inline = /^(heldout\/.+)-\d+\.js$/.exec(rel);
    if (inline === null) return rel.replace(/\.[0-9a-f]{8}(\.\w+)$/, "$1");
    const page = inline[1]!;
    const rank = (ranks.get(page) ?? 0) + 1;
    ranks.set(page, rank);
    return `${page}#${rank}`;
  });
}

function check(): void {
  const lock: { files: Locked[] } = JSON.parse(readFileSync(LOCK, "utf8"));
  let matched = 0;
  let absent = 0;
  for (const { file, sha256: want } of lock.files) {
    const path = join(DIR, file);
    if (!existsSync(path) && !file.endsWith(".js")) {
      absent++;
      continue;
    }
    if (sha256(readFileSync(path)) !== want)
      throw new Error(
        `${file} differs from the lock; freeze again from the locked site commit`,
      );
    matched++;
  }
  if (matched === 0) throw new Error(`${LOCK} matched 0 files`);
  console.log(`${matched} corpus files match the lock, ${absent} not here`);
}

// HTMLRewriter rather than a regex: a page comment that mentions <script>
// matched one, and its prose went into the corpus as code.
function inlineScripts(html: string): { type: string | null; code: string }[] {
  const found: { type: string | null; code: string }[] = [];
  new HTMLRewriter()
    .on("script:not([src])", {
      element(el) {
        found.push({ type: el.getAttribute("type"), code: "" });
      },
      text(chunk) {
        found.at(-1)!.code += chunk.text;
      },
    })
    .transform(html);
  return found;
}

async function freeze(site: string): Promise<void> {
  const listed = Bun.spawnSync(["bun", join(import.meta.dir, "corpus.ts")], {
    env: { ...process.env, SITE: site },
  });
  if (listed.exitCode !== 0) throw new Error(listed.stderr.toString());
  type Found = {
    rel: string;
    set: string;
    bytes: string | Buffer;
    entry: Record<string, unknown>;
  };
  const found: Found[] = [];
  for (const entry of JSON.parse(listed.stdout.toString()))
    found.push({
      rel: entry.rel,
      set: "tuned",
      bytes: readFileSync(entry.source),
      entry,
    });

  const { minifyInput } = await import(`${site}/tools/lib/client-assets.ts`);
  const pages = join(site, minifyInput(""));
  const seen = new Set<string>();
  for (const page of [...new Glob("**/*.html").scanSync(pages)].sort()) {
    const scripts = inlineScripts(readFileSync(join(pages, page), "utf8"));
    for (const [index, { type, code }] of scripts.entries()) {
      const runs = !type || type === "module" || type === "text/javascript";
      if (!runs) continue;
      if (code.length < INLINE_BYTES_MIN || seen.has(sha256(code))) continue;
      seen.add(sha256(code));
      const name = page.replace(/\.html$/, "");
      const rel = `heldout/${name}-${index + 1}.js`;
      const module = type === "module";
      found.push({
        rel,
        set: inlineSet(name),
        bytes: code,
        entry: { rel, kind: "js", module, source: "", parse_module: module },
      });
    }
  }
  if (seen.size === 0) throw new Error(`no inline scripts found in ${pages}`);

  const before = new Map<string, { rel: string; set: string }>();
  const last: { rel: string; set: string }[] | null = existsSync(MANIFEST)
    ? JSON.parse(readFileSync(MANIFEST, "utf8"))
    : null;
  if (last !== null) {
    const ids = identities(last.map((e) => e.rel));
    for (const [i, e] of last.entries()) before.set(ids[i]!, e);
  }
  const left: string[] = [];
  const renamed: string[] = [];
  const ids = identities(found.map((f) => f.rel));

  rmSync(join(DIR, "tuned"), { recursive: true, force: true });
  rmSync(join(DIR, "heldout"), { recursive: true, force: true });
  const files: Locked[] = [];
  const manifest = [];
  for (const [i, { rel, set, bytes, entry }] of found.entries()) {
    if (last !== null) {
      const had = before.get(ids[i]!);
      if (had === undefined) {
        left.push(rel);
        continue;
      }
      if (had.set !== set)
        throw new Error(`${rel} was in ${had.set} and would move to ${set}`);
      if (had.rel !== rel) renamed.push(`${had.rel} -> ${rel}`);
      before.delete(ids[i]!);
    }
    const file = set === "tuned" ? `tuned/${rel}` : rel;
    const path = join(DIR, file);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, bytes);
    files.push({ file, sha256: sha256(bytes) });
    const parse_module =
      set === "tuned"
        ? entry.kind === "js" && isModule(bytes.toString())
        : entry.parse_module;
    // The tools run from the repo root, and a clone has another absolute path.
    const source = relative(REPO, path);
    manifest.push({ ...entry, source, parse_module, set });
  }

  const commit = Bun.spawnSync(["git", "-C", site, "rev-parse", "HEAD"]);
  writeFileSync(MANIFEST, JSON.stringify(manifest, null, 1));
  writeFileSync(
    LOCK,
    `${JSON.stringify({ site_commit: commit.stdout.toString().trim(), files }, null, 2)}\n`,
  );
  console.log(`froze ${files.length} files, ${seen.size} inline, in ${DIR}`);
  for (const [label, rels] of [
    ["renamed", renamed],
    ["left out, not listed before", left],
    ["gone since the last freeze", [...before.values()].map((e) => e.rel)],
  ] as const)
    if (rels.length)
      console.log(`${label} (${rels.length}): ${rels.join(", ")}`);
}

if (process.argv[2] === "--check") check();
else {
  if (!process.env.SITE) throw new Error("set SITE to a built site checkout");
  await freeze(resolve(process.env.SITE));
}
