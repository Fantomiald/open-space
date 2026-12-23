// Writes the Rust server's texts (server-rs/src/i18n/) from server/i18n/, for as long as the old server stays.
//
//   node scripts/convert-server-words.ts            writes the Rust files
//   node scripts/convert-server-words.ts --values   prints what every text gives, for the Rust test that compares them
//
// A plain text is copied as Node reads it; a text with parameters is translated from its source into a function. What the
// translation does not know, it refuses with the line, rather than guess.

import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { type ESTree, parseSync } from 'vite';

const LANGUAGES = ['fr', 'en'] as const;
const source = (language: string) => fileURLToPath(new URL(`../server/i18n/${language}.ts`, import.meta.url));

/** The types a parameter of a text has, as far as these files need. */
type Type =
  | { kind: 'str'; choices?: string[] }
  | { kind: 'num' | 'bool' }
  | { kind: 'list' | 'option'; of: Type }
  | { kind: 'struct'; name: string; fields: Field[] };
type Field = { name: string; type: Type };
type Struct = Extract<Type, { kind: 'struct' }>;

const STR: Type = { kind: 'str' };
const choice = (...choices: string[]): Type => ({ kind: 'str', choices });
const struct = (name: string, fields: Field[]): Struct => ({ kind: 'struct', name, fields });

/** The types fr.ts and en.ts take from shared/, written here: the files that hold them are not read. */
const SHARED: Record<string, Type> = {
  Forge: choice('github', 'gitea'),
  AsideExchange: struct('AsideExchange', [{ name: 'question', type: STR }, { name: 'answer', type: STR }]),
  TriggerAuthor: struct('TriggerAuthor', [{ name: 'kind', type: choice('session', 'messenger', 'external', 'page', 'restore') }, { name: 'name', type: STR }]),
};

type Arrow = ESTree.ArrowFunctionExpression;
type Literal = ESTree.StringLiteral | ESTree.NumericLiteral | ESTree.BooleanLiteral;
type Param = { pattern: ESTree.ParamPattern; type: Type };
type Entry =
  | { kind: 'text'; key: string; value: string }
  | { kind: 'fn'; key: string; arrow: Arrow; params: Param[] }
  | { kind: 'group'; key: string; entries: Entry[] };

/** One language's file: its syntax tree, and what Node makes of it. */
type File = { code: string; aliases: Map<string, ESTree.TSType>; helpers: ESTree.VariableDeclarator[]; words: ESTree.ObjectExpression; values: Record<string, unknown> };

const pascal = (...words: string[]) => words.map((word) => word.replace(/(^|[-_ ])(\w)/g, (_, __, letter) => letter.toUpperCase())).join('');

function fail(code: string, node: { start: number; type: string }, why = 'not translated'): never {
  const line = code.slice(0, node.start).split('\n').length;
  throw new Error(`line ${line}, ${node.type}: ${why}`);
}

const unwrap = (node: ESTree.Expression): ESTree.Expression =>
  node.type === 'TSAsExpression' || node.type === 'ParenthesizedExpression' || node.type === 'ChainExpression' ? unwrap(node.expression as ESTree.Expression) : node;

async function load(language: string): Promise<File> {
  const path = source(language);
  const code = readFileSync(path, 'utf8');
  const parsed = parseSync(path, code);
  if (parsed.errors.length) throw new Error(`${path}: ${parsed.errors[0].message}`);
  const aliases = new Map<string, ESTree.TSType>();
  const helpers: ESTree.VariableDeclarator[] = [];
  let words: ESTree.ObjectExpression | undefined;
  for (const statement of parsed.program.body) {
    if (statement.type === 'TSTypeAliasDeclaration') aliases.set(statement.id.name, statement.typeAnnotation);
    if (statement.type === 'VariableDeclaration') helpers.push(...statement.declarations);
    if (statement.type === 'ExportNamedDeclaration' && statement.declaration?.type === 'VariableDeclaration') words = statement.declaration.declarations[0].init as ESTree.ObjectExpression;
  }
  if (!words) throw new Error(`${path}: no exported texts`);
  const module = await import(pathToFileURL(path).href);
  return { code, aliases, helpers, words, values: module[language] };
}

function readType(file: File, node: ESTree.TSType, name: string): Type {
  switch (node.type) {
    case 'TSStringKeyword':
      return STR;
    case 'TSNumberKeyword':
      return { kind: 'num' };
    case 'TSBooleanKeyword':
      return { kind: 'bool' };
    case 'TSArrayType':
      return { kind: 'list', of: readType(file, node.elementType, name) };
    case 'TSTypeOperator':
      return readType(file, node.typeAnnotation, name);
    case 'TSTypeLiteral':
      return struct(name, node.members.map((member) => readMember(file, member, name)));
    case 'TSUnionType':
      return readUnion(file, node, name);
    case 'TSTypeReference':
      return readReference(file, node, (node.typeName as ESTree.IdentifierReference).name);
    default:
      return fail(file.code, node);
  }
}

function readReference(file: File, node: ESTree.TSType, name: string): Type {
  const alias = file.aliases.get(name);
  if (alias) return readType(file, alias, name);
  return SHARED[name] ?? fail(file.code, node, `unknown type ${name}`);
}

function readUnion(file: File, node: ESTree.TSUnionType, name: string): Type {
  const some = node.types.filter((type) => type.type !== 'TSNullKeyword' && type.type !== 'TSUndefinedKeyword');
  const literals = some.map((type) => (type.type === 'TSLiteralType' ? String((type.literal as ESTree.StringLiteral).value) : null));
  if (literals.every((literal) => literal !== null)) return choice(...literals);
  if (some.length !== 1 || some.length === node.types.length) return fail(file.code, node);
  return { kind: 'option', of: readType(file, some[0], name) };
}

