import { Fragment, useEffect, useMemo, useRef, useState } from 'react';
import { automatonPersonId, roleLabel, type AutomatonRun } from '../../shared/automata.ts';
import { ACCOUNTS_BROWSERS, EFFORTS, PERMISSION_MODES, type PermissionMode } from '../../shared/protocol.ts';
import { ALL_PLUGINS, ALLOW_PRESETS, DEFAULT_TRIGGER, hookUrl, inputOf, lastRuns, MAX_RUN_COST, MAX_RUN_MINUTES, parseTriggerInput, type AllowPreset, type Trigger, type TriggerAuthor, type TriggerInput, type TriggerRestrict } from '../../shared/triggers.ts';
import { locale, t } from '../i18n/index.ts';
import { capitalized, formatAgo, formatClock, formatDuration, homeRelative } from '../lib/format.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { useNow } from '../lib/useNow.ts';
import { allRuns, roleOf } from '../state/automata.ts';
import { buildFeed } from '../state/feed.ts';
import { modeLabel, models } from '../state/labels.ts';
import { isWorking } from '../state/queue.ts';
import { canNow, useCan } from './useCan.ts';
import { useSessions } from '../state/sessions.ts';
import { folderChoices, nextStart, runStatus, runsOf, scheduleOf, versionChanges, type RunStatus } from '../state/triggers.ts';
import { Copyable } from './Copyable.tsx';
import { Feed } from './Feed.tsx';
import { FolderPicker } from './FolderPicker.tsx';
import {
  AutomatonIcon, BrandIcon, ChevronDownIcon, ClockIcon, CostIcon, FileCodeIcon, FolderIcon, GaugeIcon, GlobeIcon, InstructionsOffIcon, OnceIcon, RestoreIcon, UndoIcon, KeyIcon, LinkIcon, MemoryOffIcon, MessageIcon, PauseIcon, PhoneIcon, PlanIcon, PlayIcon, SkillOffIcon,
  ItsMeIcon, PluginOffIcon, PlusIcon, PowerIcon, RefreshIcon, RemoveIcon, RulesIcon, ServerOffIcon, SparklesIcon, StopIcon, TagIcon, PipelineIcon, TimerIcon, TuneIcon, WebhookIcon, WorkflowIcon,
} from './Icons.tsx';
import { Modal } from './Modal.tsx';
import { PageHead } from './PageHead.tsx';
import { TriggerKeys } from './SecretPrompt.tsx';
import { Row } from './PrefsRow.tsx';
import { SpawnedRow } from './SpawnedRow.tsx';
import { SaveNote } from './SaveNote.tsx';
import { ScheduleField } from './ScheduleField.tsx';
import { Switch } from './Switch.tsx';
import { AccountMenu } from './Accounts.tsx';
import { useAutosave } from './useAutosave.ts';

/** What the panel shows: a trigger (null: a new one), or the external runs. */
type Page = { trigger: string | null } | 'runs' | 'board';

export function AutomataDialog() {
  const open = useSessions((s) => s.automataOpen && s.mode !== 'focus');
  return open ? <Automata /> : null;
}

export function AutomataPage() {
  return <Automata page />;
}

/** The list's groups: the scheduled triggers, then those a webhook starts. */
const GROUPS = [{ kind: 'cron', title: () => t.automata.triggers.scheduled }, { kind: 'webhook', title: () => t.automata.triggers.hooked }] as const;

const KindIcon = ({ trigger }: { trigger: Pick<Trigger, 'kind'> }) => (trigger.kind === 'webhook' ? <WebhookIcon /> : <ClockIcon />);

/**
 * The Automates panel, laid out like the settings: the triggers down the side (made, changed, started here), then the
 * external runs other programs start (read only, when their folder is set) and the open-space MCP access.
 */
