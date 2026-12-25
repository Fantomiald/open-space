import { useEffect, useRef, useState, type ReactNode } from 'react';
import { MAIN_ACCOUNT, type AccountInfo } from '../../shared/protocol.ts';
import { agentRunner, hiddenOn, hideServer, TOOLS, type ToolServer } from '../../shared/tools.ts';
import { language, t } from '../i18n/index.ts';
import { IS_WINDOWS } from '../lib/platform.ts';
import { useSessions } from '../state/sessions.ts';
import { type GithubState, isGithub, shownLogo, type ShownTool, toolName } from '../state/tools.ts';
import { AccountBadge, accountName, useDefaultAccount } from './Accounts.tsx';
import { Copyable } from './Copyable.tsx';
import { AlertIcon, CloseIcon, ExternalLinkIcon, GuardIcon, LogoutIcon, PlayIcon, RefreshIcon, RemoveIcon, SendIcon, StartingIcon } from './Icons.tsx';
import { Switch } from './Switch.tsx';
import { OwnToolLogo } from './OwnToolLogo.tsx';
import { ToolLogo } from './ToolLogo.tsx';
import { ToolConnections } from './ToolConnections.tsx';
import { installTool, signIn, type Runner, ToolState, useTools } from './ToolsTab.tsx';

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
  if (!shown) return waited ? <aside className="cp-addons__panel" aria-label={name}><PanelHead crumb={t.addons.tools.own} onClose={onClose} /><div className="cp-tool-panel"><p className="cp-tool__state" role="status"><StartingIcon />{t.addons.tools.states.installing}</p></div></aside> : null;
  const { tool, server, connected } = shown;
  const isForge = isGithub(tool);
  const own = connected ?? server;
  const recognised = !!tool || !!own?.logo;
  const logo = shownLogo(shown, logos);
  const isIn = server !== null || connected !== null || (isForge && github.problem !== 'off');
  const words = t.addons.panel;
  return (
    <aside className="cp-addons__panel" aria-label={name}>
      <PanelHead crumb={tool ? t.addons.tools.categories[tool.category] : t.addons.tools.own} site={tool ? { href: tool.site, label: words.site(name) } : undefined} onClose={onClose}>
        {isIn && <Remove key={opened} github={isForge} name={connected?.name ?? server?.name ?? ''} />}
      </PanelHead>
      <div className="cp-tool-panel">
        <header className="cp-tool-panel__who">
          {recognised
            ? <ToolLogo logo={logo} size="large" />
            : <OwnToolLogo key={opened} name={own?.name ?? ''} logo={logo} local={server?.kind === 'local'} />}
          <div>
            <h3>{name}</h3>
            {isIn && !(isForge && github.account) ? <ToolState summary={summary(shown)} /> : <span className="cp-tool__state" data-tone={github.account && isForge ? 'on' : undefined}>{isForge && github.account ? words.github.as(github.account) : tool?.line[language]}</span>}
          </div>
        </header>
        {tool && <p className="cp-tool-panel__about">{tool.about[language]}</p>}
        {tool && !isIn && (
          <div className="cp-tool-panel__start">
            <button type="button" className="cp-button" data-variant="primary" disabled={adding || (!claude && !!tool.claudeOnly)} onClick={() => installTool(tool)}>
              {adding ? <><StartingIcon />{t.addons.tools.states.installing}</> : isForge ? words.github.turnOn : t.addons.tools.connect}
            </button>
            <p className="cp-addons__note"><GuardIcon />{isForge ? words.github.note : words.private(name)}</p>
            {tool.claudeOnly && <p className="cp-addons__note">{claude ? words.onlyClaude(name) : words.noClaude(name)}</p>}
          </div>
        )}
        {isForge && isIn && <GithubSteps github={github} />}
        {connected && <ToolConnections tool={connected} name={name} runners={runners} />}
        {server && tool && !tool.claudeOnly && (
          <div className="cp-tool-panel__start">
            <button type="button" className="cp-button" data-variant="primary" onClick={() => installTool(tool)}>{words.everyone}</button>
            <p className="cp-addons__note">{words.claudeHasIt(name)}</p>
          </div>
        )}
        {server && <Connection server={server} name={name} accounts={accounts} />}
        {tool && <Asks asks={tool.asks[language]} ready={live(shown)} able={runners.filter(({ id }) => serves(shown, id))} />}
        {server && !tool && <p className="cp-addons__note">{words.claudeOnly}</p>}
        {server && tool?.claudeOnly && <p className="cp-addons__note">{words.onlyClaude(name)}</p>}
      </div>
    </aside>
  );
}

function offeredTool(opened: string): ShownTool | null {
  const tool = TOOLS.find((each) => each.id === opened);
  return tool ? { key: tool.id, tool, server: null, connected: null } : null;
}

