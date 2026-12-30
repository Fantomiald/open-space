import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';
import { automatonPersonId, roleLabel, type AutomatonRun } from '../../shared/automata.ts';
import { ACCOUNTS_BROWSERS, PERMISSION_MODES, providerCan, type PermissionMode } from '../../shared/protocol.ts';
import type { TriggerScript } from '../../shared/scripts.ts';
import { ALL_PLUGINS, ALLOW_PRESETS, DEFAULT_HOOK_RUNS, DEFAULT_TRIGGER, hookUrl, inputOf, MAX_HOOK_RUNS, MAX_RUN_COST, MAX_RUN_MINUTES, parseTriggerInput, type AllowPreset, type Trigger, type TriggerAuthor, type TriggerInput, type TriggerRestrict } from '../../shared/triggers.ts';
import { locale, t } from '../i18n/index.ts';
import { capitalized, formatAgo, formatClock, formatDuration, homeRelative } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { allRuns, roleOf } from '../state/automata.ts';
import { buildFeed } from '../state/feed.ts';
import { modeLabel, models } from '../state/labels.ts';
import { canNow, useCan } from './useCan.ts';
import { useSessions } from '../state/sessions.ts';
import { useRunOptions } from '../state/agent-options.ts';
import { dayGroups, folderChoices, monthlyOf, nextStart, SCRIPT_ONLY, scheduleOf, startsChanged, versionChanges, withCondition } from '../state/triggers.ts';
import { AgentModel, AgentSelect, useOffersAgents } from './AgentFields.tsx';
import { Copyable } from './Copyable.tsx';
import { Feed } from './Feed.tsx';
import { FolderPicker } from './FolderPicker.tsx';
import {
  AgentIcon, ArrowsIcon, AutomatonIcon, BrandIcon, CheckIcon, ChevronLeftIcon, ClockIcon, CostIcon, FileCodeIcon, FolderIcon, GaugeIcon, GlobeIcon, InstructionsOffIcon, OnceIcon, RestoreIcon, UndoIcon, KeyIcon, LinkIcon, MemoryOffIcon, MessageIcon, PhoneIcon, SkillOffIcon, ToolOffIcon, ItsMeIcon, PluginOffIcon, RefreshIcon, RemoveIcon, ServerOffIcon, SparklesIcon, TagIcon, TerminalIcon, PipelineIcon, PlusIcon, TimerIcon, TuneIcon, WebhookIcon, GuardIcon, TestIcon,
} from './Icons.tsx';
import { TriggerKeys } from './SecretPrompt.tsx';
import { EmptyState, NumberField, Row } from './PrefsRow.tsx';
import { DEFAULT_MAX_LIVE, sharedPlaces } from '../../shared/places.ts';
import { RunInRow } from './RunInRow.tsx';
import { SpawnedRow } from './SpawnedRow.tsx';
import { SaveNote } from './SaveNote.tsx';
import { ScheduleField } from './ScheduleField.tsx';
import { ScriptFields } from './ScriptFields.tsx';
import { Segmented } from './Segmented.tsx';
import { Switch } from './Switch.tsx';
import { AccountMenu } from './Accounts.tsx';
import { useAutosave } from './useAutosave.ts';
import { agentName } from '../state/agent-name.ts';
import { ModMark } from './ModLogo.tsx';
import { AgentMark } from './AgentMark.tsx';

const MODEL_FAMILIES = ['opus', 'sonnet', 'haiku', 'fable'];

export const familyOf = (model: string) => capitalized(MODEL_FAMILIES.find((family) => model.toLowerCase().includes(family)) ?? model);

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

type Section = 'what' | 'when' | 'how' | 'rules' | 'restrict' | 'options';

