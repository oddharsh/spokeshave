// The site checkout every reference oracle imports its minifiers from, checked
// against the corpus lock (see site-lock.ts for why).

import { lockedSite } from "./site-lock.ts";

export const SITE = lockedSite(
  process.env.SITE ??
    "/Users/aadharsh/noodling/site/.claude/worktrees/inspiring-ishizaka-33fbde",
  new URL("../corpus/lock.json", import.meta.url).pathname,
);