function Automata({ page: asPage = false }: { page?: boolean }) {
  const openAutomata = useSessions((s) => s.openAutomata);
  const picked = useSessions((s) => s.automatonId);
  const state = useSessions((s) => s.triggers);
  const external = useSessions((s) => s.preferences.automataFolder !== '' || s.automata.running.length + s.automata.recent.length > 0);
  // a robot of an external run clicked in the room opens on its run
  const fresh = useSessions((s) => s.automataFresh);
  const sessions = useSessions((s) => s.sessions);
  // a linked phone runs or stops the triggers the desktop lets it, it never makes nor changes one (server/device-scope.ts)
  const manages = useCan('saveTrigger'), readsRuns = useCan('automatonLog');
  const [page, setPage] = useState<Page>(() => (picked && readsRuns ? 'runs' : fresh && manages ? { trigger: null } : asPage ? 'board' : { trigger: state.triggers[0]?.id ?? null }));
  const words = t.automata;
  const close = asPage ? () => setPage('board') : () => openAutomata(false);
  const last = useMemo(() => lastRuns(state.runs), [state.runs]);
  const shown = typeof page === 'string' ? undefined : page.trigger;
  const trigger = shown ? state.triggers.find((each) => each.id === shown) ?? null : null;
  // a change from outside the page (a session, a restore) gives the trigger's page a fresh draft, never one the page saves
  const changedAt = trigger ? state.history[trigger.id]?.[0]?.at ?? 0 : 0;
  // the groups folded in this browser
  const [folded, setFolded] = useState<Trigger['kind'][]>(() => readPreference<Trigger['kind'][]>('automataFolded', []));
  const fold = (kind: Trigger['kind']) => {
    const next = folded.includes(kind) ? folded.filter((each) => each !== kind) : [...folded, kind];
    setFolded(next);
    writePreference('automataFolded', next);
  };

  // a trigger just made shows once the server tells it; one removed gives way to the first left
  const known = useRef(new Set(state.triggers.map((each) => each.id)));
  useEffect(() => {
    const added = state.triggers.find((each) => !known.current.has(each.id));
    known.current = new Set(state.triggers.map((each) => each.id));
    if (added) setPage({ trigger: added.id });
    else if (shown && !state.triggers.some((each) => each.id === shown)) setPage({ trigger: state.triggers[0]?.id ?? null });
  }, [state.triggers, shown]);

  const body = (
      <div className="cp-prefs cp-team">
        <aside className="cp-prefs__side">
          <div className="cp-prefs__brand"><AutomatonIcon /><span>{words.title}</span></div>
          {manages && (
            <button type="button" className="cp-button cp-team__add" aria-pressed={shown === null} onClick={() => setPage({ trigger: null })}>
              <PlusIcon /><span className="cp-team__label">{words.triggers.add}</span>
            </button>
          )}
          <nav className="cp-prefs__menu cp-automata__menu" aria-label={words.tabs.triggers}>
            {GROUPS.map(({ kind, title }) => {
              // the ones that run first, those paused under them
              const group = state.triggers.filter((each) => each.kind === kind).sort((a, b) => Number(b.enabled) - Number(a.enabled));
              if (!group.length) return null;
              const isFolded = folded.includes(kind);
              return (
                <Fragment key={kind}>
                  <button
                    type="button" className="cp-automata__heading" aria-expanded={!isFolded}
                    title={isFolded ? words.triggers.unfold(title()) : words.triggers.fold(title())} onClick={() => fold(kind)}
                  >
                    <span>{title()}</span><small>{group.length}</small><ChevronDownIcon />
                  </button>
                  {group.map((each) => {
                    const run = last.get(each.id);
                    return (
                      <button key={each.id} type="button" aria-current={shown === each.id ? 'page' : undefined} data-off={!each.enabled || undefined} data-folded={(isFolded && shown !== each.id) || undefined} onClick={() => setPage({ trigger: each.id })}>
                        <KindIcon trigger={each} />
                        <span>{each.name}</span>
                        {!each.enabled
                          ? <small className="cp-automata__flag">{words.triggers.off}</small>
                          : run && <RunDot status={runStatus(run, sessions[run.sessionId ?? ''])} />}
                      </button>
                    );
                  })}
                </Fragment>
              );
            })}
          </nav>
          <DeletedTriggers />
          <nav className="cp-prefs__menu cp-team__pet" aria-label={words.title}>
            {external && readsRuns && <button type="button" aria-current={page === 'runs' ? 'page' : undefined} onClick={() => setPage('runs')}><AutomatonIcon /><span>{words.tabs.runs}</span></button>}
            {/* they live in the settings, with the webhooks' address and the external runs' folder */}
            {manages && <button type="button" onClick={() => { close(); useSessions.getState().openSettings(true, 'connections'); }}><MessageIcon /><span>{words.tabs.connections}</span></button>}
          </nav>
        </aside>
        <div className="cp-prefs__main">
          {page === 'runs' ? <RunsPage close={close} />
            : !manages && !trigger ? <p className="cp-prefs__empty">{words.triggers.none}</p>
            : <TriggerPage key={`${trigger?.id ?? 'new'}:${changedAt}`} trigger={trigger} close={close} />}
        </div>
      </div>
  );
  if (asPage) {
    return (
      <section className="cp-automata-page" aria-label={words.title} data-side={page !== 'board' || undefined}>
        <TriggerBoard shown={page === 'board' ? undefined : shown} runsShown={page === 'runs'} external={external && readsRuns} onPick={(id) => setPage({ trigger: id })} onRuns={() => setPage('runs')} />
        {page !== 'board' && (
          <aside className="cp-automata-page__side">
            {page === 'runs' ? <RunsPage close={close} /> : <TriggerPage key={`${trigger?.id ?? 'new'}:${trigger?.enabled}:${changedAt}`} trigger={trigger} close={close} />}
          </aside>
        )}
      </section>
    );
  }
  return <Modal title={words.title} onClose={close} look="panel">{body}</Modal>;
}

/** A list typed one name per line, sent as its lines that are not blank (a line being written stays as typed). */
export function LinesField({ value, label, placeholder, onChange }: { value: readonly string[]; label: string; placeholder: string; onChange: (lines: string[]) => void }) {
  const [text, setText] = useState(value.join('\n'));
  const type = (typed: string) => { setText(typed); onChange(typed.split('\n').map((line) => line.trim()).filter(Boolean)); };
  return <textarea className="cp-trigger__body" rows={Math.min(Math.max(text.split('\n').length, 2), 12)} spellCheck={false} value={text} placeholder={placeholder} aria-label={label} onChange={(e) => type(e.target.value)} />;
}

