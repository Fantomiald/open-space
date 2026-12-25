// What an agent may do through a mod (the MCP server's read_mod and act_on_mod): the operations of its service
// (server/mod-services.ts), told in words, and what any mod's page saved. A service added there is reached here once it
// describes its operations: nothing else is written for it.
import { GH_ACCOUNT, type ModInfo } from '../shared/mods.ts';
import type { Json } from './json.ts';

export interface ModAction { name: string; writes: boolean; does: string; args: Record<string, string> }

const reads = (name: string, does: string, args: Record<string, string> = {}): ModAction => ({ name, writes: false, does, args });
const writes = (name: string, does: string, args: Record<string, string> = {}): ModAction => ({ name, writes: true, does, args });

const KEY = { key: 'the ticket\'s key, e.g. WEB-12' };
const TICKETS: ModAction[] = [
  reads('me', 'Who the account is.'),
  reads('tickets', 'Lists tickets, the last changed first.', { mine: 'true: only the user\'s', query: 'words of the title, or a key (optional)' }),
  reads('ticket', 'A ticket whole: text, comments, moves (where it can go), fields (its own fields, with their name, kind, value and options).', KEY),
  reads('moves', 'Where a ticket can go now; needs: the fields a move asks for.', KEY),
  reads('people', 'Who a ticket can be given to.', KEY),
  reads('projects', 'Where a ticket can be created.'),
  reads('kinds', 'The kinds of ticket of a project.', { project: 'its id, from projects' }),
  reads('needs', 'The fields a new ticket must have.', { project: 'its id, from projects', kind: 'its id, from kinds' }),
  writes('set', 'Fills or empties one of the ticket\'s fields, whatever it is called there.', { ...KEY, field: 'its name or id, e.g. "Deliverable URL"', value: 'as its kind wants: text, number, address, date as YYYY-MM-DD, option by name, list of options; null empties it. For links, an address to add' }),
  writes('move', 'Changes a ticket\'s status. When the service refuses, the answer names the fields to fill: ask again with set.', { ...KEY, move: 'the status wanted, by name, or a move\'s id', set: 'fields to fill first, {"field name": value} (optional)' }),
  writes('assign', 'Gives a ticket to someone.', { ...KEY, person: 'their id, from people or the ticket\'s own people; null for nobody' }),
  writes('prioritize', 'Changes a ticket\'s priority.', { ...KEY, priority: 'its id, from the ticket\'s priorities' }),
  writes('label', 'Adds or removes a label.', { ...KEY, label: 'the label', on: 'true to add, false to remove' }),
  writes('estimate', 'Changes a ticket\'s points.', { ...KEY, points: 'a number, or null' }),
  writes('comment', 'Writes a comment on a ticket, in the user\'s name.', { ...KEY, text: 'the comment' }),
  writes('create', 'Creates a ticket, given to the user.', { project: 'its id, from projects', kind: 'its id, from kinds', title: 'the title', text: 'the description (optional)', set: 'its other fields, {"field name": value} (optional)' }),
];
const LINEAR_LACKS = new Set(['me', 'needs', 'people']);

const ORGANIZATION = { organization: 'its slug, from setup' };
const ERROR = { ...ORGANIZATION, id: 'the issue\'s short id, e.g. WEB-1A' };
const SENTRY: ModAction[] = [
  reads('setup', 'The organizations and projects of the account: call it first.', { organization: 'a slug (optional)' }),
  reads('issues', 'Lists issues.', { ...ORGANIZATION, project: 'its slug (optional)', status: 'open, resolved or ignored', mine: 'true: only the user\'s', text: 'words searched (optional)', sort: 'date, new, freq or user' }),
  reads('figures', 'How many issues are new since yesterday, and how many are the user\'s.', { ...ORGANIZATION, project: 'its slug (optional)' }),
  reads('issue', 'An issue and its last event: stack trace, breadcrumbs.', ERROR),
  reads('notes', 'The comments on an issue.', ERROR),
  reads('members', 'Who an issue can be given to.', { ...ORGANIZATION, project: 'its slug' }),
  writes('change', 'Resolves, reopens, ignores, assigns or prioritizes an issue.', { ...ERROR, kind: 'resolve, reopen, ignore, assign or prioritize', value: 'resolve: "next" for the next release (optional); ignore: "day" or "count" (100 more times), else forever; assign: a key from members, "" for nobody; prioritize: high, medium or low' }),
  writes('note', 'Writes a comment on an issue, in the user\'s name.', { ...ERROR, text: 'the comment' }),
];

const PLACES = { state: 'open (default) or closed', repos: 'a list of owner/repo (optional)', owners: 'a list of owners (optional)' };
const GITHUB: ModAction[] = [
  reads('me', 'Who the account is.'),
  reads('pulls', 'Lists pull requests, with their checks and reviews.', { role: 'author (default), review, assigned, involved, or all (with repos or owners)', ...PLACES, state: 'open (default), closed or merged' }),
  reads('issues', 'Lists issues.', { role: 'author (default), assigned, involved, or all (with repos or owners)', ...PLACES }),
];

export const SERVICE_ACTIONS = { jira: TICKETS, linear: TICKETS.filter(({ name }) => !LINEAR_LACKS.has(name)), sentry: SENTRY, github: GITHUB } as const satisfies Record<NonNullable<ModInfo['connection']>, ModAction[]>;

/** What any mod's page saved with the kit's OpenSpace.store: a kanban's tasks, a list. */
export const SAVED = 'saved';
export const SAVE = 'save';
const KEPT: ModAction[] = [
  reads(SAVED, 'What the mod\'s page saved: the names, or the value under one.', { name: 'one of the names (optional)' }),
  writes(SAVE, 'Replaces the value under a name, shown at once in the mod: read it first, and give it back whole in the same shape.', { name: 'the name', value: 'the whole new value' }),
];

/** Whether its service is reached from here: Jira by any connection, the others by an account of the Tools page or gh, a key being used by the mod's page alone. */
export const isReached = ({ connection, connected, uses }: ModInfo) => !!connection && connected && (connection === 'jira' || !!uses) && (connection === 'github') === (uses === GH_ACCOUNT);

export const actionsOf = (mod: ModInfo): ModAction[] => [...(isReached(mod) && mod.connection ? SERVICE_ACTIONS[mod.connection] : []), ...KEPT];

/** The actions as an agent reads them. */
export const toldActions = (actions: readonly ModAction[], writing: boolean) => actions.filter((each) => each.writes === writing).map(({ name, does, args }): Json => ({ action: name, does, ...(Object.keys(args).length ? { args } : {}) }));
