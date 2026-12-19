import { expect, test } from "bun:test";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { lockedSite } from "../tasks/oracle/site-lock.ts";

const run = (cwd: string, ...args: string[]) => {
  const git = Bun.spawnSync(["git", "-c", "commit.gpgsign=false", ...args], {
    cwd,
  });
  expect(git.exitCode).toBe(0);
  return git.stdout.toString().trim();
};

const checkout = () => {
  const dir = mkdtempSync(join(tmpdir(), "site-lock-"));
  run(dir, "init", "-q");
  run(
    dir,
    "-c",
    "user.name=t",
    "-c",
    "user.email=t@t",
    "commit",
    "-q",
    "--allow-empty",
    "-m",
    "a",
  );
  return { dir, head: run(dir, "rev-parse", "HEAD") };
};

const lock = (commit: string) => {
  const path = join(mkdtempSync(join(tmpdir(), "site-lock-")), "lock.json");
  writeFileSync(path, JSON.stringify({ site_commit: commit, files: [] }));
  return path;
};

test("a checkout at the locked commit is accepted, any other commit is refused", () => {
  const { dir, head } = checkout();
  expect(lockedSite(dir, lock(head))).toBe(dir);
  const other = "0".repeat(40);
  expect(() => lockedSite(dir, lock(other))).toThrow(
    `SITE ${dir} is at ${head}, but the corpus is locked to ${other}; check that commit out there, or set SITE to a checkout at it`,
  );
});

test("a directory that isn't a git checkout is refused", () => {
  const dir = mkdtempSync(join(tmpdir(), "site-lock-"));
  expect(() => lockedSite(dir, lock("0".repeat(40)))).toThrow(
    `SITE ${dir} is not a git checkout`,
  );
});
