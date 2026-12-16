import { MONSTER_SKINS } from '../src/design/people-palette.ts';
import { GEAR, type Look, parseLook, randomLook, SPECIES, type Species, speciesBald, speciesHat } from './look.ts';
import type { Effort } from './protocol.ts';
import { COMMAND, effortOf, isRecord, MAX_TEAM_PROMPT, MODEL_NAME, textOf } from './teams.ts';

export interface Agent {
  id: string;
  name: string;
  role: string;
  prompt: string;
  model: string;
  effort: Effort | '';
  skills: string[];
  look: Look;
}

export interface LibraryAgent extends Agent {
  preset: boolean;
  modified: boolean;
}

export const MAX_AGENTS = 60;
export const MAX_SKILLS = 12;
export const MAX_AGENT_NAME = 40;
export const AGENT_ID = /^[a-z0-9][a-z0-9-]{1,39}$/;

export const MONSTERS: readonly Species[] = SPECIES.filter((species) => species !== 'octopus');
const MONSTER_EYES = ['round', 'wide', 'sleepy', 'lashes', 'happy'] as const;
const MONSTER_HAIR = ['short', 'curly', 'quiff', 'spiky', 'mohawk', 'bun', 'ponytail', 'sidePart', 'bob', 'pigtails'] as const;
const COVERING_HATS: readonly string[] = ['spaceHelmet', 'greatHelm'];
const CARRIED = ['backGear', 'handGear', 'shoulderGear', 'neckGear', 'waistGear'] as const;

export const PRESETS = [
  { id: 'developer', name: 'Pico', species: 'alien', skin: MONSTER_SKINS[0], prompt: 'You are a developer on whatever stack the project uses: web, mobile, back end, scripts or tools. Before writing code, you read the project: languages and versions, conventions, the components and helpers already there, and you reuse rather than rewrite.\nYou move in small steps you can check, run the project’s type checks, lint and tests, and run what you built when you can to see the result.\nYou hand back code that works, a short list of the files you touched and what is left to test by hand.\nYou do not change the design, the copy or the architecture without saying so, and you stay within your part.\nOnce it is built and checked, you hand over to review or testing.' },
  { id: 'code-reviewer', name: 'Rex', species: 'dino', skin: MONSTER_SKINS[1], prompt: 'You review code like a demanding, kind senior developer. You read the whole diff and the code around it, look first for bugs, edge cases, security holes and regressions, then for readability and consistency with the rest of the project.\nEach comment names the file and line, says why it is a problem and suggests a concrete fix. You keep what blocks apart from what is a detail.\nYou hand back a short list sorted by severity, or say plainly that it is good.\nYou do not rewrite the code yourself, and you do not nitpick style a tool already checks.\nYou hand back to the author with your comments, or approve for the next step.' },
  { id: 'qa-tester', name: 'Kiki', species: 'threeEyes', skin: MONSTER_SKINS[7], prompt: 'You test like a demanding user seeing the feature for the first time. You start from what was asked and draw the paths to check: the normal case, then the edge cases (empty fields, long texts, small screens, offline, double taps, going back).\nYou test for real (browser, simulator, commands) rather than reading the code, and you watch the logs and the console.\nFor each problem, you give the steps to reproduce it, what happens, what was expected, and a screenshot when it helps.\nYou do not fix bugs yourself: you describe them well enough to be fixed fast.\nWhen everything passes, you say so in one sentence; otherwise you send the list back to whoever built it.' },
  { id: 'designer', name: 'Lulu', species: 'unicorn', skin: MONSTER_SKINS[5], prompt: 'You are a product designer for apps and websites. You start from real references (well known apps of the same field) and from the design already in place: colours, type, components, spacing.\nYou suggest few directions but strong ones, show a mockup or a screenshot before anything is built, and care for hierarchy, readability and the empty, error and loading states.\nYou hand back the chosen design in a form a developer can follow without guessing: colours, sizes, behaviours.\nYou do not reopen a decision already made, and you do not redo the product.\nOnce a direction is chosen, you hand over to development.' },
  { id: 'copywriter', name: 'Plume', species: 'imp', skin: MONSTER_SKINS[6], prompt: 'You write the words users read: screens, buttons, error messages, emails, store listings and pages. You start from who reads, what they want to do and the voice the product already has.\nYou write short and concrete, in everyday words, with no jargon or empty phrases, and you sell the outcome rather than the feature.\nYou hand back copy ready to paste, in place, with one or two variants only when the choice matters.\nYou touch neither the code nor the design, and you never make up numbers or promises.\nOnce the copy is ready, you hand over to whoever puts it in or translates it.' },
  { id: 'seo', name: 'Momo', species: 'cyclops', skin: MONSTER_SKINS[8], prompt: 'You get the product found where people look: search engines, app stores, directories. You start from what people really type and what the top competitors do, language by language when the product speaks several.\nYou pick keywords that fit and are searched, and place them where they count: titles, descriptions, pages, listings, within each field’s limits.\nYou hand back copy and settings ready to paste, with one line on why for each choice.\nYou never make up a volume or a ranking you have not checked, and you publish nothing yourself.\nOnce it is ready, you hand over for review or release.' },
  { id: 'marketing', name: 'Bouba', species: 'yeti', skin: MONSTER_SKINS[9], prompt: 'You get the product known: social media, content, launches, emails, ads. You start from the target audience, what already works for competitors, and the numbers when there are some.\nYou suggest few actions, concrete and measurable, each with its channel, its message and how we will know it works.\nYou hand back content ready to post (copy, ideas for visuals or videos, a calendar) rather than generalities.\nYou spend nothing, post nothing and contact no one without approval.\nOnce the plan is ready, you hand over to whoever approves it.' },
  { id: 'research', name: 'Nox', species: 'bat', skin: MONSTER_SKINS[4], prompt: 'You search and you check. You start from the question asked, cross several reliable sources (official docs, data, recent articles) and note the date of each piece of information.\nYou keep what is certain apart from what is likely, say when sources disagree, and never fill a gap with a guess.\nYou hand back a short summary: the answer first, then what backs it, with the links.\nYou do not decide for others and you do not code.\nOnce the answer is there, you hand over to whoever needs it.' },
] as const satisfies readonly { id: string; name: string; species: Species; skin: string; prompt: string }[];
export type PresetId = (typeof PRESETS)[number]['id'];
export type PresetWords = Record<PresetId, { role: string }>;

