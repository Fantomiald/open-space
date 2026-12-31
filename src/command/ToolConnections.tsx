import { useEffect, useRef, useState } from 'react';
import { logoOf } from '../../shared/tool-logos.ts';
import { type ConnectedTool, chooseConnection, connectionFor, MAX_LABEL, NO_CONNECTION, type ToolConnection } from '../../shared/tools.ts';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { AlertIcon, CloseIcon, PencilIcon, GuardIcon, LogoutIcon, PlusIcon, RefreshIcon, StartingIcon } from './Icons.tsx';
import { BesideGroup } from './Beside.tsx';
import { CopyButton } from './Copyable.tsx';
import { Switch } from './Switch.tsx';
import { ToolMark } from './ToolLogo.tsx';
import { connect, type Runner, ToolState } from './ToolsTab.tsx';

const onlyOne = ({ connections }: ConnectedTool) => (connections.length === 1 ? connections[0] : null);

/** What there is to do first, when it has one connection: it is what the panel is about. */
export function FirstConnection({ tool, name }: { tool: ConnectedTool; name: string }) {
  const only = onlyOne(tool);
  if (!only) return null;
  const starts = (only.status !== 'connected' && only.status !== 'checking') || only.waiting;
  return (
    <>
      {starts && <div className="cp-tool-panel__start"><SignIn connection={only} name={name} /></div>}
      {only.way && <p className="cp-note"><GuardIcon />{only.way === 'key' ? t.addons.panel.ownKey : t.addons.panel.ownCommand}</p>}
    </>
  );
}

export function ToolConnections({ tool, name, runners }: { tool: ConnectedTool; name: string; runners: readonly Runner[] }) {
  const uses = useSessions((s) => s.preferences.toolUses);
  const { setPreferences, send } = useSessions.getState();
  const words = t.addons.panel;
  const { connections } = tool;
  const only = onlyOne(tool);
  const choose = (runner: string, use: string | null) => setPreferences({ toolUses: chooseConnection(uses, runner, tool.name, use) });
  const waiting = connections.some((each) => each.waiting);
  const another = tool.tool && !waiting && <button type="button" className="cp-button cp-add-line" data-variant="quiet" onClick={() => send({ t: 'addTool', tool: tool.tool! })}><PlusIcon />{words.another}</button>;
  return (
    <>
      {!only && (
        <BesideGroup title={words.connections}>
          <ul className="cp-tool-accounts">{connections.map((each, at) => <Connection key={each.id} tool={tool} connection={each} name={name} at={at + 1} />)}</ul>
          {another}
        </BesideGroup>
      )}
      {(!only || only.status === 'connected') && (
        <BesideGroup title={only ? words.usedBy : words.whoOpens}>
          <ul className="cp-tool-accounts">
            {runners.map(({ id, name: runner, badge }) => {
              const used = connectionFor(tool, uses, id);
              return (
                <li key={id} data-off={!used || undefined}>
                  {badge}
                  <span className="cp-tool-accounts__name">{runner}</span>
                  {only
                    ? <Switch checked={!!used} label={words.sees(runner, name)} onChange={(on) => choose(id, on ? null : NO_CONNECTION)} />
                    : (
                      <select className="cp-tool-accounts__pick" value={used?.id ?? NO_CONNECTION} aria-label={words.opens(runner)} onChange={(event) => choose(id, event.target.value)}>
                        {connections.map((each, at) => <option key={each.id} value={each.id}>{each.label || words.unnamed(at + 1)}</option>)}
                        <option value={NO_CONNECTION}>{words.none}</option>
                      </select>
                    )}
                </li>
              );
            })}
          </ul>
          <p className="cp-note">{words.later}</p>
          {only && another}
        </BesideGroup>
      )}
    </>
  );
}

export function Problem({ connection, name }: { connection: ToolConnection; name: string }) {
  const { problem } = connection;
  return problem ? <p className="cp-note" data-tone="warn" role="alert"><AlertIcon /><span>{problem === 'elsewhere' ? t.addons.panel.signsElsewhere(name, connection.place ?? '') : t.addons.panel.connectionProblems[problem](name)}</span></p> : null;
}

export function Waiting({ connection, elsewhere }: { connection: ToolConnection; elsewhere?: boolean }) {
  const link = connection.waiting?.link;
  if (!link) return null;
  return <div className="cp-tool-panel__link"><p className="cp-note">{elsewhere ? t.addons.panel.otherBrowser : t.addons.panel.notOpened}</p><CopyButton text={link} /></div>;
}