/** A trigger's page (a new one when `trigger` is null): what it does, when, how it works, and its last runs. A trigger saves itself as it changes; a new one is made by its button. */
function TriggerPage({ trigger, close }: { trigger: Trigger | null; close: () => void }) {
  const sessions = useSessions((s) => s.sessions);
  const roots = useSessions((s) => s.roots);
  const defaults = useSessions((s) => s.preferences);
  const accounts = useSessions((s) => s.accounts);
  const triggers = useSessions((s) => s.triggers);
  const pipelines = useSessions((s) => s.teams.teams);
  const serverError = useSessions((s) => s.triggerError);
  const agentRoles = useSessions((s) => s.agentRoles);
  const { saveTrigger, deleteTrigger, runTrigger, cancelTriggerRun, askAgentRoles, show, openAutomata, openSettings, send: sendMessage } = useSessions.getState();
  const [draft, setDraft] = useState<TriggerInput>(() => trigger ? inputOf(trigger) : { ...DEFAULT_TRIGGER, cwd: defaults.defaultFolder || roots[0] || '', model: defaults.model, permissionMode: defaults.permissionMode });
  const [problem, setProblem] = useState<string | null>(null);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [testBody, setTestBody] = useState(t.automata.triggers.testBodyDefault);
  // typed as is (a line being written stays), sent as the list of its rules
  const [rulesText, setRulesText] = useState(draft.allowedTools.join('\n'));
  const now = useNow(30_000);
  const words = t.automata.triggers;
  const fields = words.fields;
  const change = (next: Partial<TriggerInput>) => { setDraft((before) => ({ ...before, ...next })); setProblem(null); };
  // the projects found under the roots, and the folders sessions already work in
  const directories = useSessions((s) => s.directories);
  useEffect(() => { sendMessage({ t: 'directories' }); }, [sendMessage]);
  const folders = useMemo(() => [...new Set([...folderChoices(Object.values(sessions), roots), ...directories])], [sessions, roots, directories]);
  // the roles of the folder, asked again when it changes (a little after typing stops)
  useEffect(() => {
    if (!draft.cwd.trim() || !canNow('agentRoles')) return;
    const timer = setTimeout(() => askAgentRoles(draft.cwd.trim()), 400);
    return () => clearTimeout(timer);
  }, [draft.cwd, askAgentRoles]);
  const roles = agentRoles?.cwd === draft.cwd.trim() ? agentRoles.roles : [];
  const manages = useCan('saveTrigger'), starts = useCan('runTrigger'), cancels = useCan('cancelTriggerRun');
  const next = nextStart(draft, now);
  const runs = trigger ? runsOf(triggers.runs, trigger.id) : [];
  // the sessions of its runs that still work or wait for a go, newest first: the newest can be stopped from here
  const working = runs.flatMap((run) => {
    const session = run.outcome === 'started' ? sessions[run.sessionId ?? ''] : undefined;
    return session && (isWorking(session) || session.state === 'perm') ? [session] : [];
  });
  const busy = working.find((session) => session.state === 'perm') ?? working[0] ?? null;
  const test = () => trigger && runTrigger(trigger.id, { test: true, body: testBody });

  const send = (input: TriggerInput) => {
    const parsed = parseTriggerInput(input);
    if ('error' in parsed) return words.errors[parsed.error];
    return saveTrigger(trigger?.id ?? null, parsed.input) ? null : t.settings.noServer;
  };
  // a new trigger is only sent by its button: saving as it is typed would make one per pause
  const { status } = useAutosave(draft, (input) => (trigger ? send(input) : null));
  const create = () => setProblem(send(draft));
  const typeRules = (text: string) => { setRulesText(text); change({ allowedTools: text.split('\n').map((line) => line.trim()).filter(Boolean) }); };
  const presetOn = (preset: AllowPreset) => ALLOW_PRESETS[preset].every((rule) => draft.allowedTools.includes(rule));
  const togglePreset = (preset: AllowPreset) => {
    const rules: readonly string[] = ALLOW_PRESETS[preset];
    const next = presetOn(preset) ? draft.allowedTools.filter((rule) => !rules.includes(rule)) : [...new Set([...draft.allowedTools, ...rules])];
    setRulesText(next.join('\n'));
    change({ allowedTools: next });
  };
  const restrict = (next: Partial<TriggerRestrict>) => change({ restrict: { ...draft.restrict, ...next } });
  // the triggers its runs may start themselves: any other one (the server keeps only those that exist)
  const others = triggers.triggers.filter((each) => each.id !== trigger?.id);
  const toggleStart = (id: string) => change({ mayStart: draft.mayStart.includes(id) ? draft.mayStart.filter((each) => each !== id) : [...draft.mayStart, id] });
  const shownError = problem ?? (serverError ? words.errors[serverError] : null);
  const nextLabel = next === undefined ? fields.scheduleHint
    : next === null ? fields.noNext
    : fields.next(`${new Date(next).toLocaleDateString(undefined, { weekday: 'long', day: 'numeric', month: 'long' })} ${formatClock(next)}`);

  return (
    <>
      <PageHead
        picture={trigger ? <KindIcon trigger={trigger} /> : <PlusIcon />}
        title={draft.name.trim() || words.add}
        intro={!trigger ? words.newIntro : !draft.enabled ? words.paused : trigger.kind === 'webhook' ? words.byHook : nextLabel}
        close={close}
      >
        {!manages ? null : trigger ? (
          <>
            <SaveNote status={status} />
            {confirmRemove
              ? <button type="button" className="cp-button" data-variant="danger" onClick={() => deleteTrigger(trigger.id)} onBlur={() => setConfirmRemove(false)}><RemoveIcon />{words.confirmRemove}</button>
              : <button type="button" className="cp-icon-button" aria-label={words.remove} title={words.remove} onClick={() => setConfirmRemove(true)}><RemoveIcon /></button>}
          </>
        ) : <button type="button" className="cp-button" data-variant="primary" onClick={create}>{words.create}</button>}
      </PageHead>
      {trigger && (
        <div className="cp-trigger__bar">
          <span className="cp-trigger__state" data-state={busy?.state === 'perm' ? 'perm' : busy ? 'busy' : draft.enabled ? 'on' : 'off'}>
            <span className="cp-automata__dot" aria-hidden="true" />
            <span className="cp-trigger__state-text">{busy?.state === 'perm' ? words.asking(busy.name) : working.length > 1 ? words.workingMany(working.length) : busy ? words.working(busy.name) : draft.enabled ? words.waiting : words.pausedShort}</span>
          </span>
          {busy && (
            <button type="button" className="cp-icon-button" data-variant="outlined" data-tone="danger" aria-label={words.stopHint(busy.name)} title={words.stopHint(busy.name)} disabled={busy.state === 'starting'} onClick={() => sendMessage({ t: 'interrupt', sessionId: busy.id })}>
              <StopIcon />
            </button>
          )}
          {manages && (
            <button type="button" className="cp-icon-button" data-variant="outlined" aria-label={draft.enabled ? words.pause : words.resume} title={draft.enabled ? words.pause : words.resume} aria-pressed={!draft.enabled} onClick={() => change({ enabled: !draft.enabled })}>
              {draft.enabled ? <PauseIcon /> : <PowerIcon />}
            </button>
          )}
          {starts && <button type="button" className="cp-button" title={words.runNowHint} onClick={() => runTrigger(trigger.id)}><PlayIcon /><span className="cp-team__label">{words.runNow}</span></button>}
        </div>
      )}
      <div className="cp-prefs__content">
        {shownError && <p className="cp-trigger__error" role="alert">{shownError}</p>}
        {manages && <>
        <section className="cp-prefs__group" aria-label={words.groups.what}>
          <h4 className="cp-prefs__group-title">{words.groups.what}</h4>
          <div className="cp-prefs__card">
            <Row id="trigger-name" icon={<TagIcon />} title={fields.name} hint={fields.nameHint}>
              <input value={draft.name} maxLength={60} placeholder={fields.namePlaceholder} aria-label={fields.name} onChange={(e) => change({ name: e.target.value })} />
            </Row>
            {(pipelines.length > 0 || !!draft.team) && (
              <Row id="trigger-launches" icon={<PipelineIcon />} title={fields.launches} hint={fields.launchesHint}>
                <select value={draft.team} aria-label={fields.launches} onChange={(e) => change({ team: e.target.value, ...(e.target.value || draft.cwd ? {} : { cwd: defaults.defaultFolder || roots[0] || '' }) })}>
                  <option value="">{fields.aSession}</option>
                  {draft.team && !pipelines.some((team) => team.id === draft.team) && <option value={draft.team}>{t.automata.triggers.errors.team}</option>}
                  {pipelines.map((team) => <option key={team.id} value={team.id}>{team.name}</option>)}
                </select>
              </Row>
            )}
            {!draft.team && (
              <Row id="trigger-folder" wide icon={<FolderIcon />} title={fields.folder} hint={fields.folderHint}>
                <FolderPicker field directories={folders} value={draft.cwd} placeholder={homeRelative(roots[0] ?? '')} onChange={(cwd) => change({ cwd })} />
              </Row>
            )}
            <Row id="trigger-prompt" wide icon={<MessageIcon />} title={draft.team ? fields.task : fields.prompt} hint={draft.team ? fields.taskHint : fields.promptHint}>
              <textarea rows={3} value={draft.prompt} placeholder={draft.team ? fields.taskPlaceholder : fields.promptPlaceholder} aria-label={draft.team ? fields.task : fields.prompt} onChange={(e) => change({ prompt: e.target.value })} />
            </Row>
          </div>
        </section>
        <section className="cp-prefs__group" aria-label={words.groups.when}>
          <h4 className="cp-prefs__group-title">{words.groups.when}</h4>
          <div className="cp-prefs__card">
            <Row id="trigger-kind" icon={<KindIcon trigger={draft} />} title={fields.kind} hint={fields.kindHint}>
              <div className="cp-segmented" data-icons="" role="radiogroup" aria-label={fields.kind}>
                <button type="button" role="radio" aria-checked={draft.kind === 'cron'} onClick={() => change({ kind: 'cron', cron: draft.cron || DEFAULT_TRIGGER.cron })}><ClockIcon />{fields.cron}</button>
                <button type="button" role="radio" aria-checked={draft.kind === 'webhook'} onClick={() => change({ kind: 'webhook' })}><WebhookIcon />{fields.webhook}</button>
              </div>
            </Row>
            {draft.kind === 'cron' && (
              <Row id="trigger-schedule" wide icon={<ClockIcon />} title={fields.schedule} hint={nextLabel}>
                <ScheduleField cron={draft.cron} onCron={(cron) => change({ cron })} />
              </Row>
            )}
            {draft.kind === 'cron' && (
              <Row id="trigger-catch-up" icon={<RefreshIcon />} title={fields.catchUp} hint={fields.catchUpHint}>
                <Switch checked={draft.catchUp} label={fields.catchUp} onChange={(catchUp) => change({ catchUp })} />
              </Row>
            )}
            <Row id="trigger-once" icon={<OnceIcon />} title={fields.once} hint={fields.onceHint}>
              <Switch checked={draft.once} label={fields.once} onChange={(once) => change({ once })} />
            </Row>
            {!draft.team && <SpawnedRow value={draft.spawned} onChange={(spawned) => change({ spawned })} />}
            {/* its address comes with its key, made by the server once the trigger is saved as a webhook */}
            {draft.kind === 'webhook' && trigger?.kind !== 'webhook' && (
              <Row id="trigger-hook" wide icon={<LinkIcon />} title={words.hookUrl}>
                <p className="cp-trigger__note">{trigger ? words.hookSaving : words.hookAfterCreate}</p>
              </Row>
            )}
            {draft.kind === 'webhook' && trigger?.kind === 'webhook' && (
              <Row id="trigger-hook" wide icon={<LinkIcon />} title={words.hookUrl} hint={words.hookHint}>
                <Copyable text={hookUrl(defaults.hooksAddress ? `${defaults.hooksAddress}/hooks` : triggers.hookBase, trigger)} />
                {!defaults.hooksAddress && (
                  <p className="cp-trigger__note">
                    {words.hookLocalOnly}
                    <button type="button" className="cp-link" onClick={() => { openAutomata(false); openSettings(true, 'connections', 'hooksAddress'); }}>{words.hookGoPublic}</button>.
                  </p>
                )}
              </Row>
            )}
            {draft.kind === 'webhook' && trigger?.kind === 'webhook' && !draft.team && (
              <Row id="trigger-test-body" wide icon={<FileCodeIcon />} title={words.testBody} hint={words.testBodyHint}>
                <div className="cp-trigger__test">
                  <textarea className="cp-trigger__body" rows={3} spellCheck={false} value={testBody} aria-label={words.testBody} onChange={(e) => setTestBody(e.target.value)} />
                  <button type="button" className="cp-button" title={words.testHint} onClick={test}><PlanIcon />{words.test}</button>
                </div>
              </Row>
            )}
          </div>
        </section>
        {!draft.team && <>
        <details className="cp-prefs__group cp-prefs__fold" aria-label={words.groups.how}>
          <summary className="cp-prefs__group-title">{words.groups.how}<ChevronDownIcon /></summary>
          <div className="cp-prefs__card">
            <Row id="trigger-role" icon={<AutomatonIcon />} title={fields.role} hint={fields.roleHint}>
              <select value={draft.role} aria-label={fields.role} onChange={(e) => change({ role: e.target.value })}>
                <option value="">{fields.noRole}</option>
                {draft.role && !roles.some((role) => role.name === draft.role) && <option value={draft.role}>{draft.role}</option>}
                {roles.map((role) => <option key={role.name} value={role.name} title={role.description}>{roleLabel(role.name)}</option>)}
              </select>
            </Row>
            <Row id="trigger-model" icon={<SparklesIcon />} title={fields.model} hint={fields.modelHint}>
              <select value={draft.model} aria-label={fields.model} onChange={(e) => change({ model: e.target.value })}>
                {models().map(([value, label]) => <option key={value} value={value}>{label}</option>)}
              </select>
            </Row>
            <Row id="trigger-effort" icon={<GaugeIcon />} title={fields.effort} hint={fields.effortHint}>
              <select value={draft.effort} aria-label={fields.effort} onChange={(e) => change({ effort: e.target.value as TriggerInput['effort'] })}>
                <option value="">{fields.effortDefault}</option>
                {EFFORTS.map((effort) => <option key={effort} value={effort}>{capitalized(t.composer.tune.efforts[effort])}</option>)}
              </select>
            </Row>
            <Row id="trigger-mode" icon={<TuneIcon />} title={fields.mode} hint={fields.modeHint}>
              <select value={draft.permissionMode} aria-label={fields.mode} onChange={(e) => change({ permissionMode: e.target.value as PermissionMode })}>
                {PERMISSION_MODES.map((mode) => <option key={mode} value={mode}>{modeLabel(mode, 'short')}</option>)}
              </select>
            </Row>
            <Row id="trigger-browser" icon={<GlobeIcon />} title={fields.browser} hint={fields.browserHint}>
              <select value={draft.browser} aria-label={fields.browser} onChange={(e) => change({ browser: e.target.value as TriggerInput['browser'] })}>
                <option value="">{fields.browserDefault(fields.browsers[defaults.accountsBrowser])}</option>
                {ACCOUNTS_BROWSERS.map((browser) => <option key={browser} value={browser}>{fields.browsers[browser]}</option>)}
              </select>
            </Row>
            {accounts.length > 1 && (
              <Row id="trigger-account" icon={<ItsMeIcon />} title={t.common.accounts.session} hint={fields.accountHint}>
                <AccountMenu field value={draft.account} inherit={fields.accountDefault} heading={t.common.accounts.session} label={(name) => `${t.common.accounts.session}: ${name}`} onChange={(account) => change({ account })} />
              </Row>
            )}
            <Row id="trigger-max-cost" icon={<CostIcon />} title={fields.maxCost} hint={fields.maxCostHint}>
              <input type="number" min={0} max={MAX_RUN_COST} step={0.5} inputMode="decimal" value={draft.maxCost || ''} placeholder={fields.noCap} aria-label={fields.maxCost} onChange={(e) => change({ maxCost: Number(e.target.value) || 0 })} />
            </Row>
            <Row id="trigger-max-minutes" icon={<TimerIcon />} title={fields.maxMinutes} hint={fields.maxMinutesHint}>
              <input type="number" min={0} max={MAX_RUN_MINUTES} step={5} inputMode="numeric" value={draft.maxMinutes || ''} placeholder={fields.noCap} aria-label={fields.maxMinutes} onChange={(e) => change({ maxMinutes: Number(e.target.value) || 0 })} />
            </Row>
          </div>
        </details>
        <details className="cp-prefs__group cp-prefs__fold" aria-label={words.groups.rules}>
          <summary className="cp-prefs__group-title">{words.groups.rules}<ChevronDownIcon /></summary>
          <div className="cp-prefs__card">
            <Row id="trigger-rules" wide icon={<RulesIcon />} title={fields.rules} hint={fields.rulesHint}>
              <div className="cp-trigger__rules">
                <div className="cp-trigger__presets" role="group" aria-label={fields.presets}>
                  {(Object.keys(ALLOW_PRESETS) as AllowPreset[]).map((preset) => (
                    <button key={preset} type="button" className="cp-button" data-size="small" aria-pressed={presetOn(preset)} title={ALLOW_PRESETS[preset].join(', ')} onClick={() => togglePreset(preset)}>
                      {fields.preset[preset]}
                    </button>
                  ))}
                </div>
                <textarea className="cp-trigger__body" rows={Math.min(Math.max(rulesText.split('\n').length, 3), 12)} spellCheck={false} value={rulesText} placeholder={fields.rulesPlaceholder} aria-label={fields.rules} onChange={(e) => typeRules(e.target.value)} />
              </div>
            </Row>
            {others.length > 0 && (
              <Row id="trigger-may-start" wide icon={<WorkflowIcon />} title={fields.mayStart} hint={fields.mayStartHint}>
                <div className="cp-trigger__presets" role="group" aria-label={fields.mayStart}>
                  {others.map((other) => (
                    <button key={other.id} type="button" className="cp-button" data-size="small" aria-pressed={draft.mayStart.includes(other.id)} onClick={() => toggleStart(other.id)}>
                      <KindIcon trigger={other} />{other.name}
                    </button>
                  ))}
                </div>
              </Row>
            )}
            {trigger && (
              <Row id="trigger-keys" wide icon={<KeyIcon />} title={fields.keys} hint={fields.keysHint}>
                <TriggerKeys triggerId={trigger.id} />
              </Row>
            )}
          </div>
        </details>
        <details className="cp-prefs__group cp-prefs__fold" aria-label={words.groups.restrict}>
          <summary className="cp-prefs__group-title">{words.groups.restrict}<ChevronDownIcon /></summary>
          <div className="cp-prefs__card">
            <Row id="trigger-plugins-off" wide icon={<PluginOffIcon />} title={fields.pluginsOff} hint={fields.pluginsOffHint}>
              <LinesField value={draft.restrict.plugins} label={fields.pluginsOff} placeholder={ALL_PLUGINS} onChange={(plugins) => restrict({ plugins })} />
            </Row>
            <Row id="trigger-servers-off" wide icon={<ServerOffIcon />} title={fields.serversOff} hint={fields.serversOffHint}>
              <LinesField value={draft.restrict.mcpServers} label={fields.serversOff} placeholder="github" onChange={(mcpServers) => restrict({ mcpServers })} />
            </Row>
            <Row id="trigger-claude-md-off" wide icon={<InstructionsOffIcon />} title={fields.claudeMdOff} hint={fields.claudeMdOffHint}>
              <LinesField value={draft.restrict.claudeMd} label={fields.claudeMdOff} placeholder="/path/to/CLAUDE.md" onChange={(claudeMd) => restrict({ claudeMd })} />
            </Row>
            <Row id="trigger-skills-off" wide icon={<SkillOffIcon />} title={fields.skillsOff} hint={fields.skillsOffHint}>
              <LinesField value={draft.restrict.skills} label={fields.skillsOff} placeholder="deploy" onChange={(skills) => restrict({ skills })} />
            </Row>
            <Row id="trigger-memory-off" icon={<MemoryOffIcon />} title={fields.memoryOff} hint={fields.memoryOffHint}>
              <Switch checked={draft.restrict.autoMemoryOff} label={fields.memoryOff} onChange={(autoMemoryOff) => restrict({ autoMemoryOff })} />
            </Row>
          </div>
        </details>
        <details className="cp-prefs__group cp-prefs__fold" aria-label={words.groups.options}>
          <summary className="cp-prefs__group-title">{words.groups.options}<ChevronDownIcon /></summary>
          <div className="cp-prefs__card">
            {triggers.messengers.length > 0 && (
              <>
                <Row id="trigger-messengers" wide icon={<MessageIcon />} title={fields.messengers} hint={fields.messengersHint}>
                  <div className="cp-trigger__presets">
                    {triggers.messengers.map((bot) => {
                      const on = draft.messengers.includes(bot.id);
                      return (
                        <button key={bot.id} type="button" className="cp-button" data-size="small" aria-pressed={on} onClick={() => change({ messengers: on ? draft.messengers.filter((id) => id !== bot.id) : [...draft.messengers, bot.id] })}>
                          <BrandIcon brand={bot.kind} />{bot.name}
                        </button>
                      );
                    })}
                  </div>
                </Row>
                {draft.messengers.length > 0 && (
                  <Row id="trigger-notify-done" icon={<MessageIcon />} title={fields.notifyDone} hint={fields.notifyDoneHint}>
                    <Switch checked={draft.notifyDone} label={fields.notifyDone} onChange={(notifyDone) => change({ notifyDone })} />
                  </Row>
                )}
              </>
            )}
            <Row id="trigger-remote" icon={<PhoneIcon />} title={fields.remote} hint={fields.remoteHint}>
              <Switch checked={draft.remote} label={fields.remote} onChange={(remote) => change({ remote })} />
            </Row>
          </div>
        </details>
        </>}
        </>}
        {trigger && (
          <section className="cp-prefs__group cp-trigger__history" aria-label={words.runs}>
            <h4 className="cp-prefs__group-title">{words.runs}</h4>
            {runs.length ? (
              <ul className="cp-prefs__card cp-trigger__runs">
                {runs.map((run) => {
                  const status = runStatus(run, sessions[run.sessionId ?? '']);
                  return (
                  <li key={run.id} data-outcome={status}>
                    <RunDot status={status} />
                    <span className="cp-trigger__run-text">
                      <span className="cp-trigger__outcome">{words.outcome[status]}{status === 'seat' && run.places ? ` (${run.places}/${run.places})` : ''}</span>
                      <span className="cp-trigger__run-meta">{words.source[run.source]} · {formatAgo(now - run.at)}{run.error ? ` · ${run.error}` : ''}</span>
                    </span>
                    {cancels && run.outcome === 'queued' && (
                      <button type="button" className="cp-button" data-size="small" onClick={() => cancelTriggerRun(run.id)}>{words.cancelQueued}</button>
                    )}
                    {run.sessionId && sessions[run.sessionId] && (
                      <button type="button" className="cp-button" data-size="small" onClick={() => { openAutomata(false); show(run.sessionId!); }}>{sessions[run.sessionId].name} · {words.openSession}</button>
                    )}
                  </li>
                  );
                })}
              </ul>
            ) : <p className="cp-prefs__empty">{words.noRuns}</p>}
            <p className="cp-trigger__note">{words.busyRule(draft.kind === 'webhook')}</p>
          </section>
        )}
        {trigger && manages && <TriggerHistory trigger={trigger} />}
      </div>
    </>
  );
}

