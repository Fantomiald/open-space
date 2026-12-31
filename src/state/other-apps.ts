import { styleName, type CustomStyle } from '../../shared/custom-style.ts';
import type { Conversation, ConversationCounts, OtherApp, Preferences, RootSuggestion, SessionOptions, WindowStyle } from '../../shared/protocol.ts';
import type { FoundServer } from '../../shared/tools.ts';
import { t } from '../i18n/index.ts';
import { readTheme } from './theme-file.ts';

export const AGENTS = 'agents';
/** The look taken from another app, where a style of Snowkite has its own name. */
export const OWN = 'own';
export type Look = WindowStyle | typeof OWN;
export type PartKind = 'theme' | 'projects' | 'servers' | 'conversations';

export interface AppTheme { app: string; appName: string; name: string; colors: CustomStyle }
export interface Offer { id: string; name: string; parts: { kind: PartKind; key: string; said: string; detail: string }[] }
export interface Others { apps: OtherApp[]; themes: AppTheme[]; conversations: ConversationCounts; recent: Conversation[]; servers: FoundServer[] }

/** What starts once Snowkite is open. */
export type First = { kind: 'resume'; conversation: Conversation } | { kind: 'tour' };

type Left = ReadonlySet<string>;
const LOOKS: WindowStyle[] = ['classic', 'light', 'tokyonight', 'catppuccin', 'github', 'rosepine', 'gruvbox', 'dawn'];
const RESUMED = 3;
const keyOf = (app: string, kind: PartKind) => `${app}.${kind}`;

export function othersOf(found: { apps: OtherApp[]; conversations: ConversationCounts; recent: Conversation[] } | null, servers: FoundServer[]): Others {
  const apps = found?.apps ?? [];
  const themes = apps.flatMap(({ id, name, theme }) => {
    const read = theme && readTheme(theme.text, theme.name);
    return read ? [{ app: id, appName: name, name: theme.name, colors: read.colors }] : [];
  });
  return { apps, themes, conversations: found?.conversations ?? { claude: 0, codex: 0 }, recent: found?.recent ?? [], servers };
}

const serversOf = (others: Others, app: string) => others.servers.filter((server) => server.from === `acp-${app}`);

export function offersOf(others: Others): Offer[] {
  const words = t.onboarding.apps;
  const offers = others.apps.map(({ id, name, projects }): Offer => {
    const theme = others.themes.find((each) => each.app === id);
    const servers = serversOf(others, id);
    return { id, name, parts: [
      ...(theme ? [{ kind: 'theme' as const, key: keyOf(id, 'theme'), said: words.theme(theme.name), detail: theme.name }] : []),
      ...(projects.length ? [{ kind: 'projects' as const, key: keyOf(id, 'projects'), said: words.projects(projects.length), detail: String(projects.length) }] : []),
      ...(servers.length ? [{ kind: 'servers' as const, key: keyOf(id, 'servers'), said: words.servers(servers.length), detail: servers.map((server) => server.name).join(', ') }] : []),
    ] };
  });
  const count = others.conversations.claude + others.conversations.codex;
  if (count && others.recent.length) offers.push({ id: AGENTS, name: words.agents, parts: [{ kind: 'conversations', key: keyOf(AGENTS, 'conversations'), said: words.conversations(count), detail: String(count) }] });
  return offers.filter((offer) => offer.parts.length);
}

/** The first theme that is not left. */
export const appTheme = (others: Others, left: Left) => others.themes.find((theme) => !left.has(keyOf(theme.app, 'theme')));

/** Only those of the apps offered: an agent's own are its business. */
export const takenServers = (others: Others, left: Left) => others.apps.filter((app) => !left.has(keyOf(app.id, 'servers'))).flatMap((app) => serversOf(others, app.id));

const parts = (path: string) => path.split(/[\\/]+/).filter(Boolean);
export function isWithin(path: string, folder: string): boolean {
  const inside = parts(path);
  return parts(folder).every((part, at) => part === inside[at]);
}

const parentOf = (path: string) => path.replace(/[\\/]+[^\\/]+[\\/]*$/, '');
/** A user's whole folder, too wide for the agents. */
const isHome = (folder: string) => parts(folder).length < 2 || /^(?:Users|home)$/.test(parts(parentOf(folder)).at(-1) ?? '');

/** The folders that let the agents into the projects taken: one already suggested that holds them, else the folder they are in. */
export function takenRoots(others: Others, left: Left, suggestions: readonly RootSuggestion[]): string[] {
  const known = suggestions.filter((folder) => folder.projects > 0).map((folder) => folder.path);
  let roots: string[] = [];
  for (const project of others.apps.filter((app) => !left.has(keyOf(app.id, 'projects'))).flatMap((app) => app.projects)) {
    if (roots.some((root) => isWithin(project, root))) continue;
    const parent = parentOf(project);
    const root = known.find((folder) => isWithin(project, folder)) ?? (isHome(parent) ? project : parent);
    roots = [...roots.filter((each) => !isWithin(each, root)), root];
  }
  return roots;
}

export interface LookTile { id: Look; name: string; colors?: CustomStyle }

/** The styles offered, those shown first in the settings; one gives way to the theme of another app. */
export function lookTiles(own: AppTheme | undefined): LookTile[] {
  const shipped = LOOKS.map((id): LookTile => ({ id, name: t.settings.prefs.rows.windowStyle.options[id] })).filter((tile) => tile.name !== own?.name);
  return [...(own ? [{ id: OWN, name: own.name, colors: own.colors } as const] : []), ...shipped].slice(0, LOOKS.length);
}

export function lookWishes(look: Look, own: AppTheme | undefined): Partial<Pick<Preferences, 'windowStyle' | 'customStyles' | 'customStyleId'>> {
  if (look !== OWN) return { windowStyle: look };
  if (!own) return {};
  const id = `style-${Date.now().toString(36)}`;
  return { windowStyle: 'custom', customStyles: [{ id, name: styleName(own.name), colors: own.colors }], customStyleId: id };
}

/** The latest conversations that can go on: their agent is ready, their folder one the agents may work in. */
export function resumable(others: Others, left: Left, ready: readonly string[], roots: readonly string[]): Conversation[] {
  if (left.has(keyOf(AGENTS, 'conversations'))) return [];
  return others.recent.filter(({ cwd, provider }) => cwd && ready.includes(provider ?? 'claude') && roots.some((root) => isWithin(cwd, root))).slice(0, RESUMED);
}

export function firstOptions(first: First, { defaultFolder, model, permissionMode }: Pick<Preferences, 'defaultFolder' | 'model' | 'permissionMode'>): SessionOptions {
  if (first.kind === 'tour') return { cwd: defaultFolder, model, permissionMode, text: t.onboarding.launch.tourPrompt };
  const { id, cwd, provider } = first.conversation;
  return { cwd: cwd ?? defaultFolder, model, permissionMode, resumeId: id, ...(provider ? { provider } : {}) };
}
