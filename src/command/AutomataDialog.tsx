import { useEffect, useMemo, useState } from 'react';
import { automatonPersonId, roleLabel, type AutomatonRun } from '../../shared/automata.ts';
import { inputOf, type Trigger, type TriggerAuthor, type TriggerInput } from '../../shared/triggers.ts';
import { locale, t } from '../i18n/index.ts';
import { capitalized, formatAgo, formatClock, formatDuration, homeRelative } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { agentName } from '../state/agent-name.ts';
import { allRuns, roleOf } from '../state/automata.ts';
import { buildFeed } from '../state/feed.ts';
import { useSessions } from '../state/sessions.ts';
import { dayGroups, monthlyOf, scheduleOf, versionChanges } from '../state/triggers.ts';
import { AgentMark } from './AgentMark.tsx';
import { Feed } from './Feed.tsx';
import { AutomatonIcon, ClockIcon, FolderIcon, PipelineIcon, RestoreIcon, TerminalIcon, UndoIcon, WebhookIcon } from './Icons.tsx';
import { ModMark } from './ModLogo.tsx';
import { PanelPart } from './Place.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { Segmented } from './Segmented.tsx';
import { useCan } from './useCan.ts';

const MODEL_FAMILIES = ['opus', 'sonnet', 'haiku', 'fable'];

const familyOf = (model: string) => capitalized(MODEL_FAMILIES.find((family) => model.toLowerCase().includes(family)) ?? model);

/** The agent and the model the runs of an automation work on. */
export function useRunsOn({ provider, model }: Pick<TriggerInput, 'provider' | 'model'>): string {
  const preferences = useSessions((s) => s.preferences);
  if (provider) return [agentName(provider, preferences), model].filter(Boolean).join(' ');
  const wanted = model || preferences.model;
  return wanted ? familyOf(wanted) : agentName('claude', preferences);
}

export const KindIcon = ({ trigger }: { trigger: Pick<Trigger, 'kind'> }) => (trigger.kind === 'webhook' ? <WebhookIcon /> : <ClockIcon />);

export function TriggerIcon({ trigger }: { trigger: Trigger }) {
  const mod = useSessions((s) => s.mods?.find((each) => each.trigger === trigger.id || each.refreshTrigger === trigger.id));
  if (mod) return <ModMark mod={mod} />;
  if (trigger.script?.only) return <TerminalIcon />;
  return trigger.team ? <PipelineIcon /> : <KindIcon trigger={trigger} />;
}

export function TriggerFace({ trigger }: { trigger: Trigger }) {
  const ofMod = useSessions((s) => s.mods?.some((each) => each.trigger === trigger.id || each.refreshTrigger === trigger.id));
  if (ofMod || trigger.script?.only) return <TriggerIcon trigger={trigger} />;
  return <AgentMark name={trigger.name} about={[trigger.prompt]} />;
}

/** A list typed one name per line, sent as its lines that are not blank (a line being written stays as typed). */
export function LinesField({ value, label, placeholder, onChange }: { value: readonly string[]; label: string; placeholder: string; onChange: (lines: string[]) => void }) {
  const [text, setText] = useState(value.join('\n'));
  const type = (typed: string) => { setText(typed); onChange(typed.split('\n').map((line) => line.trim()).filter(Boolean)); };
  return <textarea className="cp-trigger__body" rows={Math.min(Math.max(text.split('\n').length, 2), 12)} spellCheck={false} value={text} placeholder={placeholder} aria-label={label} onChange={(e) => type(e.target.value)} />;
}

export function scheduleLabel(trigger: Pick<TriggerInput, 'kind' | 'cron'>): string {
  const words = t.automata.triggers, fields = words.fields;
  if (trigger.kind === 'webhook') return words.webhook;
  const clock = (hour: number, minute: number) => formatClock(new Date().setHours(hour, minute, 0, 0));
  const schedule = scheduleOf(trigger.cron);
  if (schedule.kind === 'custom') {
    const monthly = monthlyOf(trigger.cron);
    return monthly ? `${words.monthly(monthly.day)}, ${clock(monthly.hour, monthly.minute)}` : words.cron(trigger.cron);
  }
  if (schedule.kind === 'hours') return fields.frequencies[`hours${schedule.every}`];
  const time = clock(schedule.hour, schedule.minute);
  if (schedule.days.length === 7) return `${fields.frequencies.daily}, ${time}`;
  const names = t.automata.board.days;
  const days = dayGroups(schedule.days)
    .map((group) => (group.length > 1 ? `${names[group[0]]}-${names[group[group.length - 1]]}` : names[group[0]]))
    .join(', ');
  return `${capitalized(days)}, ${time}`;
}