function scheduleLabel(trigger: Trigger): string {
  const words = t.automata.triggers, fields = words.fields;
  if (trigger.kind === 'webhook') return words.webhook;
  const schedule = scheduleOf(trigger.cron);
  if (schedule.kind === 'custom') return words.cron(trigger.cron);
  if (schedule.kind === 'hours') return fields.frequencies[`hours${schedule.every}`];
  const time = `${String(schedule.hour).padStart(2, '0')}:${String(schedule.minute).padStart(2, '0')}`;
  const days = schedule.days.join() === '0,1,2,3,4,5,6' ? fields.frequencies.daily
    : schedule.days.join() === '1,2,3,4,5' ? t.automata.board.weekdays
    : schedule.days.map((day) => fields.dayNames[day]).join(', ');
  return `${days}, ${time}`;
}

const folderName = (path: string) => path.split('/').filter(Boolean).pop() ?? path;

function sinceLabel(ms: number): string {
  const format = new Intl.RelativeTimeFormat(locale(), { numeric: 'auto', style: 'short' });
  const minutes = Math.round(ms / 60_000);
  if (minutes < 60) return format.format(-Math.max(minutes, 1), 'minute');
  if (minutes < 24 * 60) return format.format(-Math.round(minutes / 60), 'hour');
  return format.format(-Math.round(minutes / (24 * 60)), 'day');
}