export function TriggerForm({ trigger, focus, onCancel }: { trigger: Trigger | null; focus?: 'test'; onCancel: () => void }) {
  const sessions = useSessions((s) => s.sessions);
  const roots = useSessions((s) => s.roots);
  const defaults = useSessions((s) => s.preferences);
  const accounts = useSessions((s) => s.accounts);
  const triggers = useSessions((s) => s.triggers);
  const pipelines = useSessions((s) => s.teams.teams);
  const serverError = useSessions((s) => s.triggerError);
  const agentRoles = useSessions((s) => s.agentRoles);
  const { saveTrigger, deleteTrigger, runTrigger, askAgentRoles, openAutomata, openSettings, send: sendMessage } = useSessions.getState();
  const [draft, setDraft] = useState<TriggerInput>(() => trigger ? inputOf(trigger) : { ...DEFAULT_TRIGGER, cwd: defaults.defaultFolder || roots[0] || '', model: defaults.model, permissionMode: defaults.permissionMode });
  const [problem, setProblem] = useState<string | null>(null);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [testBody, setTestBody] = useState(t.automata.triggers.testBodyDefault);
  const [rulesText, setRulesText] = useState(draft.allowedTools.join('\n'));
  const [current, setCurrent] = useState<Section>('what');
  const body = useRef<HTMLDivElement>(null);
  const now = useNow(30_000);
  const words = t.automata.triggers;
  const fields = words.fields;
  const change = (next: Partial<TriggerInput>) => { setDraft((before) => ({ ...before, ...next })); setProblem(null); };
  const directories = useSessions((s) => s.directories);
  useEffect(() => { sendMessage({ t: 'directories' }); }, [sendMessage]);
  const folders = useMemo(() => [...new Set([...folderChoices(Object.values(sessions), roots), ...directories])], [sessions, roots, directories]);
  useEffect(() => {
    if (!draft.cwd.trim() || !canNow('agentRoles')) return;
    const timer = setTimeout(() => askAgentRoles(draft.cwd.trim()), 400);
    return () => clearTimeout(timer);
  }, [draft.cwd, askAgentRoles]);
  const offersAgents = useOffersAgents(draft.provider);
  const runOptions = useRunOptions(draft.provider);
  const roles = agentRoles?.cwd === draft.cwd.trim() ? agentRoles.roles : [];
  const manages = useCan('saveTrigger');
  const shared = useSessions((s) => s.places?.shared) ?? sharedPlaces(defaults.maxLive ?? DEFAULT_MAX_LIVE);
  const next = nextStart(draft, now);
  const test = () => trigger && runTrigger(trigger.id, { test: true, body: testBody });

  const send = (input: TriggerInput) => {
    const parsed = parseTriggerInput(input);
    if ('error' in parsed) return words.errors[parsed.error];
    return saveTrigger(trigger?.id ?? null, parsed.input) ? null : t.settings.noServer;
  };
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
  const others = triggers.triggers.filter((each) => each.id !== trigger?.id);
  const toggleStart = (id: string) => change({ mayStart: draft.mayStart.includes(id) ? draft.mayStart.filter((each) => each !== id) : [...draft.mayStart, id] });
  const shownError = problem ?? (serverError ? words.errors[serverError] : null);
  const script = draft.script;
  const only = !!script?.only;
  // a session is set up, by the trigger itself: neither a pipeline nor a script run alone
  const agentic = !draft.team && !only;
  // the keys a script gets, for a trigger with no session of its own to give them to
  const keysAlone = !!trigger && !!script && !agentic;
  const proposed = defaults.defaultFolder || roots[0] || '';
  const nextLabel = next === undefined ? fields.scheduleHint
    : next === null ? fields.noNext
    : fields.next(`${new Date(next).toLocaleDateString(locale(), { weekday: 'long', day: 'numeric', month: 'long' })} ${formatClock(next)}`);
  const runsOn = draft.provider ? [agentName(draft.provider, defaults), draft.model].filter(Boolean).join(' ') : familyOf(draft.model || defaults.model || 'Claude');
  const restricts = agentic && providerCan(draft.provider, 'restrict');
  // a script run alone only has its bots to set among the alerts
  const alerts = !draft.team && (!only || triggers.messengers.length > 0);
  const shown: Record<Section, boolean> = { what: true, when: true, how: agentic, rules: agentic || keysAlone, restrict: restricts, options: alerts };
  const sections = (Object.keys(shown) as Section[]).filter((section) => shown[section]);

  useEffect(() => {
    const scroller = body.current;
    if (!scroller) return;
    const follow = () => {
      const top = scroller.getBoundingClientRect().top + 72;
      const end = scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 4;
      const passed = sections.filter((section) => (document.getElementById(`trigger-section-${section}`)?.getBoundingClientRect().top ?? Number.POSITIVE_INFINITY) <= top);
      setCurrent(end ? sections[sections.length - 1] : passed[passed.length - 1] ?? 'what');
    };
    scroller.addEventListener('scroll', follow, { passive: true });
    return () => scroller.removeEventListener('scroll', follow);
  });
  useEffect(() => {
    if (focus === 'test') setTimeout(() => document.getElementById('setting-trigger-test-body')?.scrollIntoView({ behavior: 'smooth', block: 'center' }), 60);
  }, [focus]);
  const team = pipelines.find((each) => each.id === draft.team);
  const offCount = draft.restrict.plugins.length + draft.restrict.mcpServers.length + draft.restrict.claudeMd.length + draft.restrict.skills.length + (draft.restrict.tools?.length ?? 0) + (draft.restrict.autoMemoryOff ? 1 : 0);
  const bots = triggers.messengers.filter((bot) => draft.messengers.includes(bot.id)).map((bot) => bot.name);
  const editor = t.automata.board.editor, detail = t.automata.board.detail;
  const hints: Record<Section, string> = {
    what: [draft.name.trim(), draft.team ? team?.name : homeRelative(draft.cwd) || folderName(draft.cwd)].filter(Boolean).join(', '),
    when: scheduleLabel(draft),
    how: [runsOn, draft.effort, modeLabel(draft.permissionMode, 'short')].filter(Boolean).join(' · '),
    rules: keysAlone ? [...(triggers.links[trigger.id] ?? []).map((link) => link.name), ...(triggers.keys[trigger.id] ?? [])].join(', ') : detail.toolsCount(draft.allowedTools.length),
    restrict: offCount ? editor.off(offCount) : editor.nothingOff,
    options: bots.length ? bots.join(', ') : editor.nobody,
  };
  const upcoming: number[] = [];
  if (draft.kind === 'cron') for (let at = now, n = 0; n < 3; n++) { const start = nextStart(draft, at); if (!start) break; upcoming.push(start); at = start + 60_000; }
  const caps = [draft.maxMinutes ? `${draft.maxMinutes} min` : '', draft.maxCost ? `${draft.maxCost} $` : ''].filter(Boolean).join(' · ');
  let startsLabel = detail.session(runsOn);
  if (only) startsLabel = detail.aScript;
  else if (draft.team) startsLabel = team?.name ?? words.errors.team;
  const jump = (section: Section) => { setCurrent(section); document.getElementById(`trigger-section-${section}`)?.scrollIntoView({ behavior: 'smooth', block: 'start' }); };
  const reached = sections.indexOf(current);
  const titleOf = (section: Section) => (section === 'rules' && keysAlone ? fields.keys : words.groups[section]);
  const atOnceRow = draft.kind === 'webhook' && !(agentic && draft.runIn === 'same') && (
    <Row id="trigger-at-once" icon={<ArrowsIcon />} title={fields.atOnce} hint={fields.atOnceHint} extra={(draft.atOnce ?? DEFAULT_HOOK_RUNS) > shared && <span className="cp-prefs__row-hint">{fields.atOnceAbove(shared)}</span>}>
      <NumberField label={fields.atOnce} value={draft.atOnce} min={1} max={MAX_HOOK_RUNS} fallback={DEFAULT_HOOK_RUNS} onChange={(atOnce) => change({ atOnce })} />
    </Row>
  );
  const group = (section: Section, children: ReactNode) => (
    <section className="cp-autos__group" id={`trigger-section-${section}`} aria-label={titleOf(section)}>
      <h4>{titleOf(section)}</h4>
      <div className="cp-prefs__card">{children}</div>
    </section>
  );

  const keysRow = trigger && (
    <Row id="trigger-keys" wide icon={<KeyIcon />} title={fields.keys} hint={agentic ? fields.keysHint : fields.keysScriptHint}>
      <TriggerKeys triggerId={trigger.id} />
    </Row>
  );

  if (!manages) return null;
  return (
    <div className="cp-autos__editor">
      <nav className="cp-autos__steps" aria-label={t.automata.board.detail.tabs.settings}>
        {sections.map((section, index) => (
          <button key={section} type="button" aria-current={current === section || undefined} data-done={(!trigger && index < reached) || undefined} onClick={() => jump(section)}>
            <i aria-hidden="true">{!trigger && index < reached ? <CheckIcon /> : index + 1}</i>
            <span><b>{titleOf(section)}</b><small>{hints[section] || '-'}</small></span>
          </button>
        ))}
      </nav>
      <div className="cp-autos__editing">
        <header className="cp-autos__editing-head">
          <button type="button" className="cp-icon-button cp-autos__back" aria-label={editor.back} title={editor.back} onClick={onCancel}><ChevronLeftIcon /></button>
          <span className="cp-autos__tile">{trigger ? <TriggerFace trigger={trigger} /> : <PlusIcon />}</span>
          <h3>{trigger ? trigger.name || editor.untitled : editor.add}</h3>
          <span className="cp-autos__editing-step">{titleOf(current)}</span>
          <span className="cp-autos__grow" />
          {trigger && <SaveNote status={status} />}
        </header>
        <div ref={body} className="cp-autos__form">
      {shownError && <p className="cp-trigger__error" role="alert">{shownError}</p>}
      {group('what', <>
        <Row id="trigger-name" icon={<TagIcon />} title={fields.name} hint={fields.nameHint}>
          <input value={draft.name} maxLength={60} placeholder={fields.namePlaceholder} aria-label={fields.name} onChange={(e) => change({ name: e.target.value })} />
        </Row>
        <Row id="trigger-launches" icon={<PipelineIcon />} title={fields.launches} hint={fields.launchesHint}>
          <select value={only ? SCRIPT_ONLY : draft.team} aria-label={fields.launches} onChange={(e) => change(startsChanged(draft, e.target.value, proposed))}>
            <option value="">{fields.aSession}</option>
            {draft.team && !pipelines.some((team) => team.id === draft.team) && <option value={draft.team}>{t.automata.triggers.errors.team}</option>}
            {pipelines.map((team) => <option key={team.id} value={team.id}>{team.name}</option>)}
            <option value={SCRIPT_ONLY}>{fields.aScript}</option>
          </select>
        </Row>
        {!draft.team && (
          <Row id="trigger-folder" wide icon={<FolderIcon />} title={fields.folder} hint={fields.folderHint}>
            <FolderPicker field directories={folders} value={draft.cwd} placeholder={homeRelative(roots[0] ?? '')} onChange={(cwd) => change({ cwd })} />
          </Row>
        )}
        {!only && (
          <>
            <Row id="trigger-prompt" wide icon={<MessageIcon />} title={draft.team ? fields.task : fields.prompt} hint={draft.team ? fields.taskHint : fields.promptHint}>
              <textarea rows={3} value={draft.prompt} placeholder={draft.team ? fields.taskPlaceholder : fields.promptPlaceholder} aria-label={draft.team ? fields.task : fields.prompt} onChange={(e) => change({ prompt: e.target.value })} />
            </Row>
            <Row id="trigger-condition" icon={<TerminalIcon />} title={fields.condition} hint={fields.conditionHint}>
              <Switch checked={!!script} label={fields.condition} onChange={(on) => change({ script: withCondition(draft, on, proposed) })} />
            </Row>
          </>
        )}
        {script && <ScriptRows draft={draft} script={script} folders={folders} onChange={(next) => change({ script: next })} />}
      </>)}
      {group('when', <>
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
        {agentic && <RunInRow value={draft.runIn ?? 'new'} onChange={(place) => change({ runIn: place === 'new' ? undefined : place })} />}
        {agentic && <SpawnedRow value={draft.spawned} onChange={(spawned) => change({ spawned })} />}
        {/* a pipeline's or a script's trigger has no time cap: the number stands with what starts it */}
        {!agentic && atOnceRow}
        {draft.kind === 'webhook' && trigger?.kind !== 'webhook' && (
          <Row id="trigger-hook" wide icon={<LinkIcon />} title={words.hookUrl}>
            <p className="cp-trigger__note">{trigger ? words.hookSaving : words.hookAfterCreate}</p>
          </Row>
        )}
        {draft.kind === 'webhook' && trigger?.kind === 'webhook' && (
          <Row id="trigger-hook" wide icon={<LinkIcon />} title={words.hookUrl} hint={only ? words.hookScriptHint : words.hookHint}>
            <Copyable text={hookUrl(defaults.hooksAddress ? `${defaults.hooksAddress}/hooks` : triggers.hookBase, trigger)} />
            {!defaults.hooksAddress && (
              <p className="cp-trigger__note">
                {words.hookLocalOnly}
                <button type="button" className="cp-link" onClick={() => { openAutomata(false); openSettings(true, 'connections', 'hooksAddress'); }}>{words.hookGoPublic}</button>.
              </p>
            )}
          </Row>
        )}
        {draft.kind === 'webhook' && trigger?.kind === 'webhook' && agentic && (
          <Row id="trigger-test-body" wide icon={<FileCodeIcon />} title={words.testBody} hint={words.testBodyHint}>
            <div className="cp-trigger__test">
              <textarea className="cp-trigger__body" rows={3} spellCheck={false} value={testBody} aria-label={words.testBody} onChange={(e) => setTestBody(e.target.value)} />
              <button type="button" className="cp-button" onClick={test}><TestIcon />{words.test}</button>
            </div>
          </Row>
        )}
      </>)}
      {agentic && group('how', <>
          {offersAgents && (
            <Row id="trigger-agent" icon={<AgentIcon />} title={fields.agent} hint={fields.agentHint}>
              <AgentSelect value={draft.provider} onChange={(provider) => change(provider ? { provider, model: '', effort: '', remote: false, browser: '', account: '', restrict: DEFAULT_TRIGGER.restrict } : { provider: undefined, model: '' })} />
            </Row>
          )}
          <Row id="trigger-role" icon={<AutomatonIcon />} title={fields.role} hint={providerCan(draft.provider, 'roles') ? fields.roleHint : fields.roleAgentNote}>
            <select value={draft.role} aria-label={fields.role} onChange={(e) => change({ role: e.target.value })}>
              <option value="">{fields.noRole}</option>
              {draft.role && !roles.some((role) => role.name === draft.role) && <option value={draft.role}>{draft.role}</option>}
              {roles.map((role) => <option key={role.name} value={role.name} title={role.description}>{roleLabel(role.name)}</option>)}
            </select>
          </Row>
          <Row id="trigger-model" icon={<SparklesIcon />} title={fields.model} hint={draft.provider ? fields.agentModelHint : fields.modelHint}>
            {draft.provider ? <AgentModel provider={draft.provider} value={draft.model} onChange={(model) => change({ model })} /> : (
              <select value={draft.model} aria-label={fields.model} onChange={(e) => change({ model: e.target.value })}>
                {models().map(([value, label]) => <option key={value} value={value}>{label}</option>)}
              </select>
            )}
          </Row>
          {runOptions.efforts.length > 0 && (
            <Row id="trigger-effort" icon={<GaugeIcon />} title={fields.effort} hint={fields.effortHint}>
              <select value={draft.effort} aria-label={fields.effort} onChange={(e) => change({ effort: e.target.value as TriggerInput['effort'] })}>
                <option value="">{fields.effortDefault}</option>
                {runOptions.efforts.map((effort) => <option key={effort} value={effort}>{capitalized(t.composer.tune.efforts[effort])}</option>)}
              </select>
            </Row>
          )}
          <Row id="trigger-mode" icon={<TuneIcon />} title={fields.mode} hint={fields.modeHint}>
            <select value={draft.permissionMode} aria-label={fields.mode} onChange={(e) => change({ permissionMode: e.target.value as PermissionMode })}>
              {PERMISSION_MODES.map((mode) => <option key={mode} value={mode}>{modeLabel(mode, 'short')}</option>)}
            </select>
          </Row>
          {providerCan(draft.provider, 'chrome') && (
            <Row id="trigger-browser" icon={<GlobeIcon />} title={fields.browser} hint={fields.browserHint}>
              <select value={draft.browser} aria-label={fields.browser} onChange={(e) => change({ browser: e.target.value as TriggerInput['browser'] })}>
                <option value="">{fields.browserDefault(fields.browsers[defaults.accountsBrowser])}</option>
                {ACCOUNTS_BROWSERS.map((browser) => <option key={browser} value={browser}>{fields.browsers[browser]}</option>)}
              </select>
            </Row>
          )}
          {accounts.length > 1 && providerCan(draft.provider, 'account') && (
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
          {atOnceRow}
        </>)}
      {agentic && group('rules', <>
          <Row id="trigger-rules" wide icon={<GuardIcon />} title={fields.rules} hint={fields.rulesHint}>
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
            <Row id="trigger-may-start" wide icon={<PipelineIcon />} title={fields.mayStart} hint={fields.mayStartHint}>
              <div className="cp-trigger__presets" role="group" aria-label={fields.mayStart}>
                {others.map((other) => (
                  <button key={other.id} type="button" className="cp-button" data-size="small" aria-pressed={draft.mayStart.includes(other.id)} onClick={() => toggleStart(other.id)}>
                    <KindIcon trigger={other} />{other.name}
                  </button>
                ))}
              </div>
            </Row>
          )}
          {draft.kind === 'webhook' && draft.team && (
            <Row id="trigger-launch-choices" icon={<PipelineIcon />} title={fields.launchChoices} hint={fields.launchChoicesHint}>
              <Switch checked={draft.launchChoices} label={fields.launchChoices} onChange={(launchChoices) => change({ launchChoices })} />
            </Row>
          )}
          {keysRow}
        </>)}
      {keysAlone && group('rules', keysRow)}
      {restricts && group('restrict', <>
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
          <Row id="trigger-tools-off" wide icon={<ToolOffIcon />} title={fields.toolsOff} hint={fields.toolsOffHint}>
            <LinesField value={draft.restrict.tools ?? []} label={fields.toolsOff} placeholder="Workflow" onChange={(tools) => restrict({ tools })} />
          </Row>
          <Row id="trigger-memory-off" icon={<MemoryOffIcon />} title={fields.memoryOff} hint={fields.memoryOffHint}>
            <Switch checked={draft.restrict.autoMemoryOff} label={fields.memoryOff} onChange={(autoMemoryOff) => restrict({ autoMemoryOff })} />
          </Row>
        </>)}
      {alerts && group('options', <>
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
              {draft.messengers.length > 0 && !only && (
                <Row id="trigger-notify-done" icon={<MessageIcon />} title={fields.notifyDone} hint={fields.notifyDoneHint}>
                  <Switch checked={draft.notifyDone} label={fields.notifyDone} onChange={(notifyDone) => change({ notifyDone })} />
                </Row>
              )}
            </>
          )}
          {!only && providerCan(draft.provider, 'remote') && (
            <Row id="trigger-remote" icon={<PhoneIcon />} title={fields.remote} hint={fields.remoteHint}>
              <Switch checked={draft.remote} label={fields.remote} onChange={(remote) => change({ remote })} />
            </Row>
          )}
        </>)}
      {trigger && <TriggerHistory trigger={trigger} />}
      {trigger ? (
        <div className="cp-autos__danger">
          <p>{words.removeText}</p>
          {confirmRemove
            ? <button type="button" className="cp-button" data-variant="danger" onClick={() => deleteTrigger(trigger.id)} onBlur={() => setConfirmRemove(false)}><RemoveIcon />{words.confirmRemove}</button>
            : <button type="button" className="cp-button" data-variant="danger" onClick={() => setConfirmRemove(true)}><RemoveIcon />{words.remove}</button>}
        </div>
      ) : (
        <footer className="cp-autos__create">
          <button type="button" className="cp-button" data-variant="quiet" onClick={onCancel}>{words.cancelNew}</button>
          <button type="button" className="cp-button" data-variant="primary" onClick={create}>{words.create}</button>
        </footer>
      )}
        </div>
      </div>
      <aside className="cp-autos__preview" aria-label={editor.preview}>
        <h4>{editor.preview}</h4>
        <div className="cp-autos__preview-row">
          <span className="cp-autos__tile">{draft.team ? <PipelineIcon /> : <KindIcon trigger={draft} />}</span>
          <span><b>{draft.name.trim() || editor.untitled}</b><small>{scheduleLabel(draft)}</small></span>
          {upcoming[0] && <span className="cp-autos__preview-next"><b>{formatClock(upcoming[0])}</b><small>{dayLabel(upcoming[0], now).replace(` ${formatClock(upcoming[0])}`, '')}</small></span>}
        </div>
        <h4>{editor.what}</h4>
        <dl className="cp-autos__facts">
          <div><dt>{detail.launches}</dt><dd>{startsLabel}</dd></div>
          {!draft.team && <div><dt>{detail.folder}</dt><dd className="cp-autos__mono" title={draft.cwd}>{homeRelative(draft.cwd) || folderName(draft.cwd) || '-'}</dd></div>}
          {agentic && <div><dt>{detail.mode}</dt><dd>{modeLabel(draft.permissionMode, 'short')}</dd></div>}
          <div><dt>{detail.cap}</dt><dd>{script?.only ? `${script.minutes} min` : caps || detail.noCap}</dd></div>
        </dl>
        {upcoming.length > 0 && <>
          <h4>{editor.nexts}</h4>
          <ul className="cp-autos__nexts">{upcoming.map((at) => <li key={at}>{capitalized(new Date(at).toLocaleDateString(locale(), { weekday: 'short', day: 'numeric', month: 'short' }))}, {formatClock(at)}</li>)}</ul>
        </>}
        {draft.kind === 'webhook' && <p className="cp-autos__note">{words.byHook}</p>}
      </aside>
    </div>
  );
}

