import { useEffect, useRef } from 'react';
import { MAIN_ACCOUNT, type AccountInfo } from '../../shared/protocol.ts';
import { agentRunner, hiddenOn, hideServer, TOOLS, type ToolServer } from '../../shared/tools.ts';
import { language, t } from '../i18n/index.ts';
import { IS_WINDOWS } from '../lib/platform.ts';
import { useSessions } from '../state/sessions.ts';
import { type GithubState, isGithub, shownLogo, type ShownTool, toolName } from '../state/tools.ts';
import { AccountBadge, accountName, useDefaultAccount } from './Accounts.tsx';
import { BesideGroup, BesideHead } from './Beside.tsx';
import { Copyable } from './Copyable.tsx';
import { AlertIcon, ExternalLinkIcon, GuardIcon, LogoutIcon, PlayIcon, RefreshIcon, SendIcon, StartingIcon } from './Icons.tsx';
import { Switch } from './Switch.tsx';
import { OwnToolLogo } from './OwnToolLogo.tsx';
import { ToolLogo } from './ToolLogo.tsx';
import { FirstConnection, ToolConnections } from './ToolConnections.tsx';
import { installTool, isLocal, signIn, type Runner, ToolState, useTools } from './ToolsTab.tsx';
import { SureButton } from './Sure.tsx';

const GITHUB_CLI = 'https://cli.github.com';
const GITHUB_INSTALL = IS_WINDOWS ? 'winget install --id GitHub.cli' : 'brew install gh';
const GITHUB_SIGN_IN = 'gh auth login';

export function ToolPanel({ opened, onClose }: { opened: string; onClose: () => void }) {
  const { state, installed, github, summary, accounts, runners, live, serves } = useTools();
  const claude = useSessions((s) => s.claude?.found !== false);
  const shown: ShownTool | null = installed.find((each) => each.key === opened) ?? offeredTool(opened);
  const logos = useSessions((s) => s.preferences.toolLogos);
  const adding = !!shown?.tool && !shown.server && !!state?.working.includes(shown.tool.id);
  const name = shown ? toolName(shown) : opened.replace(/^server:/, '');
  const waited = !shown && !!state?.working.includes(name);
  const seen = useRef(false);
  useEffect(() => {
    if (shown || waited) seen.current = true;
    else if (seen.current) onClose();
  }, [shown, waited, onClose]);
  if (!shown) return waited ? (
    <aside className="cp-beside" data-wide aria-label={name}>
      <BesideHead mark={<ToolLogo logo={null} size="small" />} title={name} onClose={onClose} />
      <BesideGroup><p className="cp-wait" role="status"><StartingIcon />{t.addons.tools.states.installing}</p></BesideGroup>
    </aside>
  ) : null;
  const { tool, server, connected } = shown;
  const isForge = isGithub(tool);
  const own = connected ?? server;
  const recognised = !!tool || !!own?.logo;
  const logo = shownLogo(shown, logos);
  const isIn = server !== null || connected !== null || (isForge && github.problem !== 'off');
  const words = t.addons.panel;
  const forge = isForge ? github.account : null;
  return (
    <aside className="cp-beside" data-wide aria-label={name}>
      <BesideHead mark={<ToolLogo logo={logo} local={isLocal(shown)} size="small" />} title={name} onClose={onClose}>
        {isIn && <Remove key={opened} github={isForge} name={connected?.name ?? server?.name ?? ''} />}
        {tool && <a className="cp-icon-button" href={tool.site} target="_blank" rel="noreferrer" aria-label={words.site(name)} title={words.site(name)}><ExternalLinkIcon /></a>}
      </BesideHead>
      <div className="cp-beside__body">
        <BesideGroup>
          <div className="cp-tool-panel__who">
            {!recognised && <OwnToolLogo key={opened} name={own?.name ?? ''} logo={logo} local={isLocal(shown)} />}
            <div>
              {isIn && !forge ? <ToolState summary={summary(shown)} /> : <span className="cp-tile__state" data-tone={forge ? 'on' : undefined}>{forge ? words.github.as(forge) : tool?.line[language]}</span>}
              <span>{tool ? t.addons.tools.categories[tool.category] : t.addons.tools.own}</span>
            </div>
          </div>
          {tool && <p className="cp-tool-panel__about">{tool.about[language]}</p>}
          {tool && !isIn && (
            <div className="cp-tool-panel__start">
              <button type="button" className="cp-button" data-variant="primary" disabled={adding || (!claude && !!tool.claudeOnly)} onClick={() => installTool(tool)}>
                {adding ? <><StartingIcon />{t.addons.tools.states.installing}</> : isForge ? words.github.turnOn : t.addons.tools.connect}
              </button>
              <p className="cp-note"><GuardIcon />{isForge ? words.github.note : words.private(name)}</p>
              {tool.claudeOnly && <p className="cp-note">{claude ? words.onlyClaude(name) : words.noClaude(name)}</p>}
            </div>
          )}
          {isForge && isIn && <GithubSteps github={github} />}
          {connected && <FirstConnection tool={connected} name={name} />}
          {server && tool && !tool.claudeOnly && (
            <div className="cp-tool-panel__start">
              <button type="button" className="cp-button" data-variant="primary" onClick={() => installTool(tool)}>{words.everyone}</button>
              <p className="cp-note">{words.claudeHasIt(name)}</p>
            </div>
          )}
          {server && accounts.length < 2 && <OnlyAccount server={server} name={name} account={accounts[0]?.id ?? MAIN_ACCOUNT} />}
          {server && !tool && <p className="cp-note">{words.claudeOnly}</p>}
          {server && tool?.claudeOnly && <p className="cp-note">{words.onlyClaude(name)}</p>}
        </BesideGroup>
        {connected && <ToolConnections tool={connected} name={name} runners={runners} />}
        {server && accounts.length > 1 && <Connection server={server} name={name} accounts={accounts} />}
        {tool && <Asks asks={tool.asks[language]} ready={live(shown)} able={runners.filter(({ id }) => serves(shown, id))} />}
      </div>
    </aside>
  );
}

