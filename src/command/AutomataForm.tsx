import { type ReactNode, useEffect, useMemo, useState } from 'react';
import { roleLabel } from '../../shared/automata.ts';
import type { AutomationTemplate } from '../../shared/automation-templates.ts';
import { DEFAULT_MAX_LIVE, sharedPlaces } from '../../shared/places.ts';
import { ACCOUNTS_BROWSERS, PERMISSION_MODES, providerCan, type PermissionMode } from '../../shared/protocol.ts';
import type { TriggerScript } from '../../shared/scripts.ts';
import { ALL_PLUGINS, ALLOW_PRESETS, DEFAULT_HOOK_RUNS, DEFAULT_TRIGGER, hookUrl, inputOf, MAX_HOOK_RUNS, MAX_RUN_COST, MAX_RUN_MINUTES, parseTriggerInput, type AllowPreset, type Trigger, type TriggerInput, type TriggerRestrict } from '../../shared/triggers.ts';
import { locale, t } from '../i18n/index.ts';
import { capitalized, defaultFolder, formatClock, homeRelative } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { useRunOptions } from '../state/agent-options.ts';
import { modeLabel, models } from '../state/labels.ts';
import { useSessions } from '../state/sessions.ts';
import { folderChoices, newTrigger, nextStart, SCRIPT_ONLY, startsChanged, withCondition } from '../state/triggers.ts';
import { AccountMenu } from './Accounts.tsx';
import { AgentModel, AgentSelect, useOffersAgents, useUsualAgent } from './AgentFields.tsx';
import { KindIcon, LinesField, TriggerHistory } from './AutomataDialog.tsx';
import { PanelShell, type PanelTab } from './AutomataParts.tsx';
import { Copyable } from './Copyable.tsx';
import { FolderPicker } from './FolderPicker.tsx';
import { BrandIcon, ClockIcon, TestIcon, WebhookIcon } from './Icons.tsx';
import { PanelPart } from './Place.tsx';
import { NumberField, Row } from './PrefsRow.tsx';
import { RunInRow } from './RunInRow.tsx';
import { SaveNote } from './SaveNote.tsx';
import { ScheduleField } from './ScheduleField.tsx';
import { ScriptFields } from './ScriptFields.tsx';
import { TriggerKeys } from './SecretPrompt.tsx';
import { SpawnedRow } from './SpawnedRow.tsx';
import { Switch } from './Switch.tsx';
import { useAutosave } from './useAutosave.ts';
import { canNow } from './useCan.ts';

const NEXTS = 3;

