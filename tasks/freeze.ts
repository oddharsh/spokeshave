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
// on. The distinct inline scripts in the readable page twins were all held out
// until 2026-12-16, then split by page: `study` may be read for ideas, and
// `heldout` is only ever summed. The files all stay under `heldout/`.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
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

function freeze(site: string): void {
  const listed = Bun.spawnSync(["bun", join(import.meta.dir, "corpus.ts")], {
    env: { ...process.env, SITE: site },
  });
  if (listed.exitCode !== 0) throw new Error(listed.stderr.toString());
  const files: Locked[] = [];
  const copy = (set: string, rel: string, text: string | Buffer) => {
    const file = `${set}/${rel}`;
    const path = join(DIR, file);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, text);
    files.push({ file, sha256: sha256(text) });
    // The tools run from the repo root, and a clone has another absolute path.
    return relative(REPO, path);
  };

  const manifest = [];
  for (const entry of JSON.parse(listed.stdout.toString())) {
    const bytes = readFileSync(entry.source);
    const source = copy("tuned", entry.rel, bytes);
    const parse_module = entry.kind === "js" && isModule(bytes.toString());
    manifest.push({ ...entry, source, parse_module, set: "tuned" });
  }

  const pages = join(site, ".build/public");
  const seen = new Set<string>();
  for (const page of [...new Glob("**/*.src.html").scanSync(pages)].sort()) {
    const scripts = inlineScripts(readFileSync(join(pages, page), "utf8"));
    for (const [index, { type, code }] of scripts.entries()) {
      const runs = !type || type === "module" || type === "text/javascript";
      if (!runs) continue;
      if (code.length < INLINE_BYTES_MIN || seen.has(sha256(code))) continue;
      seen.add(sha256(code));
      const name = page.replace(/\.src\.html$/, "");
      const rel = `${name}-${index + 1}.js`;
      const source = copy("heldout", rel, code);
      const module = type === "module";
      manifest.push({
        rel: `heldout/${rel}`,
        kind: "js",
        module,
        source,
        parse_module: module,
        set: inlineSet(name),
      });
    }
  }
  if (seen.size === 0) throw new Error(`no inline scripts found in ${pages}`);

  const commit = Bun.spawnSync(["git", "-C", site, "rev-parse", "HEAD"]);
  writeFileSync(join(DIR, "corpus.json"), JSON.stringify(manifest, null, 1));
  writeFileSync(
    LOCK,
    `${JSON.stringify({ site_commit: commit.stdout.toString().trim(), files }, null, 2)}\n`,
  );
  console.log(`froze ${files.length} files, ${seen.size} inline, in ${DIR}`);
}

if (process.argv[2] === "--check") check();
else {
  if (!process.env.SITE) throw new Error("set SITE to a built site checkout");
  freeze(resolve(process.env.SITE));
}