function offeredTool(opened: string): ShownTool | null {
  const tool = TOOLS.find((each) => each.id === opened);
  return tool ? { key: tool.id, tool, server: null, connected: null } : null;
}

function Remove({ github, name }: { github: boolean; name: string }) {
  const removing = useSessions((s) => !!name && !!s.tools?.working.includes(name));
  const words = t.addons.panel;
  const label = github ? words.github.turnOff : words.remove;
  const { send, setPreferences, preferences } = useSessions.getState();
  const remove = () => { if (github) setPreferences({ forges: { ...preferences.forges, github: false } }); else send({ t: 'removeServer', name }); };
  if (removing) return <span className="cp-icon-button" role="status" aria-label={label}><StartingIcon /></span>;
  return <SureButton bare label={label} ask={{ title: github ? t.common.sure.unplug : t.common.sure.uninstall(name), said: t.common.sure.uninstallText, yes: github ? t.common.sure.unplugYes : t.common.sure.uninstallYes, act: remove }} />;
}

const checkAgain = () => useSessions.getState().send({ t: 'tools', again: true });

const whyFixed = (server: ToolServer) => (server.kind === 'local' ? t.addons.panel.local : server.keyed ? t.addons.panel.keyed : null);

function OnlyAccount({ server, name, account }: { server: ToolServer; name: string; account: string }) {
  const fixed = whyFixed(server);
  return (
    <div className="cp-tool-panel__start">
      <SignIn server={server} account={account} again={checkAgain} />
      {fixed && <p className="cp-note"><GuardIcon />{fixed}</p>}
      {server.accounts[account]?.status === 'signedOut' && !fixed && <p className="cp-note"><GuardIcon />{t.addons.panel.private(name)}</p>}
    </div>
  );
}

function Connection({ server, name, accounts }: { server: ToolServer; name: string; accounts: readonly AccountInfo[] }) {
  const hidden = useSessions((s) => s.preferences.hiddenServers);
  const { setPreferences } = useSessions.getState();
  const words = t.addons.panel;
  return (
    <BesideGroup title={words.accounts}>
      <ul className="cp-tool-accounts">
        {accounts.map((account) => {
          const off = hiddenOn(hidden, account.id).includes(server.name);
          return (
            <li key={account.id} data-off={off || undefined}>
              <AccountBadge account={account} />
              <span className="cp-tool-accounts__name">{accountName(account)}<AccountState server={server} account={account.id} off={off} /></span>
              {!off && <SignIn server={server} account={account.id} name={accountName(account)} again={checkAgain} />}
              <Switch checked={!off} label={words.sees(accountName(account), name)} onChange={(on) => setPreferences({ hiddenServers: hideServer(hidden, account.id, server.name, !on) })} />
            </li>
          );
        })}
      </ul>
      {accounts.map((account) => {
        const problem = server.accounts[account.id]?.problem;
        return problem && <p key={account.id} className="cp-note" data-tone="warn" role="alert"><AlertIcon />{accountName(account)}: {words.problems[problem]}</p>;
      })}
      <p className="cp-note">{whyFixed(server) ?? words.later}</p>
    </BesideGroup>
  );
}