function readMember(file: File, member: ESTree.TSSignature, owner: string): Field {
  if (member.type !== 'TSPropertySignature' || !member.typeAnnotation) return fail(file.code, member);
  const name = (member.key as ESTree.IdentifierName).name;
  const type = readType(file, member.typeAnnotation.typeAnnotation, pascal(owner, name));
  // a missing boolean reads as false
  return { name, type: member.optional && type.kind !== 'bool' ? { kind: 'option', of: type } : type };
}

/** A parameter with its type; `key` names the structure of one written in place. */
function readParam(file: File, pattern: ESTree.ParamPattern, key: string): Param {
  if (pattern.type === 'AssignmentPattern') {
    // a default value: the Rust caller always says it
    const value = pattern.right as Literal;
    const annotated = (pattern.left as ESTree.BindingIdentifier).typeAnnotation;
    const type: Type = annotated ? readType(file, annotated.typeAnnotation, key) : { kind: typeof value.value === 'boolean' ? 'bool' : 'str' };
    return { pattern: pattern.left as ESTree.ParamPattern, type };
  }
  const typed = pattern as ESTree.BindingIdentifier | ESTree.ObjectPattern;
  if (!typed.typeAnnotation) return fail(file.code, pattern, 'a parameter without a type');
  const name = typed.type === 'Identifier' ? pascal(key, typed.name) : pascal(key);
  const type = readType(file, typed.typeAnnotation.typeAnnotation, name);
  const optional = typed.type === 'Identifier' && typed.optional && type.kind !== 'bool';
  return { pattern, type: optional ? { kind: 'option', of: type } : type };
}

function readGroup(file: File, node: ESTree.ObjectExpression, values: Record<string, unknown>): Entry[] {
  const entries = node.properties.map((property): Entry => {
    if (property.type !== 'Property') return fail(file.code, property);
    const key = property.key.type === 'Identifier' ? property.key.name : String((property.key as ESTree.StringLiteral).value);
    const value = values[key];
    if (typeof value === 'string') return { kind: 'text', key, value };
    const written = unwrap(property.value as ESTree.Expression);
    if (typeof value === 'function') {
      const arrow = written as Arrow;
      return { kind: 'fn', key, arrow, params: arrow.params.map((param) => readParam(file, param, key)) };
    }
    return { kind: 'group', key, entries: readGroup(file, written as ESTree.ObjectExpression, value as Record<string, unknown>) };
  });
  if (entries.length !== Object.keys(values).length) fail(file.code, node, 'keys that are not written out');
  return entries;
}

/** What a parameter is tried with: enough to take every branch of the texts. */
function samples(type: Type): unknown[] {
  switch (type.kind) {
    case 'str':
      return type.choices ?? ['', 'Ada', 'main', 'é “{x}” $1 \\ 𝄞'];
    case 'num':
      return [0, 1, 2, 3, 59, 60, 90, 120, 0.125, 1.5];
    case 'bool':
      return [false, true];
    case 'list': {
      const [a, b = a, c = a] = samples(type.of).slice(1);
      return [[], [a], [a, b], [a, b, c]];
    }
    case 'option':
      return [null, ...samples(type.of)];
    case 'struct':
      return combos(type.fields.map((field) => samples(field.type))).map((values) => Object.fromEntries(type.fields.map((field, at) => [field.name, values[at]])));
  }
}

const MOST = 100;

/** Every mix of the lists, or, past `MOST`, each value at least once and `MOST` other mixes. */
function combos(lists: unknown[][]): unknown[][] {
  const total = lists.reduce((product, list) => product * list.length, 1);
  // the mix of this rank, counted as a number whose digits pick in each list
  const mix = (rank: number) => {
    let rest = rank;
    return lists.map((list) => {
      const value = list[rest % list.length];
      rest = Math.floor(rest / list.length);
      return value;
    });
  };
  if (total <= MOST) return Array.from({ length: total }, (_, rank) => mix(rank));
  const each = Array.from({ length: Math.max(...lists.map((list) => list.length)) }, (_, at) => lists.map((list) => list[at % list.length]));
  // a step that shares no factor with the small sizes of the lists, to spread the mixes
  return [...each, ...Array.from({ length: MOST }, (_, at) => mix((at * 7919 + 104_729) % total))];
}

type Text = { key: string; args: unknown[]; value: string };

/** What one language gives for every key of the reference. */
function texts(entries: Entry[], values: Record<string, unknown>, path: string[]): Text[] {
  return entries.flatMap((entry) => {
    const keys = [...path, entry.key];
    const value = values[entry.key];
    if (entry.kind === 'group') return texts(entry.entries, value as Record<string, unknown>, keys);
    const key = keys.join('.');
    if (entry.kind === 'text') return [{ key, args: [], value: value as string }];
    const text = value as (...args: unknown[]) => string;
    return combos(entry.params.map((param) => samples(param.type))).map((args) => ({ key, args, value: text(...args) }));
  });
}

// ---- From here on: the Rust text of the functions ----

const KEYWORDS = new Set('abstract as async await become box break const continue do dyn else enum extern false final fn for gen if impl in let loop macro match mod move mut override priv pub ref return static struct trait true try type typeof unsafe unsized use virtual where while yield'.split(' '));
const snake = (name: string) => {
  const low = name.replaceAll('-', '_').replaceAll(/([a-z0-9])([A-Z])/g, '$1_$2').toLowerCase();
  // these four cannot be written `r#`
  if (['crate', 'self', 'super', 'Self'].includes(low)) return `${low}_`;
  return KEYWORDS.has(low) ? `r#${low}` : low;
};

