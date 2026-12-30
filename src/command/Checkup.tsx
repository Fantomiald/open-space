import { useEffect, useState, type ReactNode } from 'react';
import type { AppUpdate, ClaudeUpdate } from '../../shared/protocol.ts';
import { CLAUDE_INSTALL, isWorkerCli, type Provider } from '../../shared/providers.ts';
import { t } from '../i18n/index.ts';
import { IS_WINDOWS } from '../lib/platform.ts';
import { agentName } from '../state/agent-name.ts';
import { isLimited } from '../state/scope.ts';
import { useSessions } from '../state/sessions.ts';
import { lacksNode } from '../state/agent-catalog.ts';
import { setupAgents } from '../state/setup-agents.ts';
import { ProviderLogo } from './AgentBadge.tsx';
import { NodeText } from './AgentCatalog.tsx';
import { AppUpdateAction } from './AppUpdateAction.tsx';
import { Copyable } from './Copyable.tsx';
import { BranchIcon, BrandMark, CheckIcon, DownloadIcon, PullRequestIcon, RefreshIcon, StarIcon, StartingIcon } from './Icons.tsx';
import { REPOSITORY } from './SettingsDialog.tsx';
import { useCan } from './useCan.ts';

type Health = 'ready' | 'signedOut' | 'missing' | 'off' | 'checking';
const HEALTH_ORDER: readonly Health[] = ['ready', 'signedOut', 'missing'];

/** Where Snowkite is with its updates, in words; what it is, before anything is known. */
function updateLine(update: AppUpdate | null) {
  const words = t.settings.prefs.update;
  switch (update?.state) {
    case 'checking': return words.looking;
    case 'downloading': return words.appDownloading(update.version);
    case 'ready': return words.readyLine(update.version);
    case 'failed': return words.unchecked;
    case 'upToDate': return words.upToDate;
    default: return t.settings.prefs.rows.version.tagline;
  }
}

export function AboutHero() {
  const limited = useSessions((s) => isLimited(s.scope));
  const update = useSessions((s) => s.appUpdate);
  const known = limited ? null : update;
  return (
    <div className="cp-about-room">
      <div className="cp-about">
        <span className="cp-about__mark" aria-hidden="true"><BrandMark /></span>
        <div className="cp-about__text">
          <strong>{t.settings.prefs.rows.version.title}<code>{__APP_VERSION__}</code></strong>
          <p role="status" data-state={known?.state} title={known?.state === 'failed' ? t.settings.prefs.update.failed(known.text) : undefined}>{updateLine(known)}</p>
        </div>
        {known && <div className="cp-about__actions"><AppUpdateAction /></div>}
      </div>
    </div>
  );
}

export function AboutMore({ onNews, onIntro, onStar }: { onNews: () => void; onIntro: () => void; onStar: () => void }) {
  const { rows, groups } = t.settings.prefs;
  return (
    <section className="cp-prefs__group cp-devices" aria-label={groups.more}>
      <h4 className="cp-devices__step">{groups.more}</h4>
      <div className="cp-about__more">
        <button type="button" className="cp-button" onClick={onNews}>{rows.links.title}</button>
        <button type="button" className="cp-button" onClick={onIntro}>{rows.links.intro}</button>
        <a className="cp-button" href={REPOSITORY} target="_blank" rel="noreferrer" title={rows.star.hint} onClick={onStar}><StarIcon />GitHub</a>
      </div>
    </section>
  );
}

function ProgramTile({ id, provider, logo, name, version, health, said, note, children }: { id: string; provider?: Provider; logo: ReactNode; name: string; version?: string; health: Health; /** in place of the health's own word */ said?: string; note?: string; children?: ReactNode }) {
  const words = t.settings.prefs.rows.checkup;
  return (
    <li className="cp-program" id={`setting-check-${id}`} data-health={health}>
      <span className="cp-program__logo" data-provider={health === 'missing' ? undefined : provider} aria-hidden="true">{logo}</span>
      <div className="cp-program__text">
        <strong>{name}</strong>
        <span className="cp-program__meta">{health === 'ready' && version ? <code>{version}</code> : said ?? words[health]}{note && health === 'ready' && ` · ${note}`}</span>
      </div>
      {children}
    </li>
  );
}

function UpdateButton({ name, update, onClick }: { name: string; update: ClaudeUpdate | null | undefined; onClick: () => void }) {
  const words = t.settings.prefs.rows.checkup;
  if (update?.state === 'checking') return <span className="cp-program__state" role="status"><StartingIcon />{words.updating}</span>;
  if (update?.state === 'upToDate' || update?.state === 'updated') return <span className="cp-program__state" data-done role="status"><CheckIcon />{t.settings.prefs.update[update.state]}</span>;
  const label = `${words.update}: ${name}`;
  return <button type="button" className="cp-button" data-size="small" data-variant="quiet" aria-label={label} title={update ? t.settings.prefs.update.failed(update.text) : undefined} onClick={onClick}>{update ? t.settings.prefs.update.retry : words.update}</button>;
}

