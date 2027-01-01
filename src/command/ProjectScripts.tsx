import { Fragment, useId, useMemo, useState } from 'react';
import { MAX_PROJECT_SCRIPTS, MAX_SCRIPT, type ProjectScripts as Scripts } from '../../shared/app-preferences.ts';
import { isFullPath } from '../../shared/paths.ts';
import { agentClis, PERMISSION_MODES, type WorkerCli } from '../../shared/protocol.ts';
import { MAX_SCRIPT_MINUTES } from '../../shared/scripts.ts';
import { seenRepos } from '../../shared/tag-rules.ts';
import { t } from '../i18n/index.ts';
import { agentName } from '../state/agent-name.ts';
import { modeLabel } from '../state/labels.ts';
import { folderName, homeRelative } from '../lib/format.ts';
import { useSessions } from '../state/sessions.ts';
import { CreateButton, GroupAction } from './Group.tsx';
import { ChevronRightIcon, FolderIcon, ForwardIcon, PlusIcon } from './Icons.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { MenuButton } from './PreviewBar.tsx';
import { SureButton } from './Sure.tsx';

type Projects = Record<string, Scripts>;

export function ProjectScripts({ value, onChange }: { value: Projects; onChange: (projects: Projects) => void }) {
  const words = t.settings.prefs.rows.projectScripts;
  const sessions = useSessions((s) => s.sessions);
  const [typing, setTyping] = useState(false);
  const [other, setOther] = useState('');
  const [unfolded, setUnfolded] = useState<string | null>(null);
  const seen = useMemo(() => seenRepos(Object.values(sessions)).flatMap((folder) => folder.repos.map((repo) => repo.main)), [sessions]);
  const preferences = useSessions((s) => s.preferences);
  const details = useSessions((s) => s.workerDetails);
  const status = useSessions((s) => s.workerStatus);
  const claudeModels = useSessions((s) => s.models);
  const modelsOf = (provider: WorkerCli | 'claude' | undefined) => (provider && provider !== 'claude' ? (details[provider]?.models ?? []).map(({ id, name }) => [id, name] as const) : claudeModels.map(({ value: id, label }) => [id, label] as const));
  const hint = useId();
  const roots = Object.keys(value);
  const free = seen.filter((root) => !roots.includes(root));
  const add = (root: string) => { onChange({ ...value, [root]: { setup: '', archive: '' } }); setTyping(false); setOther(''); setUnfolded(root); };
  const typed = other.trim().replace(/(.)[\\/]+$/, '$1');
  const valid = isFullPath(typed) && !roots.includes(typed);
  return (
    <div className="cp-scripts">
      {roots.length < MAX_PROJECT_SCRIPTS && (
        <GroupAction>
          {free.length
            ? <MenuButton label={words.add} icon={<><PlusIcon /><span>{words.add}</span></>} className="cp-button" variant="create" items={[...free.map((root) => ({ label: homeRelative(root), icon: <FolderIcon />, run: () => add(root) })), { label: words.elsewhere, icon: <FolderIcon />, apart: true, run: () => setTyping(true) }]} />
            : <CreateButton label={words.add} pressed={typing} onClick={() => setTyping(true)} />}
        </GroupAction>
      )}
      {typing && (
        <div className="cp-scripts__add">
          <input aria-label={words.other} value={other} placeholder={words.other} spellCheck={false} autoCapitalize="none" autoFocus onChange={(e) => setOther(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter' && valid) { e.preventDefault(); add(typed); } if (e.key === 'Escape') { e.stopPropagation(); setTyping(false); setOther(''); } }} />
          <button type="button" className="cp-button" data-variant="primary" disabled={!valid} onClick={() => add(typed)}>{words.add}</button>
          {typed.length > 2 && !isFullPath(typed) && <span className="cp-row__hint">{words.invalid}</span>}
        </div>
      )}
      {!roots.length && !typing && <EmptyState icon={<FolderIcon />} title={words.none} text={words.noneText} />}
      {roots.map((root) => (
        <section key={root} className="cp-scripts__project" aria-label={folderName(root)}>
          <header className="cp-scripts__head">
            <button type="button" className="cp-scripts__fold" aria-expanded={unfolded === root} onClick={() => setUnfolded(unfolded === root ? null : root)}><ChevronRightIcon /><strong>{folderName(root)}</strong><span title={root}>{homeRelative(root)}</span></button>
            <SureButton bare small label={words.remove(folderName(root))} ask={{ title: t.common.sure.remove(folderName(root)), said: t.common.sure.project, yes: t.common.sure.removeYes, act: () => { const { [root]: _, ...rest } = value; onChange(rest); } }} />
          </header>
          {unfolded === root && <>
          <ProjectStart scripts={value[root]!} agents={agentClis(preferences).filter((cli) => status[cli] || cli === value[root]!.provider)} name={(cli) => agentName(cli, preferences)} models={modelsOf(value[root]!.provider)} onChange={(change) => onChange({ ...value, [root]: { ...value[root]!, ...change } })} />
          {(['setup', 'archive', 'check', 'commands'] as const).map((which) => (
            <Fragment key={which}>
            <label className="cp-scripts__field">
              <span>{words[which]}</span>
              <textarea rows={1} aria-describedby={which === 'check' ? hint : undefined} maxLength={MAX_SCRIPT} value={value[root]![which] ?? ''} placeholder={words.placeholders[which]} spellCheck={false} autoCapitalize="none" onChange={(e) => onChange({ ...value, [root]: { ...value[root]!, [which]: e.target.value } })} />
            </label>
            {which === 'check' && <CheckLimit hint={hint} minutes={value[root]!.checkMinutes} onChange={(checkMinutes) => onChange({ ...value, [root]: { ...value[root]!, checkMinutes } })} />}
            </Fragment>
          ))}
          <div className="cp-scripts__share">
            <span className="cp-row__hint">{words.shareHint}</span>
            <button type="button" className="cp-button" data-size="small" onClick={() => useSessions.getState().send({ t: 'shareProject', root })}><ForwardIcon />{words.share}</button>
          </div>
          </>}
        </section>
      ))}
      {roots.length > 0 && <p className="cp-row__hint">{words.shared}</p>}
    </div>
  );
}

/** What the queue stops the check after when nothing is given (ProjectScripts.checkMinutes). */
const USUAL_MINUTES = '20';

/** What the check is for, and how long it may take: empty is the usual limit, a number is brought within the bounds. */
function CheckLimit({ hint, minutes, onChange }: { hint: string; minutes: number | undefined; onChange: (minutes: number | undefined) => void }) {
  const [typed, setTyped] = useState<string | null>(null);
  const words = t.settings.prefs.rows.projectScripts;
  const type = (text: string) => {
    setTyped(text);
    onChange(text === '' ? undefined : Math.min(Math.max(Math.round(Number(text)), 1), MAX_SCRIPT_MINUTES));
  };
  return (
    <>
      <p id={hint} className="cp-row__hint cp-scripts__hint">{words.checkHint}</p>
      <label className="cp-scripts__field">
        <span>{words.checkMinutes}</span>
        <input type="number" autoComplete="off" min={1} max={MAX_SCRIPT_MINUTES} inputMode="numeric" value={typed ?? minutes ?? ''} placeholder={USUAL_MINUTES} onChange={(event) => type(event.target.value)} onBlur={() => setTyped(null)} />
      </label>
    </>
  );
}

/** What the new sessions of a project start on: '' leaves each as any other session's. */
function ProjectStart({ scripts, agents, name, models, onChange }: {
  scripts: Scripts; agents: readonly WorkerCli[]; name: (cli: WorkerCli | 'claude') => string; models: readonly (readonly [string, string])[]; onChange: (change: Partial<Scripts>) => void;
}) {
  const words = t.settings.prefs.rows.projectScripts;
  const { provider, model, permissionMode, isolate } = scripts;
  const known = !model || models.some(([id]) => id === model);
  return (
    <>
      <label className="cp-scripts__field">
        <span>{words.agent}</span>
        <select value={provider ?? ''} onChange={(event) => onChange({ provider: (event.target.value || undefined) as Scripts['provider'], model: undefined })}>
          <option value="">{words.usual}</option>
          {(['claude', ...agents] as const).map((cli) => <option key={cli} value={cli}>{name(cli)}</option>)}
        </select>
      </label>
      <label className="cp-scripts__field">
        <span>{words.model}</span>
        <select value={model ?? ''} onChange={(event) => onChange({ model: event.target.value || undefined })}>
          <option value="">{words.usual}</option>
          {models.map(([id, label]) => <option key={id} value={id}>{label}</option>)}
          {!known && <option value={model}>{model}</option>}
        </select>
      </label>
      <label className="cp-scripts__field">
        <span>{words.permissions}</span>
        <select value={permissionMode ?? ''} onChange={(event) => onChange({ permissionMode: (event.target.value || undefined) as Scripts['permissionMode'] })}>
          <option value="">{words.usual}</option>
          {PERMISSION_MODES.map((mode) => <option key={mode} value={mode}>{modeLabel(mode, 'short')}</option>)}
        </select>
      </label>
      <label className="cp-scripts__field">
        <span>{words.isolate}</span>
        <select value={isolate === undefined ? '' : isolate ? 'on' : 'off'} onChange={(event) => onChange({ isolate: event.target.value ? event.target.value === 'on' : undefined })}>
          <option value="">{words.usual}</option>
          <option value="on">{words.isolateOn}</option>
          <option value="off">{words.isolateOff}</option>
        </select>
      </label>
    </>
  );
}