/** A Rust string literal; what would not be seen in the file is written by its number. */
const escaped = (text: string) =>
  text.replaceAll(/[\\"]|(?! )[\p{Cc}\p{Cf}\p{Z}]/gu, (char) => {
    const known: Record<string, string> = { '\\': '\\\\', '"': '\\"', '\n': '\\n', '\r': '\\r', '\t': '\\t' };
    return known[char] ?? `\\u{${char.codePointAt(0)?.toString(16)}}`;
  });
const quote = (text: string) => `"${escaped(text)}"`;

/** A piece of a string being built: words as they are, or a Rust expression that gives some. */
type Part = { lit: string } | { code: string };
/** A JavaScript expression once in Rust. A string keeps its pieces, so that nested ones make a single format!. */
type Value =
  | { is: 'str'; parts: Part[]; owned: boolean }
  | { is: 'num' | 'bool'; code: string; literal?: number }
  | { is: 'len'; list: string }
  | { is: 'list'; code: string; of: Type }
  | { is: 'option'; code: string; of: Type }
  | { is: 'struct'; code: string; type: Struct }
  | { is: 'fn'; code: string; params: Param[] };
type Str = Extract<Value, { is: 'str' }>;

const words = (lit: string): Str => ({ is: 'str', parts: [{ lit }], owned: false });
const expression = (code: string, owned: boolean): Str => ({ is: 'str', parts: [{ code }], owned });

/** A value of this type found under this Rust expression. */
function held(type: Type, code: string): Value {
  switch (type.kind) {
    case 'str':
      return expression(code, false);
    case 'num':
    case 'bool':
      return { is: type.kind, code };
    case 'list':
      return { is: 'list', code, of: type.of };
    case 'option':
      return { is: 'option', code, of: type.of };
    case 'struct':
      return { is: 'struct', code, type };
  }
}

function format(parts: Part[]): string {
  const args: string[] = [];
  const pattern = parts.map((part) => {
    if ('lit' in part) return escaped(part.lit).replaceAll(/(?<!\\u)[{}](?![0-9a-f]*\})/g, '$&$&');
    if (/^[a-z_]\w*$/.test(part.code)) return `{${part.code}}`;
    args.push(part.code);
    return '{}';
  });
  const quoted = `"${pattern.join('')}"`;
  return `format!(${[quoted, ...args].join(', ')})`;
}

const literalOf = (value: Str) => (value.parts.every((part) => 'lit' in part) ? value.parts.map((part) => (part as { lit: string }).lit).join('') : null);
const singleCode = (value: Str) => (value.parts.length === 1 && 'code' in value.parts[0] ? value.parts[0].code : null);

/** The string as a `String`. */
function owned(value: Str): string {
  const literal = literalOf(value);
  if (literal !== null) return literal ? `${quote(literal)}.to_owned()` : 'String::new()';
  const code = singleCode(value);
  if (code === null) return format(value.parts);
  return value.owned ? code : `${code}.to_owned()`;
}

/** The string where a `&str` will do. */
function borrowed(value: Str): string {
  const literal = literalOf(value);
  if (literal !== null) return quote(literal);
  const code = singleCode(value);
  if (code === null) return `&${format(value.parts)}`;
  return value.owned ? `&${code}` : code;
}

type Scope = {
  file: File;
  language: string;
  dictionary: Entry[];
  names: Map<string, Value>;
  /** the Rust names read, to leave the other parameters unnamed */
  used: Set<string>;
};

const bind = (scope: Scope, name: string, value: Value): Scope => ({ ...scope, names: new Map(scope.names).set(name, value) });
const refuse = (scope: Scope, node: ESTree.Node | ESTree.Expression, why?: string): never => fail(scope.file.code, node as { start: number; type: string }, why);

function asStr(scope: Scope, node: ESTree.Expression): Str {
  const value = translate(scope, node);
  return value.is === 'str' ? value : refuse(scope, node, `a string was expected, not ${value.is}`);
}

/** The pieces a value adds to a template. */
function pieces(scope: Scope, node: ESTree.Expression): Part[] {
  const value = translate(scope, node);
  if (value.is === 'str') return value.parts;
  if (value.is === 'len') return [{ code: `${value.list}.len()` }];
  if (value.is === 'num' || value.is === 'bool') return [value.literal === undefined ? { code: value.code } : { lit: String(value.literal) }];
  // `number | null` written as it is: JavaScript says "null"
  if (value.is === 'option') return [{ code: `${value.code}.map_or_else(|| "null".to_owned(), |value| value.to_string())` }];
  return refuse(scope, node, `a ${value.is} in a template`);
}

/** Whether JavaScript takes the value for true. */
function truthy(scope: Scope, node: ESTree.Expression): string {
  const value = translate(scope, node);
  switch (value.is) {
    case 'bool':
      return value.code;
    case 'num':
      return `${value.code} != 0.0`;
    case 'len':
      return `!${value.list}.is_empty()`;
    case 'str':
      return `!${borrowed(value).replace(/^&/, '')}.is_empty()`;
    case 'option':
      return value.of.kind === 'str' ? `${value.code}.is_some_and(|text| !text.is_empty())` : `${value.code}.is_some()`;
    default:
      return refuse(scope, node, `a ${value.is} as a condition`);
  }
}

