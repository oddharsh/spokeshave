// SVG and XML: the output must read as the same tree as the source.
//
// A strict reader of its own (it shares nothing with shave_xml_minifier)
// parses both into element trees and compares them: the XML declaration as
// written, element names in order, attribute sets by decoded value, and text
// by decoded value. Comments are dropped and adjacent text and CDATA join, as
// an XML reader reports them. Whitespace-only text is ignored only where it
// can't render: in an element with element children, not one of the
// text-bearing elements below, and not under xml:space="preserve". `d` on
// <path> compares as a list of segments with numeric arguments.
//
// The site stages SVG and XML after its own build steps, so the reference is
// the staged bytes.
import type { OracleModule, Verdict } from "./types.ts";

type Element = {
  name: string;
  attributes: Map<string, string>;
  children: Node[];
};
type Node = Element | string;

const PRESERVE = new Set([
  "text",
  "tspan",
  "textPath",
  "title",
  "desc",
  "style",
  "script",
  "summary",
  "content",
  "description",
  "subtitle",
  "rights",
]);
const ENTITIES: Record<string, string> = {
  amp: "&",
  lt: "<",
  gt: ">",
  quot: '"',
  apos: "'",
};
const NAME = /[A-Za-z_:\u0080-￿][\w:.\-\u0080-￿]*/y;

class Reader {
  pos = 0;
  constructor(readonly text: string) {}

  fail(message: string): never {
    throw new Error(`${message} at ${this.pos}`);
  }

  eat(literal: string): boolean {
    if (!this.text.startsWith(literal, this.pos)) return false;
    this.pos += literal.length;
    return true;
  }

  spaces() {
    while (/[ \t\r\n]/.test(this.text[this.pos] ?? "")) this.pos++;
  }

  name(): string {
    NAME.lastIndex = this.pos;
    const match = NAME.exec(this.text);
    if (!match) this.fail("expected a name");
    this.pos += match[0].length;
    return match[0];
  }

  decode(raw: string, attribute: boolean): string {
    const normalized = raw.replace(/\r\n?/g, "\n");
    const spaced = attribute ? normalized.replace(/[\t\n]/g, " ") : normalized;
    return spaced.replace(/&([^;]*);|&/g, (whole, body: string | undefined) => {
      if (body === undefined) this.fail("bare &");
      if (body in ENTITIES) return ENTITIES[body]!;
      const code = body.startsWith("#x")
        ? Number.parseInt(body.slice(2), 16)
        : body.startsWith("#")
          ? Number(body.slice(1))
          : Number.NaN;
      if (!Number.isInteger(code) || code < 9)
        this.fail(`unknown reference ${whole}`);
      return String.fromCodePoint(code);
    });
  }

  comment() {
    const end = this.text.indexOf("-->", this.pos);
    if (end < 0) this.fail("unterminated comment");
    if (this.text.slice(this.pos + 4, end).includes("--"))
      this.fail("-- in comment");
    this.pos = end + 3;
  }

  misc() {
    for (;;) {
      this.spaces();
      if (this.text.startsWith("<!--", this.pos)) this.comment();
      else if (
        this.text.startsWith("<!", this.pos) ||
        this.text.startsWith("<?", this.pos)
      )
        this.fail("DOCTYPE or PI");
      else return;
    }
  }

  document(): { declaration: string; root: Element } {
    let declaration = "";
    if (this.text.startsWith("<?xml ")) {
      const end = this.text.indexOf("?>");
      declaration = this.text.slice(0, end + 2);
      this.pos = end + 2;
    }
    this.misc();
    const root = this.element();
    this.misc();
    if (this.pos !== this.text.length) this.fail("content after the root");
    return { declaration, root };
  }

  element(): Element {
    if (!this.eat("<")) this.fail("expected <");
    const name = this.name();
    const attributes = new Map<string, string>();
    for (;;) {
      this.spaces();
      if (this.eat("/>")) return { name, attributes, children: [] };
      if (this.eat(">")) break;
      const key = this.name();
      this.spaces();
      if (!this.eat("=")) this.fail("expected =");
      this.spaces();
      const quote = this.text[this.pos];
      if (quote !== '"' && quote !== "'") this.fail("expected a quote");
      const end = this.text.indexOf(quote, this.pos + 1);
      const raw = this.text.slice(this.pos + 1, end);
      if (end < 0 || raw.includes("<")) this.fail("bad attribute value");
      if (attributes.has(key)) this.fail(`duplicate attribute ${key}`);
      attributes.set(key, this.decode(raw, true));
      this.pos = end + 1;
    }
    const children: Node[] = [];
    const pushText = (text: string) => {
      if (!text) return;
      if (typeof children.at(-1) === "string")
        children[children.length - 1] += text;
      else children.push(text);
    };
    for (;;) {
      const lt = this.text.indexOf("<", this.pos);
      if (lt < 0) this.fail(`unclosed <${name}>`);
      const raw = this.text.slice(this.pos, lt);
      if (raw.includes("]]>")) this.fail("]]> in text");
      pushText(this.decode(raw, false));
      this.pos = lt;
      if (this.text.startsWith("<!--", lt)) this.comment();
      else if (this.eat("<![CDATA[")) {
        const end = this.text.indexOf("]]>", this.pos);
        if (end < 0) this.fail("unterminated CDATA");
        pushText(this.text.slice(this.pos, end));
        this.pos = end + 3;
      } else if (this.eat("</")) {
        if (this.name() !== name) this.fail(`mismatched </...> for <${name}>`);
        this.spaces();
        if (!this.eat(">")) this.fail("expected >");
        return { name, attributes, children };
      } else if (
        this.text.startsWith("<!", lt) ||
        this.text.startsWith("<?", lt)
      )
        this.fail("declaration or PI in content");
      else children.push(this.element());
    }
  }
}

