import { type FormEvent, useEffect, useRef, useState } from 'react';
import { FORGE_COMMANDS, isCommandForge, type ModInfo, type ModService, toolOfMod } from '../../shared/mods.ts';
import type { ToolConnection } from '../../shared/tools.ts';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { BackIcon, CheckIcon, ColumnsIcon, ExternalLinkIcon, GuardIcon, KeyIcon, PlusIcon, RefreshIcon, StartingIcon } from './Icons.tsx';
import type { MenuItem } from './MenuItems.tsx';
import { Modal } from './Modal.tsx';
import { ActionMenu } from './ModWindows.tsx';
import { ModLogo, originOf } from './ModLogo.tsx';
import { Problem, Waiting } from './ToolConnections.tsx';
import { ToolLogo, ToolMark } from './ToolLogo.tsx';
import { connect } from './ToolsTab.tsx';

const NONE: readonly ToolConnection[] = [];

export const useConnectionsTo = (tool: string | undefined) => useSessions((s) => s.tools?.connected.find((each) => each.name === tool)?.connections ?? NONE);

export function useModAccount(mod: ModInfo): string | null {
  const connections = useConnectionsTo(toolOfMod(mod));
  const at = connections.findIndex((each) => each.id === mod.uses);
  return at < 0 ? null : connections[at].label || (connections.length > 1 ? t.addons.panel.unnamed(at + 1) : null);
}

/** Connects a mod to the service it works with: the user agrees to it, never the mod's page (which only asks for this dialog). */
export function ModConnectDialog() {
  const mod = useSessions((s) => s.mods?.find((each) => each.id === s.modConnecting));
  if (!mod?.connection) return null;
  const close = () => useSessions.getState().openModConnect(null);
  const tool = toolOfMod(mod);
  return (
    <Modal title={t.mods.connect.title(t.mods.connect.services[mod.connection])} onClose={close}>
      <div className="cp-mod-connect">
        <Head mod={mod} service={mod.connection} />
        {isCommandForge(mod.connection) ? <CommandAccess key={mod.id} mod={mod} forge={mod.connection} onDone={close} /> : tool ? <AccountPicker key={mod.id} mod={mod} tool={tool} service={mod.connection} onDone={close} /> : <KeysForm key={mod.id} mod={mod} onDone={close} />}
      </div>
    </Modal>
  );
}

function Head({ mod, service }: { mod: ModInfo; service: ModService }) {
  return (
    <div className="cp-mod-connect__head">
      <ModLogo official={originOf(mod)} icon={mod.icon} chosen={mod.logo} />
      <p>{t.mods.connect.may[service](mod.name)}</p>
    </div>
  );
}

export function ModAccountChoice({ mod, service, tool }: { mod: ModInfo; service: ModService; tool: string }) {
  const several = useConnectionsTo(tool).length > 1;
  const words = t.mods.connect, name = words.services[service];
  const done = () => {};
  return (
    <div className="cp-mod-choice">
      <ToolLogo logo={isCommandForge(service) ? service : tool} />
      <h3>{several ? words.which(name) : words.title(name)}</h3>
      <p>{several ? words.already : words.may[service](mod.name)}</p>
      {isCommandForge(service) ? <CommandAccess mod={mod} forge={service} onDone={done} centered /> : <AccountPicker mod={mod} tool={tool} service={service} onDone={done} />}
    </div>
  );
}