/** The two answers of a condition, brought to one Rust type. */
function either(scope: Scope, node: ESTree.Expression, one: Value, other: Value, write: (one: string, other: string) => string): Value {
  if (one.is === 'str' && other.is === 'str') {
    const plain = (value: Str) => literalOf(value) !== null || (singleCode(value) !== null && !value.owned);
    const give = plain(one) && plain(other) ? borrowed : owned;
    return expression(write(give(one), give(other)), give === owned);
  }
  if ((one.is === 'num' || one.is === 'bool') && one.is === other.is) return { is: one.is, code: write(one.code, other.code) };
  return refuse(scope, node, `answers of two kinds, ${one.is} and ${other.is}`);
}

const branches = (test: string) => (one: string, other: string) => {
  // `else if` needs no braces, unless something follows the chain
  const rest = other.startsWith('if ') && other.endsWith('}') ? other : `{ ${other} }`;
  return `if ${test} { ${one} } else ${rest}`;
};

/** The name `x` of the first `x?.` of a condition. */
function optionalRoot(node: unknown): string | null {
  if (!node || typeof node !== 'object') return null;
  const member = node as ESTree.MemberExpression;
  if (member.type === 'MemberExpression' && member.optional && member.object.type === 'Identifier') return member.object.name;
  for (const child of Object.values(node)) {
    const found = optionalRoot(child);
    if (found) return found;
  }
  return null;
}

const isNull = (node: ESTree.Expression) => node.type === 'Literal' && node.value === null;

/** `x === null ? …`: the name of x, when it may be null. */
function comparedToNull(scope: Scope, test: ESTree.Expression): string | null {
  if (test.type !== 'BinaryExpression' || test.operator !== '===' || !isNull(test.right) || test.left.type !== 'Identifier') return null;
  return scope.names.get(test.left.name)?.is === 'option' ? test.left.name : null;
}

/** An option taken apart: `match` with the value named in the answer that has it. */
function match(scope: Scope, node: ESTree.ConditionalExpression, name: string): Value {
  const option = scope.names.get(name);
  if (option?.is !== 'option') return refuse(scope, node, `${name} is not optional`);
  scope.used.add(option.code);
  const inside = bind(scope, name, held(option.of, name));
  const test = unwrap(node.test);
  if (test.type === 'BinaryExpression') {
    const [none, some] = [translate(scope, node.consequent), translate(inside, node.alternate)];
    return either(scope, node, none, some, (one, other) => `match ${option.code} { None => ${one}, Some(${name}) => ${other} }`);
  }
  // `x ? …` or `x?.field ? …`: there is one, and what is asked of it is true
  const asked = test.type === 'Identifier' ? truthy(bind(scope, name, held(option.of, name)), test) : truthy(inside, test);
  const [some, none] = [translate(inside, node.consequent), translate(scope, node.alternate)];
  return either(scope, node, some, none, (one, other) => `match ${option.code}.filter(|${name}| ${asked}) { Some(${name}) => ${one}, None => ${other} }`);
}

function conditional(scope: Scope, node: ESTree.ConditionalExpression): Value {
  const test = unwrap(node.test);
  const name = comparedToNull(scope, test) ?? optionalRoot(node.test) ?? (test.type === 'Identifier' && scope.names.get(test.name)?.is === 'option' ? test.name : null);
  if (name) return match(scope, node, name);
  const [one, other] = [translate(scope, node.consequent), translate(scope, node.alternate)];
  return either(scope, node, one, other, branches(truthy(scope, node.test)));
}

/** `a || b`: a when JavaScript takes it for true, else b. */
function orElse(scope: Scope, node: ESTree.LogicalExpression): Value {
  const left = translate(scope, node.left);
  if (left.is === 'bool') return { is: 'bool', code: `${left.code} || ${truthy(scope, node.right)}` };
  if (left.is !== 'option') return refuse(scope, node, `a ${left.is} before ||`);
  const otherwise = borrowed(asStr(scope, node.right));
  return expression(`${left.code}.filter(|text| !text.is_empty()).unwrap_or(${otherwise})`, false);
}

/** `a && b`: a condition, or the string b when a holds. */
function andThen(scope: Scope, node: ESTree.LogicalExpression): Value {
  const left = translate(scope, node.left);
  if (left.is === 'option' && node.left.type === 'Identifier') {
    scope.used.add(left.code);
    const right = owned(asStr(bind(scope, node.left.name, held(left.of, left.code)), node.right));
    return expression(`${left.code}.map_or_else(String::new, |${left.code}| ${right})`, true);
  }
  const right = translate(scope, node.right);
  const test = truthy(scope, node.left);
  if (right.is === 'bool') return { is: 'bool', code: `${test} && ${right.code}` };
  return either(scope, node, right, words(''), branches(test));
}

function logical(scope: Scope, node: ESTree.LogicalExpression): Value {
  if (node.operator === '||') {
    const left = translate(scope, node.left);
    if (left.is !== 'str') return orElse(scope, node);
    // the empty string is the false one: ask that way round
    const test = `${borrowed(left).replace(/^&/, '')}.is_empty()`;
    return either(scope, node, asStr(scope, node.right), left, branches(test));
  }
  if (node.operator === '&&') return andThen(scope, node);
  return refuse(scope, node);
}

const RUST_OPERATORS: Record<string, string> = { '===': '==', '!==': '!=', '<': '<', '>': '>', '<=': '<=', '>=': '>=', '%': '%', '/': '/', '*': '*', '-': '-' };
const ARITHMETIC = new Set(['%', '/', '*', '-']);

