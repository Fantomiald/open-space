// What is on a simulator's screen, by iOS's accessibility: the elements the page outlines, and the lines the agent reads to
// touch by name rather than by pixel. Pure functions, on what serve-sim answers.
import type { ScreenElement } from '../shared/simulator.ts';
import { asArray, asJson, asString } from './json.ts';

const MAX_ELEMENTS = 200;
const MAX_LABEL = 200;
/** the tallest line of iOS's own status bar, in points: the time, the network, the battery */
const STATUS_BAR = { iphone: 60, ipad: 34 };
/** what a person acts on: without a name, VoiceOver cannot tell what it does */
const NEEDS_NAME = new Set(['Button', 'Image', 'Link', 'Cell', 'TextField', 'SecureTextField', 'TextArea', 'SearchField', 'Switch', 'CheckBox', 'Slider', 'PopUpButton', 'Tab', 'RadioButton']);

interface Frame { x: number; y: number; width: number; height: number }

function frameOf(value: unknown): Frame | null {
  const { x, y, width, height } = asJson(value);
  return [x, y, width, height].every((each) => typeof each === 'number' && Number.isFinite(each)) ? { x, y, width, height } as Frame : null;
}

/** The elements of a tree of serve-sim's /ax, top to bottom, as fractions of the screen as shown: named, or needing a name, and none of iOS's status bar. Null when the tree holds no screen. */
export function screenElements(json: string, family: 'iphone' | 'ipad'): ScreenElement[] | null {
  const root = asJson(asArray(JSON.parse(json))[0]);
  const screen = frameOf(root.frame);
  if (!screen || screen.width <= 1 || screen.height <= 1) return null;
  const found: ScreenElement[] = [];
  const portrait = screen.height > screen.width;
  const visit = (value: unknown) => {
    if (found.length >= MAX_ELEMENTS) return;
    const node = asJson(value), frame = frameOf(node.frame), type = asString(node.type);
    const label = asString(node.AXLabel).trim().slice(0, MAX_LABEL), text = asString(node.AXValue).trim().slice(0, MAX_LABEL);
    if (frame) {
      const left = Math.max(0, frame.x), top = Math.max(0, frame.y), right = Math.min(screen.width, frame.x + frame.width), bottom = Math.min(screen.height, frame.y + frame.height);
      const whole = frame.width >= screen.width - 1 && frame.height >= screen.height - 1;
      const status = (portrait || family === 'ipad') && bottom <= STATUS_BAR[family] && !['Button', 'Link'].includes(type);
      if (!whole && !status && right - left > 1 && bottom - top > 1 && (label || text || NEEDS_NAME.has(type))) {
        found.push({
          type, role: asString(node.role_description) || type, label, value: text, named: !!(label || text) || !NEEDS_NAME.has(type), enabled: node.enabled !== false,
          x: left / screen.width, y: top / screen.height, width: (right - left) / screen.width, height: (bottom - top) / screen.height,
        });
      }
    }
    for (const child of asArray(node.children)) visit(child);
  };
  for (const child of asArray(root.children)) visit(child);
  const seen = new Set<string>();
  const once = ({ type, x, y, width, height }: ScreenElement) => { const place = `${type}:${x}:${y}:${width}:${height}`; return !seen.has(place) && seen.add(place); };
  return found.filter(once).sort((a, b) => a.y - b.y || a.x - b.x);
}

/** What the app wrote, for the agent to read as a name and never as anything else: in quotes, on one line, short. */
export const quoted = (value: unknown) => JSON.stringify((typeof value === 'string' ? value : JSON.stringify(value) ?? '').slice(0, MAX_LABEL));
/** serve-sim's own words: a kind of element, a ref */
const plain = (value: unknown) => asString(value).replace(/[^\w@ .-]/g, '').slice(0, 40);

/** An element as the agent reads it: @e2 Button "Add a hike", disabled. */
function toldNode(value: unknown): string {
  const node = asJson(value);
  return [`${plain(node.ref)} ${plain(node.type) || plain(node.role)}`, asString(node.label) ? ` ${quoted(node.label)}` : '', asString(node.value) ? ` = ${quoted(node.value)}` : '', asString(node.id) ? ` id ${quoted(node.id)}` : '', node.enabled === false ? ', disabled' : ''].join('');
}

export const toldElements = (nodes: unknown): string => asArray(nodes).slice(0, MAX_ELEMENTS).map(toldNode).join('\n');

/** What was touched: Button "Add". */
export const toldTarget = (target: unknown): string => { const { role, label } = asJson(target); return `${plain(role)} ${quoted(asString(label))}`; };

/** What changed on the screen since the agent last looked, once it stopped moving or not. */
export function toldChange(answer: unknown): string {
  const { settle, diff } = asJson(answer), { added, removed, changed } = asJson(diff);
  const changes = [
    ...asArray(added).map((node) => `+ ${toldNode(node)}`),
    ...asArray(removed).map(asJson).map((node) => `- ${plain(node.ref)} ${quoted(asString(node.label))}`),
    ...asArray(changed).map(asJson).map((node) => `~ ${plain(node.ref)} ${quoted(asString(node.label))}: ${Object.entries(asJson(node.fields)).map(([field, both]) => [field, asArray(both)] as const).map(([field, [before, after]]) => `${plain(field)} ${quoted(before)} -> ${quoted(after)}`).join(', ')}`),
  ];
  return `screen: ${asJson(settle).settled === false ? 'still moving' : 'stable'}\n${changes.length ? changes.slice(0, MAX_ELEMENTS).join('\n') : 'nothing named changed'}`;
}
