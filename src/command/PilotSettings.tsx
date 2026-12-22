// Settings > Review and pull requests: the pull request pilot's defaults, its guards and the rule of each repository
// (Preferences.pilot, shared/pilot.ts). One row each, in the family of the settings' rows.
import { type ReactNode, useState } from 'react';
import {
  DEFAULT_PILOT_PREFERENCES, isRepoKey, MAX_PILOT_REPOS, PILOT_ATTEMPTS, PILOT_BEYOND, PILOT_BUDGETS, PILOT_PUBLISH, PILOT_REPO_RULES, pilotRule, repoKey,
  type PilotAction, type PilotPreferences, type PilotRepoRule,
} from '../../shared/pilot.ts';
import { t } from '../i18n/index.ts';
import { formatDollars } from '../lib/format.ts';
import { pilotRepos } from '../state/pilot.ts';
import { useSessions } from '../state/sessions.ts';
import { BellIcon, BranchIcon, CheckIcon, CloseIcon, CostIcon, GuardIcon, MergeIcon, MessageIcon, PlusIcon, PullRequestIcon, RefreshIcon, TimerIcon } from './Icons.tsx';
import { Choice, Row } from './PrefsRow.tsx';
import { Switch } from './Switch.tsx';

const ACTION_ROWS = { pilotFixChecks: 'fixChecks', pilotAnswerReviews: 'answerReviews', pilotResolveConflicts: 'resolveConflicts', pilotMergeWhenGreen: 'mergeWhenGreen' } as const satisfies Record<string, PilotAction>;
const ACTION_ICONS: Record<PilotAction, () => ReactNode> = { fixChecks: CheckIcon, answerReviews: MessageIcon, resolveConflicts: RefreshIcon, mergeWhenGreen: MergeIcon };

export type PilotRowId = 'pilotNew' | keyof typeof ACTION_ROWS | 'pilotPublish' | 'pilotAttempts' | 'pilotBudget' | 'pilotBeyond' | 'pilotRepos';

/** One row of the pilot's settings; `pilot` absent (an older server): its defaults. */
export function PilotRow({ id, pilot = DEFAULT_PILOT_PREFERENCES, onChange, flash }: { id: PilotRowId; pilot?: PilotPreferences; onChange: (pilot: PilotPreferences) => void; flash: boolean }) {
  const rows = t.settings.prefs.rows;
  const set = (changes: Partial<PilotPreferences>) => onChange({ ...pilot, ...changes });
  const labelledBy = `setting-${id}-title`;
  switch (id) {
    case 'pilotNew': return (
      <Row id={id} flash={flash} icon={<PullRequestIcon />} title={rows.pilotNew.title} hint={rows.pilotNew.hint}>
        <Switch checked={pilot.newPullRequests} onChange={(newPullRequests) => set({ newPullRequests })} label={rows.pilotNew.title} />
      </Row>
    );
    case 'pilotFixChecks': case 'pilotAnswerReviews': case 'pilotResolveConflicts': case 'pilotMergeWhenGreen': {
      const action = ACTION_ROWS[id];
      const Icon = ACTION_ICONS[action];
      return (
        <Row id={id} flash={flash} sub icon={<Icon />} title={rows[id].title} hint={rows[id].hint}>
          <Switch checked={pilot.actions[action]} onChange={(on) => set({ actions: { ...pilot.actions, [action]: on } })} label={rows[id].title} />
        </Row>
      );
    }
    case 'pilotPublish': return (
      <Row id={id} flash={flash} icon={<GuardIcon />} title={rows.pilotPublish.title} hint={rows.pilotPublish.hint}>
        <Choice labelledBy={labelledBy} value={pilot.publish} onChange={(publish) => set({ publish })} options={PILOT_PUBLISH.map((choice) => [choice, rows.pilotPublish.options[choice]] as const)} />
      </Row>
    );
    case 'pilotAttempts': return (
      <Row id={id} flash={flash} icon={<TimerIcon />} title={rows.pilotAttempts.title} hint={rows.pilotAttempts.hint}>
        <Choice mono labelledBy={labelledBy} value={String(pilot.attempts)} onChange={(value) => set({ attempts: Number(value) })} options={PILOT_ATTEMPTS.map((count) => [String(count), String(count)] as const)} />
      </Row>
    );
    case 'pilotBudget': return (
      <Row id={id} flash={flash} icon={<CostIcon />} title={rows.pilotBudget.title} hint={rows.pilotBudget.hint}>
        <select aria-labelledby={labelledBy} value={pilot.budget} onChange={(e) => set({ budget: Number(e.target.value) })}>
          {PILOT_BUDGETS.map((dollars) => <option key={dollars} value={dollars}>{formatDollars(dollars)}</option>)}
        </select>
      </Row>
    );
    case 'pilotBeyond': return (
      <Row id={id} flash={flash} icon={<BellIcon muted={false} />} title={rows.pilotBeyond.title}>
        <Choice labelledBy={labelledBy} value={pilot.beyond} onChange={(beyond) => set({ beyond })} options={PILOT_BEYOND.map((choice) => [choice, rows.pilotBeyond.options[choice]] as const)} />
      </Row>
    );
    case 'pilotRepos': return <PilotRepos pilot={pilot} onChange={(repos) => set({ repos })} flash={flash} />;
  }
}