/** What an automation does and when, then the rest: one that exists saves itself, a new one is created by its button. */
export function AutomataForm({ trigger, tab, from, onTab, onClose }: { trigger: Trigger | null; tab: 'settings' | 'advanced'; from?: AutomationTemplate; onTab: (tab: PanelTab) => void; onClose: () => void }) {
  const sessions = useSessions((s) => s.sessions);
  const roots = useSessions((s) => s.roots);
  const defaults = useSessions((s) => s.preferences);
  const triggers = useSessions((s) => s.triggers);
  const pipelines = useSessions((s) => s.teams.teams);
  const serverError = useSessions((s) => s.triggerError);
  const agentRoles = useSessions((s) => s.agentRoles);
  const directories = useSessions((s) => s.directories);
  const shared = useSessions((s) => s.places?.shared) ?? sharedPlaces(defaults.maxLive ?? DEFAULT_MAX_LIVE);
  const agent = useUsualAgent();
  const { saveTrigger, runTrigger, askAgentRoles, openAutomata, openSettings, send: sendMessage } = useSessions.getState();
  const proposed = defaultFolder(roots, defaults.defaultFolder);
  const [draft, setDraft] = useState<TriggerInput>(() => (trigger ? inputOf(trigger) : newTrigger({ folder: proposed, agent, model: defaults.model, permissionMode: defaults.permissionMode }, from)));
  const [problem, setProblem] = useState<string | null>(null);
  const [testBody, setTestBody] = useState(t.automata.triggers.testBodyDefault);
  const [rulesText, setRulesText] = useState(draft.allowedTools.join('\n'));
  const now = useNow(30_000);
  const words = t.automata.triggers, fields = words.fields, groups = words.groups;
  const change = (next: Partial<TriggerInput>) => { setDraft((before) => ({ ...before, ...next })); setProblem(null); };
  const restrict = (next: Partial<TriggerRestrict>) => change({ restrict: { ...draft.restrict, ...next } });
  useEffect(() => { sendMessage({ t: 'directories' }); }, [sendMessage]);
  const folders = useMemo(() => [...new Set([...folderChoices(Object.values(sessions), roots), ...directories])], [sessions, roots, directories]);
  useEffect(() => {
    if (!draft.cwd.trim() || !canNow('agentRoles')) return;
    const timer = setTimeout(() => askAgentRoles(draft.cwd.trim()), 400);
    return () => clearTimeout(timer);
  }, [draft.cwd, askAgentRoles]);

  const send = (input: TriggerInput) => {
    const parsed = parseTriggerInput(input);
    if ('error' in parsed) return words.errors[parsed.error];
    return saveTrigger(trigger?.id ?? null, parsed.input) ? null : t.settings.noServer;
  };
  const { status } = useAutosave(draft, (input) => (trigger ? send(input) : null));
  const shownError = problem ?? (serverError ? words.errors[serverError] : null);

  const script = draft.script;
  const only = !!script?.only;
  const hooked = draft.kind === 'webhook';
  // a session is set up, by the trigger itself: neither a pipeline nor a script run alone
  const agentic = !draft.team && !only;
  const test = () => trigger && runTrigger(trigger.id, { test: true, body: testBody });

  const starts: number[] = [];
  for (let at = now; starts.length < NEXTS;) { const start = nextStart(draft, at); if (!start) break; starts.push(start); at = start + 60_000; }
  const dated = (at: number) => `${new Date(at).toLocaleDateString(locale(), { weekday: 'short', day: 'numeric', month: 'short' })} ${formatClock(at)}`;
  const nextLabel = nextStart(draft, now) === undefined ? fields.scheduleHint : starts.length ? `${t.automata.board.editor.nexts}: ${starts.map(dated).join(', ')}` : fields.noNext;

  const settings = (
    <>
      <PanelPart title={fields.name}>
        <div className="cp-row__control cp-autos__field">
          <input className="cp-autos__name-field" value={draft.name} maxLength={60} placeholder={fields.namePlaceholder} aria-label={fields.name} data-autofocus={trigger ? undefined : true} onChange={(e) => change({ name: e.target.value })} />
        </div>
      </PanelPart>
      <PanelPart title={groups.when} action={(
        <div className="cp-segmented" data-icons="" role="radiogroup" aria-label={fields.kind}>
          <button type="button" role="radio" aria-checked={!hooked} onClick={() => change({ kind: 'cron', cron: draft.cron || DEFAULT_TRIGGER.cron })}><ClockIcon />{fields.cron}</button>
          <button type="button" role="radio" aria-checked={hooked} onClick={() => change({ kind: 'webhook' })}><WebhookIcon />{fields.webhook}</button>
        </div>
      )}>
        <div className="cp-block">
          {!hooked && (
            <div className="cp-row" data-wide="true" id="setting-trigger-schedule">
              <div className="cp-row__control"><ScheduleField cron={draft.cron} onCron={(cron) => change({ cron })} /></div>
              <span className="cp-row__hint">{nextLabel}</span>
            </div>
          )}
          {draft.kind === 'webhook' && trigger?.kind !== 'webhook' && (
            <Row id="trigger-hook" wide title={words.hookUrl}>
              <p className="cp-trigger__note">{trigger ? words.hookSaving : words.hookAfterCreate}</p>
            </Row>
          )}
          {draft.kind === 'webhook' && trigger?.kind === 'webhook' && (
            <Row id="trigger-hook" wide title={words.hookUrl} hint={only ? words.hookScriptHint : words.hookHint}>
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
            <Row id="trigger-test-body" wide title={words.testBody} hint={words.testBodyHint}>
              <div className="cp-trigger__test">
                <textarea className="cp-trigger__body" rows={3} spellCheck={false} value={testBody} aria-label={words.testBody} onChange={(e) => setTestBody(e.target.value)} />
                <button type="button" className="cp-button" onClick={test}><TestIcon />{words.test}</button>
              </div>
            </Row>
          )}
        </div>
      </PanelPart>
      <PanelPart title={groups.what}>
        {only ? script && <div className="cp-block"><ScriptRows draft={draft} script={script} folders={folders} onChange={(next) => change({ script: next })} /></div> : (
          <div className="cp-row__control cp-autos__field" data-tall="true">
            <textarea value={draft.prompt} placeholder={draft.team ? fields.taskPlaceholder : fields.promptPlaceholder} aria-label={draft.team ? fields.task : fields.prompt} onChange={(e) => change({ prompt: e.target.value })} />
          </div>
        )}
      </PanelPart>
      <PanelPart title={groups.with}>
        <div className="cp-block">
          <Row id="trigger-launches" title={fields.launches} hint={fields.launchesHint}>
            <select value={only ? SCRIPT_ONLY : draft.team} aria-label={fields.launches} onChange={(e) => change(startsChanged(draft, e.target.value, proposed))}>
              <option value="">{fields.aSession}</option>
              {draft.team && !pipelines.some((team) => team.id === draft.team) && <option value={draft.team}>{t.automata.triggers.errors.team}</option>}
              {pipelines.map((team) => <option key={team.id} value={team.id}>{team.name}</option>)}
              <option value={SCRIPT_ONLY}>{fields.aScript}</option>
            </select>
          </Row>
          {!draft.team && (
            <Row id="trigger-folder" title={fields.folder}>
              <FolderPicker field directories={folders} value={draft.cwd} placeholder={homeRelative(roots[0] ?? '')} onChange={(cwd) => change({ cwd })} />
            </Row>
          )}
          {agentic && <AgentRows draft={draft} change={change} />}
        </div>
      </PanelPart>
    </>
  );

  const typeRules = (text: string) => { setRulesText(text); change({ allowedTools: text.split('\n').map((line) => line.trim()).filter(Boolean) }); };
  const presetOn = (preset: AllowPreset) => ALLOW_PRESETS[preset].every((rule) => draft.allowedTools.includes(rule));
  const togglePreset = (preset: AllowPreset) => {
    const rules: readonly string[] = ALLOW_PRESETS[preset];
    const next = presetOn(preset) ? draft.allowedTools.filter((rule) => !rules.includes(rule)) : [...new Set([...draft.allowedTools, ...rules])];
    setRulesText(next.join('\n'));
    change({ allowedTools: next });
  };
  const others = triggers.triggers.filter((each) => each.id !== trigger?.id);
  const toggleStart = (id: string) => change({ mayStart: draft.mayStart.includes(id) ? draft.mayStart.filter((each) => each !== id) : [...draft.mayStart, id] });

  const part = (title: string, children: ReactNode, count?: string) => <PanelPart title={title} action={count && <span className="cp-autos__part-count">{count}</span>}><div className="cp-block">{children}</div></PanelPart>;
  const offCount = draft.restrict.plugins.length + draft.restrict.mcpServers.length + draft.restrict.claudeMd.length + draft.restrict.skills.length + (draft.restrict.tools?.length ?? 0) + (draft.restrict.autoMemoryOff ? 1 : 0);
  const atOnce = hooked && !(agentic && draft.runIn === 'same');
  const choosable = hooked && !!draft.team;
  const advanced = (
    <>
      {part(groups.start, <>
        {!hooked && (
          <Row id="trigger-catch-up" title={fields.catchUp} hint={fields.catchUpHint}>
            <Switch checked={draft.catchUp} label={fields.catchUp} onChange={(catchUp) => change({ catchUp })} />
          </Row>
        )}
        <Row id="trigger-once" title={fields.once} hint={fields.onceHint}>
          <Switch checked={draft.once} label={fields.once} onChange={(once) => change({ once })} />
        </Row>
        {agentic && <RunInRow value={draft.runIn ?? 'new'} onChange={(place) => change({ runIn: place === 'new' ? undefined : place })} />}
        {agentic && <SpawnedRow value={draft.spawned} onChange={(spawned) => change({ spawned })} />}
      </>)}
      {agentic && <SessionPart draft={draft} change={change} roles={agentRoles?.cwd === draft.cwd.trim() ? agentRoles.roles : []} />}
      {(agentic || atOnce) && part(groups.caps, <>
        {agentic && <>
          <Row id="trigger-max-cost" title={fields.maxCost} hint={fields.maxCostHint}>
            <input type="number" min={0} max={MAX_RUN_COST} step={0.5} inputMode="decimal" value={draft.maxCost || ''} placeholder={fields.noCap} aria-label={fields.maxCost} onChange={(e) => change({ maxCost: Number(e.target.value) || 0 })} />
          </Row>
          <Row id="trigger-max-minutes" title={fields.maxMinutes} hint={fields.maxMinutesHint}>
            <input type="number" min={0} max={MAX_RUN_MINUTES} step={5} inputMode="numeric" value={draft.maxMinutes || ''} placeholder={fields.noCap} aria-label={fields.maxMinutes} onChange={(e) => change({ maxMinutes: Number(e.target.value) || 0 })} />
          </Row>
        </>}
        {atOnce && (
          <Row id="trigger-at-once" title={fields.atOnce} hint={fields.atOnceHint} extra={(draft.atOnce ?? DEFAULT_HOOK_RUNS) > shared && <span className="cp-row__hint">{fields.atOnceAbove(shared)}</span>}>
            <NumberField label={fields.atOnce} value={draft.atOnce} min={1} max={MAX_HOOK_RUNS} fallback={DEFAULT_HOOK_RUNS} onChange={(next) => change({ atOnce: next })} />
          </Row>
        )}
      </>)}
      {!only && part(groups.condition, <>
        <Row id="trigger-condition" title={fields.condition} hint={fields.conditionHint}>
          <Switch checked={!!script} label={fields.condition} onChange={(on) => change({ script: withCondition(draft, on, proposed) })} />
        </Row>
        {script && <ScriptRows draft={draft} script={script} folders={folders} onChange={(next) => change({ script: next })} />}
      </>)}
      {(agentic || choosable || (trigger && script)) && part(groups.rules, <>
        {agentic && <>
          <Row id="trigger-rules" wide title={fields.rules} hint={fields.rulesHint}>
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
            <Row id="trigger-may-start" wide title={fields.mayStart} hint={fields.mayStartHint}>
              <div className="cp-trigger__presets" role="group" aria-label={fields.mayStart}>
                {others.map((other) => (
                  <button key={other.id} type="button" className="cp-button" data-size="small" aria-pressed={draft.mayStart.includes(other.id)} onClick={() => toggleStart(other.id)}>
                    <KindIcon trigger={other} />{other.name}
                  </button>
                ))}
              </div>
            </Row>
          )}
        </>}
        {choosable && (
          <Row id="trigger-launch-choices" title={fields.launchChoices} hint={fields.launchChoicesHint}>
            <Switch checked={draft.launchChoices} label={fields.launchChoices} onChange={(launchChoices) => change({ launchChoices })} />
          </Row>
        )}
        {trigger && (agentic || script) && (
          <Row id="trigger-keys" wide title={fields.keys} hint={agentic ? fields.keysHint : fields.keysScriptHint}>
            <TriggerKeys triggerId={trigger.id} />
          </Row>
        )}
      </>)}
      {agentic && providerCan(draft.provider, 'restrict') && part(groups.restrict, <>
          <Row id="trigger-plugins-off" wide title={fields.pluginsOff} hint={fields.pluginsOffHint}>
            <LinesField value={draft.restrict.plugins} label={fields.pluginsOff} placeholder={ALL_PLUGINS} onChange={(plugins) => restrict({ plugins })} />
          </Row>
          <Row id="trigger-servers-off" wide title={fields.serversOff} hint={fields.serversOffHint}>
            <LinesField value={draft.restrict.mcpServers} label={fields.serversOff} placeholder="github" onChange={(mcpServers) => restrict({ mcpServers })} />
          </Row>
          <Row id="trigger-claude-md-off" wide title={fields.claudeMdOff} hint={fields.claudeMdOffHint}>
            <LinesField value={draft.restrict.claudeMd} label={fields.claudeMdOff} placeholder="/path/to/CLAUDE.md" onChange={(claudeMd) => restrict({ claudeMd })} />
          </Row>
          <Row id="trigger-skills-off" wide title={fields.skillsOff} hint={fields.skillsOffHint}>
            <LinesField value={draft.restrict.skills} label={fields.skillsOff} placeholder="deploy" onChange={(skills) => restrict({ skills })} />
          </Row>
          <Row id="trigger-tools-off" wide title={fields.toolsOff} hint={fields.toolsOffHint}>
            <LinesField value={draft.restrict.tools ?? []} label={fields.toolsOff} placeholder="Workflow" onChange={(tools) => restrict({ tools })} />
          </Row>
          <Row id="trigger-memory-off" title={fields.memoryOff} hint={fields.memoryOffHint}>
            <Switch checked={draft.restrict.autoMemoryOff} label={fields.memoryOff} onChange={(autoMemoryOff) => restrict({ autoMemoryOff })} />
          </Row>
      </>, offCount ? t.automata.board.editor.off(offCount) : undefined)}
      {/* a script run alone only has its bots to set among the alerts */}
      {!draft.team && (triggers.messengers.length > 0 || (!only && providerCan(draft.provider, 'remote'))) && part(groups.options, <>
          {triggers.messengers.length > 0 && (
            <>
              <Row id="trigger-messengers" wide title={fields.messengers} hint={fields.messengersHint}>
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
                <Row id="trigger-notify-done" title={fields.notifyDone} hint={fields.notifyDoneHint}>
                  <Switch checked={draft.notifyDone} label={fields.notifyDone} onChange={(notifyDone) => change({ notifyDone })} />
                </Row>
              )}
            </>
          )}
          {!only && providerCan(draft.provider, 'remote') && (
            <Row id="trigger-remote" title={fields.remote} hint={fields.remoteHint}>
              <Switch checked={draft.remote} label={fields.remote} onChange={(remote) => change({ remote })} />
            </Row>
          )}
      </>)}
      {trigger && <TriggerHistory trigger={trigger} />}
    </>
  );

  return (
    <PanelShell
      trigger={trigger} tab={tab} onTab={onTab} onClose={onClose} note={trigger && <SaveNote status={status} />}
      making={<>
        <button type="button" className="cp-button" data-variant="quiet" onClick={onClose}>{words.cancelNew}</button>
        <button type="button" className="cp-button" data-variant="primary" onClick={() => setProblem(send(draft))}>{words.create}</button>
      </>}
    >
      {shownError && <p className="cp-trigger__error" role="alert">{shownError}</p>}
      {tab === 'settings' ? settings : advanced}
    </PanelShell>
  );
}

