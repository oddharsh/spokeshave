// Yuku's parse and scope analysis, presented as the terser AST that
// classes.ts reads: the same node classes, inheritance, fields, walk order and
// SymbolDef shape (orig, references, undeclared, global, export).
//
// Why an adapter rather than an ESTree rewrite of the census: it keeps the
// census logic untouched, so the terser census and this one can be compared
// field by field on a real tree before any rule changes. On aadhar.sh's
// staged tree (2026-12-08) yuku parsed and resolved scopes about 7x faster
// than terser's parse + figure_out_scope (133 vs 935 ms for 313 units).
//
// Terser's own quirks are NOT copied where they lose information: a
// parenthesized node starts at its own first token here, where terser starts
// it at the `(`. classes.ts reads a string's quote at `start.pos`, so terser
// treats `("x")` as an unplaced literal and reserves its words; this places it.
import { parse as yukuParse } from "yuku";

// `any` here mirrors terser's untyped AST: classes.ts reads it duck-typed.
type Def = {
  name: string;
  orig: any[];
  references: any[];
  undeclared: boolean;
  global: boolean;
  export: number;
};

export class AST_Node {
  static TYPE = "Node";
  static KEYS: readonly string[] = [];
  start: { pos: number };
  [k: string]: any;
  constructor(pos: number, props: Record<string, any> = {}) {
    this.start = { pos };
    Object.assign(this, props);
  }
  get TYPE(): string {
    return (this.constructor as typeof AST_Node).TYPE;
  }
  walk(tw: TreeWalker): void {
    tw.visit(this);
  }
}
const def = <T extends typeof AST_Node>(
  Base: T,
  TYPE: string,
  KEYS?: readonly string[],
): T => {
  const C = class extends (Base as any) {} as any;
  C.TYPE = TYPE;
  if (KEYS) C.KEYS = KEYS;
  return C;
};

export class TreeWalker {
  stack: any[] = [];
  constructor(readonly fn: (this: TreeWalker, node: any) => any) {}
  parent(n = 0) {
    return this.stack[this.stack.length - 2 - n];
  }
  visit(node: any) {
    this.stack.push(node);
    if (!this.fn.call(this, node))
      for (const k of (node.constructor as typeof AST_Node).KEYS) {
        const v = node[k];
        if (Array.isArray(v)) {
          for (const x of v) if (x instanceof AST_Node) x.walk(this);
        } else if (v instanceof AST_Node) v.walk(this);
      }
    this.stack.pop();
  }
}