function dayLabel(at: number, now: number): string {
  const startOf = (time: number) => new Date(time).setHours(0, 0, 0, 0);
  const days = Math.round((startOf(at) - startOf(now)) / 86_400_000);
  const day = days <= 1 ? new Intl.RelativeTimeFormat(locale(), { numeric: 'auto' }).format(days, 'day') : new Date(at).toLocaleDateString(locale(), { weekday: 'long' });
  return `${day} ${formatClock(at)}`;
}

function TriggerBoard({ shown, runsShown, external, onPick, onRuns }: { shown: string | null | undefined; runsShown: boolean; external: boolean; onPick: (id: string | null) => void; onRuns: () => void }) {
  const state = useSessions((s) => s.triggers);
  const sessions = useSessions((s) => s.sessions);
  const { saveTrigger, runTrigger } = useSessions.getState();
  const pipelines = useSessions((s) => s.teams.teams);
  const pipelineNames = useMemo(() => new Map(pipelines.map((team) => [team.id, team.name])), [pipelines]);
  const manages = useCan('saveTrigger'), starts = useCan('runTrigger');
  const now = useNow(30_000);
  const words = t.automata, board = words.board;
  const last = useMemo(() => lastRuns(state.runs), [state.runs]);
  const rows = GROUPS.flatMap(({ kind }) => state.triggers.filter((each) => each.kind === kind).sort((a, b) => Number(b.enabled) - Number(a.enabled)));
  const statusOf = (trigger: Trigger) => {
    const run = last.get(trigger.id);
    return run ? { run, status: runStatus(run, sessions[run.sessionId ?? '']) } : null;
  };
  const working = rows.filter((each) => { const status = statusOf(each)?.status; return status === 'working' || status === 'asking'; }).length;
  const nextLabel = (trigger: Trigger) => {
    if (!trigger.enabled) return words.triggers.off;
    if (trigger.kind === 'webhook') return board.onCall;
    const next = nextStart(trigger, now);
    return next ? dayLabel(next, now) : '';
  };
  const upcoming = rows.flatMap((trigger) => {
    const at = trigger.enabled && trigger.kind === 'cron' ? nextStart(trigger, now) : null;
    return at ? [{ trigger, at }] : [];
  }).sort((a, b) => a.at - b.at)[0];
  return (
    <div className="cp-autoboard">
      <div className="cp-autoboard__head">
        <div className="cp-autoboard__title">
          <h2>{words.title}</h2>
          {rows.length > 0 && <p>{board.summary(rows.filter((each) => each.enabled).length, working)}{upcoming && <> · {board.upcoming(upcoming.trigger.name, dayLabel(upcoming.at, now))}</>}</p>}
        </div>
        {external && <button type="button" className="cp-button" aria-pressed={runsShown} onClick={onRuns}><AutomatonIcon />{words.tabs.runs}</button>}
        {manages && rows.length > 0 && shown !== null && <button type="button" className="cp-button" data-variant="primary" onClick={() => onPick(null)}><PlusIcon />{words.triggers.add}</button>}
      </div>
      {rows.length === 0 ? shown !== null && (
        <div className="cp-autoboard__empty">
          <span className="cp-autoboard__empty-icon"><AutomatonIcon /></span>
          <h3>{words.triggers.none}</h3>
          <p>{words.triggers.newIntro}</p>
          {manages && <button type="button" className="cp-button" data-variant="primary" onClick={() => onPick(null)}><PlusIcon />{words.triggers.add}</button>}
        </div>
      ) : (
        <div className="cp-autoboard__table" role="table" aria-label={words.title}>
          <div className="cp-autoboard__row" role="row" data-head>
            <span role="columnheader" /><span role="columnheader">{board.columns.name}</span><span role="columnheader">{board.columns.start}</span>
            <span role="columnheader">{board.columns.last}</span><span role="columnheader">{board.columns.next}</span><span role="columnheader">{board.columns.on}</span><span role="columnheader" />
          </div>
          {rows.map((trigger) => {
            const info = statusOf(trigger);
            const busy = info?.status === 'working' || info?.status === 'asking';
            return (
              <div key={trigger.id} className="cp-autoboard__row" role="row" aria-current={shown === trigger.id || undefined} data-off={!trigger.enabled || undefined} onClick={() => onPick(trigger.id)}>
                <span className="cp-autoboard__icon" role="cell"><KindIcon trigger={trigger} /></span>
                <span className="cp-autoboard__name" role="cell"><button type="button" className="cp-autoboard__open" onClick={(e) => { e.stopPropagation(); onPick(trigger.id); }}>{trigger.name}</button><small>{trigger.team ? pipelineNames.get(trigger.team) ?? t.automata.triggers.errors.team : folderName(trigger.cwd)}</small></span>
                <span role="cell">{scheduleLabel(trigger)}</span>
                <span className="cp-autoboard__last" role="cell">
                  {info
                    ? <span className="cp-autoboard__pill" data-outcome={info.status}><RunDot status={info.status} /><span className="cp-autoboard__outcome">{words.triggers.outcome[info.status]}</span><small>{sinceLabel(now - info.run.at)}</small></span>
                    : <span className="cp-autoboard__none">{board.never}</span>}
                </span>
                <span role="cell">{nextLabel(trigger)}</span>
                <span role="cell" onClick={(e) => e.stopPropagation()}>
                  {manages && <Switch checked={trigger.enabled} label={trigger.enabled ? words.triggers.pause : words.triggers.resume} onChange={() => saveTrigger(trigger.id, { ...inputOf(trigger), enabled: !trigger.enabled })} />}
                </span>
                <span role="cell" onClick={(e) => e.stopPropagation()}>
                  {starts && <button type="button" className="cp-icon-button" aria-label={words.triggers.runNow} title={words.triggers.runNowHint} disabled={busy} onClick={() => runTrigger(trigger.id)}><PlayIcon /></button>}
                </span>
              </div>
            );
          })}
        </div>
      )}
      <DeletedTriggers />
    </div>
  );
}