export function dayLabel(at: number, now: number): string {
  const startOf = (time: number) => new Date(time).setHours(0, 0, 0, 0);
  const days = Math.round((startOf(at) - startOf(now)) / 86_400_000);
  const day = days <= 1 ? new Intl.RelativeTimeFormat(locale(), { numeric: 'auto' }).format(days, 'day') : new Date(at).toLocaleDateString(locale(), { weekday: 'long' });
  return `${day} ${formatClock(at)}`;
}

function authorName(by: TriggerAuthor): string {
  const authors = t.automata.triggers.authors;
  return by.kind === 'session' || by.kind === 'messenger' ? authors[by.kind](by.name) : authors[by.kind];
}

/** The versions of an automation replaced from somewhere else, to put one back. */
export function TriggerHistory({ trigger }: { trigger: Trigger }) {
  const versions = useSessions((s) => s.triggers.history[trigger.id]);
  const restoreTrigger = useSessions((s) => s.restoreTrigger);
  const now = useNow(30_000);
  const words = t.automata.triggers.history;
  const names = t.automata.triggers.fieldNames;
  if (!versions?.length) return null;
  const current = inputOf(trigger);
  return (
    <PanelPart title={words.title}>
      <p className="cp-autos__note">{words.hint}</p>
      <ul className="cp-block cp-autos__versions">
        {versions.map((version) => {
          const changes = versionChanges(version.input, current);
          return (
            <li key={version.at}>
              <span className="cp-autos__version-text">
                <b>{words.replacedBy(authorName(version.by), formatAgo(now - version.at))}</b>
                {changes.length > 0 && <small>{words.changed(changes.map((field) => names[field]).join(', '))}</small>}
                {changes.includes('prompt') && (
                  <details className="cp-autos__previous">
                    <summary>{words.previousPrompt}</summary>
                    <p>{version.input.prompt}</p>
                  </details>
                )}
              </span>
              <button type="button" className="cp-button" data-size="small" title={words.restoreHint} disabled={changes.length === 0} onClick={() => restoreTrigger(trigger.id, version.at)}>
                <UndoIcon />{words.restore}
              </button>
            </li>
          );
        })}
      </ul>
    </PanelPart>
  );
}