// The hierarchy classes.ts tests with instanceof, as terser has it.
export const AST_Statement = def(AST_Node, "Statement");
export const AST_Block = def(AST_Statement, "Block", ["body"]);
export const AST_BlockStatement = def(AST_Block, "BlockStatement");
export const AST_Scope = def(AST_Block, "Scope");
export const AST_Toplevel = def(AST_Scope, "Toplevel");
export const AST_Lambda = def(AST_Scope, "Lambda", [
  "name",
  "argnames",
  "body",
]);
export const AST_Accessor = def(AST_Lambda, "Accessor");
export const AST_Function = def(AST_Lambda, "Function");
export const AST_Arrow = def(AST_Lambda, "Arrow");
export const AST_Defun = def(AST_Lambda, "Defun");
export const AST_Class = def(AST_Scope, "Class", [
  "name",
  "extends",
  "properties",
]);
export const AST_DefClass = def(AST_Class, "DefClass");
export const AST_ClassExpression = def(AST_Class, "ClassExpression");
export const AST_ClassStaticBlock = def(AST_Scope, "ClassStaticBlock");
export const AST_TryBlock = def(AST_Block, "TryBlock");
export const AST_Catch = def(AST_Block, "Catch", ["argname", "body"]);
export const AST_Finally = def(AST_Block, "Finally");
export const AST_Switch = def(AST_Block, "Switch", ["expression", "body"]);
export const AST_SwitchBranch = def(AST_Block, "SwitchBranch");
export const AST_Default = def(AST_SwitchBranch, "Default");
export const AST_Case = def(AST_SwitchBranch, "Case", ["expression", "body"]);
export const AST_SimpleStatement = def(AST_Statement, "SimpleStatement", [
  "body",
]);
export const AST_Directive = def(AST_Statement, "Directive");
export const AST_EmptyStatement = def(AST_Statement, "EmptyStatement");
export const AST_Debugger = def(AST_Statement, "Debugger");
export const AST_Exit = def(AST_Statement, "Exit", ["value"]);
export const AST_Return = def(AST_Exit, "Return");
export const AST_Throw = def(AST_Exit, "Throw");
export const AST_LoopControl = def(AST_Statement, "LoopControl", ["label"]);
export const AST_Break = def(AST_LoopControl, "Break");
export const AST_Continue = def(AST_LoopControl, "Continue");
export const AST_If = def(AST_Statement, "If", [
  "condition",
  "body",
  "alternative",
]);
export const AST_LabeledStatement = def(AST_Statement, "LabeledStatement", [
  "label",
  "body",
]);
export const AST_IterationStatement = def(AST_Statement, "IterationStatement");
export const AST_For = def(AST_IterationStatement, "For", [
  "init",
  "condition",
  "step",
  "body",
]);
export const AST_ForIn = def(AST_IterationStatement, "ForIn", [
  "init",
  "object",
  "body",
]);
export const AST_ForOf = def(AST_ForIn, "ForOf");
export const AST_While = def(AST_IterationStatement, "While", [
  "condition",
  "body",
]);
export const AST_Do = def(AST_IterationStatement, "Do", ["body", "condition"]);
export const AST_With = def(AST_Statement, "With", ["expression", "body"]);
export const AST_Try = def(AST_Statement, "Try", [
  "body",
  "bcatch",
  "bfinally",
]);
export const AST_Definitions = def(AST_Statement, "Definitions", [
  "definitions",
]);
export const AST_Var = def(AST_Definitions, "Var");
export const AST_Let = def(AST_Definitions, "Let");
export const AST_Const = def(AST_Definitions, "Const");
export const AST_Using = def(AST_Definitions, "Using");
export const AST_VarDef = def(AST_Node, "VarDef", ["name", "value"]);
export const AST_Export = def(AST_Statement, "Export", [
  "exported_definition",
  "exported_value",
  "exported_names",
  "module_name",
]);
export const AST_Import = def(AST_Node, "Import", [
  "imported_name",
  "imported_names",
  "module_name",
]);
export const AST_NameMapping = def(AST_Node, "NameMapping", [
  "foreign_name",
  "name",
]);
export const AST_Call = def(AST_Node, "Call", ["expression", "args"]);
export const AST_New = def(AST_Call, "New");
export const AST_DynamicImport = def(AST_Node, "DynamicImport", ["args"]);
export const AST_PropAccess = def(AST_Node, "PropAccess", ["expression"]);
export const AST_Dot = def(AST_PropAccess, "Dot");
export const AST_DotHash = def(AST_PropAccess, "DotHash");
export const AST_Sub = def(AST_PropAccess, "Sub", ["expression", "property"]);
export const AST_Chain = def(AST_Node, "Chain", ["expression"]);
export const AST_Sequence = def(AST_Node, "Sequence", ["expressions"]);
export const AST_Unary = def(AST_Node, "Unary", ["expression"]);
export const AST_UnaryPrefix = def(AST_Unary, "UnaryPrefix");
export const AST_UnaryPostfix = def(AST_Unary, "UnaryPostfix");
export const AST_Binary = def(AST_Node, "Binary", ["left", "right"]);
export const AST_Assign = def(AST_Binary, "Assign");
export const AST_DefaultAssign = def(AST_Binary, "DefaultAssign");
export const AST_Conditional = def(AST_Node, "Conditional", [
  "condition",
  "consequent",
  "alternative",
]);
export const AST_Await = def(AST_Node, "Await", ["expression"]);
export const AST_Yield = def(AST_Node, "Yield", ["expression"]);
export const AST_Array = def(AST_Node, "Array", ["elements"]);
export const AST_Object = def(AST_Node, "Object", ["properties"]);
export const AST_ObjectProperty = def(AST_Node, "ObjectProperty", [
  "key",
  "value",
]);
export const AST_ObjectKeyVal = def(AST_ObjectProperty, "ObjectKeyVal");
export const AST_ObjectGetter = def(AST_ObjectProperty, "ObjectGetter");
export const AST_ObjectSetter = def(AST_ObjectProperty, "ObjectSetter");
export const AST_ConciseMethod = def(AST_ObjectProperty, "ConciseMethod");
export const AST_ClassProperty = def(AST_ObjectProperty, "ClassProperty");
export const AST_Expansion = def(AST_Node, "Expansion", ["expression"]);
export const AST_Destructuring = def(AST_Node, "Destructuring", ["names"]);
export const AST_TemplateString = def(AST_Node, "TemplateString", ["segments"]);
export const AST_TemplateSegment = def(AST_Node, "TemplateSegment");
export const AST_PrefixedTemplateString = def(
  AST_Node,
  "PrefixedTemplateString",
  ["prefix", "template_string"],
);
export const AST_Constant = def(AST_Node, "Constant");
export const AST_String = def(AST_Constant, "String");
export const AST_Number = def(AST_Constant, "Number");
export const AST_BigInt = def(AST_Constant, "BigInt");
export const AST_RegExp = def(AST_Constant, "RegExp");
export const AST_Atom = def(AST_Constant, "Atom");
export const AST_Null = def(AST_Atom, "Null");
export const AST_NaN = def(AST_Atom, "NaN");
export const AST_Undefined = def(AST_Atom, "Undefined");
export const AST_Hole = def(AST_Atom, "Hole");
export const AST_Infinity = def(AST_Atom, "Infinity");
export const AST_Boolean = def(AST_Atom, "Boolean");
export const AST_True = def(AST_Boolean, "True");
export const AST_False = def(AST_Boolean, "False");
export const AST_Symbol = def(AST_Node, "Symbol");
export const AST_SymbolDeclaration = def(AST_Symbol, "SymbolDeclaration");
export const AST_SymbolFunarg = def(AST_SymbolDeclaration, "SymbolFunarg");
export const AST_SymbolVar = def(AST_SymbolDeclaration, "SymbolVar");
export const AST_SymbolLet = def(AST_SymbolDeclaration, "SymbolLet");
export const AST_SymbolConst = def(AST_SymbolDeclaration, "SymbolConst");
export const AST_SymbolUsing = def(AST_SymbolDeclaration, "SymbolUsing");
export const AST_SymbolCatch = def(AST_SymbolDeclaration, "SymbolCatch");
export const AST_SymbolDefun = def(AST_SymbolDeclaration, "SymbolDefun");
export const AST_SymbolLambda = def(AST_SymbolDeclaration, "SymbolLambda");
export const AST_SymbolDefClass = def(AST_SymbolDeclaration, "SymbolDefClass");
export const AST_SymbolClass = def(AST_SymbolDeclaration, "SymbolClass");
export const AST_SymbolImport = def(AST_SymbolDeclaration, "SymbolImport");
export const AST_SymbolMethod = def(AST_Symbol, "SymbolMethod");
export const AST_SymbolImportForeign = def(AST_Symbol, "SymbolImportForeign");
export const AST_SymbolExportForeign = def(AST_Symbol, "SymbolExportForeign");
export const AST_SymbolRef = def(AST_Symbol, "SymbolRef");
export const AST_SymbolExport = def(AST_SymbolRef, "SymbolExport");
export const AST_Label = def(AST_Symbol, "Label");
export const AST_LabelRef = def(AST_Symbol, "LabelRef");
export const AST_This = def(AST_Symbol, "This");
export const AST_Super = def(AST_This, "Super");
export const AST_NewTarget = def(AST_Node, "NewTarget");
export const AST_ImportMeta = def(AST_Node, "ImportMeta");

