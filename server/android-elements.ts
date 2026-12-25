// What is on an Android screen, by its accessibility (`uiautomator dump`): the same elements as an iOS screen's
// (server/simulator-elements.ts), for the page to outline and the agent to touch by name. Pure functions.
import type { ScreenElement } from '../shared/simulator.ts';
import { quoted } from './simulator-elements.ts';

const MAX_ELEMENTS = 200;
const MAX_LABEL = 200;
/** the kinds of views as they are called on iOS too, by the end of their class */
const TYPES: [RegExp, string][] = [
  [/ImageButton$|Button$/, 'Button'], [/EditText$/, 'TextField'], [/Switch(?:Compat)?$/, 'Switch'], [/CheckBox$/, 'CheckBox'], [/RadioButton$/, 'RadioButton'],
  [/SeekBar$/, 'Slider'], [/Spinner$/, 'PopUpButton'], [/ImageView$/, 'Image'], [/TextView$/, 'StaticText'],
];

const ENTITIES: Record<string, string> = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'" };
const plainText = (text: string) => text.replace(/&(?:#(\d+)|#x([0-9a-fA-F]+)|(\w+));/g, (whole, decimal, hex, name) => {
  const code = decimal ? Number(decimal) : hex ? Number.parseInt(hex, 16) : 0;
  return name ? ENTITIES[name] ?? whole : code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : '';
});

interface Node { attributes: Record<string, string>; children: Node[] }

/** The tree of the dump. Its own format alone: tags `node`, attributes in double quotes. */
function treeOf(xml: string): Node {
  const root: Node = { attributes: {}, children: [] }, open = [root];
  for (const [, closing, attributes, alone] of xml.matchAll(/<(\/?)node\b((?:\s+[\w-]+="[^"]*")*)\s*(\/?)>/g)) {
    if (closing) { if (open.length > 1) open.pop(); continue; }
    const node: Node = { attributes: Object.fromEntries([...attributes.matchAll(/([\w-]+)="([^"]*)"/g)].map(([, name, value]) => [name, plainText(value)])), children: [] };
    open.at(-1)!.children.push(node);
    if (!alone) open.push(node);
  }
  return root;
}

const wordsOf = ({ attributes }: Node) => (attributes['content-desc'] || attributes.text || '').trim();
/** What a view says for the views inside it, as a screen reader does: a row that is touched is named by its texts. */
const wordsWithin = (node: Node): string[] => node.children.flatMap((child) => (child.attributes.clickable === 'true' ? [] : [wordsOf(child), ...(wordsOf(child) ? [] : wordsWithin(child))])).filter(Boolean);

/**
 * The elements shown, top to bottom, as fractions of the screen as shown: what a person acts on, and the texts that no such
 * element says already. None of the system's bars. Null when the dump holds no screen.
 */
export function androidElements(xml: string, size: { width: number; height: number }): ScreenElement[] | null {
  if (!xml.includes('<hierarchy')) return null;
  const found: ScreenElement[] = [];
  const visit = (node: Node, said: boolean) => {
    if (found.length >= MAX_ELEMENTS) return;
    const { attributes } = node;
    if (attributes.package === 'com.android.systemui') return;
    const bounds = /^\[(-?\d+),(-?\d+)\]\[(-?\d+),(-?\d+)\]$/.exec(attributes.bounds ?? '')?.slice(1).map(Number);
    const acts = attributes.clickable === 'true' || attributes['long-clickable'] === 'true' || attributes.checkable === 'true';
    const own = wordsOf(node), kind = TYPES.find(([shape]) => shape.test(attributes.class ?? ''))?.[1] ?? 'StaticText', type = acts && kind === 'StaticText' ? 'Button' : kind;
    const label = (own || (acts ? wordsWithin(node).join(', ') : '') || (type === 'TextField' ? attributes.hint ?? '' : '')).slice(0, MAX_LABEL);
    if (bounds && (acts || type === 'TextField' || (own && !said))) {
      const [left, top, right, bottom] = [Math.max(0, bounds[0]), Math.max(0, bounds[1]), Math.min(size.width, bounds[2]), Math.min(size.height, bounds[3])];
      const whole = right - left >= size.width - 1 && bottom - top >= size.height - 1;
      if (!whole && right - left > 1 && bottom - top > 1) {
        const value = attributes.password === 'true' ? '' : type === 'TextField' && attributes['content-desc'] ? attributes.text : attributes.checkable === 'true' ? (attributes.checked === 'true' ? 'on' : 'off') : '';
        found.push({
          type, role: type, label, value: value.slice(0, MAX_LABEL), named: !!label, enabled: attributes.enabled !== 'false',
          x: left / size.width, y: top / size.height, width: (right - left) / size.width, height: (bottom - top) / size.height,
        });
      }
    }
    for (const child of node.children) visit(child, said || acts);
  };
  for (const child of treeOf(xml).children) visit(child, false);
  return found.sort((a, b) => a.y - b.y || a.x - b.x);
}

/** An element as given to the agent, under a name that stays its own from a look to the next. */
export interface Named { ref: string; element: ScreenElement }

const sameThing = (a: ScreenElement, b: ScreenElement) => a.type === b.type && a.label === b.label;
const apart = (a: ScreenElement, b: ScreenElement) => Math.abs(a.x - b.x) + Math.abs(a.y - b.y);

/** The names of what is on the screen now: what was there before keeps its own, wherever it moved; `next` counts those given. */
export function named(elements: readonly ScreenElement[], before: readonly Named[], next: number): { all: Named[]; next: number } {
  const left = [...before], all: Named[] = [];
  for (const element of elements) {
    const same = left.filter((each) => sameThing(each.element, element)).sort((a, b) => apart(a.element, element) - apart(b.element, element))[0];
    if (same) left.splice(left.indexOf(same), 1);
    all.push({ ref: same?.ref ?? `@e${++next}`, element });
  }
  return { all, next };
}

/** As the agent reads it: @e2 Button "Add", disabled. What the app wrote is in quotes. */
export const toldNamed = ({ ref, element }: Named) => `${ref} ${element.type}${element.label ? ` ${quoted(element.label)}` : ''}${element.value ? ` = ${quoted(element.value)}` : ''}${element.enabled ? '' : ', disabled'}`;

/** What changed between two looks. */
export function toldDifference(before: readonly Named[], after: readonly Named[], still: boolean): string {
  const was = new Map(before.map((each) => [each.ref, each])), is = new Set(after.map((each) => each.ref));
  const changes = [
    ...after.filter(({ ref }) => !was.has(ref)).map((each) => `+ ${toldNamed(each)}`),
    ...before.filter(({ ref }) => !is.has(ref)).map((each) => `- ${each.ref} ${quoted(each.element.label)}`),
    ...after.flatMap((each) => { const old = was.get(each.ref)?.element.value; return old !== undefined && old !== each.element.value ? [`~ ${each.ref} ${quoted(each.element.label)}: value ${quoted(old)} -> ${quoted(each.element.value)}`] : []; }),
  ];
  return `screen: ${still ? 'stable' : 'still moving'}\n${changes.length ? changes.slice(0, MAX_ELEMENTS).join('\n') : 'nothing named changed'}`;
}
