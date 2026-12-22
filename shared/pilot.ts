// The pull request pilot (server/pilot.ts): what it may do on a session's pull request, its guards, and the rule of
// each repository. The settings hold the defaults (Preferences.pilot); each pull request keeps its own state
// (PullRequestLink.pilot), first taken from them and from its repository's rule, then changed in its panel.

/** What the pilot may do on its own: wake the session for a failed check, a review asking for changes or a conflict, and merge. */
export const PILOT_ACTIONS = ['fixChecks', 'answerReviews', 'resolveConflicts', 'mergeWhenGreen'] as const;
export type PilotAction = (typeof PILOT_ACTIONS)[number];
export type PilotActions = Record<PilotAction, boolean>;

/** The wakes a pull request may cost before the pilot stops. */
export const PILOT_ATTEMPTS = [1, 2, 3, 5] as const;
/** What the turns the pilot starts may spend on one pull request, in dollars at list prices. */
export const PILOT_BUDGETS = [0.5, 1, 2, 5, 10] as const;
/** Past its attempts or its budget: stop and tell the user, or stop and ask them whether to go on. */
export const PILOT_BEYOND = ['stop', 'ask'] as const;
export type PilotBeyond = (typeof PILOT_BEYOND)[number];
/** Whether the session shows its fix and its answers and waits for the user before it writes to GitHub, or pushes and answers by itself. */
export const PILOT_PUBLISH = ['ask', 'auto'] as const;
export type PilotPublish = (typeof PILOT_PUBLISH)[number];
/** A repository's rule: the settings' defaults, everything up to the merge without asking, or never anything. */
export const PILOT_REPO_RULES = ['default', 'always', 'never'] as const;
export type PilotRepoRule = (typeof PILOT_REPO_RULES)[number];

/** At most this many repositories have a rule of their own. */
export const MAX_PILOT_REPOS = 50;

export interface PilotPreferences {
  /** the pilot is on for each pull request a session links from now on */
  newPullRequests: boolean;
  actions: PilotActions;
  attempts: number;
  budget: number;
  beyond: PilotBeyond;
  /** what a woken session does with its work, on the repositories without a rule of their own (pilotPublishes) */
  publish: PilotPublish;
  /** the rule of a repository, by its key (repoKey: "owner/repo", or "owner/*" for all of an owner's) */
  repos: Record<string, PilotRepoRule>;
}

export const DEFAULT_PILOT_ACTIONS: PilotActions = { fixChecks: true, answerReviews: true, resolveConflicts: true, mergeWhenGreen: false };

export const DEFAULT_PILOT_PREFERENCES: PilotPreferences = {
  newPullRequests: false, actions: DEFAULT_PILOT_ACTIONS, attempts: 3, budget: 2, beyond: 'stop', publish: 'ask', repos: {},
};


/** Why the pilot stopped on a pull request: its attempts are used, or its budget is spent. */
export type PilotStop = 'attempts' | 'budget';

/** The pilot of one pull request. */
export interface PilotState {
  on: boolean;
  actions: PilotActions;
  /** the wakes it cost so far */
  attempts: number;
  /** what the turns it started spent, in dollars */
  costUsd: number;
  /** what the session had spent when the pilot last woke it: that turn's cost is counted once the session rests */
  spentAt?: number;
  /** stopped past its guards, until the user lets it go on */
  stopped?: PilotStop;
  /** how many times the user let it go on past its guards: each adds the attempts and the budget again */
  granted?: number;
  /** the head commit it asked GitHub to merge once allowed */
  mergeAsked?: string;
  /** the head commit it last woke the session for a conflict on */
  conflictAt?: string;
  /** the head commit it last woke the session for failed checks on; gone once its checks no longer fail */
  checksAt?: string;
  /** the time of the latest review asking for changes it dealt with ('' when GitHub gave none) */
  reviewAt?: string;
  /** merged while the session was at work: it rests and its worktree is tidied once it is done */
  finishing?: true;
}

const OWNER_REPO = /^[\w.-]+\/(?:[\w.-]+|\*)$/;

/** The key of a repository's rule: "owner/repo" in lower case. */
export const repoKey = (repo: string) => repo.trim().toLowerCase();

/** Whether a key names a repository, or all of an owner's ("owner/*"). */
export const isRepoKey = (key: string) => OWNER_REPO.test(key) && !key.split('/').some((part) => part === '.' || part === '..');

/** The rule of a repository: its own, else its owner's ("owner/*"), else the defaults. */
export function pilotRule(preferences: PilotPreferences, repo: string): PilotRepoRule {
  const key = repoKey(repo);
  const own = preferences.repos[key] ?? preferences.repos[`${key.split('/')[0]}/*`];
  return own ?? 'default';
}

/** Whether a session the pilot woke may push and answer on this repository without the user's go. */
export const pilotPublishes = (preferences: PilotPreferences, repo: string): boolean => {
  const rule = pilotRule(preferences, repo);
  return rule === 'always' || (rule === 'default' && preferences.publish === 'auto');
};