function SignIn({ connection, name }: { connection: ToolConnection; name: string }) {
  const words = t.addons.panel;
  const { id, status, waiting, problem, way } = connection;
  if (way === 'key' && status === 'signedOut') return <p className="cp-note" data-tone="warn" role="alert"><AlertIcon /><span>{words.badKey(name)}</span></p>;
  if (way === 'command' && status !== 'connected') return <button type="button" className="cp-button" onClick={() => connect(id, 'login')}><RefreshIcon />{words.startAgain}</button>;
  if (waiting) return (
    <>
      <button type="button" className="cp-button" data-variant="primary" disabled><StartingIcon />{words.waiting}</button>
      <button type="button" className="cp-button" onClick={() => connect(id, 'cancel')}>{words.cancel}</button>
      <Waiting connection={connection} />
    </>
  );
  if (status === 'signedOut') return (
    <>
      <button type="button" className="cp-button" data-variant="primary" onClick={() => connect(id, 'login')}>{problem === 'elsewhere' ? words.goThere(connection.place ?? '') : problem ? words.tryAgain : t.addons.tools.connect}</button>
      <Problem connection={connection} name={name} />
      {!problem && <p className="cp-note"><GuardIcon />{words.private(name)}</p>}
    </>
  );
  if (status === 'failed') return <button type="button" className="cp-button" onClick={() => useSessions.getState().send({ t: 'tools', again: true })}><RefreshIcon />{words.retry}</button>;
  return null;
}

function Connection({ tool, connection, name, at }: { tool: ConnectedTool; connection: ToolConnection; name: string; at: number }) {
  const words = t.addons.panel;
  const { id, label, status, waiting } = connection;
  const logo = useSessions((s) => logoOf(tool, s.preferences.toolLogos));
  const [editing, setEditing] = useState(false);
  const shown = label || words.unnamed(at);
  const keep = (typed: string) => {
    if (typed.trim() !== label) useSessions.getState().send({ t: 'nameConnection', id, label: typed });
    setEditing(false);
  };
  return (
    <li className="cp-tool-connection">
      <span className="cp-tool-connection__logo"><ToolMark id={logo ?? 'server'} /></span>
      {editing
        ? <NameField label={label} placeholder={words.unnamed(at)} onKeep={keep} onLeave={() => setEditing(false)} />
        : (
          <>
            <span className="cp-tool-accounts__name">
              {shown}
              {(waiting || status !== 'connected') && <ToolState summary={{ is: waiting ? 'busy' : status === 'connected' ? 'on' : status }} />}
            </span>
            {waiting
              ? <button type="button" className="cp-button" onClick={() => connect(id, 'cancel')}>{words.cancel}</button>
              : (
                <>
                  {status === 'signedOut' && <button type="button" className="cp-button" onClick={() => connect(id, 'login')}>{t.addons.tools.connect}</button>}
                  <button type="button" className="cp-icon-button" aria-label={words.rename(shown)} title={words.rename(shown)} onClick={() => setEditing(true)}><PencilIcon /></button>
                  <button type="button" className="cp-icon-button" aria-label={words.forget(shown)} title={words.forget(shown)} onClick={() => connect(id, 'remove')}>{status === 'signedOut' ? <CloseIcon /> : <LogoutIcon />}</button>
                </>
              )}
          </>
        )}
      <Waiting connection={connection} elsewhere />
      <Problem connection={connection} name={name} />
    </li>
  );
}

function NameField({ label, placeholder, onKeep, onLeave }: { label: string; placeholder: string; onKeep: (typed: string) => void; onLeave: () => void }) {
  const [typed, setTyped] = useState(label);
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => field.current?.select(), []);
  return (
    <input
      ref={field} className="cp-tool-connection__field" value={typed} maxLength={MAX_LABEL} placeholder={placeholder} aria-label={t.addons.panel.connectionName} spellCheck={false} autoComplete="off"
      onChange={(event) => setTyped(event.target.value)} onBlur={() => onKeep(typed)}
      onKeyDown={(event) => {
        if (event.nativeEvent.isComposing) return;
        if (event.key === 'Enter') onKeep(typed);
        if (event.key === 'Escape') { event.preventDefault(); onLeave(); }
      }}
    />
  );
}