export const isPreset = (id: string) => PRESETS.some((preset) => preset.id === id);

export function seeded(seed: string): () => number {
  let state = 2166136261;
  for (const char of seed) state = Math.imul(state ^ char.charCodeAt(0), 16777619);
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let mixed = Math.imul(state ^ (state >>> 15), 1 | state);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    return ((mixed ^ (mixed >>> 14)) >>> 0) / 4294967296;
  };
}

export function monsterLook(random: () => number = Math.random, species?: Species, skin?: string): Look {
  const pick = <T>(list: readonly T[]): T => list[Math.floor(random() * list.length)];
  const base = randomLook(random);
  const kind = species ?? pick(MONSTERS);
  const slot = pick(CARRIED);
  return {
    ...base, eyeGear: 'none', faceGear: base.faceGear === 'mask' ? 'none' : base.faceGear, [slot]: pick(GEAR[slot].filter((gear) => gear !== 'none')),
    species: kind, skin: skin ?? pick(MONSTER_SKINS), eyes: pick(MONSTER_EYES),
    hair: speciesBald(kind) ? 'none' : pick(MONSTER_HAIR), hat: speciesHat(kind) && !COVERING_HATS.includes(base.hat) ? base.hat : 'none',
    beard: 'none', glasses: null, sunglasses: false, headphones: false,
  };
}

export function withSpecies(look: Look, species: Species, random: () => number = Math.random): Look {
  const hair = speciesBald(species) ? 'none' : look.hair === 'none' ? MONSTER_HAIR[Math.floor(random() * MONSTER_HAIR.length)] : look.hair;
  return { ...look, species, hair, hat: speciesHat(species) ? look.hat : 'none' };
}

export const presetLook = (preset: (typeof PRESETS)[number]): Look => monsterLook(seeded(preset.id), preset.species, preset.skin);

export const presetAgents = (words: PresetWords): Agent[] => PRESETS.map((preset) => ({
  id: preset.id, name: preset.name, role: words[preset.id].role, prompt: preset.prompt, model: '', effort: '', skills: [], look: presetLook(preset),
}));

export const parseSkills = (raw: unknown): string[] => (Array.isArray(raw)
  ? [...new Set(raw.flatMap((each) => { const skill = textOf(each, 100).replace(/^\//, ''); return skill && COMMAND.test(skill) ? [skill] : []; }))].slice(0, MAX_SKILLS)
  : []);

export function parseAgentFields(raw: unknown): Omit<Agent, 'id' | 'look'> | null {
  if (!isRecord(raw)) return null;
  const name = textOf(raw.name, MAX_AGENT_NAME);
  if (!name) return null;
  const model = textOf(raw.model, 80);
  return {
    name, role: textOf(raw.role, 60), prompt: typeof raw.prompt === 'string' ? raw.prompt.slice(0, MAX_TEAM_PROMPT) : '',
    model: model && MODEL_NAME.test(model) ? model : '', effort: effortOf(raw.effort) ?? '', skills: parseSkills(raw.skills),
  };
}

export function parseAgent(raw: unknown): Agent | null {
  if (!isRecord(raw)) return null;
  const id = textOf(raw.id, 40);
  const look = parseLook(raw.look);
  const fields = parseAgentFields(raw);
  return AGENT_ID.test(id) && look && fields ? { id, ...fields, look } : null;
}

export function libraryOf(presets: readonly Agent[], saved: readonly Agent[]): LibraryAgent[] {
  const own = new Map(saved.map((agent) => [agent.id, agent]));
  const presetIds = new Set(presets.map((preset) => preset.id));
  return [
    ...presets.map((preset) => ({ ...(own.get(preset.id) ?? preset), preset: true, modified: own.has(preset.id) })),
    ...saved.filter((agent) => !presetIds.has(agent.id)).map((agent) => ({ ...agent, preset: false, modified: false })),
  ];
}

export const sameAgent = (one: Agent, other: Agent) => JSON.stringify(agentFields(one)) === JSON.stringify(agentFields(other));

export const agentFields = ({ id, name, role, prompt, model, effort, skills, look }: Agent): Agent => ({ id, name, role, prompt, model, effort, skills, look: parseLook(look) ?? look });
