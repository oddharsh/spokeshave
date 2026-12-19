// The site checkout every reference oracle imports its minifiers from. The
// frozen inputs come from tasks/corpus/lock.json's site_commit, so a checkout
// at any other commit judges them against rules they weren't built with: on
// 2026-12-19 the old default checkout failed 8 of 74 pages that way.

import { readFileSync } from "node:fs";

export const lockedSite = (site: string, lockPath: string): string => {
  const { site_commit } = JSON.parse(readFileSync(lockPath, "utf8")) as {
    site_commit: string;
  };
  const git = Bun.spawnSync(["git", "-C", site, "rev-parse", "HEAD"]);
  if (git.exitCode !== 0)
    throw new Error(
      `SITE ${site} is not a git checkout (${git.stderr.toString().trim()}); set SITE to a site checkout at ${site_commit}`,
    );
  const head = git.stdout.toString().trim();
  if (head !== site_commit)
    throw new Error(
      `SITE ${site} is at ${head}, but the corpus is locked to ${site_commit}; check that commit out there, or set SITE to a checkout at it`,
    );
  return site;
};
