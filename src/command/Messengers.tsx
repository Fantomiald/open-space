import { type ChangeEvent, useState, type FormEvent, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { MAX_MESSENGERS, MESSENGER_KINDS, MESSENGER_MODEL, MESSENGER_NAMES, parseMessengerInput, type Messenger, type MessengerKind, type MessengerProblem } from '../../shared/messengers.ts';
import { slackAppAddress } from '../../shared/slack-app.ts';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { Copyable } from './Copyable.tsx';
import { RemoveDialog, Tile } from './DeviceTiles.tsx';
import { AgentIcon, AlertIcon, BrandIcon, CheckIcon, CrewIcon, ExternalLinkIcon, MessageIcon, PhoneIcon, PlusIcon, RemoveIcon, SettingsIcon, TagIcon } from './Icons.tsx';
import { Step, stepState, Waiting } from './LinkDialog.tsx';
import type { MenuItem } from './MenuItems.tsx';
import { Modal } from './Modal.tsx';
import { Row } from './PrefsRow.tsx';
import { QrCode } from './QrCode.tsx';
import { Switch } from './Switch.tsx';

const AGENT_MODELS = [['haiku', 'Haiku'], ['sonnet', 'Sonnet'], ['opus', 'Opus']] as const;

type Asked = { what: 'link' | 'settings' | 'remove'; id: string } | { what: 'add'; kind?: MessengerKind };

function ChatArt({ kind, small }: { kind: MessengerKind; small?: boolean }) {
  const words = t.automata.connections.preview;
  return (
    <span className="cp-phone-chat" data-brand={kind} data-small={small || undefined} aria-hidden="true">
      <span className="cp-phone-chat__bar"><BrandIcon brand={kind} /><b>Snowkite</b></span>
      <span className="cp-phone-chat__bubble"><b>api-refactor</b>{words.asks}<code>npm run build</code></span>
      <span className="cp-phone-chat__keys"><i>{words.allow}</i><i>{words.deny}</i></span>
      {!small && <span className="cp-phone-chat__bubble" data-mine>{words.answer}</span>}
    </span>
  );
}

export function MessengersGroup() {
  const bots = useSessions((s) => s.triggers.messengers);
  const [asked, setAsked] = useState<Asked | null>(null);
  const [shown, setShown] = useState<MessengerKind>('telegram');
  const words = t.automata.connections;
  const close = () => setAsked(null);
  const bot = asked && asked.what !== 'add' ? bots.find((each) => each.id === asked.id) : undefined;
  return (
    <section className="cp-prefs__group cp-devices" aria-label={words.title}>
      <h4 className="cp-devices__step">
        {words.title}
        {bots.length > 0 && bots.length < MAX_MESSENGERS && <span className="cp-devices__tools"><button type="button" className="cp-button" onClick={() => setAsked({ what: 'add' })}><PlusIcon />{words.add}</button></span>}
      </h4>
      {bots.length ? (
        <ul className="cp-devices__grid" data-alone={bots.length === 1 || undefined}>{bots.map((each) => <BotTile key={each.id} bot={each} ask={(what) => setAsked({ what, id: each.id })} />)}</ul>
      ) : (
        <div className="cp-invite">
          <div className="cp-invite__text">
            <strong>{words.inviteTitle}</strong>
            <p>{words.intro}</p>
            <div className="cp-invite__services">
              {MESSENGER_KINDS.map((kind) => (
                <button key={kind} type="button" className="cp-button" onPointerEnter={() => setShown(kind)} onFocus={() => setShown(kind)} onClick={() => setAsked({ what: 'add', kind })}>
                  <BrandIcon brand={kind} />{MESSENGER_NAMES[kind]}
                </button>
              ))}
            </div>
          </div>
          <div className="cp-invite__stage"><ChatArt kind={shown} /></div>
        </div>
      )}
      {asked?.what === 'add' && !asked.kind && <PickService onPick={(kind) => setAsked({ what: 'add', kind })} onClose={close} />}
      {asked?.what === 'add' && asked.kind && <LinkBot kind={asked.kind} onClose={close} />}
      {asked?.what === 'link' && bot && <LinkBot kind={bot.kind} bot={bot} onClose={close} />}
      {asked?.what === 'settings' && bot && <BotSettings bot={bot} onClose={close} />}
      {asked?.what === 'remove' && bot && (
        <RemoveDialog title={words.confirmTitle(bot.name)} action={words.confirmRemove} onClose={close} onRemove={() => { useSessions.getState().deleteMessenger(bot.id); return true; }}>
          <p>{words.confirm} {words.services[bot.kind].confirm}</p>
        </RemoveDialog>
      )}
    </section>
  );
}

function PickService({ onPick, onClose }: { onPick: (kind: MessengerKind) => void; onClose: () => void }) {
  const words = t.automata.connections;
  return createPortal(
    <Modal title={words.add} onClose={onClose}>
      <div className="cp-services">
        {MESSENGER_KINDS.map((kind) => (
          <button key={kind} type="button" className="cp-choice" onClick={() => onPick(kind)}>
            <BrandIcon brand={kind} /><strong>{MESSENGER_NAMES[kind]}</strong><span>{words.services[kind].needs}</span>
          </button>
        ))}
      </div>
    </Modal>,
    document.body,
  );
}

const ASKS_LINK: ReadonlySet<MessengerProblem> = new Set<MessengerProblem>(['token', 'chat']);

function BotTile({ bot, ask }: { bot: Messenger; ask: (what: 'link' | 'settings' | 'remove') => void }) {
  const { send } = useSessions.getState();
  const words = t.automata.connections;
  const relink = () => { if (bot.linked || bot.problem === 'chat') send({ t: 'relinkMessenger', id: bot.id }); ask('link'); };
  const service = words.services[bot.kind];
  const works = bot.linked && !bot.problem;
  const items: MenuItem[] = [
    { label: words.settings, icon: <SettingsIcon />, run: () => ask('settings') },
    ...(works ? [{ label: words.test, icon: <MessageIcon />, run: () => { send({ t: 'testMessenger', id: bot.id }); } }, { label: service.relink, icon: <PhoneIcon />, run: relink }] : []),
    { label: words.confirmRemove, icon: <RemoveIcon />, danger: true, run: () => ask('remove') },
  ];
  const asksLink = bot.problem ? ASKS_LINK.has(bot.problem) : !bot.linked;
  return (
    <Tile
      art={<ChatArt kind={bot.kind} small />} name={bot.name} tone={works ? 'on' : 'wait'} items={items} meta={bot.username ? `@${bot.username}` : undefined}
      state={bot.problem ? words.problem : bot.linked ? words.linked : words.waiting} note={bot.problem ? problemWords(bot.kind, bot.problem) : undefined}
    >
      {asksLink && <button type="button" className="cp-button" data-size="small" onClick={relink}>{bot.problem === 'token' ? words.replaceToken : words.linkShort}</button>}
    </Tile>
  );
}

const problemWords = (kind: MessengerKind, problem: MessengerProblem) => (problem === 'token' ? t.automata.connections.services[kind].wrongToken : t.automata.connections.problems[problem](MESSENGER_NAMES[kind]));

function Problem({ children }: { children: ReactNode }) {
  return <p className="cp-linking__problem" role="alert"><AlertIcon />{children}</p>;
}

function LinkBot({ kind, bot: given, onClose }: { kind: MessengerKind; bot?: Messenger; onClose: () => void }) {
  const bots = useSessions((s) => s.triggers.messengers);
  const { saveMessenger, send } = useSessions.getState();
  const [known] = useState(() => new Set(bots.map((each) => each.id)));
  const [token, setToken] = useState('');
  const [appToken, setAppToken] = useState('');
  const [sent, setSent] = useState(false);
  const [wrong, setWrong] = useState<string | null>(null);
  const words = t.automata.connections;
  const service = words.services[kind];
  const title = words.link(MESSENGER_NAMES[kind]);
  const bot = given ?? bots.find((each) => !known.has(each.id) && each.kind === kind);
  const refused = bot?.problem === 'token';
  const checking = sent && !refused && !bot;
  const step = bot && !refused ? 3 : 2;

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const parsed = parseMessengerInput({ kind, name: bot?.name ?? '', token, ...(kind === 'slack' ? { appToken } : {}), allSessions: bot?.allSessions ?? false, markRelayed: bot?.markRelayed, model: bot?.model ?? '' }, true);
    if ('error' in parsed) return setWrong(parsed.error === 'token' ? service.notToken : words.errors[parsed.error]);
    if (!saveMessenger(bot?.id ?? null, parsed.input)) return setWrong(t.settings.noServer);
    setSent(true);
    setToken('');
    setAppToken('');
  };

  if (bot?.linked && !bot.problem) {
    return createPortal(
      <Modal title={title} onClose={onClose}>
        <div className="cp-linking__done" role="status">
          <span className="cp-linking__check"><CheckIcon /></span>
          <strong>{words.doneTitle(MESSENGER_NAMES[kind])}</strong>
          <p>{words.linkedText}</p>
        </div>
        <div className="cp-form__actions cp-linking__actions">
          <button type="button" className="cp-button" data-variant="quiet" onClick={() => send({ t: 'testMessenger', id: bot.id })}><MessageIcon />{words.test}</button>
          <button type="button" className="cp-button" data-variant="primary" data-autofocus onClick={onClose}>{t.settings.devices.finish}</button>
        </div>
      </Modal>,
      document.body,
    );
  }

  const missing = !token.trim() || (kind === 'slack' && !appToken.trim());
  const createAddress = kind === 'slack' ? slackAppAddress(words.slackApp) : CREATE_ADDRESSES[kind];
  const typing = (set: (value: string) => void) => (event: ChangeEvent<HTMLInputElement>) => { set(event.target.value); setWrong(null); };
  return createPortal(
    <Modal title={title} onClose={onClose}>
      <form className="cp-linking__form" onSubmit={submit}>
        <ol className="cp-linking">
          <Step number={1} state={step === 3 ? 'done' : 'now'} title={service.create}>
            <p>{service.createText}</p>
            <a className="cp-button" href={createAddress} target="_blank" rel="noreferrer"><ExternalLinkIcon />{service.open}</a>
          </Step>
          <Step number={2} state={stepState(2, step)} title={service.paste}>
            <input type="password" value={token} data-autofocus disabled={checking} placeholder={service.tokenPlaceholder} aria-label={service.token} aria-invalid={!!wrong || undefined} autoComplete="off" spellCheck={false} onChange={typing(setToken)} />
            {kind === 'slack' && <input type="password" value={appToken} disabled={checking} placeholder={words.appTokenPlaceholder} aria-label={words.appToken} aria-invalid={!!wrong || undefined} autoComplete="off" spellCheck={false} onChange={typing(setAppToken)} />}
            {checking ? <Waiting>{words.checking(MESSENGER_NAMES[kind])}</Waiting> : wrong ? <Problem>{wrong}</Problem> : refused && !token ? <Problem>{service.wrongToken}</Problem> : <p>{service.tokenHint}</p>}
          </Step>
          <Step number={3} state={stepState(3, step)} title={service.linkChat}>
            {bot?.problem && <Problem>{problemWords(kind, bot.problem)}</Problem>}
            {bot && (kind === 'telegram' ? <TelegramLink bot={bot} /> : <CodeLink bot={bot} />)}
          </Step>
        </ol>
        <div className="cp-form__actions cp-linking__actions">
          {step === 2 && <button type="submit" className="cp-button" data-variant="primary" disabled={missing || checking}>{words.next}</button>}
        </div>
      </form>
    </Modal>,
    document.body,
  );
}