type DeclKind = typeof AST_SymbolDeclaration | null; // null: an assignment target, so a reference

/** Parse a script or module into the terser shape, scopes resolved. Throws on a syntax error. */
export function parse(source: string, options: { module: boolean }): any {
  const file = yukuParse(source, {
    lang: "js",
    sourceType: options.module ? "module" : "script",
    analyze: true,
    preserveParens: false,
  } as any);
  const error = file.diagnostics.find((d: any) => d.severity === "error");
  if (error) throw new SyntaxError(`${error.message} (${error.start})`);

  // Yuku keys bindings and references by node; an identifier's offset is as
  // unique and survives the copy into terser shapes.
  const root = file.rootScope;
  const defs = new Map<any, Def>();
  const declAt = new Map<number, Def>();
  for (const b of file.bindings) {
    // Every def in terser's toplevel scope is global, a module's included.
    const d: Def = {
      name: b.name,
      orig: [],
      references: [],
      undeclared: false,
      global: b.scope === root,
      export: 0,
    };
    defs.set(b, d);
    for (const n of b.declarations) declAt.set(n.start, d);
  }
  const refAt = new Map<number, Def | null>();
  for (const r of file.references)
    refAt.set(r.node.start, r.binding ? defs.get(r.binding)! : null);
  const globals = new Map<string, Def>();
  const globalDef = (sym: any): Def => {
    let g = globals.get(sym.name);
    if (!g) {
      g = {
        name: sym.name,
        orig: [sym],
        references: [],
        undeclared: true,
        global: true,
        export: 0,
      };
      globals.set(sym.name, g);
    }
    return g;
  };

  const ref = (id: any, C: typeof AST_Node = AST_SymbolRef) => {
    const sym = new C(id.start, { name: id.name });
    const d = refAt.has(id.start)
      ? refAt.get(id.start)
      : (declAt.get(id.start) ?? null);
    sym.thedef = d ?? globalDef(sym);
    sym.thedef.references.push(sym);
    return sym;
  };
  const decl = (id: any, C: typeof AST_Node) => {
    const sym = new C(id.start, { name: id.name });
    const d = declAt.get(id.start);
    if (d) {
      sym.thedef = d;
      d.orig.push(sym);
    }
    return sym;
  };
  const keyOf = (p: any): any =>
    p.computed
      ? x(p.key)
      : p.key.type === "Identifier"
        ? p.key.name
        : p.key.type === "PrivateIdentifier"
          ? `#${p.key.name}`
          : String(p.key.value);

  // A binding or assignment target: an identifier or a pattern.
  const target = (n: any, kind: DeclKind): any => {
    if (!n) return null;
    switch (n.type) {
      case "Identifier":
        return kind ? decl(n, kind) : ref(n);
      case "ObjectPattern":
        return new AST_Destructuring(n.start, {
          is_array: false,
          names: n.properties.map((p: any) =>
            p.type === "RestElement"
              ? new AST_Expansion(p.start, {
                  expression: target(p.argument, kind),
                })
              : new AST_ObjectKeyVal(p.start, {
                  key: keyOf(p),
                  value: target(p.value, kind),
                }),
          ),
        });
      case "ArrayPattern":
        return new AST_Destructuring(n.start, {
          is_array: true,
          names: n.elements.map((e: any) =>
            e ? target(e, kind) : new AST_Hole(n.start),
          ),
        });
      case "AssignmentPattern":
        return new AST_DefaultAssign(n.start, {
          operator: "=",
          left: target(n.left, kind),
          right: x(n.right),
        });
      case "RestElement":
        return new AST_Expansion(n.start, {
          expression: target(n.argument, kind),
        });
      default:
        return x(n); // a member expression as an assignment target
    }
  };

  const body = (n: any): any[] =>
    n.type === "BlockStatement" ? n.body.map(x) : [x(n)];
  const lambda = (n: any, C: typeof AST_Node, nameKind: DeclKind): any =>
    new C(n.start, {
      name: n.id ? decl(n.id, nameKind!) : null,
      argnames: n.params.map((p: any) => target(p, AST_SymbolFunarg)),
      body:
        n.body.type === "BlockStatement"
          ? n.body.body.map(x)
          : [new AST_Return(n.body.start, { value: x(n.body) })],
      async: n.async,
      is_generator: n.generator,
    });
  const classMember = (m: any): any => {
    if (m.type === "StaticBlock")
      return new AST_ClassStaticBlock(m.start, { body: m.body.map(x) });
    if (m.type === "MethodDefinition") {
      const C =
        m.kind === "get"
          ? AST_ObjectGetter
          : m.kind === "set"
            ? AST_ObjectSetter
            : AST_ConciseMethod;
      return new C(m.start, {
        static: m.static,
        key: m.computed
          ? x(m.key)
          : new AST_SymbolMethod(m.key.start, { name: keyOf(m) }),
        value: lambda(m.value, AST_Accessor, null),
      });
    }
    return new AST_ClassProperty(m.start, {
      static: m.static,
      key: keyOf(m),
      value: m.value ? x(m.value) : null,
    });
  };
  const declarationKind = (k: string): [typeof AST_Node, typeof AST_Node] =>
    k === "var"
      ? [AST_Var, AST_SymbolVar]
      : k === "let"
        ? [AST_Let, AST_SymbolLet]
        : k === "const"
          ? [AST_Const, AST_SymbolConst]
          : [AST_Using, AST_SymbolUsing];
  // terser marks a def exported when its declaration sits directly under the export.
  const markExport = (d: any) => {
    const mark = (sym: any) => sym?.thedef && (sym.thedef.export = 1);
    if (d instanceof AST_Defun || d instanceof AST_DefClass) mark(d.name);
    if (d instanceof AST_Definitions)
      for (const v of d.definitions) {
        const w = new TreeWalker(
          (s: any) => void (s instanceof AST_SymbolDeclaration && mark(s)),
        );
        v.name.walk(w);
      }
  };
  const moduleName = (s: any) => (s ? x(s) : null);

  function x(n: any): any {
    if (!n) return null;
    switch (n.type) {
      // ---------- statements ----------
      case "ExpressionStatement":
        return n.directive !== undefined && n.directive !== null
          ? new AST_Directive(n.start, { value: n.directive })
          : new AST_SimpleStatement(n.start, { body: x(n.expression) });
      case "BlockStatement":
        return new AST_BlockStatement(n.start, { body: n.body.map(x) });
      case "EmptyStatement":
        return new AST_EmptyStatement(n.start);
      case "DebuggerStatement":
        return new AST_Debugger(n.start);
      case "ReturnStatement":
        return new AST_Return(n.start, { value: x(n.argument) });
      case "ThrowStatement":
        return new AST_Throw(n.start, { value: x(n.argument) });
      case "BreakStatement":
        return new AST_Break(n.start, {
          label: n.label
            ? new AST_LabelRef(n.label.start, { name: n.label.name })
            : null,
        });
      case "ContinueStatement":
        return new AST_Continue(n.start, {
          label: n.label
            ? new AST_LabelRef(n.label.start, { name: n.label.name })
            : null,
        });
      case "IfStatement":
        return new AST_If(n.start, {
          condition: x(n.test),
          body: x(n.consequent),
          alternative: x(n.alternate),
        });
      case "LabeledStatement":
        return new AST_LabeledStatement(n.start, {
          label: new AST_Label(n.label.start, { name: n.label.name }),
          body: x(n.body),
        });
      case "ForStatement":
        return new AST_For(n.start, {
          init: x(n.init),
          condition: x(n.test),
          step: x(n.update),
          body: x(n.body),
        });
      case "ForInStatement":
      case "ForOfStatement": {
        const init =
          n.left.type === "VariableDeclaration"
            ? x(n.left)
            : target(n.left, null);
        const C = n.type === "ForInStatement" ? AST_ForIn : AST_ForOf;
        return new C(n.start, {
          init,
          object: x(n.right),
          body: x(n.body),
          await: !!n.await,
        });
      }
      case "WhileStatement":
        return new AST_While(n.start, {
          condition: x(n.test),
          body: x(n.body),
        });
      case "DoWhileStatement":
        return new AST_Do(n.start, { body: x(n.body), condition: x(n.test) });
      case "WithStatement":
        return new AST_With(n.start, {
          expression: x(n.object),
          body: x(n.body),
        });
      case "SwitchStatement":
        return new AST_Switch(n.start, {
          expression: x(n.discriminant),
          body: n.cases.map((c: any) =>
            c.test
              ? new AST_Case(c.start, {
                  expression: x(c.test),
                  body: c.consequent.map(x),
                })
              : new AST_Default(c.start, { body: c.consequent.map(x) }),
          ),
        });
      case "TryStatement":
        return new AST_Try(n.start, {
          body: new AST_TryBlock(n.block.start, { body: n.block.body.map(x) }),
          bcatch: n.handler
            ? new AST_Catch(n.handler.start, {
                argname: target(n.handler.param, AST_SymbolCatch),
                body: n.handler.body.body.map(x),
              })
            : null,
          bfinally: n.finalizer
            ? new AST_Finally(n.finalizer.start, {
                body: n.finalizer.body.map(x),
              })
            : null,
        });
      case "VariableDeclaration": {
        const [C, S] = declarationKind(n.kind);
        return new C(n.start, {
          definitions: n.declarations.map(
            (v: any) =>
              new AST_VarDef(v.start, {
                name: target(v.id, S),
                value: x(v.init),
              }),
          ),
        });
      }
      case "FunctionDeclaration":
        return lambda(n, AST_Defun, AST_SymbolDefun);
      case "ClassDeclaration":
      case "ClassExpression": {
        const decl_ = n.type === "ClassDeclaration";
        return new (decl_ ? AST_DefClass : AST_ClassExpression)(n.start, {
          name: n.id
            ? decl(n.id, decl_ ? AST_SymbolDefClass : AST_SymbolClass)
            : null,
          extends: x(n.superClass),
          properties: n.body.body.map(classMember),
        });
      }
      case "ImportDeclaration": {
        let imported_name = null;
        const imported_names: any[] = [];
        for (const s of n.specifiers) {
          const local = decl(s.local, AST_SymbolImport);
          if (s.type === "ImportDefaultSpecifier") imported_name = local;
          else
            imported_names.push(
              new AST_NameMapping(s.start, {
                foreign_name: new AST_SymbolImportForeign(
                  s.imported?.start ?? s.start,
                  {
                    name:
                      s.type === "ImportNamespaceSpecifier"
                        ? "*"
                        : (s.imported.name ?? s.imported.value),
                  },
                ),
                name: local,
              }),
            );
        }
        return new AST_Import(n.start, {
          imported_name,
          imported_names,
          module_name: moduleName(n.source),
        });
      }
      case "ExportNamedDeclaration": {
        if (n.declaration) {
          const d = x(n.declaration);
          markExport(d);
          return new AST_Export(n.start, { exported_definition: d });
        }
        const module_name = moduleName(n.source);
        return new AST_Export(n.start, {
          module_name,
          exported_names: n.specifiers.map(
            (s: any) =>
              new AST_NameMapping(s.start, {
                foreign_name: new AST_SymbolExportForeign(s.exported.start, {
                  name: s.exported.name ?? s.exported.value,
                }),
                // A re-export names the other module's binding: a global, as terser has it.
                name: module_name
                  ? (() => {
                      const sym = new AST_SymbolExport(s.local.start, {
                        name: s.local.name ?? s.local.value,
                      });
                      sym.thedef = globalDef(sym);
                      sym.thedef.export = 1;
                      sym.thedef.references.push(sym);
                      return sym;
                    })()
                  : ref(s.local, AST_SymbolExport),
              }),
          ),
        });
      }
      case "ExportDefaultDeclaration": {
        const d = n.declaration;
        if (d.type === "FunctionDeclaration" || d.type === "ClassDeclaration") {
          const e = x(d);
          markExport(e);
          return new AST_Export(n.start, {
            exported_definition: e,
            is_default: true,
          });
        }
        return new AST_Export(n.start, {
          exported_value: x(d),
          is_default: true,
        });
      }
      case "ExportAllDeclaration":
        return new AST_Export(n.start, {
          module_name: moduleName(n.source),
          exported_names: [],
        });

      // ---------- expressions ----------
      case "Identifier":
        return ref(n);
      case "Literal": {
        const v = n.value;
        if (n.regex)
          return new AST_RegExp(n.start, {
            value: { source: n.regex.pattern, flags: n.regex.flags },
          });
        if (n.bigint !== undefined && n.bigint !== null)
          return new AST_BigInt(n.start, { value: n.bigint });
        if (typeof v === "string")
          return new AST_String(n.start, { value: v, quote: n.raw?.[0] });
        if (typeof v === "number")
          return new AST_Number(n.start, { value: v, raw: n.raw });
        if (v === true) return new AST_True(n.start);
        if (v === false) return new AST_False(n.start);
        if (v === null) return new AST_Null(n.start);
        throw new Error(`yuku-ast: literal ${n.raw} at ${n.start}`);
      }
      case "TemplateLiteral": {
        const segments: any[] = [];
        n.quasis.forEach((q: any, i: number) => {
          // terser starts a segment at the backtick or `}` before its text.
          segments.push(
            new AST_TemplateSegment(q.start - 1, {
              value: q.value.cooked,
              raw: q.value.raw,
            }),
          );
          if (i < n.expressions.length) segments.push(x(n.expressions[i]));
        });
        return new AST_TemplateString(n.start, { segments });
      }
      case "TaggedTemplateExpression":
        return new AST_PrefixedTemplateString(n.start, {
          prefix: x(n.tag),
          template_string: x(n.quasi),
        });
      case "ThisExpression":
        return new AST_This(n.start, { name: "this" });
      case "Super":
        return new AST_Super(n.start, { name: "super" });
      case "MetaProperty":
        return n.meta.name === "import"
          ? new AST_ImportMeta(n.start)
          : new AST_NewTarget(n.start);
      case "ArrayExpression":
        return new AST_Array(n.start, {
          elements: n.elements.map((e: any) =>
            e ? x(e) : new AST_Hole(n.start),
          ),
        });
      case "ObjectExpression":
        return new AST_Object(n.start, {
          properties: n.properties.map((p: any) => {
            if (p.type === "SpreadElement")
              return new AST_Expansion(p.start, { expression: x(p.argument) });
            if (p.kind === "get" || p.kind === "set" || p.method) {
              const C =
                p.kind === "get"
                  ? AST_ObjectGetter
                  : p.kind === "set"
                    ? AST_ObjectSetter
                    : AST_ConciseMethod;
              return new C(p.start, {
                key: p.computed
                  ? x(p.key)
                  : new AST_SymbolMethod(p.key.start, { name: keyOf(p) }),
                value: lambda(p.value, AST_Accessor, null),
              });
            }
            return new AST_ObjectKeyVal(p.start, {
              key: keyOf(p),
              value: x(p.value),
            });
          }),
        });
      case "FunctionExpression":
        return lambda(n, AST_Function, AST_SymbolLambda);
      case "ArrowFunctionExpression":
        return lambda(n, AST_Arrow, null);
      case "CallExpression":
        return new AST_Call(n.start, {
          expression: x(n.callee),
          args: n.arguments.map(x),
          optional: !!n.optional,
        });
      case "NewExpression":
        return new AST_New(n.start, {
          expression: x(n.callee),
          args: n.arguments.map(x),
        });
      case "ImportExpression":
        return new AST_DynamicImport(n.start, {
          args: [x(n.source), ...(n.options ? [x(n.options)] : [])],
        });
      case "MemberExpression":
        if (n.computed)
          return new AST_Sub(n.start, {
            expression: x(n.object),
            property: x(n.property),
            optional: !!n.optional,
          });
        if (n.property.type === "PrivateIdentifier")
          return new AST_DotHash(n.start, {
            expression: x(n.object),
            property: n.property.name,
            optional: !!n.optional,
          });
        return new AST_Dot(n.start, {
          expression: x(n.object),
          property: n.property.name,
          optional: !!n.optional,
        });
      case "ChainExpression":
        return new AST_Chain(n.start, { expression: x(n.expression) });
      case "SequenceExpression":
        return new AST_Sequence(n.start, { expressions: n.expressions.map(x) });
      case "UnaryExpression":
        return new AST_UnaryPrefix(n.start, {
          operator: n.operator,
          expression: x(n.argument),
        });
      case "UpdateExpression":
        return new (n.prefix ? AST_UnaryPrefix : AST_UnaryPostfix)(n.start, {
          operator: n.operator,
          expression: target(n.argument, null),
        });
      case "BinaryExpression":
      case "LogicalExpression":
        return new AST_Binary(n.start, {
          operator: n.operator,
          left: x(n.left),
          right: x(n.right),
        });
      case "AssignmentExpression":
        return new AST_Assign(n.start, {
          operator: n.operator,
          left: target(n.left, null),
          right: x(n.right),
        });
      case "ConditionalExpression":
        return new AST_Conditional(n.start, {
          condition: x(n.test),
          consequent: x(n.consequent),
          alternative: x(n.alternate),
        });
      case "AwaitExpression":
        return new AST_Await(n.start, { expression: x(n.argument) });
      case "YieldExpression":
        return new AST_Yield(n.start, {
          expression: x(n.argument),
          is_star: n.delegate,
        });
      case "SpreadElement":
        return new AST_Expansion(n.start, { expression: x(n.argument) });
      case "ParenthesizedExpression":
        return x(n.expression);
      case "PrivateIdentifier":
        return new AST_SymbolRef(n.start, { name: `#${n.name}` }); // `#x in o`
      default:
        throw new Error(
          `yuku-ast: no terser shape for ${n.type} at ${n.start}`,
        );
    }
  }

  const tree = new AST_Toplevel(file.program.start, {
    body: file.program.body.map(x),
  });
  tree.figure_out_scope = () => {}; // scopes are resolved above
  return tree;
}
