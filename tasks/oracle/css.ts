// CSS: a differential through Lightning CSS, the engine the site ships with.
//
// reference: the site's own build path, tools/lib/css-parse.ts's
// parseCss(filename, text, { minify: true }), which appends
// src/styles/custom-media.css and expands @custom-media. The served file adds
// a one-line `/*! minified at deploy ... */` banner on top, which is the
// build's and not the minifier's, so it is left out of both sides.
//
// check: normalize the source and our output through that same call, then
// require identical token streams. Lightning parses every declaration into
// typed values, folds longhands, merges adjacent rules and reprints
// canonically, so two stylesheets that mean the same to it print the same.
// Anything we change that Lightning reads differently (a value, a selector,
// rule order, a dropped fallback) shows up as a difference.
//
// Plain text equality is one notch too strict. A value holding var() is one
// Lightning cannot type, so it reprints the tokens with their source spacing
// and spelling: `clamp(4px, calc(…))` keeps its space after the comma, a
// custom property keeps `96.0%`. So both sides go through `canon` first,
// which forgets exactly two things the CSS grammar never reads: whitespace
// beside a separator (`,` `/`, after `(`, before `)`, and around a `*` with a
// number beside it, which only happens in calc), and the spelling of a
// number (`96.0%` and `96%` are one token value). Strings and url() bodies
// pass through untouched, and so does every other space, so a descendant
// combinator or a `calc()` minus still has to match.
import type { OracleModule } from "./types.ts";

const SITE =
  process.env.SITE ??
  "/Users/aadharsh/noodling/site/.claude/worktrees/inspiring-ishizaka-33fbde";
const { parseCss } = (await import(`${SITE}/tools/lib/css-parse.ts`)) as {
  parseCss: (
    filename: string,
    text: string,
    options: { minify: boolean },
  ) => string;
};

const filename = (rel: string) => `src/styles/${rel}`;

type Tok = { text: string; space: boolean; numeric: boolean };

const TOKEN =
  /\s+|"[^"]*"|'[^']*'|url\([^)"']*\)|[+-]?(?:\d+\.?\d*|\.\d+)(?:%|[a-zA-Z]+)?|#[\w-]+|-?-?[a-zA-Z_\u0080-￿][\w\u0080-￿-]*\(?|@[\w-]+|[^\s]/gy;

// `96.0%` -> `96%`, `0.50` -> `.5`, `+3` -> `3`, `-0` -> `0`
const respell = (text: string) => {
  const m = /^([+-]?)(\d*)(?:\.(\d*))?(.*)$/.exec(text)!;
  const integer = m[2].replace(/^0+/, ""),
    fraction = (m[3] ?? "").replace(/0+$/, "");
  if (!integer && !fraction) return `0${m[4]}`;
  return `${m[1] === "-" ? "-" : ""}${integer}${fraction ? "." + fraction : ""}${m[4]}`;
};

const tokens = (css: string): Tok[] => {
  const out: Tok[] = [];
  let space = false;
  TOKEN.lastIndex = 0;
  for (let m: RegExpExecArray | null; (m = TOKEN.exec(css));) {
    const text = m[0];
    if (/^\s/.test(text)) {
      space = true;
      continue;
    }
    const numeric = /^[+-]?\.?\d/.test(text);
    out.push({ text: numeric ? respell(text) : text, space, numeric });
    space = false;
  }
  return out;
};

const isSeparator = (t: Tok | undefined) =>
  t !== undefined && (t.text === "," || t.text === "/");
const opens = (t: Tok | undefined) =>
  t !== undefined && t.text.endsWith("(") && !t.text.startsWith('"');
const calcTimes = (list: Tok[], i: number) =>
  list[i]?.text === "*" && (list[i - 1]?.numeric || list[i + 1]?.numeric);

const canon = (css: string) => {
  const list = tokens(css);
  let out = "";
  for (let i = 0; i < list.length; i++) {
    const t = list[i],
      p = list[i - 1];
    const droppable =
      isSeparator(p) ||
      isSeparator(t) ||
      opens(p) ||
      t.text === ")" ||
      calcTimes(list, i) ||
      calcTimes(list, i - 1);
    if (t.space && !droppable) out += " ";
    out += t.text;
  }
  return out;
};

// Point at the first differing byte, with a little context on each side.
const firstDifference = (a: string, b: string) => {
  let i = 0;
  while (i < a.length && a[i] === b[i]) i++;
  return `at byte ${i}: source normalizes to …${a.slice(Math.max(0, i - 50), i + 50)}… but output to …${b.slice(Math.max(0, i - 50), i + 50)}…`;
};

export default {
  reference: (source, entry) =>
    parseCss(filename(entry.rel), source, { minify: true }),
  check: (source, output, entry) => {
    const expected = canon(
      parseCss(filename(entry.rel), source, { minify: true }),
    );
    let actual: string;
    try {
      actual = canon(parseCss(filename(entry.rel), output, { minify: true }));
    } catch (error) {
      return {
        ok: false,
        reason: `output does not parse cleanly: ${String(error).slice(0, 200)}`,
      };
    }
    return actual === expected
      ? { ok: true }
      : { ok: false, reason: firstDifference(expected, actual) };
  },
} satisfies OracleModule;