/** The pilot of a pull request just linked: from its repository's rule, else from the settings. */
export function initialPilot(preferences: PilotPreferences, repo: string): PilotState {
  const rule = pilotRule(preferences, repo);
  const actions = rule === 'always' ? { fixChecks: true, answerReviews: true, resolveConflicts: true, mergeWhenGreen: true } : { ...preferences.actions };
  return { on: rule === 'always' || (rule === 'default' && preferences.newPullRequests), actions, attempts: 0, costUsd: 0 };
}

/** The attempts and the budget a pull request has now: the settings', once more for each time the user let it go on. */
export function pilotLimits(preferences: PilotPreferences, state: PilotState): { attempts: number; budget: number } {
  const rounds = 1 + (state.granted ?? 0);
  return { attempts: preferences.attempts * rounds, budget: preferences.budget * rounds };
}

/** What stops the pilot before one more wake, given what the running turn spent so far (`running`); null: it may go on. */
export function pilotStop(preferences: PilotPreferences, state: PilotState, running = 0): PilotStop | null {
  const limits = pilotLimits(preferences, state);
  if (state.attempts >= limits.attempts) return 'attempts';
  return state.costUsd + running >= limits.budget ? 'budget' : null;
}

const isObject = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value);
const finite = (value: unknown) => (typeof value === 'number' && Number.isFinite(value) && value >= 0 ? value : undefined);

function parseActions(raw: unknown, fallback: PilotActions): PilotActions {
  const found = isObject(raw) ? raw : {};
  return Object.fromEntries(PILOT_ACTIONS.map((action) => [action, typeof found[action] === 'boolean' ? found[action] : fallback[action]])) as PilotActions;
}

/** The pilot's settings found in untrusted JSON, each field checked, the defaults for the rest. */
export function parsePilotPreferences(raw: unknown): PilotPreferences {
  if (!isObject(raw)) return DEFAULT_PILOT_PREFERENCES;
  const repos = isObject(raw.repos)
    ? Object.fromEntries(Object.entries(raw.repos).map(([key, rule]) => [repoKey(key), rule] as const)
      .filter(([key, rule]) => isRepoKey(key) && PILOT_REPO_RULES.some((each) => each === rule)).slice(0, MAX_PILOT_REPOS)) as Record<string, PilotRepoRule>
    : {};
  return {
    newPullRequests: typeof raw.newPullRequests === 'boolean' ? raw.newPullRequests : DEFAULT_PILOT_PREFERENCES.newPullRequests,
    actions: parseActions(raw.actions, DEFAULT_PILOT_ACTIONS),
    attempts: PILOT_ATTEMPTS.find((each) => each === raw.attempts) ?? DEFAULT_PILOT_PREFERENCES.attempts,
    budget: PILOT_BUDGETS.find((each) => each === raw.budget) ?? DEFAULT_PILOT_PREFERENCES.budget,
    beyond: PILOT_BEYOND.find((each) => each === raw.beyond) ?? DEFAULT_PILOT_PREFERENCES.beyond,
    publish: PILOT_PUBLISH.find((each) => each === raw.publish) ?? DEFAULT_PILOT_PREFERENCES.publish,
    repos,
  };
}

/** A pull request's pilot as saved in sessions.json; undefined when there is none. */
export function parsePilotState(raw: unknown): PilotState | undefined {
  if (!isObject(raw) || typeof raw.on !== 'boolean') return undefined;
  const sha = (value: unknown) => (typeof value === 'string' && /^[\da-f]{4,100}$/i.test(value) ? value : undefined);
  const spentAt = finite(raw.spentAt);
  const granted = finite(raw.granted);
  const mergeAsked = sha(raw.mergeAsked);
  const conflictAt = sha(raw.conflictAt);
  const checksAt = sha(raw.checksAt);
  return {
    on: raw.on, actions: parseActions(raw.actions, { fixChecks: false, answerReviews: false, resolveConflicts: false, mergeWhenGreen: false }),
    attempts: Math.floor(finite(raw.attempts) ?? 0), costUsd: finite(raw.costUsd) ?? 0,
    ...(spentAt !== undefined ? { spentAt } : {}),
    ...(raw.stopped === 'attempts' || raw.stopped === 'budget' ? { stopped: raw.stopped } : {}),
    ...(granted ? { granted: Math.floor(granted) } : {}),
    ...(mergeAsked ? { mergeAsked } : {}),
    ...(conflictAt ? { conflictAt } : {}),
    ...(checksAt ? { checksAt } : {}),
    ...(typeof raw.reviewAt === 'string' && raw.reviewAt.length <= 100 ? { reviewAt: raw.reviewAt } : {}),
    ...(raw.finishing === true ? { finishing: true as const } : {}),
  };
}