type Change = (next: Partial<TriggerInput>) => void;

/** Who does the work, and with which model. */
function AgentRows({ draft, change }: { draft: TriggerInput; change: Change }) {
  const offers = useOffersAgents(draft.provider);
  const fields = t.automata.triggers.fields;
  return (
    <>
      {offers && (
        <Row id="trigger-agent" title={fields.agent} hint={fields.agentHint}>
          <AgentSelect value={draft.provider} onChange={(provider) => change(provider ? { provider, model: '', effort: '', remote: false, browser: '', account: '', restrict: DEFAULT_TRIGGER.restrict } : { provider: undefined, model: '' })} />
        </Row>
      )}
      <Row id="trigger-model" title={fields.model} hint={draft.provider ? fields.agentModelHint : undefined}>
        {draft.provider ? <AgentModel provider={draft.provider} value={draft.model} onChange={(model) => change({ model })} /> : (
          <select value={draft.model} aria-label={fields.model} onChange={(e) => change({ model: e.target.value })}>
            {models().map(([value, label]) => <option key={value} value={value}>{label}</option>)}
          </select>
        )}
      </Row>
    </>
  );
}

/** How its session works, besides its agent and its model. */
function SessionPart({ draft, change, roles }: { draft: TriggerInput; change: Change; roles: readonly { name: string; description: string }[] }) {
  const defaults = useSessions((s) => s.preferences);
  const accounts = useSessions((s) => s.accounts);
  const runOptions = useRunOptions(draft.provider);
  const words = t.automata.triggers, fields = words.fields;
  return (
    <PanelPart title={words.groups.how}>
      <div className="cp-block">
          <Row id="trigger-role" title={fields.role} hint={providerCan(draft.provider, 'roles') ? fields.roleHint : fields.roleAgentNote}>
            <select value={draft.role} aria-label={fields.role} onChange={(e) => change({ role: e.target.value })}>
              <option value="">{fields.noRole}</option>
              {draft.role && !roles.some((role) => role.name === draft.role) && <option value={draft.role}>{draft.role}</option>}
              {roles.map((role) => <option key={role.name} value={role.name} title={role.description}>{roleLabel(role.name)}</option>)}
            </select>
          </Row>
          {runOptions.efforts.length > 0 && (
            <Row id="trigger-effort" title={fields.effort} hint={fields.effortHint}>
              <select value={draft.effort} aria-label={fields.effort} onChange={(e) => change({ effort: e.target.value as TriggerInput['effort'] })}>
                <option value="">{fields.effortDefault}</option>
                {runOptions.efforts.map((effort) => <option key={effort} value={effort}>{capitalized(t.composer.tune.efforts[effort])}</option>)}
              </select>
            </Row>
          )}
          <Row id="trigger-mode" title={fields.mode} hint={fields.modeHint}>
            <select value={draft.permissionMode} aria-label={fields.mode} onChange={(e) => change({ permissionMode: e.target.value as PermissionMode })}>
              {PERMISSION_MODES.map((mode) => <option key={mode} value={mode}>{modeLabel(mode, 'short')}</option>)}
            </select>
          </Row>
          {providerCan(draft.provider, 'chrome') && (
            <Row id="trigger-browser" title={fields.browser} hint={fields.browserHint}>
              <select value={draft.browser} aria-label={fields.browser} onChange={(e) => change({ browser: e.target.value as TriggerInput['browser'] })}>
                <option value="">{fields.browserDefault(fields.browsers[defaults.accountsBrowser])}</option>
                {ACCOUNTS_BROWSERS.map((browser) => <option key={browser} value={browser}>{fields.browsers[browser]}</option>)}
              </select>
            </Row>
          )}
          {accounts.length > 1 && providerCan(draft.provider, 'account') && (
            <Row id="trigger-account" title={t.common.accounts.session} hint={fields.accountHint}>
              <AccountMenu field value={draft.account} inherit={fields.accountDefault} heading={t.common.accounts.session} label={(name) => `${t.common.accounts.session}: ${name}`} onChange={(account) => change({ account })} />
            </Row>
          )}
      </div>
    </PanelPart>
  );
}

/** A trigger's script: its command and time, the folder it runs in, and for a condition whether the run gets its output. */
function ScriptRows({ draft, script, folders, onChange }: { draft: TriggerInput; script: TriggerScript; folders: string[]; onChange: (script: TriggerScript) => void }) {
  const fields = t.automata.triggers.fields;
  return (
    <>
      <Row id="trigger-script" wide title={fields.script} hint={script.only ? fields.scriptHint : undefined}>
        <ScriptFields value={script} onChange={onChange} />
      </Row>
      {/* a script run alone runs in the trigger's folder, above */}
      {(!script.only || script.cwd) && (
        <Row id="trigger-script-folder" wide title={fields.scriptFolder} hint={draft.team ? fields.folderHint : fields.scriptFolderHint}>
          <FolderPicker field directories={folders} value={script.cwd} placeholder={homeRelative(draft.cwd)} onChange={(cwd) => onChange({ ...script, cwd })} />
        </Row>
      )}
      {!script.only && (
        <Row id="trigger-script-give" title={fields.give} hint={fields.giveHint}>
          <Switch checked={!!script.give} label={fields.give} onChange={(give) => onChange({ ...script, give: give || undefined })} />
        </Row>
      )}
    </>
  );
}
