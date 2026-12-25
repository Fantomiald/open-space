// Writes the native window's words (native/core/src/words/) from src/i18n/, the page's, which stay the only source.
// While native/main-ahead.txt is there, they are main's src/i18n/ (see ahead.ts), and the words of KEPT this branch's.
//
//   node native/tools/convert-words.ts            writes fr.rs, en.rs, words.rs and compare.rs
//   node native/tools/convert-words.ts --check    fails when they are behind src/i18n
//   node native/tools/convert-words.ts --values   prints what every text gives, for the Rust test that compares them
//
// A plain text is copied as Node reads it, once for each system that words it differently; a text with parameters is
// translated from its source into a function. What the translation does not know is written by hand in BY_HAND, or
// refused with its line, rather than guessed.

import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { type ESTree, parseSync } from 'vite';
import { ahead } from './ahead.ts';

/** This branch: its page, and the files written here. */
const ROOT = new URL('../../', import.meta.url);
/** The page the words are read from. */
const PAGE = pathToFileURL(`${ahead()}/`);
/**
 * The words main took away that screens not carried over yet still use, read from this branch's page. The change that
 * carries a screen over takes its words off.
 */
const KEPT = [
  'session.detail.changesTitle',
  'session.feed.filesTab',
  'session.feed.browserTab',
  'session.feed.pagesTab',
  'session.feed.flowTab',
  'session.pages.wrongLink',
  'settings.devices.step1',
  'settings.devices.step2',
  'settings.devices.waiting',
  'settings.devices.add',
  'settings.devices.addComputer',
  'settings.devices.compareComputer',
  'settings.devices.linkingComputer',
  'settings.devices.kinds',
  'settings.devices.missingStep',
  'settings.devices.hideLink',
  'settings.devices.orOpenLink',
  'settings.devices.compare',
  'settings.devices.linking',
  'settings.devices.columns',
  'settings.devices.emptyTitle',
  'settings.devices.empty',
  'settings.machines.add',
  'settings.machines.link',
  'settings.machines.cancel',
  'settings.machines.save',
  'settings.prefs.sections.machines',
  'settings.prefs.keywords.machines',
  'settings.prefs.intros.machines',
  'mods.heading',
  'mods.open',
  'mods.draft',
  'mods.openTitle',
  'mods.newPlaceholder',
  'mods.newHint',
  'mods.settingsView.back',
  'mods.settingsView.buttonRunAny',
  'mods.settingsView.buttonRunNone',
  'showcase.whatsNew.releases.2.7',
  'focus.panelOpen',
  'focus.tabs.thread',
  'focus.tabs.agents',
  'focus.agentsOpen',
  'focus.pullRequestOpen',
  'focus.reviews',
  'computer.noApp',
  'computer.resume',
  'computer.card.title',
  'computer.card.means',
  'computer.card.meansOnce',
  'computer.card.reasons.unidentified',
];
const LANGUAGES = ['fr', 'en'] as const;
/** The words of the pages a phone opens, which the app keeps apart from the rest. */
const APART = ['link', 'offline'];
/** What `navigator.platform` says on each system Atrium runs on, in the order the values are read in. */
const SYSTEMS = ['MacIntel', 'Win32', 'Linux x86_64'];

/** The types a parameter of a text has, as far as these files need. */
type Type = { kind: 'str' | 'num' | 'bool' } | { kind: 'list' | 'option'; of: Type } | { kind: 'record'; fields: string[]; types: Type[] };

type Arrow = ESTree.ArrowFunctionExpression;
type Literal = ESTree.StringLiteral | ESTree.NumericLiteral | ESTree.BooleanLiteral;
type Item = string | Record<string, string>;
type Entry =
  | { kind: 'text'; key: string }
  /** `fields` for a list of objects, none for a list of texts */
  | { kind: 'list'; key: string; fields: string[] | null }
  /** `many` for the few that give a list of texts */
  | { kind: 'fn'; key: string; params: Type[]; many: boolean }
  | { kind: 'group'; key: string; entries: Entry[] };

/** One area of one language (`fr/common.ts`): its source, and what it declares. */
type Module = { path: string; code: string; helpers: ESTree.VariableDeclarator[]; words: ESTree.ObjectExpression };
type Values = Record<string, unknown>;
type Language = { name: string; modules: Record<string, Module>; values: Values };

// a key may be any text (`opus[1m]`, `System prompt`): its letters and digits make the Rust name
const parts = (name: string) => name.split(/[^A-Za-z0-9]+/).filter(Boolean);
const pascal = (...names: string[]) => names.flatMap(parts).map((part) => part[0].toUpperCase() + part.slice(1)).join('');

function fail(module: Module, node: { start: number; type: string }, why = 'not translated'): never {
  const line = module.code.slice(0, node.start).split('\n').length;
  throw new Error(`${module.path}:${line}: ${why} (${node.type})`);
}

const unwrap = (node: ESTree.Expression): ESTree.Expression =>
  node.type === 'TSAsExpression' || node.type === 'ParenthesizedExpression' ? unwrap(node.expression as ESTree.Expression) : node;

// ---- Reading the page's words ----

const load = async (page: URL, path: string) => await import(new URL(path, page).href);

function parse(page: URL, language: string, area: string): Module {
  const path = `src/i18n/${language}/${area}.ts`;
  const code = readFileSync(new URL(path, page), 'utf8');
  const parsed = parseSync(path, code);
  if (parsed.errors.length) throw new Error(`${path}: ${parsed.errors[0].message}`);
  const helpers: ESTree.VariableDeclarator[] = [];
  let words: ESTree.ObjectExpression | undefined;
  for (const statement of parsed.program.body) {
    if (statement.type === 'VariableDeclaration') helpers.push(...statement.declarations);
    if (statement.type === 'ExportNamedDeclaration' && statement.declaration?.type === 'VariableDeclaration') words = statement.declaration.declarations[0].init as ESTree.ObjectExpression;
  }
  if (!words) throw new Error(`${path}: no exported texts`);
  return { path, code, helpers, words };
}