/** A trigger's script: its command and time, the folder it runs in, and for a condition whether the run gets its output. */
function ScriptRows({ draft, script, folders, onChange }: { draft: TriggerInput; script: TriggerScript; folders: string[]; onChange: (script: TriggerScript) => void }) {
  const fields = t.automata.triggers.fields;
  return (
    <>
      <Row id="trigger-script" wide icon={<TerminalIcon />} title={fields.script} hint={script.only ? fields.scriptHint : undefined}>
        <ScriptFields value={script} onChange={onChange} />
      </Row>
      {/* a script run alone runs in the trigger's folder, above */}
      {(!script.only || script.cwd) && (
        <Row id="trigger-script-folder" wide icon={<FolderIcon />} title={fields.scriptFolder} hint={draft.team ? fields.folderHint : fields.scriptFolderHint}>
          <FolderPicker field directories={folders} value={script.cwd} placeholder={homeRelative(draft.cwd)} onChange={(cwd) => onChange({ ...script, cwd })} />
        </Row>
      )}
      {!script.only && (
        <Row id="trigger-script-give" icon={<MessageIcon />} title={fields.give} hint={fields.giveHint}>
          <Switch checked={!!script.give} label={fields.give} onChange={(give) => onChange({ ...script, give: give || undefined })} />
        </Row>
      )}
    </>
  );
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

export const folderName = (path: string) => path.split('/').filter(Boolean).pop() ?? path;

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

function TriggerHistory({ trigger }: { trigger: Trigger }) {
  const versions = useSessions((s) => s.triggers.history[trigger.id]);
  const restoreTrigger = useSessions((s) => s.restoreTrigger);
  const now = useNow(30_000);
  const words = t.automata.triggers.history;
  const names = t.automata.triggers.fieldNames;
  if (!versions?.length) return null;
  const current = inputOf(trigger);
  return (
    <section className="cp-autos__group cp-autos__versions" aria-label={words.title}>
      <h4>{words.title}</h4>
      <p className="cp-autos__note">{words.hint}</p>
      <ul>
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
    </section>
  );
}

export function DeletedTriggers() {
  const deleted = useSessions((s) => s.triggers.deleted);
  const restoreTrigger = useSessions((s) => s.restoreTrigger);
  const manages = useCan('saveTrigger');
  const now = useNow(30_000);
  const words = t.automata.triggers.deleted;
  if (!manages || !deleted.length) return null;
  return (
    <section className="cp-autos__deleted" aria-label={words.title}>
      <h4>{words.title}</h4>
      <ul>
        {deleted.map(({ at, by, trigger }) => (
          <li key={`${trigger.id}:${at}`}>
            <span className="cp-autos__tile"><KindIcon trigger={trigger} /></span>
            <span className="cp-autos__name">
              <b>{trigger.name}</b>
              <small>{words.by(authorName(by), formatAgo(now - at))}</small>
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