/** A side of a comparison, `against` the other one: `.length` is a whole number. */
function operand(scope: Scope, value: Value, node: ESTree.Expression, against: Value): string {
  if (value.is === 'str') return borrowed(value);
  if (value.is === 'len') return `${value.list}.len()`;
  if (value.is === 'num') return against.is === 'len' && value.literal !== undefined ? String(value.literal) : value.code;
  if (value.is === 'bool') return value.code;
  return refuse(scope, node, `a ${value.is} compared`);
}

function binary(scope: Scope, node: ESTree.BinaryExpression): Value {
  const [left, right] = [translate(scope, node.left as ESTree.Expression), translate(scope, node.right)];
  if (node.operator === '+') return { is: 'str', parts: [...pieces(scope, node.left as ESTree.Expression), ...pieces(scope, node.right)], owned: true };
  const operator = RUST_OPERATORS[node.operator] ?? refuse(scope, node, node.operator);
  if (isNull(node.right) && left.is === 'option') return { is: 'bool', code: `${left.code}.${operator === '==' ? 'is_none' : 'is_some'}()` };
  if (left.is === 'len' && right.is === 'num' && right.literal === 0) return { is: 'bool', code: `${operator === '==' ? '' : '!'}${left.list}.is_empty()` };
  const code = `${operand(scope, left, node, right)} ${operator} ${operand(scope, right, node, left)}`;
  return { is: ARITHMETIC.has(node.operator) ? 'num' : 'bool', code };
}

/** `fr.prompt.secrets`: a text of the dictionary, named from inside it. */
function reference(scope: Scope, node: ESTree.MemberExpression): Value | null {
  const path: string[] = [];
  let at: ESTree.Expression = node;
  while (at.type === 'MemberExpression' && !at.computed) {
    path.unshift((at.property as ESTree.IdentifierName).name);
    at = at.object;
  }
  if (at.type !== 'Identifier' || at.name !== scope.language) return null;
  let entries = scope.dictionary;
  for (const key of path.slice(0, -1)) entries = (entries.find((entry) => entry.key === key) as Extract<Entry, { kind: 'group' }>).entries;
  const found = entries.find((entry) => entry.key === path.at(-1));
  const code = `${scope.language.toUpperCase()}.${path.map(snake).join('.')}`;
  if (found?.kind === 'text') return expression(code, false);
  if (found?.kind === 'fn') return { is: 'fn', code: `(${code})`, params: found.params };
  return { is: 'struct', code, type: struct(pascal(...path), []) };
}

function computed(scope: Scope, node: ESTree.MemberExpression): Value {
  const object = translate(scope, node.object);
  // `fr.forges.names[forge]`
  if (object.is === 'struct') {
    const key = borrowed(asStr(scope, node.property as ESTree.Expression));
    return expression(`${object.code}.get(${key}).unwrap_or(${key})`, false);
  }
  const index = node.property as ESTree.NumericLiteral;
  if (object.is === 'list' && index.value === 0) return expression(`${object.code}.first().map_or("", String::as_str)`, false);
  return refuse(scope, node);
}

function member(scope: Scope, node: ESTree.MemberExpression): Value {
  if (node.computed) return computed(scope, node);
  const found = reference(scope, node);
  if (found) return found;
  const object = translate(scope, node.object);
  const name = (node.property as ESTree.IdentifierName).name;
  if (name === 'length' && object.is === 'list') return { is: 'len', list: object.code };
  if (object.is !== 'struct') return refuse(scope, node, `.${name} of a ${object.is}`);
  const field = object.type.fields.find((each) => each.name === name) ?? refuse(scope, node, `no field ${name}`);
  return held(field.type, `${object.code}.${snake(name)}`);
}

/** The arguments of a call to a text or a helper, as its Rust signature takes them. */
function passed(scope: Scope, node: ESTree.CallExpression, params: Param[]): string {
  return node.arguments
    .map((argument, at) => {
      const value = translate(scope, argument as ESTree.Expression);
      if (value.is === 'str' && params[at].type.kind === 'str') return borrowed(value);
      return 'code' in value ? value.code : refuse(scope, argument as ESTree.Expression, `a ${value.is} passed`);
    })
    .join(', ');
}

/** `list.map((each) => …)` and `list.map(({ a, b }) => …)`. */
function mapped(scope: Scope, list: Extract<Value, { is: 'list' }>, arrow: Arrow): Value {
  const param = arrow.params[0];
  let inside = scope;
  let pattern: string;
  if (param.type === 'Identifier') {
    pattern = snake(param.name);
    inside = bind(scope, param.name, held(list.of, pattern));
  } else {
    const type = list.of as Struct;
    const names = type.fields.map((field) => field.name);
    for (const name of names) inside = bind(inside, name, held(STR, snake(name)));
    pattern = `${type.name} { ${names.map(snake).join(', ')} }`;
  }
  const body = owned(asStr(inside, arrow.body as ESTree.Expression));
  return { is: 'list', code: `${list.code}.iter().map(|${pattern}| ${body}).collect::<Vec<_>>()`, of: STR };
}

function joined(scope: Scope, list: Extract<Value, { is: 'list' }>, separator: ESTree.Expression): Value {
  const items = list.of.kind === 'num' ? `${list.code}.iter().map(f64::to_string).collect::<Vec<_>>()` : list.code;
  return expression(`${items}.join(${borrowed(asStr(scope, separator))})`, true);
}