async function read(page: URL, name: string): Promise<Language> {
  // first: the areas take `plural` from it, and it takes them all
  await load(page, 'src/i18n/index.ts');
  const values: Values = { ...(await load(page, `src/i18n/${name}/index.ts`))[name] };
  for (const area of APART) values[area] = (await load(page, `src/i18n/${name}/${area}.ts`))[area];
  return { name, values, modules: Object.fromEntries(Object.keys(values).map((area) => [area, parse(page, name, area)])) };
}

/** The file each kept text is written in, under what it is written as. */
const keptFrom = new WeakMap<ESTree.Expression, Module>();

/** Puts a word this branch's page has, and the one read does not, beside the others. */
function keep(dotted: string, language: Language, branch: Language) {
  const [area, ...keys] = dotted.split('.');
  const module = branch.modules[area];
  let [values, node] = [language.values[area] as Values, language.modules[area].words];
  let [ours, theirs] = [branch.values[area] as Values, module.words];
  let rest = keys.join('.');
  while (rest) {
    // a key may have a dot of its own (a version of the releases)
    const whole = theirs.properties.some((each) => each.type === 'Property' && keyOf(each) === rest);
    const key = whole ? rest : rest.split('.')[0];
    rest = rest.slice(key.length + 1);
    const property = theirs.properties.find((each): each is ESTree.ObjectProperty => each.type === 'Property' && keyOf(each) === key);
    if (!property) throw new Error(`${dotted} is in no ${language.name} page: take it off KEPT`);
    const value = unwrap(property.value as ESTree.Expression);
    if (!(key in values)) {
      values[key] = ours[key];
      node.properties.push(property);
      keptFrom.set(value, module);
      return;
    }
    const there = written(language.modules[area], node).get(key) as ESTree.ObjectExpression;
    [values, node, ours, theirs] = [values[key] as Values, there, ours[key] as Values, value as ESTree.ObjectExpression];
  }
  throw new Error(`${dotted} is main's: take it off KEPT`);
}

/** The plain texts of both languages as this system words them: the script runs itself once for each. */
function plainOn(system: string): Record<string, Values> {
  const script = fileURLToPath(import.meta.url);
  return JSON.parse(execFileSync(process.execPath, [script, '--plain', system], { encoding: 'utf8', maxBuffer: 1 << 26 }));
}

function readType(module: Module, node: ESTree.TSType): Type {
  switch (node.type) {
    case 'TSStringKeyword':
      return { kind: 'str' };
    case 'TSNumberKeyword':
      return { kind: 'num' };
    case 'TSBooleanKeyword':
      return { kind: 'bool' };
    case 'TSArrayType':
      return { kind: 'list', of: readType(module, node.elementType) };
    case 'TSTypeLiteral': {
      const members = node.members.map((each) => each as ESTree.TSPropertySignature);
      return {
        kind: 'record',
        fields: members.map((each) => (each.key as ESTree.IdentifierName).name),
        types: members.map((each) => readType(module, (each.typeAnnotation as ESTree.TSTypeAnnotation).typeAnnotation)),
      };
    }
    case 'TSTypeOperator':
      return readType(module, node.typeAnnotation);
    case 'TSUnionType': {
      const some = node.types.filter((type) => type.type !== 'TSNullKeyword' && type.type !== 'TSUndefinedKeyword');
      if (some.length !== 1 || some.length === node.types.length) return fail(module, node);
      return { kind: 'option', of: readType(module, some[0]) };
    }
    default:
      return fail(module, node);
  }
}

function readParam(module: Module, pattern: ESTree.ParamPattern): Type {
  // `idle = false`: the Rust caller always says it
  if (pattern.type === 'AssignmentPattern') return { kind: typeof (pattern.right as Literal).value === 'boolean' ? 'bool' : 'str' };
  const typed = pattern as ESTree.BindingIdentifier;
  if (typed.type !== 'Identifier' || !typed.typeAnnotation) return fail(module, pattern, 'a parameter this script does not know');
  const type = readType(module, typed.typeAnnotation.typeAnnotation);
  // a missing boolean reads as false
  return typed.optional && type.kind !== 'bool' ? { kind: 'option', of: type } : type;
}

const keyOf = (property: ESTree.ObjectProperty) =>
  property.key.type === 'Identifier' ? property.key.name : String((property.key as ESTree.StringLiteral).value);

/** The values written under each key of an object; a key written alone names a constant of the file. */
function written(module: Module, node: ESTree.ObjectExpression): Map<string, ESTree.Expression> {
  return new Map(node.properties.map((property) => {
    if (property.type !== 'Property') return fail(module, property);
    return [keyOf(property), unwrap(property.value as ESTree.Expression)];
  }));
}

function listEntry(module: Module, key: string, node: ESTree.Expression, value: Item[]): Entry {
  const fields = typeof value[0] === 'object' ? Object.keys(value[0]) : null;
  const same = (item: Item) => (fields ? Object.keys(item).join() === fields.join() : typeof item === 'string');
  if (!value.every(same)) return fail(module, node, 'a list of different things');
  return { kind: 'list', key, fields };
}

/** The shape of the reference: what every language must have. */
function readGroup(module: Module, node: ESTree.ObjectExpression, values: Values): Entry[] {
  const nodes = written(module, node);
  return Object.entries(values).map(([key, value]): Entry => {
    const source = nodes.get(key) ?? fail(module, node, `${key} is not written out`);
    if (typeof value === 'string') return { kind: 'text', key };
    if (Array.isArray(value)) return listEntry(module, key, source, value);
    if (typeof value !== 'function' && typeof value !== 'object') return fail(module, source, `${key} is a ${typeof value}`);
    if (typeof value === 'function') {
      const params = (source as Arrow).params.map((param) => readParam(module, param));
      return { kind: 'fn', key, params, many: Array.isArray(value(...params.map((param) => samples(param)[0]))) };
    }
    return { kind: 'group', key, entries: readGroup(module, source as ESTree.ObjectExpression, value as Values) };
  });
}