function AccountState({ server, account, off }: { server: ToolServer; account: string; off: boolean }) {
  const on = server.accounts[account] ?? { status: 'checking' as const };
  if (off) return <ToolState summary={{ is: 'off' }} />;
  if (server.kind === 'local') return <ToolState summary={{ is: 'local' }} />;
  return <ToolState summary={{ is: on.busy === 'login' ? 'busy' : on.busy ? 'checking' : on.status === 'connected' ? 'on' : on.status ?? 'local' }} />;
}

function SignIn({ server, account, name, again }: { server: ToolServer; account: string; name?: string; again: () => void }) {
  const { send } = useSessions.getState();
  const words = t.addons.panel;
  const on = server.accounts[account];
  if (server.kind === 'local' || !on || on.status === 'checking' || on.busy === 'logout') return null;
  const target = { name: server.name, account };
  const row = name !== undefined;
  if (on.busy === 'login') return (
    <>
      {!row && <button type="button" className="cp-button" data-variant="primary" disabled><StartingIcon />{words.waiting}</button>}
      <button type="button" className="cp-button" onClick={() => send({ t: 'serverLoginCancel', ...target })}>{words.cancel}</button>
    </>
  );
  const problem = !row && on.problem && <p className="cp-note" data-tone="warn" role="alert"><AlertIcon />{words.problems[on.problem]}</p>;
  if (on.status === 'signedOut' && !server.keyed) return (
    <>
      <button type="button" className="cp-button" data-variant={row ? undefined : 'primary'} aria-label={row ? words.signInTo(name) : undefined} onClick={() => signIn(server.name, account)}>{t.addons.tools.connect}</button>
      {problem}
    </>
  );
  if (on.status === 'connected') {
    if (server.keyed || on.problem === 'noSignIn') return problem || null;
    return row
      ? <button type="button" className="cp-icon-button" aria-label={words.signOutOf(name)} title={words.signOutOf(name)} onClick={() => send({ t: 'serverLogout', ...target })}><LogoutIcon /></button>
      : <button type="button" className="cp-button" data-compact onClick={() => send({ t: 'serverLogout', ...target })}><LogoutIcon />{words.signOut}</button>;
  }
  return row
    ? <button type="button" className="cp-icon-button" aria-label={words.retry} title={words.retry} onClick={again}><RefreshIcon /></button>
    : <button type="button" className="cp-button" onClick={again}><RefreshIcon />{words.retry}</button>;
}

function GithubSteps({ github }: { github: GithubState }) {
  const words = t.addons.panel.github;
  if (!github.problem) return <p className="cp-note"><GuardIcon />{words.note}</p>;
  if (github.problem === 'checking') return null;
  return (
    <div className="cp-tool-panel__start">
      <div className="cp-agent-step">
        <p className="cp-note">{github.problem === 'missing' ? words.install : words.signIn}</p>
        <Copyable text={github.problem === 'missing' ? GITHUB_INSTALL : GITHUB_SIGN_IN} />
        {github.problem === 'missing' && <a className="cp-mod-connect__link" href={GITHUB_CLI} target="_blank" rel="noreferrer">{words.otherInstall}<ExternalLinkIcon /></a>}
      </div>
      <button type="button" className="cp-button" data-variant="primary" onClick={() => useSessions.getState().send({ t: 'forges' })}><RefreshIcon />{t.addons.panel.retry}</button>
    </div>
  );
}

const shownAsk = (ask: string) => (/\s$/.test(ask) ? `${ask.replace(/[:\s]+$/, '')}…` : ask);

function Asks({ asks, ready, able }: { asks: readonly string[]; ready: boolean; able: readonly Runner[] }) {
  const account = useDefaultAccount();
  const agent = useSessions((s) => s.preferences.defaultProvider);
  const usual = agent && agent !== 'claude' ? agentRunner(agent) : account;
  const words = t.addons.panel;
  const elsewhere = ready && able.length > 0 && !able.some(({ id }) => id === usual);
  return (
    <BesideGroup title={ready ? words.launch : words.asks}>
      {elsewhere && <p className="cp-note">{words.pickRunner(able.map((each) => each.name).join(', '))}</p>}
      <ul className="cp-tool-asks">
        {asks.map((ask) => (
          <li key={ask}>
            {ready
              ? <button type="button" onClick={() => useSessions.getState().openNewSession({ command: ask })}><PlayIcon /><span>{shownAsk(ask)}</span><SendIcon /></button>
              : <span>{shownAsk(ask)}</span>}
          </li>
        ))}
      </ul>
    </BesideGroup>
  );
}
