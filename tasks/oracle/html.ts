// HTML: the site's own minifier is the reference. The reference is
// tools/lib/html-minify.ts's minifyHtml, imported from the site checkout (SITE,
// default the worktree the corpus was staged from). Nothing here calls the
// shave crate.
//
// HTML_ORACLE picks the check:
//   bytes (default)  output === minifyHtml(source), byte for byte. The parity step.
//   dom              bytes, or else the same DOM: Chrome's own parser
//                    (DOMParser, through the site's playwright-core and the
//                    installed Google Chrome) reads the reference and the
//                    output, and the two trees must match node for node:
//                    element names and namespaces, every attribute and value,
//                    every text and comment, template contents included. No
//                    whitespace rule is relaxed, because the reference already
//                    applied the TS's whitespace policy, so a bespoke step may
//                    change bytes but never the tree.
// On exit it prints how many files passed by bytes and how many only by DOM.
import type { OracleModule, Verdict } from "./types.ts";

const SITE =
  process.env.SITE ??
  "/Users/aadharsh/noodling/site/.claude/worktrees/inspiring-ishizaka-33fbde";
const MODE = process.env.HTML_ORACLE ?? "bytes";
if (MODE !== "bytes" && MODE !== "dom")
  throw new Error(`HTML_ORACLE must be bytes or dom, not ${MODE}`);
const { minifyHtml } = (await import(`${SITE}/tools/lib/html-minify.ts`)) as {
  minifyHtml: (src: string) => string;
};

const tally = { bytes: 0, dom: 0, failed: 0 };
process.on("exit", () =>
  console.log(
    `html oracle (${MODE}): ${tally.bytes} byte-identical, ${tally.dom} DOM-identical only, ${tally.failed} failed`,
  ),
);

// The first place two sequences part, with a little context.
function firstDifference(a: string | string[], b: string | string[]): string {
  let i = 0;
  while (i < a.length && i < b.length && a[i] === b[i]) i++;
  const show = (x: string | string[]) =>
    JSON.stringify(x.slice(Math.max(0, i - 2), i + 3)).slice(0, 240);
  return `at ${i}: reference ${show(a)} vs output ${show(b)}`;
}

// One browser page for the whole run, opened on the first DOM comparison and
// closed after 3 s idle: oracle.ts has no end hook, and an open browser keeps
// the process alive.
type Page = {
  evaluate: (fn: (html: string) => string[], html: string) => Promise<string[]>;
};
let page: Promise<{ close: () => Promise<void>; page: Page }> | undefined;
let idle: ReturnType<typeof setTimeout> | undefined;
async function browser(): Promise<Page> {
  page ??= (async () => {
    const { chromium } = await import(
      `${SITE}/node_modules/playwright-core/index.mjs`
    );
    const instance = await chromium.launch({
      channel: "chrome",
      headless: true,
    });
    return {
      close: () => instance.close(),
      page: await (await instance.newContext()).newPage(),
    };
  })();
  const open = await page;
  clearTimeout(idle);
  idle = setTimeout(() => {
    page = undefined;
    void open.close();
  }, 3000);
  return open.page;
}

// Runs in the page: the parsed document as one line per node.
function tree(html: string): string[] {
  const lines: string[] = [];
  const walk = (node: Node, depth: number) => {
    for (const child of Array.from(node.childNodes)) {
      const pad = String(depth);
      if (child.nodeType === 1) {
        const el = child as Element;
        const attrs = Array.from(el.attributes)
          .map(
            (a) =>
              `${a.namespaceURI ?? ""}:${a.name}=${JSON.stringify(a.value)}`,
          )
          .sort();
        lines.push(
          `${pad} <${el.namespaceURI}|${el.localName} ${attrs.join(" ")}>`,
        );
        walk(
          el.localName === "template"
            ? (el as HTMLTemplateElement).content
            : el,
          depth + 1,
        );
      } else if (child.nodeType === 3)
        lines.push(`${pad} text ${JSON.stringify(child.nodeValue)}`);
      else if (child.nodeType === 8)
        lines.push(`${pad} comment ${JSON.stringify(child.nodeValue)}`);
      else if (child.nodeType === 10)
        lines.push(`${pad} doctype ${(child as DocumentType).name}`);
      else lines.push(`${pad} node ${child.nodeType}`);
    }
  };
  walk(new DOMParser().parseFromString(html, "text/html"), 0);
  return lines;
}

async function check(source: string, output: string): Promise<Verdict> {
  const reference = minifyHtml(source);
  if (output === reference) return { ok: true };
  if (MODE === "bytes")
    return {
      ok: false,
      reason: `bytes differ ${firstDifference(reference, output)}`,
    };
  const p = await browser();
  const [want, got] = [
    await p.evaluate(tree, reference),
    await p.evaluate(tree, output),
  ];
  if (want.length === got.length && want.every((line, i) => line === got[i]))
    return { ok: true, reason: "" } as Verdict;
  return { ok: false, reason: `DOM differs ${firstDifference(want, got)}` };
}

export default {
  reference: (source) => minifyHtml(source),
  check: async (source, output) => {
    const verdict = await check(source, output);
    if (!verdict.ok) tally.failed++;
    else if (output === minifyHtml(source)) tally.bytes++;
    else tally.dom++;
    return verdict;
  },
} satisfies OracleModule;