const CREATE_ADDRESSES = { telegram: 'https://t.me/BotFather', discord: 'https://discord.com/developers/applications' } as const;

function TelegramLink({ bot }: { bot: Messenger }) {
  const [byHand, setByHand] = useState(false);
  const words = t.automata.connections;
  const address = bot.username && bot.linkCode ? `https://t.me/${bot.username}?start=${bot.linkCode}` : null;
  return (
    <>
      {address ? (
        <div className="cp-linking__scan">
          <QrCode text={address} label={words.qrLabel} />
          <div>
            <p>{words.scan}</p>
            <a className="cp-button" data-size="small" href={address} target="_blank" rel="noreferrer"><ExternalLinkIcon />{words.openHere}</a>
            {!byHand && <button type="button" className="cp-button" data-size="small" data-variant="quiet" onClick={() => setByHand(true)}>{words.byHand}</button>}
          </div>
        </div>
      ) : !bot.problem && <Waiting>{words.checking(MESSENGER_NAMES.telegram)}</Waiting>}
      {byHand && bot.linkCode && <><p>{words.byHandText(bot.username)}</p><div className="cp-devices__link"><Copyable text={`/start ${bot.linkCode}`} /></div></>}
      {address && <Waiting>{words.waitingPhone}</Waiting>}
    </>
  );
}

