import { expect, test } from "bun:test";
import { refineNames } from "../tasks/js/match.ts";

test("a dictionary can swap interfering names using printed UTF-8 offsets", () => {
  const seen: string[] = [];
  const plans = [
    ...refineNames(
      "é a+b",
      [
        ["a", [3]],
        ["b", [5]],
      ],
      [[0], [0]],
      ["x"],
      "abx",
      (text) => {
        seen.push(text);
        return text === "é b+a" ? 0 : 1;
      },
    ),
  ];
  expect(plans).toEqual([["b", "a"]]);
  expect(new Set(seen)).toEqual(new Set(["é a+b", "é b+a"]));
});

test("a swap cannot hide another binding in an overlapping scope", () => {
  const plans = [
    ...refineNames(
      "a+b+a",
      [
        ["a", [0]],
        ["b", [2]],
        ["a", [4]],
      ],
      [[0], [0, 1], [1]],
      [],
      "ab",
      (text) => {
        expect(text).toBe("a+b+a");
        return 0;
      },
    ),
  ];
  expect(plans).toEqual([]);
});

test("a non-ASCII identifier cannot be rewritten in one byte", () => {
  const plans = [
    ...refineNames("π", [["π", [0]]], [[0]], [], "x", (text) => {
      expect(text).toBe("π");
      return 0;
    }),
  ];
  expect(plans).toEqual([]);
});