// ---- The values Node gives, for the Rust test ----

/** What a parameter is tried with: enough to take every branch of the texts. */
function samples(type: Type): unknown[] {
  switch (type.kind) {
    case 'str':
      return ['', 'Ada', 'merge', '12 h', 'é “{x}” $1 \\ 𝄞'];
    case 'num':
      return [0, 1, 2, 3, 59, 60, 90, 120, 0.125, 1.5, 999, 1000, 1440, 3600, 7200, 86_400, 999_950, 1_250_000];
    case 'bool':
      return [false, true];
    case 'list': {
      const [a, b, c] = samples(type.of).slice(1);
      return [[], [a], [a, b], [a, b, c]];
    }
    case 'option':
      return [null, ...samples(type.of)];
    case 'record':
      return combos(type.types.map((each) => samples(each).slice(0, 4))).map((values) => Object.fromEntries(type.fields.map((field, at) => [field, values[at]])));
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

type Text = { key: string; args: unknown[]; value: unknown };

/** What one language gives for every key of the reference. */
function texts(entries: Entry[], values: Values, path: string[]): Text[] {
  return entries.flatMap((entry) => {
    const keys = [...path, entry.key];
    const value = values[entry.key];
    if (entry.kind === 'group') return texts(entry.entries, value as Values, keys);
    const key = keys.join('.');
    if (entry.kind !== 'fn') return [{ key, args: [], value }];
    const text = value as (...args: unknown[]) => string;
    return combos(entry.params.map(samples)).map((args) => ({ key, args, value: text(...args) }));
  });
}

// ---- From here on: the Rust text of the functions ----

const KEYWORDS = new Set('abstract as async await become box break const continue do dyn else enum extern false final fn for gen if impl in let loop macro match mod move mut override priv pub ref return static struct trait true try type typeof unsafe unsized use virtual where while yield'.split(' '));
const snake = (name: string) => {
  const spelled = parts(name).join('_').replaceAll(/([a-z0-9])([A-Z])/g, '$1_$2').toLowerCase();
  const low = /^\d|^$/.test(spelled) ? `_${spelled}` : spelled;
  // these three cannot be written `r#`
  if (['crate', 'self', 'super'].includes(low)) return `${low}_`;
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
  | { is: 'fn'; code: string; params: Type[] };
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
    case 'option':
      return { is: type.kind, code, of: type.of };
    case 'record':
      // only read whole, by an expression written by hand
      return { is: 'list', code, of: type };
  }
}

/** How many files a commit takes from each repository. */
function filesFrom(one: string, many: string, within: string): { reads: string[]; value: Value } {
  const code = `if parts.len() == 1 { several(parts[0].1, "${one}", "${many}") } else { parts.iter().map(|(name, count)| format!("{} ${within} {name}", several(*count, "${one}", "${many}"))).collect::<Vec<_>>().join(", ") }`;
  return { reads: ['parts'], value: expression(code, true) };
}

/**
 * The few expressions this script does not translate, under the source they were written from: once that source
 * changes they are no longer found, and the script refuses it until they are written again.
 */
const BY_HAND: Record<string, { reads: string[]; value: Value }> = {
  '/^\\d/.test(when)': { reads: ['when'], value: { is: 'bool', code: 'when.starts_with(|first: char| first.is_ascii_digit())' } },
  '/^[aeiouyhàâéèêîôûAEIOUYHÀÂÉÈÊÎÔÛ]/.test(name)': { reads: ['name'], value: { is: 'bool', code: 'name.starts_with(|first: char| "aeiouyhàâéèêîôûAEIOUYHÀÂÉÈÊÎÔÛ".contains(first))' } },
  '/^[aeiou]/i.test(model)': { reads: ['model'], value: { is: 'bool', code: 'model.starts_with(|first: char| "aeiouAEIOU".contains(first))' } },
  "String(seconds % 60).padStart(2, '0')": { reads: ['seconds'], value: expression('super::two_digits(seconds % 60.0)', true) },
  "parts.length === 1 ? several(parts[0]!.count, '1 fichier', 'fichiers') : parts.map(({ name, count }) => `${several(count, '1 fichier', 'fichiers')} dans ${name}`).join(', ')": filesFrom('1 fichier', 'fichiers', 'dans'),
  "parts.length === 1 ? several(parts[0]!.count, '1 file', 'files') : parts.map(({ name, count }) => `${several(count, '1 file', 'files')} in ${name}`).join(', ')": filesFrom('1 file', 'files', 'in'),
  "new Intl.NumberFormat(locale, { notation: 'compact', maximumFractionDigits: 1 }).format(count)": { reads: ['count', 'locale'], value: expression('super::compact(count, locale)', true) },
  "({ http: 'HTTP', sse: 'SSE', stdio: 'local', ws: 'WebSocket', 'claudeai-proxy': '' } as Readonly<Record<string, string>>)[type] ?? type": {
    reads: ['r#type'],
    value: expression('match r#type { "http" => "HTTP", "sse" => "SSE", "stdio" => "local", "ws" => "WebSocket", "claudeai-proxy" => "", other => other }', false),
  },
};

function format(parts: Part[]): string {
  const args: string[] = [];
  const pattern = parts.map((part) => {
    // doubled before escaping, which writes braces of its own
    if ('lit' in part) return escaped(part.lit.replaceAll(/[{}]/g, '$&$&'));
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
  module: Module;
  names: Map<string, Value>;
  /** the Rust names read, to leave the other parameters unnamed */
  used: Set<string>;
};

const bind = (scope: Scope, name: string, value: Value): Scope => ({ ...scope, names: new Map(scope.names).set(name, value) });
const refuse = (scope: Scope, node: ESTree.Node | ESTree.Expression, why?: string): never => fail(scope.module, node as { start: number; type: string }, why);

function asStr(scope: Scope, node: ESTree.Expression): Str {
  const value = translate(scope, node);
  return value.is === 'str' ? value : refuse(scope, node, `a string was expected, not ${value.is}`);
}

function asNum(scope: Scope, node: ESTree.Expression): string {
  const value = translate(scope, node);
  return value.is === 'num' ? value.code : refuse(scope, node, `a number was expected, not ${value.is}`);
}

/** The pieces a value adds to a template. */
function pieces(scope: Scope, node: ESTree.Expression): Part[] {
  const value = translate(scope, node);
  if (value.is === 'str') return value.parts;
  if (value.is === 'len') return [{ code: `${value.list}.len()` }];
  if (value.is === 'num') return [value.literal === undefined ? { code: value.code } : { lit: String(value.literal) }];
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
  // two lists written out: of any length each, so both as a Vec
  if (one.is === 'list' && other.is === 'list' && one.of.kind === 'str') {
    const grown = (code: string) => (code.startsWith('[') ? `vec!${code}` : code);
    return { ...one, code: write(grown(one.code), grown(other.code)) };
  }
  if ((one.is === 'num' || one.is === 'bool') && one.is === other.is) return { is: one.is, code: write(one.code, other.code) };
  return refuse(scope, node, `answers of two kinds, ${one.is} and ${other.is}`);
}

const branches = (test: string) => (one: string, other: string) => {
  // `else if` needs no braces, unless something follows the chain
  const rest = other.startsWith('if ') && other.endsWith('}') ? other : `{ ${other} }`;
  return `if ${test} { ${one} } else ${rest}`;
};

/** The `x` of `x !== null` or `x === null`, when it may be missing. */
function comparedToNull(scope: Scope, test: ESTree.Expression, operator: '===' | '!=='): string | null {
  if (test.type !== 'BinaryExpression' || test.operator !== operator || !isNull(test.right) || test.left.type !== 'Identifier') return null;
  return scope.names.get(test.left.name)?.is === 'option' ? test.left.name : null;
}

/** A value that may be missing, taken apart: `match` with it named in the answer that has it. */
function match(scope: Scope, node: ESTree.ConditionalExpression, name: string): Value {
  const option = scope.names.get(name);
  if (option?.is !== 'option') return refuse(scope, node, `${name} is not optional`);
  const rust = snake(name);
  scope.used.add(option.code);
  const inside = bind(scope, name, held(option.of, rust));
  const test = unwrap(node.test);
  if (test.type !== 'Identifier') return refuse(scope, node, `a condition on ${name} this script does not know`);
  const asked = truthy(bind(scope, name, held(option.of, rust)), test);
  const [some, none] = [translate(inside, node.consequent), translate(scope, node.alternate)];
  return either(scope, node, some, none, (one, other) => `match ${option.code}.filter(|&${rust}| ${asked}) { Some(${rust}) => ${one}, None => ${other} }`);
}

function conditional(scope: Scope, node: ESTree.ConditionalExpression): Value {
  const test = unwrap(node.test);
  if (test.type === 'Identifier' && scope.names.get(test.name)?.is === 'option') return match(scope, node, test.name);
  const [one, other] = [translate(scope, node.consequent), translate(scope, node.alternate)];
  return either(scope, node, one, other, branches(truthy(scope, node.test)));
}

/** `a ?? b`: a when there is one. */
function unlessMissing(scope: Scope, node: ESTree.LogicalExpression): Value {
  const left = translate(scope, node.left);
  if (left.is !== 'option' || left.of.kind !== 'str') return refuse(scope, node, `a ${left.is} before ??`);
  return expression(`${left.code}.unwrap_or(${borrowed(asStr(scope, node.right))})`, false);
}

/** `a && b`: a condition, or the string b when a holds. */
function andThen(scope: Scope, node: ESTree.LogicalExpression): Value {
  // `x !== null && …`: the answer reads x, which is there
  const name = comparedToNull(scope, unwrap(node.left), '!==');
  if (name) {
    const option = scope.names.get(name) as Extract<Value, { is: 'option' }>;
    scope.used.add(option.code);
    const right = owned(asStr(bind(scope, name, held(option.of, snake(name))), node.right));
    return expression(`${option.code}.map_or_else(String::new, |${snake(name)}| ${right})`, true);
  }
  const right = translate(scope, node.right);
  const test = truthy(scope, node.left);
  if (right.is === 'bool') return { is: 'bool', code: `${test} && ${right.code}` };
  return either(scope, node, right, words(''), branches(test));
}

function logical(scope: Scope, node: ESTree.LogicalExpression): Value {
  if (node.operator === '??') return unlessMissing(scope, node);
  if (node.operator === '&&') return andThen(scope, node);
  const left = translate(scope, node.left);
  // two counts are only asked whether either is there: as a value, Rust would not take the boolean
  if (left.is === 'num') return { is: 'bool', code: `[${left.code}, ${asNum(scope, node.right)}].iter().any(|&count| count != 0.0)` };
  if (left.is === 'bool') return { is: 'bool', code: `(${left.code} || ${truthy(scope, node.right)})` };
  if (left.is === 'option' && left.of.kind === 'str') return expression(`${left.code}.filter(|text| !text.is_empty()).unwrap_or(${borrowed(asStr(scope, node.right))})`, false);
  if (left.is !== 'str') return refuse(scope, node, `a ${left.is} before ||`);
  // the empty string is the false one: ask that way round
  const test = `${borrowed(left).replace(/^&/, '')}.is_empty()`;
  return either(scope, node, asStr(scope, node.right), left, branches(test));
}

const RUST_OPERATORS: Record<string, string> = { '===': '==', '!==': '!=', '<': '<', '>': '>', '<=': '<=', '>=': '>=', '%': '%', '/': '/', '*': '*', '-': '-' };
const ARITHMETIC = new Set(['%', '/', '*', '-']);

const isNull = (node: ESTree.Expression) => node.type === 'Literal' && node.value === null;

/** A side of a comparison, `against` the other one: `.length` is a whole number. */
function operand(scope: Scope, value: Value, node: ESTree.Expression, against: Value): string {
  if (value.is === 'str') return borrowed(value);
  if (value.is === 'len') return `${value.list}.len()`;
  if (value.is === 'num' && against.is === 'len' && value.literal !== undefined) return String(value.literal);
  // the parentheses of the source
  const nested = unwrap(node).type === 'BinaryExpression';
  if (value.is === 'num' || value.is === 'bool') return nested ? `(${value.code})` : value.code;
  return refuse(scope, node, `a ${value.is} compared`);
}

/** `a + b`: `names.length + more` adds, as JavaScript does when neither side is a text. */
function plus(scope: Scope, sides: readonly ESTree.Expression[]): Value {
  const [one, other] = sides.map((side) => translate(scope, side));
  const added = one.is === 'len' ? `${one.list}.len() as f64` : one.is === 'num' && one.code;
  if (added && other.is === 'num') return { is: 'num', code: `(${added} + ${other.code})` };
  return { is: 'str', parts: sides.flatMap((side) => pieces(scope, side)), owned: true };
}

function binary(scope: Scope, node: ESTree.BinaryExpression): Value {
  const sides = [node.left as ESTree.Expression, node.right] as const;
  if (node.operator === '+') return plus(scope, sides);
  const operator = RUST_OPERATORS[node.operator] ?? refuse(scope, node, node.operator);
  const left = translate(scope, sides[0]);
  if (isNull(node.right) && left.is === 'option') return { is: 'bool', code: `${left.code}.${operator === '==' ? 'is_none' : 'is_some'}()` };
  const right = translate(scope, sides[1]);
  if (left.is === 'len' && right.is === 'num' && right.literal === 0) return { is: 'bool', code: `${operator === '==' ? '' : '!'}${left.list}.is_empty()` };
  const code = `${operand(scope, left, sides[0], right)} ${operator} ${operand(scope, right, sides[1], left)}`;
  return { is: ARITHMETIC.has(node.operator) ? 'num' : 'bool', code };
}

function member(scope: Scope, node: ESTree.MemberExpression): Value {
  const object = translate(scope, node.object);
  if (node.computed) {
    const index = node.property as ESTree.NumericLiteral;
    if (object.is === 'list' && index.value === 0) return expression(`${object.code}.first().map_or("", String::as_str)`, false);
    return refuse(scope, node);
  }
  const name = (node.property as ESTree.IdentifierName).name;
  if (name === 'length' && object.is === 'list') return { is: 'len', list: object.code };
  return refuse(scope, node, `.${name} of a ${object.is}`);
}

/** The arguments of a call to a helper, as its Rust signature takes them. */
function passed(scope: Scope, node: ESTree.CallExpression, params: Type[]): string {
  return node.arguments
    .map((argument, at) => {
      const value = translate(scope, argument as ESTree.Expression);
      if (value.is === 'str' && params[at].kind === 'str') return borrowed(value);
      return 'code' in value ? value.code : refuse(scope, argument as ESTree.Expression, `a ${value.is} passed`);
    })
    .join(', ');
}

/** The source of the arguments, to check that a method is used the one way it is translated. */
const argumentsOf = (scope: Scope, node: ESTree.CallExpression) =>
  node.arguments.map((argument) => scope.module.code.slice(argument.start, argument.end)).join(', ');

type Method = (scope: Scope, object: Value, node: ESTree.CallExpression) => Value | null;

// a map: `toLocaleString` written as a key would take the type of the one every object has
const METHODS = new Map<string, Method>([
  ['join', (scope, object, node) => {
    if (object.is !== 'list') return null;
    return expression(`${object.code}.join(${borrowed(asStr(scope, node.arguments[0] as ESTree.Expression))})`, true);
  }],
  ['filter', (scope, object, node) => {
    if (object.is !== 'list' || argumentsOf(scope, node) !== 'Boolean') return null;
    return { ...object, code: `${object.code}.into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>()` };
  }],
  ['slice', (scope, object, node) =>
    object.is === 'list' && argumentsOf(scope, node) === '0, -1' ? { ...object, code: `${object.code}[..${object.code}.len().saturating_sub(1)]` } : null],
  ['at', (scope, object, node) =>
    // the last of none is written as JavaScript writes it
    object.is === 'list' && argumentsOf(scope, node) === '-1' ? expression(`${object.code}.last().map_or("undefined", String::as_str)`, false) : null],
  ['toLocaleString', (scope, object, node) => {
    const language = /^'(fr|en)(?:-[A-Z]{2})?'$/.exec(argumentsOf(scope, node))?.[1];
    return object.is === 'num' && language ? expression(`super::grouped(${object.code}, "${language}")`, true) : null;
  }],
  ['toLowerCase', (_, object) => (object.is === 'str' ? expression(`${borrowed(object).replace(/^&/, '')}.to_lowercase()`, true) : null)],
  ['endsWith', (scope, object, node) => {
    if (object.is !== 'str') return null;
    return { is: 'bool', code: `${borrowed(object).replace(/^&/, '')}.ends_with(${borrowed(asStr(scope, node.arguments[0] as ESTree.Expression))})` };
  }],
]);

function call(scope: Scope, node: ESTree.CallExpression): Value {
  const callee = unwrap(node.callee);
  if (callee.type === 'MemberExpression' && !callee.computed) {
    const method = (callee.property as ESTree.IdentifierName).name;
    if (callee.object.type === 'Identifier' && callee.object.name === 'Math' && (method === 'round' || method === 'floor')) {
      const value = asNum(scope, node.arguments[0] as ESTree.Expression);
      return { is: 'num', code: method === 'round' ? `super::round(${value})` : `(${value}).floor()` };
    }
    const known = METHODS.get(method);
    const result = known?.(scope, translate(scope, callee.object), node);
    if (result) return result;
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
  return { is: 'list', code: `[${items.join(', ')}]`, of: { kind: 'str' } };
}

function translate(scope: Scope, node: ESTree.Expression): Value {
  const source = scope.module.code.slice(node.start, node.end);
  if (Object.hasOwn(BY_HAND, source)) {
    for (const name of BY_HAND[source].reads) scope.used.add(name);
    return BY_HAND[source].value;
  }
  const bare = unwrap(node);
  if (bare !== node) return translate(scope, bare);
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

/** The statements of a function written with a block: constants, early answers, the last one. */
function block(scope: Scope, statements: ESTree.Statement[]): string {
  const [statement, ...rest] = statements;
  if (statement.type === 'ReturnStatement' && !rest.length) return owned(asStr(scope, statement.argument as ESTree.Expression));
  if (statement.type === 'IfStatement' && !statement.alternate && statement.consequent.type === 'ReturnStatement') {
    const early = owned(asStr(scope, statement.consequent.argument as ESTree.Expression));
    return `if ${truthy(scope, statement.test)} { return ${early}; } ${block(scope, rest)}`;
  }
  if (statement.type !== 'VariableDeclaration') return refuse(scope, statement);
  const { id, init } = statement.declarations[0];
  const name = (id as ESTree.BindingIdentifier).name;
  const value = translate(scope, init as ESTree.Expression);
  if (value.is === 'list') return `let ${snake(name)} = ${value.code}; ${block(bind(scope, name, { ...value, code: snake(name) }), rest)}`;
  if (value.is !== 'str') return refuse(scope, statement, `a constant that is a ${value.is}`);
  const code = singleCode(value) ?? (literalOf(value) === null ? format(value.parts) : quote(literalOf(value) as string));
  const inside = bind(scope, name, expression(snake(name), value.owned && literalOf(value) === null));
  return `let ${snake(name)} = ${code}; ${block(inside, rest)}`;
}

/** The body of a function, as a `String`. */
const body = (scope: Scope, arrow: Arrow) =>
  arrow.body.type === 'BlockStatement' ? `{ ${block(scope, arrow.body.body)} }` : owned(asStr(scope, arrow.body));

/** The body of a function that gives a list. */
function listBody(scope: Scope, arrow: Arrow): string {
  const node = arrow.body as ESTree.Expression;
  const value = translate(scope, node);
  if (value.is !== 'list') return refuse(scope, node, 'a list was expected');
  if (value.code.startsWith('[')) return `vec!${value.code}`;
  return value.code.includes('vec![') ? value.code : refuse(scope, node, 'a list was expected');
}

/** A function's body, and the names its parameters take once it is known which of them it reads. */
function compiled(scope: Scope, arrow: Arrow, params: Type[], many = false): { code: string; names: string[] } {
  let inside: Scope = { ...scope, used: new Set() };
  const names = params.map((type, at) => {
    const pattern = arrow.params[at];
    // TypeScript lets a language leave out the parameters it does not read
    if (!pattern) return '_';
    const written = (pattern.type === 'AssignmentPattern' ? pattern.left : pattern) as ESTree.BindingIdentifier;
    inside = bind(inside, written.name, held(type, snake(written.name)));
    return snake(written.name);
  });
  const code = many ? listBody(inside, arrow) : body(inside, arrow);
  return { code, names: names.map((name) => (inside.used.has(name) ? name : '_')) };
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
    case 'record':
      // owned texts: they are only ever held in a list
      return `(${type.types.map((each) => (each.kind === 'str' ? 'String' : rustType(each, life))).join(', ')})`;
  }
};

// ---- The files ----

/** A group of texts whose keys are all plain: the page looks some of them up by a key it holds. */
const plain = (entries: Entry[]) => entries.every((entry) => entry.kind === 'text');

function getter(name: string, entries: Entry[]): string {
  const known = entries.map((entry) => `${quote(entry.key)} => Some(self.${snake(entry.key)}),`).join('\n');
  return `impl ${name} {
/// The text under the key the page reads it with.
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
  const below: string[] = [];
  const fields = entries.map((entry) => {
    const field = `pub ${snake(entry.key)}:`;
    const inner = pascal(...path, entry.key);
    if (entry.kind === 'text') return `${field} &'static str,`;
    if (entry.kind === 'fn') return `${field} fn(${entry.params.map((param) => rustType(param, '')).join(', ')}) -> ${entry.many ? 'Vec<String>' : 'String'},`;
    if (entry.kind === 'group') {
      below.push(...shapes(inner, entry.entries, [...path, entry.key]));
      return `${field} ${inner},`;
    }
    if (!entry.fields) return `${field} &'static [&'static str],`;
    const each = entry.fields.map((field) => `pub ${snake(field)}: &'static str,`).join('\n');
    below.push(`pub struct ${inner} {\n${each}\n}`);
    return `${field} &'static [${inner}],`;
  });
  const get = plain(entries) ? [getter(name, entries)] : [];
  return [`pub struct ${name} {\n${fields.join('\n')}\n}`, ...get, ...below];
}

/** A plain text as each system words it, in the order of `SYSTEMS`. */
function perSystem([mac, windows, linux]: string[]): string {
  if (mac === windows && windows === linux) return quote(mac);
  const other = windows === linux ? quote(linux) : `if cfg!(windows) { ${quote(windows)} } else { ${quote(linux)} }`;
  if (mac === linux) return `if cfg!(windows) { ${quote(windows)} } else { ${quote(mac)} }`;
  return `if cfg!(target_os = "macos") { ${quote(mac)} } else { ${other} }`;
}

/** The names the files of the page take from elsewhere. */
const imported = (): Map<string, Value> => new Map<string, Value>([
  ['plural', { is: 'fn', code: 'super::plural', params: [{ kind: 'num' }, { kind: 'str' }, { kind: 'str' }] }],
  ['IS_WINDOWS', { is: 'bool', code: 'cfg!(windows)' }],
]);

/** The constants and functions an area keeps beside its texts. */
function helpers(module: Module): { scope: Scope; code: string[] } {
  let scope: Scope = { module, names: imported(), used: new Set() };
  const code = module.helpers.map((helper) => {
    const name = (helper.id as ESTree.BindingIdentifier).name;
    const init = helper.init as ESTree.Expression;
    // a constant is written where a function reads it: the plain texts already hold what it gives
    if (init.type !== 'ArrowFunctionExpression') {
      scope = bind(scope, name, translate(scope, init));
      return '';
    }
    const params = init.params.map((param) => readParam(module, param));
    const { code, names } = compiled(scope, init, params);
    scope = bind(scope, name, { is: 'fn', code: snake(name), params });
    const signature = names.map((each, at) => `${each}: ${rustType(params[at], '')}`).join(', ');
    return `fn ${snake(name)}(${signature}) -> String {\n${code}\n}`;
  });
  return { scope, code: code.filter(Boolean) };
}

type Read = { systems: Values[]; scope: Scope; path: string[] };

function listOf(entry: Extract<Entry, { kind: 'list' }>, at: Read, inner: string): string {
  const lists = at.systems.map((values) => values[entry.key] as Item[]);
  if (lists.some((list) => list.length !== lists[0].length)) return refuse(at.scope, at.scope.module.words, `${entry.key} has not the same length on every system`);
  const items = lists[0].map((item, rank) => {
    if (!entry.fields) return perSystem(lists.map((list) => list[rank] as string));
    const fields = entry.fields.map((field) => `${snake(field)}: ${perSystem(lists.map((list) => (list[rank] as Record<string, string>)[field]))},`);
    return `${inner} { ${fields.join(' ')} }`;
  });
  return `&[${items.join(', ')}]`;
}

/** The texts of one area of one language, filling the structures. */
function filled(entries: Entry[], node: ESTree.ObjectExpression, at: Read): string {
  const nodes = written(at.scope.module, node);
  const name = pascal(...at.path);
  // a key the reference has and this language lacks does not compile; one it has alone is refused
  const fields = [...nodes].map(([key, source]) => {
    const entry = entries.find((each) => each.key === key) ?? refuse(at.scope, source, `${[...at.path, key].join('.')} is not in the reference`);
    const inner = pascal(...at.path, key);
    const field = `${snake(key)}:`;
    const module = keptFrom.get(source);
    const scope: Scope = module ? { module, names: imported(), used: new Set() } : at.scope;
    if (entry.kind === 'text') return `${field} ${perSystem(at.systems.map((values) => values[key] as string))},`;
    if (entry.kind === 'list') return `${field} ${listOf(entry, at, inner)},`;
    if (entry.kind === 'fn') {
      const { code, names } = compiled(scope, source as Arrow, entry.params, entry.many);
      return `${field} |${names.join(', ')}| ${code},`;
    }
    const below = { scope, path: [...at.path, key], systems: at.systems.map((values) => values[key] as Values) };
    return `${field} ${filled(entry.entries, source as ESTree.ObjectExpression, below)},`;
  });
  return `${name} {\n${fields.join('\n')}\n}`;
}

const HEADER = '// Written by native/tools/convert-words.ts from src/i18n/: change the texts there and run it again.';

function languageFile(language: Language, dictionary: Entry[], systems: Record<string, Values>[]): string {
  const code: string[] = [];
  const areas = dictionary.map((entry) => {
    const area = entry as Extract<Entry, { kind: 'group' }>;
    const module = language.modules[area.key];
    const own = helpers(module);
    code.push(...own.code);
    const at: Read = { scope: own.scope, path: [area.key], systems: systems.map((each) => each[language.name][area.key] as Values) };
    return `${snake(area.key)}: ${filled(area.entries, module.words, at)},`;
  });
  const all = `pub static ${language.name.toUpperCase()}: Dictionary = Dictionary {\n${areas.join('\n')}\n};`;
  return [`${HEADER}\n\nuse super::words::*;`, ...code, all].join('\n\n');
}

/** The Rust expression that reads an argument of this type back from the JSON of `--values`, given by reference. */
function decoded(type: Type, json: string): string {
  switch (type.kind) {
    case 'str':
      return `string(${json})`;
    case 'num':
      return `number(${json})`;
    case 'bool':
      return `flag(${json})`;
    case 'list':
      return type.of.kind === 'record' ? `&${json.replace(/^&/, '')}.as_array().expect("a list").iter().map(|item| ${decoded(type.of, 'item')}).collect::<Vec<_>>()` : `&strings(${json})`;
    case 'option':
      return `(!${json.replace(/^&/, '')}.is_null()).then(|| ${decoded(type.of, json)})`;
    case 'record': {
      const at = (field: string) => `&${json.replace(/^&/, '')}[${quote(field)}]`;
      const read = type.types.map((each, rank) => (each.kind === 'str' ? `string(${at(type.fields[rank])}).to_owned()` : decoded(each, at(type.fields[rank]))));
      return `(${read.join(', ')})`;
    }
  }
}

function arms(entries: Entry[], path: string[]): [string, string][] {
  return entries.flatMap((entry): [string, string][] => {
    const keys = [...path, entry.key];
    if (entry.kind === 'group') return arms(entry.entries, keys);
    const key = keys.join('.');
    const field = `words.${keys.map(snake).join('.')}`;
    if (entry.kind === 'fn') {
      const args = entry.params.map((param, at) => decoded(param, `&args[${at}]`)).join(', ');
      return [[key, `Value::from((${field})(${args}))`]];
    }
    if (entry.kind === 'text' || !entry.fields) return [[key, `json!(${field})`]];
    const item = entry.fields.map((each) => `${quote(each)}: item.${snake(each)}`).join(', ');
    return [[key, `${field}.iter().map(|item| json!({ ${item} })).collect()`]];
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

fn strings(json: &Value) -> Vec<String> {
    json.as_array().expect("a list").iter().map(|item| string(item).to_owned()).collect()
}`;

/** One function for each area: a single \`match\` of every text takes the compiler minutes. */
function compareFile(dictionary: Entry[]): string {
  const areas = dictionary.map((entry) => ({ name: snake(entry.key), key: entry.key, arms: arms([entry], []) }));
  const keys = areas.flatMap((area) => area.arms.map(([key]) => `${quote(key)},`));
  const functions = areas.map((area) => {
    const matched = area.arms.map(([key, code]) => `${quote(key)} => ${code},`).join('\n');
    const args = area.arms.some(([, code]) => code.includes('args[')) ? 'args' : '_args';
    return `fn ${area.name}(words: &Dictionary, key: &str, ${args}: &Value) -> Option<Value> {\nSome(match key {\n${matched}\n_ => return None,\n})\n}`;
  });
  const routed = areas.map((area) => `${quote(area.key)} => ${area.name}(words, key, args),`).join('\n');
  return [
    `${HEADER}\n//! Gives any text by its key, for the test that compares them all with Node.\n\nuse serde_json::{Value, json};\n\nuse super::words::*;`,
    DECODERS,
    `pub static KEYS: [&str; ${keys.length}] = [\n${keys.join('\n')}\n];`,
    `pub fn value(words: &Dictionary, key: &str, args: &Value) -> Option<Value> {\nmatch key.split('.').next()? {\n${routed}\n_ => None,\n}\n}`,
    ...functions,
  ].join('\n\n');
}

function wordsFile(dictionary: Entry[]): string {
  return [`${HEADER}\n//! The shape of the texts, which fr.rs and en.rs both fill: a key one of them lacks does not compile.`, ...shapes('Dictionary', dictionary, [])].join('\n\n');
}

/** As `cargo fmt` will want it. RUSTFMT: the variable cargo reads too, to name another one than the first of the PATH. */
function formatted(code: string): string {
  const config = fileURLToPath(new URL('native/rustfmt.toml', ROOT));
  return execFileSync(process.env.RUSTFMT || 'rustfmt', ['--edition', '2024', '--config-path', config, '--emit', 'stdout'], { input: `${code}\n`, encoding: 'utf8', maxBuffer: 1 << 26 });
}

const pathOf = (name: string) => `native/core/src/words/${name}.rs`;

/** What is written there now, with the line ends of any system. */
function current(name: string): string {
  try {
    return readFileSync(new URL(pathOf(name), ROOT), 'utf8').replaceAll('\r\n', '\n');
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === 'ENOENT') return '';
    throw error;
  }
}

// ---- What was asked ----

const [asked, system] = process.argv.slice(2);
if (asked === '--plain') {
  Object.defineProperty(globalThis, 'navigator', { value: { platform: system, language: 'en', languages: ['en'] } });
}
const languages: Language[] = [];
for (const name of LANGUAGES) {
  const language = await read(PAGE, name);
  if (KEPT.length) {
    const branch = await read(ROOT, name);
    for (const dotted of KEPT) keep(dotted, language, branch);
  }
  languages.push(language);
}
const [reference] = languages;
const dictionary = Object.entries(reference.values).map(([area, values]): Entry => {
  const module = reference.modules[area];
  return { kind: 'group', key: area, entries: readGroup(module, module.words, values as Values) };
});

if (asked === '--plain') {
  // the functions are left out by JSON itself
  process.stdout.write(JSON.stringify(Object.fromEntries(languages.map((language) => [language.name, language.values]))));
} else if (asked === '--values') {
  // a kept text counts with the `plural` of its own page
  const pages = await Promise.all([PAGE, ROOT].map((page) => load(page, 'src/i18n/index.ts')));
  const all = languages.map((language) => {
    // `plural` counts as the language shown does
    for (const page of pages) page.setLanguage(language.name);
    return [language.name, texts(dictionary, language.values, [])];
  });
  process.stdout.write(JSON.stringify(Object.fromEntries(all)));
} else if (asked === '--check' || asked === undefined) {
  if (KEPT.length) console.log([`kept for screens not carried over yet (${KEPT.length}):`, ...KEPT].join('\n  '));
  const systems = SYSTEMS.map(plainOn);
  const made: [string, string][] = [
    ['words', wordsFile(dictionary)],
    ...languages.map((language): [string, string] => [language.name, languageFile(language, dictionary, systems)]),
    ['compare', compareFile(dictionary)],
  ];
  // all of them first: one that cannot be formatted leaves every file as it was
  for (const [name, code] of made.map(([name, code]) => [name, formatted(code)])) {
    if (asked === undefined) writeFileSync(new URL(pathOf(name), ROOT), code);
    else if (current(name) !== code) {
      console.error(`${pathOf(name)} is behind src/i18n: run node native/tools/convert-words.ts`);
      process.exitCode = 1;
    }
  }
} else {
  console.error('node native/tools/convert-words.ts [--check | --values]');
  process.exitCode = 2;
}