function CodeLink({ bot }: { bot: Messenger }) {
  const words = t.automata.connections;
  if (!bot.chat || !bot.linkCode) return bot.problem ? null : <Waiting>{words.checking(MESSENGER_NAMES[bot.kind])}</Waiting>;
  return (
    <>
      <p>{bot.kind === 'discord' ? words.discordChat : words.slackChat}</p>
      <div className="cp-linking__links">
        {bot.install && <a className="cp-button" data-size="small" href={bot.install} target="_blank" rel="noreferrer"><PlusIcon />{words.addToServer}</a>}
        <a className="cp-button" data-size="small" href={bot.chat} target="_blank" rel="noreferrer"><ExternalLinkIcon />{words.openChat}</a>
      </div>
      <div className="cp-devices__link"><Copyable text={bot.linkCode} /></div>
      <Waiting>{words.waitingCode}</Waiting>
    </>
  );
}

function BotSettings({ bot, onClose }: { bot: Messenger; onClose: () => void }) {
  const [name, setName] = useState(bot.name);
  const words = t.automata.connections;
  const change = (next: Partial<Pick<Messenger, 'name' | 'allSessions' | 'markRelayed' | 'model'>>) => useSessions.getState().saveMessenger(bot.id, { kind: bot.kind, name: bot.name, allSessions: bot.allSessions, markRelayed: bot.markRelayed, model: bot.model, ...next });
  return createPortal(
    <Modal title={bot.name} onClose={onClose}>
      <div className="cp-prefs__card cp-connections__settings">
        <Row id="bot-name" icon={<TagIcon />} title={words.name}>
          <input value={name} maxLength={40} aria-label={words.name} onChange={(event) => setName(event.target.value)} onBlur={() => { if (name.trim() && name.trim() !== bot.name) change({ name: name.trim() }); }} />
        </Row>
        <Row id="bot-all" icon={<CrewIcon />} title={words.allSessions} hint={words.allSessionsHint}>
          <Switch checked={bot.allSessions} label={words.allSessions} onChange={(allSessions) => change({ allSessions })} />
        </Row>
        <Row id="bot-relayed" icon={<MessageIcon />} title={words.markRelayed} hint={words.markRelayedHint}>
          <Switch checked={bot.markRelayed} label={words.markRelayed} onChange={(markRelayed) => change({ markRelayed })} />
        </Row>
        <Row id="bot-model" icon={<AgentIcon />} title={words.model} hint={words.modelHint}>
          <select value={bot.model || MESSENGER_MODEL} aria-label={words.model} onChange={(event) => change({ model: event.target.value })}>
            {AGENT_MODELS.map(([value, label]) => <option key={value} value={value}>{label}</option>)}
          </select>
        </Row>
      </div>
    </Modal>,
    document.body,
  );
}