function useAgentPrograms() {
  const claude = useSessions((s) => s.claude);
  const account = useSessions((s) => s.claudeAccount);
  const accounts = useSessions((s) => s.accounts);
  const status = useSessions((s) => s.workerStatus);
  const preferences = useSessions((s) => s.preferences);
  const programs = useSessions((s) => s.agentPrograms);
  const needsNode = useSessions((s) => s.needsNode);
  const updates = useSessions((s) => s.agentUpdates);
  const claudeUpdate = useSessions((s) => s.claudeUpdate);
  const updatesClaude = useCan('updateClaude');
  const updatesAgents = useCan('updateAgent');
  return setupAgents({ claude, account, status, preferences })
    .map(({ cli, state }) => ({ cli, state: cli === 'claude' && state === 'signedOut' && accounts.some((each) => each.loggedIn) ? 'ready' as const : state }))
    .map((agent) => ({ ...agent, needsNode: agent.cli !== 'claude' && lacksNode(agent.cli, { status, needsNode }) }))
    .filter((agent) => agent.state !== 'missing' || agent.cli === 'claude' || agent.needsNode)
    .sort((a, b) => HEALTH_ORDER.indexOf(a.state) - HEALTH_ORDER.indexOf(b.state))
    .map(({ cli, state, needsNode }) => (isWorkerCli(cli)
      ? { cli: cli as Provider, state, needsNode, name: agentName(cli, preferences), version: programs[cli]?.version, update: updates[cli], run: updatesAgents && !needsNode && programs[cli]?.updates ? () => { useSessions.getState().send({ t: 'updateAgent', cli }); } : null }
      : { cli: cli as Provider, state, needsNode, name: 'Claude Code', version: claude?.version, update: claudeUpdate, run: updatesClaude && claude?.found ? () => useSessions.getState().updateClaude() : null }));
}

function UpdateAll() {
  const waiting = useAgentPrograms().filter(({ run, update }) => run && (!update || update.state === 'failed'));
  if (waiting.length < 2) return null;
  return <span className="cp-devices__tools"><button type="button" className="cp-button" data-size="small" onClick={() => { for (const { run } of waiting) run?.(); }}><DownloadIcon />{t.settings.prefs.rows.checkup.updateAll}</button></span>;
}

export function AboutPrograms() {
  const limited = useSessions((s) => isLimited(s.scope));
  const groups = t.settings.prefs.groups;
  return (
    <>
      <section className="cp-prefs__group cp-devices" aria-label={groups.agents}>
        <h4 className="cp-devices__step">{groups.agents}<UpdateAll /></h4>
        <AgentsCheckup />
      </section>
      {!limited && (
        <section className="cp-prefs__group cp-devices" aria-label={groups.checkup}>
          <h4 className="cp-devices__step">{groups.checkup}<span className="cp-devices__tools"><CheckAgain /></span></h4>
          <ToolsCheckup />
        </section>
      )}
    </>
  );
}

export function AgentsCheckup() {
  const agents = useAgentPrograms();
  return (
      <ul className="cp-programs">
        {agents.map(({ cli, state, needsNode, name, version, update, run }) => (
          <ProgramTile key={cli} id={cli} provider={cli} logo={<ProviderLogo provider={cli} />} name={name} version={version} health={state} said={needsNode ? t.onboarding.check.needsNode : undefined}>
            {needsNode && <p className="cp-program__fix cp-program__why"><NodeText text={t.common.accounts.agents.needsNode(name)} /></p>}
            {state === 'missing' ? !needsNode && <div className="cp-program__fix"><Copyable text={CLAUDE_INSTALL} /></div>
              : state === 'signedOut' ? <button type="button" className="cp-button" data-size="small" onClick={() => useSessions.getState().openSettings(true, 'accounts')}>{t.common.accounts.login}</button>
              : run && <UpdateButton name={name} update={update} onClick={run} />}
          </ProgramTile>
        ))}
      </ul>
  );
}

function CheckAgain() {
  const words = t.settings.prefs.rows.checkup;
  const send = useSessions((s) => s.send);
  const checks = useSessions((s) => s.setupChecks);
  const [before, setBefore] = useState<number | null>(checks);
  useEffect(() => { send({ t: 'checkSetup' }); }, [send]);
  const busy = checks === before;
  return <button type="button" className="cp-button" data-size="small" disabled={busy} aria-busy={busy || undefined} onClick={() => { setBefore(checks); send({ t: 'checkSetup' }); }}><RefreshIcon />{busy ? words.checking : words.again}</button>;
}

export function ToolsCheckup() {
  const words = t.settings.prefs.rows.checkup;
  const forges = useSessions((s) => s.preferences.forges);
  const git = useSessions((s) => s.setupGit);
  const github = useSessions((s) => s.forges?.find((forge) => forge.forge === 'github'));
  const on = forges?.github === true;
  const githubHealth: Health = !github ? 'checking' : !github.version ? 'missing' : !on ? 'off' : github.accounts.length ? 'ready' : 'signedOut';
  const gitHealth: Health = git === undefined ? 'checking' : git ? 'ready' : 'missing';
  return (
    <ul className="cp-programs">
      <ProgramTile id="git" logo={<BranchIcon />} name={words.git} version={git || undefined} health={gitHealth}>
        {gitHealth === 'missing' && <div className="cp-program__fix"><Copyable text={IS_WINDOWS ? 'winget install Git.Git' : 'xcode-select --install'} /></div>}
      </ProgramTile>
      <ProgramTile id="gh" logo={<PullRequestIcon />} name={words.gh} version={github?.version?.split(' ')[0]} health={githubHealth} note={github?.accounts[0]?.user}>
        {githubHealth === 'off' && <button type="button" className="cp-button" data-size="small" onClick={() => useSessions.getState().setPreferences({ forges: { ...forges, github: true } })}>{words.turnOn}</button>}
        {githubHealth === 'signedOut' && <div className="cp-program__fix"><Copyable text="gh auth login" /></div>}
        {githubHealth === 'missing' && <div className="cp-program__fix"><Copyable text={IS_WINDOWS ? 'winget install GitHub.cli' : 'brew install gh'} /></div>}
      </ProgramTile>
    </ul>
  );
}
