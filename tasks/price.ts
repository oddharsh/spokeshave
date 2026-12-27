// Build the extra offline Brotli candidate with a different literal price.
// Work on a disposable copy of Cargo's pinned source, never the registry.
import {
  cpSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
  copyFileSync,
} from "node:fs";
import { join, dirname } from "node:path";
import { tmpdir } from "node:os";
const root = join(import.meta.dir, "..");
function cargo(cwd: string, ...args: string[]) {
  const result = Bun.spawnSync(["cargo", ...args, "--offline"], { cwd });
  if (!result.success) throw new Error(result.stderr.toString());
  return result.stdout.toString();
}
const metadata = JSON.parse(
  cargo(root, "metadata", "--locked", "--format-version", "1"),
) as { packages: { name: string; version: string; manifest_path: string }[] };
const dep = metadata.packages.find(
  (p) => p.name === "brotli" && p.version === "9.1.5",
);
if (!dep) throw new Error("review the cost model before upgrading Brotli");
const tmp = mkdtempSync(join(tmpdir(), "shave-prices-"));
try {
  const dir = join(tmp, "brotli");
  cpSync(dirname(dep.manifest_path), dir, { recursive: true });
  const file = join(dir, "src/enc/backward_references/hq.rs");
  const old = readFileSync(file, "utf8");
  const anchor = "for i in 0usize..704usize {";
  const passes = "for i in 0usize..2usize {";
  if (old.split(anchor).length !== 2 || old.split(passes).length !== 2)
    throw new Error("unexpected literal cost model");
  writeFileSync(
    file,
    old
      .replace(
        passes,
        `let rounds = if std::env::args().nth(1).as_deref() == Some("--refine") { 8 } else { 2 };
      for i in 0usize..rounds {`,
      )
      .replace(
        anchor,
        `let multiplier: floatX = std::env::args().nth(2).unwrap().parse().unwrap();
        for price in &mut cost_literal { *price *= multiplier; }
        ${anchor}`,
      ),
  );
  copyFileSync(join(root, "Cargo.lock"), join(tmp, "Cargo.lock"));
  writeFileSync(
    join(tmp, "Cargo.toml"),
    `[package]
name="shave-price"
edition="2021"
version="0.0.0"
[dependencies]
brotli={path="brotli"}
[[bin]]
name="shave-price"
path="encode.rs"
`,
  );
  copyFileSync(
    join(root, "crates/shave/examples/encode.rs"),
    join(tmp, "encode.rs"),
  );
  cargo(tmp, "build", "--release", "--target-dir", join(tmp, "target"));
  copyFileSync(
    join(tmp, "target/release/shave-price"),
    join(root, "target/release/examples/shave-price"),
  );
} finally {
  rmSync(tmp, { recursive: true, force: true });
}