const METHODS: Record<string, (scope: Scope, object: Value, node: ESTree.CallExpression) => Value | null> = {
  join: (scope, object, node) => (object.is === 'list' ? joined(scope, object, node.arguments[0] as ESTree.Expression) : null),
  map: (scope, object, node) => (object.is === 'list' ? mapped(scope, object, node.arguments[0] as Arrow) : null),
  // .filter(Boolean)
  filter: (_, object) => (object.is === 'list' ? { ...object, code: `${object.code}.into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>()` } : null),
  // .slice(0, -1)
  slice: (_, object) => (object.is === 'list' ? { ...object, code: `${object.code}[..${object.code}.len().saturating_sub(1)]` } : null),
  // .at(-1)
  at: (_, object) => (object.is === 'list' ? expression(`${object.code}.last().map_or("", String::as_str)`, false) : null),
  toFixed: (_, object) => (object.is === 'num' ? expression(`super::to_fixed2(${object.code})`, true) : null),
};

function call(scope: Scope, node: ESTree.CallExpression): Value {
  const callee = unwrap(node.callee);
  if (callee.type === 'MemberExpression' && !callee.computed) {
    const method = (callee.property as ESTree.IdentifierName).name;
    if (Object.hasOwn(METHODS, method)) {
      const result = METHODS[method](scope, translate(scope, callee.object), node);
      if (result) return result;
    }
  }
  const called = translate(scope, callee);
  if (called.is !== 'fn') return refuse(scope, node, 'a call this script does not know');
  return expression(`${called.code}(${passed(scope, node, called.params)})`, true);
}

function identifier(scope: Scope, node: ESTree.IdentifierReference): Value {
  const value = scope.names.get(node.name) ?? refuse(scope, node, `unknown name ${node.name}`);
  let code: string | null = null;
  if (value.is === 'str') code = singleCode(value);
  else if ('code' in value) code = value.code;
  if (code) scope.used.add(code.split('.')[0]);
  return value;
}

function literal(scope: Scope, node: Literal): Value {
  if (typeof node.value === 'string') return words(node.value);
  if (typeof node.value === 'number') return { is: 'num', code: Number.isInteger(node.value) ? `${node.value}.0` : String(node.value), literal: node.value };
  return refuse(scope, node);
}

function template(scope: Scope, node: ESTree.TemplateLiteral): Value {
  const parts = node.quasis.flatMap((quasi, at): Part[] => {
    const text: Part[] = quasi.value.cooked ? [{ lit: quasi.value.cooked }] : [];
    return at < node.expressions.length ? [...text, ...pieces(scope, node.expressions[at])] : text;
  });
  return { is: 'str', parts, owned: true };
}

function array(scope: Scope, node: ESTree.ArrayExpression): Value {
  const items = node.elements.map((element) => owned(asStr(scope, element as ESTree.Expression)));
  return { is: 'list', code: `[${items.join(', ')}]`, of: STR };
}

function translate(scope: Scope, node: ESTree.Expression): Value {
  const bare = unwrap(node);
  switch (bare.type) {
    case 'Literal':
      return literal(scope, bare as Literal);
    case 'TemplateLiteral':
      return template(scope, bare);
    case 'Identifier':
      return identifier(scope, bare);
    case 'ConditionalExpression':
      return conditional(scope, bare);
    case 'LogicalExpression':
      return logical(scope, bare);
    case 'BinaryExpression':
      return binary(scope, bare as ESTree.BinaryExpression);
    case 'MemberExpression':
      return member(scope, bare);
    case 'CallExpression':
      return call(scope, bare);
    case 'ArrayExpression':
      return array(scope, bare);
    case 'UnaryExpression':
      return bare.operator === '!' ? { is: 'bool', code: `!${truthy(scope, bare.argument)}`.replace(/^!!/, '') } : refuse(scope, bare, bare.operator);
    default:
      return refuse(scope, bare);
  }
}

/** The body of a function, its constants first, as a `String`. */
function body(scope: Scope, arrow: Arrow): string {
  if (arrow.body.type !== 'BlockStatement') return owned(asStr(scope, arrow.body));
  let inside = scope;
  const lines = arrow.body.body.map((statement) => {
    if (statement.type === 'ReturnStatement') return owned(asStr(inside, statement.argument as ESTree.Expression));
    if (statement.type !== 'VariableDeclaration') return refuse(scope, statement);
    const { id, init } = statement.declarations[0];
    const name = (id as ESTree.BindingIdentifier).name;
    const value = asStr(inside, init as ESTree.Expression);
    const code = singleCode(value) ?? (literalOf(value) === null ? format(value.parts) : quote(literalOf(value) as string));
    inside = bind(inside, name, expression(snake(name), value.owned && literalOf(value) === null));
    return `let ${snake(name)} = ${code};`;
  });
  return `{ ${lines.join(' ')} }`;
}

/** The names a function gives its parameters, and the Rust pattern that names them once the body is known. */
function parameters(scope: Scope, arrow: Arrow, params: Param[]): { inside: Scope; patterns: () => string[] } {
  let inside: Scope = { ...scope, used: new Set() };
  const patterns = params.map((param, at) => {
    const written = arrow.params[at];
    // TypeScript lets a language leave out the parameters it does not read
    if (!written) return () => '_';
    const pattern = written.type === 'AssignmentPattern' ? written.left : written;
    if (pattern.type === 'Identifier') {
      const name = snake(pattern.name);
      inside = bind(inside, pattern.name, held(param.type, name));
      return () => (inside.used.has(name) ? name : '_');
    }
    const type = param.type as Struct;
    const taken = (pattern as ESTree.ObjectPattern).properties.map((property) => ((property as ESTree.BindingProperty).key as ESTree.IdentifierName).name);
    for (const name of taken) inside = bind(inside, name, held((type.fields.find((field) => field.name === name) as Field).type, snake(name)));
    return () => {
      const named = taken.map(snake).filter((name) => inside.used.has(name));
      if (!named.length) return '_';
      return `${type.name} { ${[...named, ...(named.length < type.fields.length ? ['..'] : [])].join(', ')} }`;
    };
  });
  // the scopes made later share the set of the names read
  return { inside, patterns: () => patterns.map((pattern) => pattern()) };
}