function PanelHead({ crumb, site, onClose, children }: { crumb: string; site?: { href: string; label: string }; onClose: () => void; children?: ReactNode }) {
  return (
    <header className="cp-addons__panel-head">
      <span>{crumb}</span>
      {children}
      {site && <a className="cp-icon-button" href={site.href} target="_blank" rel="noreferrer" aria-label={site.label} title={site.label}><ExternalLinkIcon /></a>}
      <button type="button" className="cp-icon-button" aria-label={t.addons.close} title={t.addons.close} onClick={onClose}><CloseIcon /></button>
    </header>
  );
}

function Remove({ github, name }: { github: boolean; name: string }) {
  const [sure, setSure] = useState(false);
  const removing = useSessions((s) => !!name && !!s.tools?.working.includes(name));
  const words = t.addons.panel;
  const label = github ? words.github.turnOff : words.remove;
  const { send, setPreferences, preferences } = useSessions.getState();
  const remove = () => { if (github) setPreferences({ forges: { ...preferences.forges, github: false } }); else send({ t: 'removeServer', name }); };
  if (removing) return <span className="cp-icon-button" role="status" aria-label={label}><StartingIcon /></span>;
  return sure
    ? <button type="button" className="cp-button" data-variant="danger" onBlur={() => setSure(false)} onPointerLeave={() => setSure(false)} onClick={remove}>{github ? words.github.turnOffSure : words.removeSure}</button>
    : <button type="button" className="cp-icon-button cp-tool-panel__remove" aria-label={label} title={label} onClick={() => setSure(true)}><RemoveIcon /></button>;
}

function Connection({ server, name, accounts }: { server: ToolServer; name: string; accounts: readonly AccountInfo[] }) {
  const hidden = useSessions((s) => s.preferences.hiddenServers);
  const { send, setPreferences } = useSessions.getState();
  const words = t.addons.panel;
  const again = () => send({ t: 'tools', again: true });
  const fixed = server.kind === 'local' ? words.local : server.keyed ? words.keyed : null;
  if (accounts.length < 2) {
    const account = accounts[0]?.id ?? MAIN_ACCOUNT;
    return (
      <div className="cp-tool-panel__start">
        <SignIn server={server} account={account} again={again} />
        {fixed && <p className="cp-addons__note"><GuardIcon />{fixed}</p>}
        {server.accounts[account]?.status === 'signedOut' && !fixed && <p className="cp-addons__note"><GuardIcon />{words.private(name)}</p>}
      </div>
    );
  }
  return (
    <section className="cp-tool-panel__section">
      <h4>{words.accounts}</h4>
      <ul className="cp-tool-accounts">
        {accounts.map((account) => {
          const off = hiddenOn(hidden, account.id).includes(server.name);
          return (
            <li key={account.id} data-off={off || undefined}>
              <AccountBadge account={account} />
              <span className="cp-tool-accounts__name">{accountName(account)}<AccountState server={server} account={account.id} off={off} /></span>
              {!off && <SignIn server={server} account={account.id} name={accountName(account)} again={again} />}
              <Switch checked={!off} label={words.sees(accountName(account), name)} onChange={(on) => setPreferences({ hiddenServers: hideServer(hidden, account.id, server.name, !on) })} />
            </li>
          );
        })}
      </ul>
      {accounts.map((account) => {
        const problem = server.accounts[account.id]?.problem;
        return problem && <p key={account.id} className="cp-tool-panel__problem" role="alert"><AlertIcon />{accountName(account)}: {words.problems[problem]}</p>;
      })}
      <p className="cp-addons__note">{fixed ?? words.later}</p>
    </section>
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
      <button type="button" className="cp-button" data-variant={row ? undefined : 'quiet'} onClick={() => send({ t: 'serverLoginCancel', ...target })}>{words.cancel}</button>
    </>
  );
  const problem = !row && on.problem && <p className="cp-tool-panel__problem" role="alert"><AlertIcon />{words.problems[on.problem]}</p>;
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
  if (!github.problem) return <p className="cp-addons__note"><GuardIcon />{words.note}</p>;
  if (github.problem === 'checking') return null;
  return (
    <div className="cp-tool-panel__start">
      <div className="cp-agent-step">
        <span>{github.problem === 'missing' ? words.install : words.signIn}</span>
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
    <section className="cp-tool-panel__section">
      <h4>{ready ? words.launch : words.asks}</h4>
      {elsewhere && <p className="cp-addons__note">{words.pickRunner(able.map((each) => each.name).join(', '))}</p>}
      <ul className="cp-tool-asks">
        {asks.map((ask) => (
          <li key={ask}>
            {ready
              ? <button type="button" onClick={() => useSessions.getState().openNewSession({ command: ask })}><PlayIcon /><span>{shownAsk(ask)}</span><SendIcon /></button>
              : <span>{shownAsk(ask)}</span>}
          </li>
        ))}
      </ul>
    </section>
  );
}