export function ModAccountSwitch({ mod, service, tool }: { mod: ModInfo; service: ModService; tool: string }) {
  const connections = useConnectionsTo(tool);
  const live = useSessions((s) => s.connection === 'live');
  const loaded = useSessions((s) => s.tools !== null);
  const { giveConnection, installBeside, openModConnect, send } = useSessions.getState();
  useEffect(() => { if (live && !loaded) send({ t: 'tools', list: true }); }, [live, loaded, send]);
  const words = t.mods.connect, name = words.services[service], logo = <ToolMark id={isCommandForge(service) ? service : tool} />;
  const labelOf = (each: ToolConnection, at: number) => each.label || (connections.length > 1 ? t.addons.panel.unnamed(at + 1) : name);
  const at = connections.findIndex((each) => each.id === mod.uses);
  if (at < 0) return null;
  const items: MenuItem[] = [
    ...connections.map((each, index) => ({ label: labelOf(each, index), icon: logo, checked: each.id === mod.uses, run: () => { if (each.id === mod.uses) return; if (each.status === 'signedOut') openModConnect(mod.id); else giveConnection(mod.id, each.id); } })),
    { label: words.another(name), icon: <PlusIcon />, apart: true, run: () => openModConnect(mod.id) },
    ...(mod.catalog && connections.length > 1 ? [{ label: words.beside, icon: <ColumnsIcon />, run: () => installBeside(mod.id) }] : []),
  ];
  return <span className="cp-mod-account"><ActionMenu items={items} trigger={{ label: words.accounts, icon: logo, text: labelOf(connections[at], at), opens: true }} /></span>;
}

function CommandAccess({ mod, forge, onDone, centered }: { mod: ModInfo; forge: keyof typeof FORGE_COMMANDS; onDone: () => void; centered?: boolean }) {
  const on = useSessions((s) => s.preferences.forges?.[forge] === true);
  const { giveConnection, setPreferences } = useSessions.getState();
  const words = t.mods.connect, command = FORGE_COMMANDS[forge], through = words.command(command);
  const allow = () => {
    if (!on) setPreferences({ forges: { ...useSessions.getState().preferences.forges, [forge]: true } });
    if (giveConnection(mod.id, command)) onDone();
  };
  const button = <button type="button" className="cp-button" data-variant="primary" data-autofocus onClick={allow}>{words.allow}</button>;
  if (centered) return <div className="cp-mod-choice__gh">{button}<p>{through}</p></div>;
  return (
    <div className="cp-form__actions cp-mod-connect__ways">
      <p className="cp-note"><GuardIcon />{through}</p>
      {button}
    </div>
  );
}

