import { useState, type FormEvent, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { MAX_MESSENGERS, MESSENGER_MODEL, parseMessengerInput, SOON_MESSENGERS, type Messenger, type MessengerProblem } from '../../shared/messengers.ts';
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
const BRAND_NAMES = { telegram: 'Telegram', slack: 'Slack', discord: 'Discord' } as const;

type Asked = { what: 'link' | 'settings' | 'remove'; id: string } | { what: 'add' };

function ChatArt({ small }: { small?: boolean }) {
  const words = t.automata.connections.preview;
  return (
    <span className="cp-phone-chat" data-small={small || undefined} aria-hidden="true">
      <span className="cp-phone-chat__bar"><BrandIcon brand="telegram" /><b>Snowkite</b></span>
      <span className="cp-phone-chat__bubble"><b>api-refactor</b>{words.asks}<code>npm run build</code></span>
      <span className="cp-phone-chat__keys"><i>{words.allow}</i><i>{words.deny}</i></span>
      {!small && <span className="cp-phone-chat__bubble" data-mine>{words.answer}</span>}
    </span>
  );
}

export function MessengersGroup() {
  const bots = useSessions((s) => s.triggers.messengers);
  const [asked, setAsked] = useState<Asked | null>(null);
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
            <BrandIcon brand="telegram" />
            <strong>{words.inviteTitle}</strong>
            <p>{words.intro}</p>
            <button type="button" className="cp-button" data-variant="primary" onClick={() => setAsked({ what: 'add' })}>{words.link}</button>
          </div>
          <div className="cp-invite__stage"><ChatArt /></div>
        </div>
      )}
      <p className="cp-devices__foot">{words.soon(SOON_MESSENGERS.map((brand) => BRAND_NAMES[brand]))}</p>
      {(asked?.what === 'add' || (asked?.what === 'link' && bot)) && <LinkBot bot={bot} onClose={close} />}
      {asked?.what === 'settings' && bot && <BotSettings bot={bot} onClose={close} />}
      {asked?.what === 'remove' && bot && (
        <RemoveDialog title={words.confirmTitle(bot.name)} action={words.confirmRemove} onClose={close} onRemove={() => { useSessions.getState().deleteMessenger(bot.id); return true; }}>
          <p>{words.confirm}</p>
        </RemoveDialog>
      )}
    </section>
  );
}

const ASKS_LINK: ReadonlySet<MessengerProblem> = new Set<MessengerProblem>(['token', 'chat']);

function BotTile({ bot, ask }: { bot: Messenger; ask: (what: 'link' | 'settings' | 'remove') => void }) {
  const { send } = useSessions.getState();
  const words = t.automata.connections;
  const relink = () => { if (bot.linked || bot.problem === 'chat') send({ t: 'relinkMessenger', id: bot.id }); ask('link'); };
  const works = bot.linked && !bot.problem;
  const items: MenuItem[] = [
    { label: words.settings, icon: <SettingsIcon />, run: () => ask('settings') },
    ...(works ? [{ label: words.test, icon: <MessageIcon />, run: () => { send({ t: 'testMessenger', id: bot.id }); } }, { label: words.relink, icon: <PhoneIcon />, run: relink }] : []),
    { label: words.confirmRemove, icon: <RemoveIcon />, danger: true, run: () => ask('remove') },
  ];
  const asksLink = bot.problem ? ASKS_LINK.has(bot.problem) : !bot.linked;
  return (
    <Tile
      art={<ChatArt small />} name={bot.name} tone={works ? 'on' : 'wait'} items={items} meta={bot.username ? `@${bot.username}` : undefined}
      state={bot.problem ? words.problem : bot.linked ? words.linked : words.waiting} note={bot.problem ? words.problems[bot.problem] : undefined}
    >
      {asksLink && <button type="button" className="cp-button" data-size="small" onClick={relink}>{bot.problem === 'token' ? words.replaceToken : words.linkPhone}</button>}
    </Tile>
  );
}

function Problem({ children }: { children: ReactNode }) {
  return <p className="cp-linking__problem" role="alert"><AlertIcon />{children}</p>;
}

