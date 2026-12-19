// Differential fuzz: the Rust crate against the site's TS minifyHtml over
// seeded, generated fragments. Refusals are counted, not compared.
//
//   cargo build --release -p shave_html_minifier --example minify_html
//   bun crates/shave_html_minifier/tests/differential.ts [count] [seed]
import { spawnSync } from "node:child_process";

const SITE =
  process.env.SITE ??
  "/Users/aadharsh/noodling/site/.claude/worktrees/inspiring-ishizaka-33fbde";
const { minifyHtml } = (await import(`${SITE}/tools/lib/html-minify.ts`)) as {
  minifyHtml: (s: string) => string;
};
const BIN = new URL(
  "../../../target/release/examples/minify_html",
  import.meta.url,
).pathname;

const count = Number(process.argv[2] ?? 20000);
const seed = Number(process.argv[3] ?? 1);
let state = seed >>> 0;
const rand = () => {
  state = (state + 0x6d2b79f5) >>> 0;
  let t = state;
  t = Math.imul(t ^ (t >>> 15), t | 1);
  t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const pick = <T>(xs: T[]): T => xs[Math.floor(rand() * xs.length)];

const TAGS = [
  "p",
  "div",
  "li",
  "ul",
  "ol",
  "span",
  "a",
  "b",
  "pre",
  "code",
  "td",
  "th",
  "tr",
  "table",
  "tbody",
  "thead",
  "tfoot",
  "dt",
  "dd",
  "dl",
  "option",
  "optgroup",
  "select",
  "svg",
  "g",
  "path",
  "math",
  "body",
  "html",
  "head",
  "img",
  "br",
  "input",
  "meta",
  "button",
  "form",
  "section",
  "noscript",
  "video",
  "h1",
  "dialog",
  "label",
  "Main",
  "DIV",
  "x-el",
];
const RAW = ["script", "style", "title", "textarea", "SCRIPT"];
const ATTRS = [
  "class",
  "id",
  "hidden",
  "href",
  "src",
  "alt",
  "type",
  "loading",
  "target",
  "method",
  "content",
  "name",
  "value",
  "action",
  "disabled",
  "data-x",
  "style",
  "media",
  "shape",
  "open",
  "TITLE",
];
const VALUES = [
  "",
  "x",
  "two words",
  "  a  b ",
  "until-found",
  "hidden",
  "eager",
  "EAGER",
  "_self",
  "get",
  "submit",
  "text/javascript",
  "module",
  "viewport",
  "width=device-width , initial-scale=1",
  "a&amp;b",
  "&lt;x&gt;",
  'say "hi"',
  "it's",
  "/x/y",
  "rect",
  "all",
  "a=b",
  "`",
  "&copy",
  "&#x41;",
  "1 , 2",
];
const TEXT = [
  " ",
  "  ",
  "\n",
  "\t",
  "a",
  "word",
  " a ",
  " ",
  "&amp;",
  "&amp;copy",
  "&amp;x;",
  "&lt;",
  "&gt;",
  "&rarr;",
  "&dagger;",
  "&check;",
  "&colon;",
  "&#65;",
  "&#x3c;",
  "&nbsp;",
  "&unknown;",
  "&#;",
  "&amp",
  "<",
  "< b",
  "1 <2",
  ">",
  " ",
  "\f",
  "\v",
  "x\r\ny",
];

function attr(): string {
  const name = pick(ATTRS);
  const r = rand();
  if (r < 0.2) return name;
  const v = pick(VALUES);
  if (r < 0.5) return `${name}="${v.replace(/"/g, "&quot;")}"`;
  if (r < 0.7 && !v.includes("'")) return `${name}='${v}'`;
  if (/^[^\s"'=<>`]+$/.test(v)) return `${name}=${v}`;
  return `${name}="${v.replace(/"/g, "&quot;")}"`;
}
function fragment(depth: number): string {
  let s = "";
  const n = 1 + Math.floor(rand() * 5);
  for (let k = 0; k < n; k++) {
    const r = rand();
    if (r < 0.3) s += pick(TEXT);
    else if (r < 0.62 && depth < 5) {
      const tag = pick(TAGS);
      const attrs = Array.from({ length: Math.floor(rand() * 3) }, attr)
        .map((a) => " " + a)
        .join("");
      s +=
        `<${tag}${attrs}${rand() < 0.1 ? "/" : ""}>` +
        fragment(depth + 1) +
        (rand() < 0.75 ? `</${rand() < 0.1 ? tag.toUpperCase() : tag}>` : "");
    } else if (r < 0.7) {
      const tag = pick(RAW);
      s += `<${tag}${rand() < 0.4 ? " " + attr() : ""}>${pick([" x < y ", "a&lt;b&amp;c", "&lt;/title>", "", "  \n  "])}${rand() < 0.9 ? `</${tag}>` : ""}`;
    } else if (r < 0.76)
      s += pick([
        "<!-- c -->",
        "<!--#ssi-->",
        "<!DOCTYPE html>",
        "<!-->",
        "<!x>",
        "<!-- open ",
      ]);
    else if (r < 0.8)
      s += pick([
        "</p>",
        "</li>",
        "</div>",
        "</br>",
        "</x >",
        "</a b>",
        '<a b="x"c>',
        "<1>",
        "<p/ >",
      ]);
    else s += pick(TEXT);
  }
  return s;
}

const docs = Array.from({ length: count }, () => fragment(0));
const run = spawnSync(BIN, ["--nul"], {
  input: docs.join("\0"),
  maxBuffer: 1 << 30,
});
if (run.status !== 0)
  throw new Error(`minify exited ${run.status}: ${run.stderr}`);
const outs = run.stdout.toString("utf8").split("\0");
let same = 0,
  refused = 0,
  differ = 0;
for (let k = 0; k < docs.length; k++) {
  if (outs[k].startsWith("\u0001")) {
    refused++;
    continue;
  }
  const want = minifyHtml(docs[k]);
  if (outs[k] === want) same++;
  else if (differ++ < 5)
    console.log(
      `DIFF ${JSON.stringify(docs[k])}\n  ts:   ${JSON.stringify(want)}\n  rust: ${JSON.stringify(outs[k])}`,
    );
}
console.log(
  `seed ${seed}: ${count} fragments, ${same} identical, ${differ} differ, ${refused} refused`,
);
process.exitCode = differ ? 1 : 0;
