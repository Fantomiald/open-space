import { useState } from 'react';
import { FORGES, type Forge, type ForgeStatus } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { Copyable } from './Copyable.tsx';
import { claudeMcpCommand, externalMcpConfig } from '../state/triggers.ts';
import { KeyIcon, RefreshIcon } from './Icons.tsx';
import { Group, GroupAction } from './Group.tsx';
import { Choice, Row } from './PrefsRow.tsx';
import { Switch } from './Switch.tsx';

/** Whether other programs reach Snowkite's MCP server, at which address, and how to add it to them. */
export function AccessGroup() {
  const url = useSessions((s) => s.triggers.externalMcp);
  const setExternalMcp = useSessions((s) => s.setExternalMcp);
  const [way, setWay] = useState<'command' | 'config' | 'url'>('command');
  const words = t.automata.access;
  const texts = url ? { command: claudeMcpCommand(url), config: externalMcpConfig(url), url } : null;
  return (
    <Group title={t.automata.tabs.access}>
        <Row id="access-enabled" title={words.title} hint={words.intro}>
          <Switch checked={!!url} label={words.enable} onChange={(on) => setExternalMcp(on)} />
        </Row>
        {texts && (
          <Row id="access-way" wide title={words.connect} hint={words.secret}>
            <div className="cp-access-way">
              <div className="cp-access-way__head">
                <Choice labelledBy="setting-access-way-title" value={way} options={[['command', 'Claude Code'], ['config', 'JSON'], ['url', words.url]]} onChange={setWay} />
                <button type="button" className="cp-button" data-size="small" title={words.regenerateHint} onClick={() => setExternalMcp(true)}><KeyIcon />{words.regenerate}</button>
              </div>
              <Copyable text={texts[way]} block={way === 'config'} />
            </div>
          </Row>
        )}
    </Group>
  );
}

/** The forges Snowkite may call the CLI of to read and watch pull requests: whether each is installed and signed in, and its switch. */
export function ForgesGroup() {
  const forges = useSessions((s) => s.forges);
  const enabled = useSessions((s) => s.preferences.forges);
  const setPreferences = useSessions((s) => s.setPreferences);
  const send = useSessions((s) => s.send);
  const words = t.automata.forges;
  return (
    <Group title={words.title} note={words.intro}>
      <GroupAction><button type="button" className="cp-button" onClick={() => send({ t: 'forges' })}><RefreshIcon />{words.refresh}</button></GroupAction>
        {FORGES.map((forge) => {
          const on = enabled?.[forge] === true;
          return (
            <Row key={forge} id={`forge-${forge}`} title={words.names[forge]} extra={<ForgeLines forge={forge} on={on} status={forges?.find((each) => each.forge === forge)} />}>
              <Switch checked={on} label={words.toggle(words.names[forge])} onChange={(next) => setPreferences({ forges: { ...enabled, [forge]: next } })} />
            </Row>
          );
        })}
    </Group>
  );
}

/** A forge's lines under its name: its CLI and version, then (once on) who it is signed in as, or what is left to do. */
function ForgeLines({ forge, on, status }: { forge: Forge; on: boolean; status: ForgeStatus | undefined }) {
  const words = t.automata.forges;
  const lines: string[] = [];
  if (!status) lines.push(words.checking);
  else if (!status.version) lines.push(words.notInstalled, words.install[forge]);
  else {
    lines.push(words.installed(status.cli, status.version));
    if (on && status.error) lines.push(words.error(status.error));
    else if (on) lines.push(...(status.accounts.length ? status.accounts.map((account) => words.account(account.user, account.host)) : [words.notSignedIn[forge]]));
  }
  return <>{lines.map((line) => <span key={line} className="cp-row__hint">{line}</span>)}</>;
}