function closure(scope: Scope, arrow: Arrow, params: Param[]): string {
  const { inside, patterns } = parameters(scope, arrow, params);
  const code = body(inside, arrow);
  return `|${patterns().join(', ')}| ${code}`;
}

const rustType = (type: Type, life: string): string => {
  switch (type.kind) {
    case 'str':
      return `&${life}str`;
    case 'num':
      return 'f64';
    case 'bool':
      return 'bool';
    case 'list':
      return `&${life}[${type.of.kind === 'str' ? 'String' : rustType(type.of, life)}]`;
    case 'option':
      return `Option<${rustType(type.of, life)}>`;
    case 'struct':
      return `${type.name}<${life.trim() || "'_"}>`;
  }
};

/** A group of texts whose keys are all plain: the old server looks some of them up by a key it holds. */
const plain = (entries: Entry[]) => entries.every((entry) => entry.kind === 'text');

function getter(name: string, entries: Entry[]): string {
  const known = entries.map((entry) => `${quote(entry.key)} => Some(self.${snake(entry.key)}),`).join('\n');
  return `impl ${name} {
/// The text under the key the old server reads it with.
pub fn get(&self, key: &str) -> Option<&'static str> {
match key {
${known}
_ => None,
}
}
}`;
}

/** The structures of the groups, outermost first. */
function shapes(name: string, entries: Entry[], path: string[]): string[] {
  const fields = entries.map((entry) => {
    if (entry.kind === 'text') return `pub ${snake(entry.key)}: &'static str,`;
    if (entry.kind === 'group') return `pub ${snake(entry.key)}: ${pascal(...path, entry.key)},`;
    return `pub ${snake(entry.key)}: fn(${entry.params.map((param) => rustType(param.type, '')).join(', ')}) -> String,`;
  });
  const get = plain(entries) ? [getter(name, entries)] : [];
  const below = entries.flatMap((entry) => (entry.kind === 'group' ? shapes(pascal(...path, entry.key), entry.entries, [...path, entry.key]) : []));
  return [`pub struct ${name} {\n${fields.join('\n')}\n}`, ...get, ...below];
}

/** The structures the parameters need, each once. */
function argumentShapes(entries: Entry[], found = new Map<string, Struct>()): Map<string, Struct> {
  const visit = (type: Type) => {
    if (type.kind === 'list' || type.kind === 'option') visit(type.of);
    if (type.kind !== 'struct') return;
    const known = found.get(type.name);
    if (known && JSON.stringify(known) !== JSON.stringify(type)) throw new Error(`two structures are named ${type.name}`);
    found.set(type.name, type);
    for (const field of type.fields) visit(field.type);
  };
  for (const entry of entries) {
    if (entry.kind === 'group') argumentShapes(entry.entries, found);
    if (entry.kind === 'fn') for (const param of entry.params) visit(param.type);
  }
  return found;
}

function argumentShape(type: Struct): string {
  const fields = type.fields.map((field) => `pub ${snake(field.name)}: ${rustType(field.type, "'a ")},`).join('\n');
  return `#[derive(Clone, Copy, Debug)]\npub struct ${type.name}<'a> {\n${fields}\n}`;
}

/** The texts of one language, filling the structures. */
function filled(name: string, entries: Entry[], node: ESTree.ObjectExpression, values: Record<string, unknown>, path: string[], scope: Scope): string {
  const written = new Map(node.properties.map((property) => {
    const { key, value } = property as ESTree.ObjectProperty;
    return [key.type === 'Identifier' ? key.name : String((key as ESTree.StringLiteral).value), unwrap(value as ESTree.Expression)];
  }));
  // the keys of this language: one the reference has and it lacks, or the other way, does not compile
  const fields = [...written].map(([key, value]) => {
    const entry = entries.find((each) => each.key === key);
    const own = values[key];
    if (typeof own === 'string') return `${snake(key)}: ${quote(own)},`;
    if (entry?.kind === 'fn') return `${snake(key)}: ${closure(scope, value as Arrow, entry.params)},`;
    if (entry?.kind !== 'group') return refuse(scope, value, `${[...path, key].join('.')} is not in the reference`);
    return `${snake(key)}: ${filled(pascal(...path, key), entry.entries, value as ESTree.ObjectExpression, own as Record<string, unknown>, [...path, key], scope)},`;
  });
  return `${name} {\n${fields.join('\n')}\n}`;
}

/** The constants and functions a file keeps beside its texts. */
function helpers(scope: Scope): { scope: Scope; code: string[] } {
  let inside = scope;
  const code = scope.file.helpers.map((helper) => {
    const name = (helper.id as ESTree.BindingIdentifier).name;
    const init = helper.init as ESTree.Expression;
    if (init.type !== 'ArrowFunctionExpression') {
      const value = asStr(inside, init);
      const constant = snake(name).toUpperCase();
      inside = bind(inside, name, expression(constant, false));
      return `const ${constant}: &str = ${quote(literalOf(value) ?? refuse(scope, init, 'a constant that is not plain words'))};`;
    }
    const params = init.params.map((param) => readParam(scope.file, param, name));
    const { inside: within, patterns } = parameters(inside, init, params);
    const given = body(within, init);
    const signature = patterns().map((pattern, at) => `${pattern}: ${rustType(params[at].type, '')}`);
    inside = bind(inside, name, { is: 'fn', code: snake(name), params });
    return `fn ${snake(name)}(${signature.join(', ')}) -> String {\n${given}\n}`;
  });
  return { scope: inside, code };
}