export function DeletedTriggers({ onRestore }: { onRestore: () => void }) {
  const deleted = useSessions((s) => s.triggers.deleted);
  const restoreTrigger = useSessions((s) => s.restoreTrigger);
  const manages = useCan('saveTrigger');
  const now = useNow(30_000);
  const words = t.automata.triggers.deleted;
  if (!manages || !deleted.length) return null;
  return (
    <section className="cp-autos__deleted" aria-label={words.title}>
      <div className="cp-autos__head"><h3>{words.title}</h3></div>
      <ul className="cp-block">
        {deleted.map(({ at, by, trigger }) => (
          <li key={`${trigger.id}:${at}`}>
            <span className="cp-autos__tile"><KindIcon trigger={trigger} /></span>
            <span className="cp-autos__name">
              <b>{trigger.name}</b>
              <small>{words.by(authorName(by), formatAgo(now - at))}</small>
            </span>
            <button type="button" className="cp-icon-button" aria-label={`${words.restore} ${trigger.name}`} title={words.restoreHint(trigger.name)} onClick={() => { onRestore(); restoreTrigger(trigger.id, at); }}>
              <RestoreIcon />
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** A run's role, as people read it. */
const roleName = (run: AutomatonRun) => roleLabel(run.role || run.task || run.id);

/** The external runs, read only: those at work and the last ended, and for the one picked its role, task and thread. */
export function RunsPage() {
  const state = useSessions((s) => s.automata);
  const picked = useSessions((s) => s.automatonId);
  const pickedAgent = useSessions((s) => s.automatonAgent);
  const folder = useSessions((s) => s.preferences.automataFolder);
  const openAutomata = useSessions((s) => s.openAutomata);
  const words = t.automata.runs;
  const runs = allRuns(state);
  const run = runs.find((candidate) => candidate.id === picked) ?? state.running[0] ?? state.recent[0] ?? null;
  // opened without a run: the first one is shown, its thread asked for
  useEffect(() => { if (run && run.id !== picked) openAutomata(true, run.id); }, [run, picked, openAutomata]);
  return (
    <>
      {state.folder !== 'ok' ? (
        <div className="cp-prefs__content"><EmptyState icon={<FolderIcon />} title={t.common.empty.externalRuns} text={state.folder === 'off' ? words.off : words.missing(homeRelative(folder))} /></div>
      ) : (
        <div className="cp-automata">
          <nav className="cp-automata__runs" aria-label={t.automata.tabs.runs}>
            <h3>{words.running}</h3>
            {state.running.length ? <RunList runs={state.running} current={run?.id ?? null} /> : <p className="cp-muted">{words.noneRunning}</p>}
            <h3>{words.recent}</h3>
            {state.recent.length ? <RunList runs={state.recent} current={run?.id ?? null} /> : <p className="cp-muted">{words.none}</p>}
          </nav>
          {run ? <RunDetail key={`${run.id}/${pickedAgent ?? ''}`} run={run} /> : <p className="cp-muted">{words.pick}</p>}
        </div>
      )}
    </>
  );
}

function RunList({ runs, current }: { runs: readonly AutomatonRun[]; current: string | null }) {
  const openAutomata = useSessions((s) => s.openAutomata);
  const now = useNow(30_000);
  return (
    <ul>
      {runs.map((run) => (
        <li key={run.id}>
          <button type="button" className="cp-automata__run" aria-current={run.id === current || undefined} data-status={run.status} onClick={() => openAutomata(true, run.id)}>
            <span className="cp-automata__run-role"><AutomatonIcon />{roleName(run)}</span>
            <span className="cp-automata__run-task">{run.task || homeRelative(run.cwd) || run.id}</span>
            <span className="cp-automata__run-when">{t.automata.runs.status[run.status]} · {formatDuration(now - (run.endedAt ?? run.startedAt))}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}

function RunDetail({ run }: { run: AutomatonRun }) {
  const state = useSessions((s) => s.automata);
  const log = useSessions((s) => s.automatonLogs[run.id]);
  // a click on a sub-agent in the room opens its run on its thread
  const [agent, setAgent] = useState<string | null>(() => useSessions.getState().automatonAgent);
  const now = useNow(10_000);
  const words = t.automata.runs;
  const role = roleOf(state, run.role);
  const feed = useMemo(() => buildFeed(log?.events ?? []), [log]);
  const subagents = feed.items.filter((item) => item.kind === 'subagent');
  // a sub-agent is named after its role (server/flows/src/automation/watch/automata.rs): .claude/agents says what it is for
  const agentName = subagents.find((item) => item.agentId === agent)?.name;
  const agentRole = agentName ? state.roles.find((candidate) => roleLabel(candidate.name) === agentName) : undefined;
  const running = run.status === 'running';
  const hasTranscript = /^[0-9a-f-]{36}$/.test(run.sessionId) && run.cwd !== '';

  return (
    <section className="cp-automata__detail" aria-label={roleName(run)}>
      <header className="cp-automata__head">
        <h3><AutomatonIcon />{roleName(run)}</h3>
        <span className="cp-automata__status" data-status={run.status}>{words.status[run.status]}</span>
        <span className="cp-muted">{running ? words.started(formatDuration(now - run.startedAt)) : run.endedAt ? words.lasted(formatDuration(run.endedAt - run.startedAt)) : ''}</span>
      </header>
      <dl className="cp-automata__facts">
        {run.role && (
          <>
            <dt>{words.role}</dt>
            <dd>
              {role?.description || words.noRole}
              {role?.model && <span className="cp-automata__meta">{words.model(role.model)}</span>}
            </dd>
          </>
        )}
        <dt>{words.task}</dt>
        <dd>{run.task || words.noTask}</dd>
        {run.cwd && (
          <>
            <dt>{words.folder}</dt>
            <dd>{homeRelative(run.cwd)}</dd>
          </>
        )}
      </dl>
      {log?.truncated && <p className="cp-automata__note">{words.truncated}</p>}
      {subagents.length > 0 && (
        <Segmented className="cp-automata__tabs" label={words.subagents} value={agent ?? ''} onChange={(key) => setAgent(key || null)} items={[
          { key: '', label: words.conversation },
          ...subagents.map((item) => ({ key: item.agentId, label: item.task ? `${item.name} · ${item.task}` : item.name, title: item.task || item.name })),
        ]} />
      )}
      {agentRole?.description && <p className="cp-automata__note">{agentRole.description}</p>}
      <div className="cp-automata__thread">
        {hasTranscript ? (
          <Feed feed={feed} sessionId={automatonPersonId(run.id)} loading={!log} speaker={roleName(run)} working={running} drafts={{}} agent={agent} setAgent={setAgent} />
        ) : <p className="cp-muted">{words.noTranscript}</p>}
      </div>
    </section>
  );
}