function LinkBot({ bot: given, onClose }: { bot?: Messenger; onClose: () => void }) {
  const bots = useSessions((s) => s.triggers.messengers);
  const { saveMessenger, send } = useSessions.getState();
  const [known] = useState(() => new Set(bots.map((each) => each.id)));
  const [token, setToken] = useState('');
  const [sent, setSent] = useState(false);
  const [wrong, setWrong] = useState<string | null>(null);
  const [byHand, setByHand] = useState(false);
  const words = t.automata.connections;
  const bot = given ?? bots.find((each) => !known.has(each.id));
  const refused = bot?.problem === 'token';
  const checking = sent && !refused && !bot;
  const step = bot && !refused ? 3 : 2;

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const parsed = parseMessengerInput({ name: bot?.name ?? '', token, allSessions: bot?.allSessions ?? false, markRelayed: bot?.markRelayed, model: bot?.model ?? '' }, true);
    if ('error' in parsed) return setWrong(words.errors[parsed.error]);
    if (!saveMessenger(bot?.id ?? null, parsed.input)) return setWrong(t.settings.noServer);
    setSent(true);
    setToken('');
  };

  if (bot?.linked && !bot.problem) {
    return createPortal(
      <Modal title={words.link} onClose={onClose}>
        <div className="cp-linking__done" role="status">
          <span className="cp-linking__check"><CheckIcon /></span>
          <strong>{words.doneTitle}</strong>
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

  const address = bot?.username && bot.linkCode ? `https://t.me/${bot.username}?start=${bot.linkCode}` : null;
  return createPortal(
    <Modal title={words.link} onClose={onClose}>
      <form className="cp-linking__form" onSubmit={submit}>
        <ol className="cp-linking">
          <Step number={1} state={step === 3 ? 'done' : 'now'} title={words.steps.create}>
            <p>{words.steps.createText}</p>
            <a className="cp-button" href="https://t.me/BotFather" target="_blank" rel="noreferrer"><ExternalLinkIcon />{words.openFather}</a>
          </Step>
          <Step number={2} state={stepState(2, step)} title={words.steps.token}>
            <input type="password" value={token} data-autofocus disabled={checking} placeholder={words.tokenPlaceholder} aria-label={words.token} aria-invalid={!!wrong || undefined} autoComplete="off" spellCheck={false} onChange={(event) => { setToken(event.target.value); setWrong(null); }} />
            {checking ? <Waiting>{words.checking}</Waiting> : wrong ? <Problem>{wrong}</Problem> : refused && !token ? <Problem>{words.problems.token}</Problem> : <p>{words.tokenHint}</p>}
          </Step>
          <Step number={3} state={stepState(3, step)} title={words.steps.phone}>
            {bot?.problem && <Problem>{words.problems[bot.problem]}</Problem>}
            {address && bot?.username ? (
              <div className="cp-linking__scan">
                <QrCode text={address} label={words.qrLabel} />
                <div>
                  <p>{words.scan}</p>
                  <a className="cp-button" data-size="small" href={address} target="_blank" rel="noreferrer"><ExternalLinkIcon />{words.openHere}</a>
                  {!byHand && <button type="button" className="cp-button" data-size="small" data-variant="quiet" onClick={() => setByHand(true)}>{words.byHand}</button>}
                </div>
              </div>
            ) : !bot?.problem && <Waiting>{words.checking}</Waiting>}
            {byHand && bot?.linkCode && <><p>{words.byHandText(bot.username)}</p><div className="cp-devices__link"><Copyable text={`/start ${bot.linkCode}`} /></div></>}
            {address && <Waiting>{words.waitingPhone}</Waiting>}
          </Step>
        </ol>
        <div className="cp-form__actions cp-linking__actions">
          {step === 2 && <button type="submit" className="cp-button" data-variant="primary" disabled={!token.trim() || checking}>{words.next}</button>}
        </div>
      </form>
    </Modal>,
    document.body,
  );
}

function BotSettings({ bot, onClose }: { bot: Messenger; onClose: () => void }) {
  const [name, setName] = useState(bot.name);
  const words = t.automata.connections;
  const change = (next: Partial<Pick<Messenger, 'name' | 'allSessions' | 'markRelayed' | 'model'>>) => useSessions.getState().saveMessenger(bot.id, { name: bot.name, allSessions: bot.allSessions, markRelayed: bot.markRelayed, model: bot.model, ...next });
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