const local = (name: string) => name.slice(name.lastIndexOf(":") + 1);

// Path data as [command, ...numbers] segments, implicit commands spelled out.
const ARITY: Record<string, number> = {
  z: 0,
  h: 1,
  v: 1,
  m: 2,
  l: 2,
  t: 2,
  s: 4,
  q: 4,
  c: 6,
  a: 7,
};
function segments(data: string): (string | number)[][] {
  const tokens = data.match(/[A-Za-z]|[+-]?(?:\d+\.?\d*|\.\d+)/g) ?? [];
  if (data.replace(/[A-Za-z]|[+-]?(?:\d+\.?\d*|\.\d+)|[\s,]/g, "") !== "")
    throw new Error(`path data has stray characters: ${data}`);
  const out: (string | number)[][] = [];
  let command = "";
  for (let i = 0; i < tokens.length;) {
    if (/[A-Za-z]/.test(tokens[i]!)) command = tokens[i++]!;
    else if (command === "M") command = "L";
    else if (command === "m") command = "l";
    else if (!command || /z/i.test(command))
      throw new Error(`path data: number without a command: ${data}`);
    const arity = ARITY[command.toLowerCase()];
    if (arity === undefined)
      throw new Error(`path data: unknown command ${command}`);
    const args = tokens.slice(i, i + arity).map(Number);
    if (args.length !== arity || args.some(Number.isNaN))
      throw new Error(`path data: short segment ${command}: ${data}`);
    out.push([command, ...args]);
    i += arity;
  }
  return out;
}

function compare(
  a: Element,
  b: Element,
  where: string,
  preserve: boolean,
): string | null {
  const here = `${where}/${a.name}`;
  if (a.name !== b.name)
    return `${here}: element <${b.name}> in place of <${a.name}>`;
  if (a.attributes.size !== b.attributes.size)
    return `${here}: ${a.attributes.size} attributes became ${b.attributes.size}`;
  for (const [key, value] of a.attributes) {
    const other = b.attributes.get(key);
    if (other === undefined) return `${here}: attribute ${key} dropped`;
    if (key === "d" && local(a.name) === "path") {
      if (JSON.stringify(segments(value)) !== JSON.stringify(segments(other)))
        return `${here}: path data differs: ${value.slice(0, 40)} vs ${other.slice(0, 40)}`;
    } else if (value !== other)
      return `${here}: ${key}="${value.slice(0, 40)}" became "${other.slice(0, 40)}"`;
  }
  const space = a.attributes.get("xml:space");
  const keep = space === undefined ? preserve : space === "preserve";
  const significant = (e: Element) => {
    const ignorable =
      !keep &&
      !PRESERVE.has(local(e.name)) &&
      e.children.some((c) => typeof c !== "string");
    return e.children.filter(
      (c) => !(ignorable && typeof c === "string" && /^[ \t\r\n]*$/.test(c)),
    );
  };
  const left = significant(a);
  const right = significant(b);
  if (left.length !== right.length)
    return `${here}: ${left.length} children became ${right.length}`;
  for (let i = 0; i < left.length; i++) {
    const [x, y] = [left[i]!, right[i]!];
    if (typeof x === "string" || typeof y === "string") {
      if (x !== y)
        return `${here}: text ${JSON.stringify(String(typeof x === "string" ? x : `<${x.name}>`).slice(0, 40))} became ${JSON.stringify(String(typeof y === "string" ? y : `<${y.name}>`).slice(0, 40))}`;
    } else {
      const difference = compare(x, y, here, keep);
      if (difference) return difference;
    }
  }
  return null;
}

export default {
  reference: (source) => source,
  check: (source, output): Verdict => {
    let before: ReturnType<Reader["document"]>;
    let after: ReturnType<Reader["document"]>;
    try {
      before = new Reader(source).document();
    } catch (error) {
      return {
        ok: false,
        reason: `source does not parse: ${String(error).slice(0, 120)}`,
      };
    }
    try {
      after = new Reader(output).document();
    } catch (error) {
      return {
        ok: false,
        reason: `output does not parse: ${String(error).slice(0, 120)}`,
      };
    }
    if (before.declaration !== after.declaration)
      return {
        ok: false,
        reason: `XML declaration ${JSON.stringify(before.declaration)} became ${JSON.stringify(after.declaration)}`,
      };
    try {
      const difference = compare(before.root, after.root, "", false);
      return difference ? { ok: false, reason: difference } : { ok: true };
    } catch (error) {
      return { ok: false, reason: String(error).slice(0, 160) };
    }
  },
} satisfies OracleModule;