function AccountPicker({ mod, tool, service, onDone }: { mod: ModInfo; tool: string; service: ModService; onDone: () => void }) {
  const connections = useConnectionsTo(tool);
  const [keyed, setKeyed] = useState(false);
  const [wanted, setWanted] = useState<string | null>(null);
  const before = useRef<ReadonlySet<string> | null>(null);
  const began = useRef(false);
  const live = useSessions((s) => s.connection === 'live');
  const { send, giveConnection } = useSessions.getState();
  const words = t.mods.connect, name = words.services[service];
  useEffect(() => { if (live) send({ t: 'tools' }); }, [live, send]);
  const awaited = connections.find((each) => (wanted ? each.id === wanted : before.current && !before.current.has(each.id)));
  const step = !awaited ? null : awaited.waiting ? 'waiting' : awaited.status === 'connected' ? 'connected' : null;
  const target = awaited?.id;
  // biome-ignore lint/correctness/useExhaustiveDependencies: once per step of the sign-in
  useEffect(() => {
    if (step === 'waiting') began.current = true;
    else if (step === 'connected' && began.current && target && giveConnection(mod.id, target)) onDone();
  }, [step, target]);
  if (keyed) return <KeysForm mod={mod} onDone={onDone} onBack={() => setKeyed(false)} />;
  const pick = ({ id, status, waiting }: ToolConnection) => {
    if (waiting) return;
    if (status !== 'signedOut') { if (giveConnection(mod.id, id)) onDone(); return; }
    signIn(id);
  };
  const signIn = (id: string) => { before.current = null; began.current = false; setWanted(id); connect(id, 'login'); };
  const cancel = (id: string) => { before.current = null; began.current = false; setWanted(null); connect(id, 'cancel'); };
  const add = () => { began.current = false; before.current = new Set(connections.map((each) => each.id)); setWanted(null); send({ t: 'addTool', tool }); };
  const waiting = connections.some((each) => each.waiting);
  return (
    <>
      {connections.length > 0 && (
        <ul className="cp-mod-accounts" aria-label={words.accounts}>
          {connections.map((each, at) => {
            const label = each.label || (connections.length > 1 ? t.addons.panel.unnamed(at + 1) : name), used = each.id === mod.uses;
            return (
              <li key={each.id} data-used={used || undefined}>
                <button type="button" className="cp-mod-accounts__pick" aria-pressed={used} disabled={!!each.waiting} onClick={() => pick(each)}>
                  <span className="cp-tool-connection__logo"><ToolMark id={tool} /></span>
                  <span className="cp-mod-accounts__name">{label}</span>
                  {each.waiting ? <span className="cp-tile__state"><StartingIcon />{t.addons.tools.states.busy}</span>
                    : each.status === 'signedOut' ? <span className="cp-tile__state" data-tone="wait">{t.addons.tools.states.signedOut}</span>
                    : each.status === 'failed' ? <span className="cp-tile__state" data-tone="failed">{t.addons.tools.states.failed}</span>
                    : used && <CheckIcon />}
                </button>
                {each.waiting
                  ? <button type="button" className="cp-button" onClick={() => cancel(each.id)}>{t.mods.cancel}</button>
                  : each.status !== 'signedOut' && <button type="button" className="cp-icon-button" aria-label={words.signInAgain(label)} title={words.signInAgain(label)} onClick={() => signIn(each.id)}><RefreshIcon /></button>}
                <Waiting connection={each} elsewhere={connections.length > 1} />
                <Problem connection={each} name={name} />
              </li>
            );
          })}
        </ul>
      )}
      {words.tick[service] && <p className="cp-note"><GuardIcon />{words.tick[service]}</p>}
      <div className="cp-form__actions cp-mod-connect__ways">
        <button type="button" className="cp-button" data-variant="quiet" onClick={() => setKeyed(true)}><KeyIcon />{words.withKey}</button>
        <button type="button" className="cp-button" data-variant={connections.length ? undefined : 'primary'} data-autofocus={!connections.length || undefined} disabled={waiting} onClick={add}>{connections.length > 0 && <PlusIcon />}{connections.length ? words.another(name) : words.signIn(name)}</button>
      </div>
    </>
  );
}

function KeysForm({ mod, onDone, onBack }: { mod: ModInfo; onDone: () => void; onBack?: () => void }) {
  const [values, setValues] = useState<Record<string, string>>({});
  const words = t.mods.connect;
  const given = mod.env.map(({ name }) => ({ name, value: (values[name] ?? '').trim() }));
  const complete = given.every(({ name, value }) => value || mod.envSet.includes(name));
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (complete && useSessions.getState().connectMod(mod.id, given.filter(({ value }) => value))) onDone();
  };
  return (
    <form className="cp-form" onSubmit={submit}>
      {mod.env.map((need, index) => (
        <label key={need.name}>
          <span className="cp-mod-connect__label">
            {need.label || need.name}
            {need.url && <a className="cp-mod-connect__link" href={need.url} target="_blank" rel="noreferrer">{words.make}<ExternalLinkIcon /></a>}
          </span>
          <input
            type={need.plain ? 'text' : 'password'} value={values[need.name] ?? ''} autoComplete={need.plain ? 'off' : 'new-password'} spellCheck={false} autoCapitalize="off"
            placeholder={mod.envSet.includes(need.name) ? words.kept : need.example} data-autofocus={index === 0 || undefined}
            onChange={(event) => setValues({ ...values, [need.name]: event.target.value })}
          />
        </label>
      ))}
      <p className="cp-note">{words.keptHere}</p>
      <div className="cp-form__actions">
        <button type="button" className="cp-button" data-variant={onBack ? 'quiet' : undefined} data-back={onBack ? true : undefined} onClick={onBack ?? onDone}>{onBack && <BackIcon />}{onBack ? words.back : t.mods.cancel}</button>
        <button type="submit" className="cp-button" data-variant="primary" disabled={!complete}>{words.connect}</button>
      </div>
    </form>
  );
}
