import { expect, test } from "bun:test";
import {
  censusClasses,
  applyClassNames,
  assertClassIntegrity,
} from "../src/classes.ts";
import { stableClasses } from "../tasks/stable-classes.ts";

test("prior assignments must still be free, unique and eligible", () => {
  const files = new Map([
    ["public/index.html", '<div class="banner footer content card a"></div>'],
  ]);
  const before = censusClasses(files, { publicDir: "public" });
  const map = stableClasses(
    before,
    new Map([
      ["banner", "x"],
      ["footer", "y"],
      ["card", "z"],
    ]),
    new Map([
      ["banner", "b"],
      ["footer", "b"],
      ["card", "a"],
      ["content", "c"],
      ["missing", "d"],
    ]),
    new Set(["content"]),
  );
  expect([...map]).toEqual([
    ["banner", "b"],
    ["footer", "y"],
    ["card", "z"],
  ]);
  const after = applyClassNames(files, before, map);
  assertClassIntegrity(
    before,
    censusClasses(after, { publicDir: "public" }),
    map,
    3,
  );
});