/** The rule of each repository: those set, those of the linked pull requests; and a field to add one. */
function PilotRepos({ pilot, onChange, flash }: { pilot: PilotPreferences; onChange: (repos: Record<string, PilotRepoRule>) => void; flash: boolean }) {
  const words = t.settings.prefs.rows.pilotRepos;
  const sessions = useSessions((s) => s.sessions);
  const [adding, setAdding] = useState('');
  const linked = Object.values(sessions).flatMap((session) => session.pullRequests ?? []);
  const repos = pilotRepos(pilot, linked);
  const shownRule = (key: string): PilotRepoRule => pilot.repos[key] ?? 'default';
  const setRule = (key: string, rule: PilotRepoRule) => onChange({ ...pilot.repos, [key]: rule });
  const forget = (key: string) => onChange(Object.fromEntries(Object.entries(pilot.repos).filter(([each]) => each !== key)));
  const typed = repoKey(adding);
  const valid = isRepoKey(typed) && Object.keys(pilot.repos).length < MAX_PILOT_REPOS;
  const add = () => {
    if (!valid) return;
    if (!pilot.repos[typed]) setRule(typed, 'default');
    setAdding('');
  };
  return (
    <>
      {repos.map((key) => {
        const own = pilot.repos[key];
        const effective = key.endsWith('/*') ? shownRule(key) : pilotRule(pilot, key);
        const hint = !own && effective !== 'default' ? words.inherits(words.options[effective]) : undefined;
        return (
          <Row key={key} id={`pilotRepos-${key}`} flash={flash} icon={<BranchIcon />} title={key} hint={hint}>
            <span className="cp-pilot-repo">
              <Choice labelledBy={`setting-pilotRepos-${key}-title`} value={shownRule(key)} onChange={(rule) => setRule(key, rule)} options={PILOT_REPO_RULES.map((rule) => [rule, words.options[rule]] as const)} />
              {own && <button type="button" className="cp-icon-button" aria-label={words.remove(key)} title={words.remove(key)} onClick={() => forget(key)}><CloseIcon /></button>}
            </span>
          </Row>
        );
      })}
      <Row id="pilotRepos" flash={flash} icon={<GuardIcon />} title={words.title} hint={adding && !valid ? words.invalid : words.hint}>
        <form className="cp-pilot-repo" onSubmit={(e) => { e.preventDefault(); add(); }}>
          <input aria-labelledby="setting-pilotRepos-title" value={adding} placeholder={words.placeholder} spellCheck={false} autoCapitalize="none" onChange={(e) => setAdding(e.target.value)} />
          <button type="submit" className="cp-button" disabled={!valid}><PlusIcon />{words.add}</button>
        </form>
      </Row>
    </>
  );
}