/** A run's state as a coloured dot, its name in its title. */
function RunDot({ status }: { status: RunStatus }) {
  return <span className="cp-automata__dot" data-outcome={status} title={t.automata.triggers.outcome[status]} />;
}

/** Who changed or deleted a trigger, as the page names them. */
function authorName(by: TriggerAuthor): string {
  const authors = t.automata.triggers.authors;
  return by.kind === 'session' || by.kind === 'messenger' ? authors[by.kind](by.name) : authors[by.kind];
}

/** The versions of a trigger replaced from outside the page, newest first, each put back in one click. */
function TriggerHistory({ trigger }: { trigger: Trigger }) {
  const versions = useSessions((s) => s.triggers.history[trigger.id]);
  const restoreTrigger = useSessions((s) => s.restoreTrigger);
  const now = useNow(30_000);
  const words = t.automata.triggers.history;
  const names = t.automata.triggers.fieldNames;
  if (!versions?.length) return null;
  const current = inputOf(trigger);
  return (
    <section className="cp-prefs__group cp-trigger__history" aria-label={words.title}>
      <h4 className="cp-prefs__group-title">{words.title}</h4>
      <ul className="cp-prefs__card cp-trigger__runs cp-trigger__versions">
        {versions.map((version) => {
          const changes = versionChanges(version.input, current);
          return (
            <li key={version.at}>
              <span className="cp-trigger__run-text">
                <span className="cp-trigger__outcome">{words.replacedBy(authorName(version.by), formatAgo(now - version.at))}</span>
                {changes.length > 0 && <span className="cp-trigger__run-meta">{words.changed(changes.map((field) => names[field]).join(', '))}</span>}
                {changes.includes('prompt') && (
                  <details className="cp-trigger__previous">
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
      <p className="cp-trigger__note">{words.hint}</p>
    </section>
  );
}

/** The triggers deleted lately, newest first, each put back in one click (same id, same webhook address). */
function DeletedTriggers() {
  const deleted = useSessions((s) => s.triggers.deleted);
  const restoreTrigger = useSessions((s) => s.restoreTrigger);
  const manages = useCan('saveTrigger');
  const now = useNow(30_000);
  const words = t.automata.triggers.deleted;
  if (!manages || !deleted.length) return null;
  return (
    <section className="cp-automata__deleted" aria-label={words.title}>
      <h3>{words.title}</h3>
      <ul>
        {deleted.map(({ at, by, trigger }) => (
          <li key={`${trigger.id}:${at}`}>
            <KindIcon trigger={trigger} />
            <span className="cp-automata__deleted-text">
              <span>{trigger.name}</span>
              <small title={words.by(authorName(by), formatAgo(now - at))}>{words.by(authorName(by), formatAgo(now - at))}</small>
            </span>
            <button type="button" className="cp-icon-button" aria-label={`${words.restore} ${trigger.name}`} title={words.restoreHint(trigger.name)} onClick={() => restoreTrigger(trigger.id, at)}>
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
function RunsPage({ close }: { close: () => void }) {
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
      <PageHead picture={<AutomatonIcon />} title={t.automata.tabs.runs} intro={words.head} close={close} />
      {state.folder !== 'ok' ? (
        <div className="cp-prefs__content"><p className="cp-prefs__empty">{state.folder === 'off' ? words.off : words.missing(homeRelative(folder))}</p></div>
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
  // a sub-agent is named after its role (server/automata.ts): .claude/agents says what it is for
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
        <div className="cp-automata__tabs" role="tablist" aria-label={words.subagents}>
          <button type="button" role="tab" aria-selected={agent === null} onClick={() => setAgent(null)}>{words.conversation}</button>
          {subagents.map((item) => (
            <button key={item.agentId} type="button" role="tab" aria-selected={agent === item.agentId} data-status={item.status} title={item.task} onClick={() => setAgent(item.agentId)}>
              {item.name} · {item.task}
            </button>
          ))}
        </div>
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
