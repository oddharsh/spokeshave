import { expect, test } from "bun:test";
import { shape } from "../tasks/oracle/xml.ts";

const same = (a: string, b: string) => expect(shape(a)).toEqual(shape(b));
const differs = (a: string, b: string) =>
  expect(shape(a)).not.toEqual(shape(b));

test("relative commands and H/V draw the same shape as absolute L", () => {
  expect(shape("M3 9q0-6 6-6h14v3.5")).toEqual([
    "M 3 9",
    "Q 3 3 9 3",
    "L 23 3",
    "L 23 6.5",
  ]);
  same("M3 9Q3 3 9 3H23", "M3 9q0-6 6-6h14");
  differs("M3 9Q3 3 9 3H23", "M3 9q0-6 6-6h15");
});

test("decimal sums are exact, so rounding a coordinate still fails", () => {
  same("M0 0L.1 .2l.2 .1", "M0 0L.1 .2L.3 .3");
  same("M1.50 +2", "M1.5 2");
  differs("M0 0L1.2345 0", "M0 0L1.235 0");
});

test("S and T reflect the previous control point, or use the pen after other commands", () => {
  same("M0 0C1 1 2 1 3 0S5 -1 6 0", "M0 0C1 1 2 1 3 0C4 -1 5 -1 6 0");
  same("M0 0L1 1S2 2 3 3", "M0 0L1 1C1 1 2 2 3 3");
  same("M0 0Q1 1 2 0T4 0", "M0 0Q1 1 2 0Q3 -1 4 0");
  differs("M0 0Q1 1 2 0T4 0", "M0 0Q1 1 2 0Q2 0 4 0");
});

test("Z moves the pen back to the subpath start, and pairs after m continue as l", () => {
  same("M1 1L2 2Zl1 0", "M1 1L2 2ZL2 1");
  same("m1 1 2 2", "M1 1L3 3");
  differs("M1 1L2 2Zl1 0", "M1 1L2 2ZL3 2");
});

test("arc radii and flags are not offsets; only the end point moves", () => {
  same("M1 1a2 2 0 0 1 3 3", "M1 1A2 2 0 0 1 4 4");
  differs("M1 1a2 2 0 0 1 3 3", "M1 1A3 3 0 0 1 4 4");
});

test("rewrites that change the drawing or its markers stay different", () => {
  differs("M0 0L0 0L1 1", "M0 0L1 1");
  differs("M0 0L1 0L0 0", "M0 0L1 0Z");
});