const HEADER = '// Written by scripts/convert-server-words.ts from server/i18n/: change the texts there and run it again.';

function languageFile(language: string, file: File, entries: Entry[]): string {
  const { scope, code } = helpers({ file, language, dictionary: entries, names: new Map(), used: new Set() });
  const texts = filled('ServerDictionary', entries, file.words, file.values, [], scope);
  return [`${HEADER}\n\nuse super::words::*;`, ...code, `pub static ${language.toUpperCase()}: ServerDictionary = ${texts};`].join('\n\n');
}

/** The Rust expression that reads an argument of this type back from the JSON of `--values`, given by reference. */
function decoded(type: Type, json: string): string {
  const inside = json.replace(/^&/, '');
  switch (type.kind) {
    case 'str':
      return `string(${json})`;
    case 'num':
      return `number(${json})`;
    case 'bool':
      return `flag(${json})`;
    case 'list':
      if (type.of.kind === 'str') return `strings(${json})`;
      return `items(${json}).iter().map(${itemDecoder(type.of)}).collect::<Vec<_>>().leak()`;
    case 'option':
      return `(!${inside}.is_null()).then(|| ${decoded(type.of, json)})`;
    case 'struct': {
      const fields = type.fields.map((field) => {
        const at = `&${inside}[${quote(field.name)}]`;
        return `${snake(field.name)}: ${decoded(field.type, at)}`;
      });
      return `${type.name} { ${fields.join(', ')} }`;
    }
  }
}

function itemDecoder(type: Type): string {
  if (type.kind === 'num') return 'number';
  return `|item| ${decoded(type, 'item')}`;
}

function arms(entries: Entry[], path: string[]): [string, string][] {
  return entries.flatMap((entry): [string, string][] => {
    const keys = [...path, entry.key];
    if (entry.kind === 'group') return arms(entry.entries, keys);
    const group = `words.${path.map(snake).join('.')}`;
    const key = keys.join('.');
    const field = `${group}.${snake(entry.key)}`;
    if (entry.kind === 'text') return [[key, plain(entries) ? `${group}.get(${quote(entry.key)})?.to_owned()` : `${field}.to_owned()`]];
    const args = entry.params.map((param, at) => decoded(param.type, `&args[${at}]`)).join(', ');
    return [[key, `(${field})(${args})`]];
  });
}

const DECODERS = `fn string(json: &Value) -> &str {
    json.as_str().expect("a string")
}

fn number(json: &Value) -> f64 {
    json.as_f64().expect("a number")
}

fn flag(json: &Value) -> bool {
    json.as_bool().expect("a boolean")
}

fn items(json: &Value) -> &[Value] {
    json.as_array().expect("a list")
}

/// Kept until the test ends: the structures borrow their lists.
fn strings(json: &Value) -> &'static [String] {
    items(json).iter().map(|item| string(item).to_owned()).collect::<Vec<_>>().leak()
}`;

function compareFile(entries: Entry[]): string {
  const all = arms(entries, []);
  const keys = all.map(([key]) => `${quote(key)},`).join('\n');
  const matched = all.map(([key, code]) => `${quote(key)} => ${code},`).join('\n');
  return [
    `${HEADER}\n//! Gives any text by its key, for the test that compares them all with Node.\n\nuse serde_json::Value;\n\nuse super::words::*;`,
    DECODERS,
    `pub const KEYS: [&str; ${all.length}] = [\n${keys}\n];`,
    `pub fn text(words: &ServerDictionary, key: &str, args: &Value) -> Option<String> {\nSome(match key {\n${matched}\n_ => return None,\n})\n}`,
  ].join('\n\n');
}

function wordsFile(entries: Entry[]): string {
  const given = [...argumentShapes(entries).values()].map(argumentShape);
  return [`${HEADER}\n//! The shape of the texts, which fr.rs and en.rs both fill: a key one of them lacks does not compile.`, ...given, ...shapes('ServerDictionary', entries, [])].join('\n\n');
}

function write() {
  const out = (name: string) => fileURLToPath(new URL(`../server-rs/src/i18n/${name}.rs`, import.meta.url));
  const made: [string, string][] = [
    ['words', wordsFile(dictionary)],
    ...LANGUAGES.map((language): [string, string] => [language, languageFile(language, files[language], dictionary)]),
    ['compare', compareFile(dictionary)],
  ];
  for (const [name, code] of made) writeFileSync(out(name), `${code}\n`);
  // RUSTFMT: the variable cargo reads too, to name another one than the first of the PATH
  execFileSync(process.env.RUSTFMT || 'rustfmt', ['--edition', '2024', ...made.map(([name]) => out(name))], { stdio: 'inherit' });
}

const files = Object.fromEntries(await Promise.all(LANGUAGES.map(async (language) => [language, await load(language)] as const)));
const dictionary = readGroup(files.fr, files.fr.words, files.fr.values);

if (process.argv.includes('--values')) {
  const all = Object.fromEntries(LANGUAGES.map((language) => [language, texts(dictionary, files[language].values, [])]));
  process.stdout.write(JSON.stringify(all));
} else write();
