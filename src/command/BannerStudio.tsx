import { useEffect, useState } from 'react';
import { MAX_MOD_REQUEST, type ModInfo } from '../../shared/mods.ts';
import { t } from '../i18n/index.ts';
import { formatElapsed } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { isChanging, writerOf } from '../state/banner-studio.ts';
import { askedBy, makingOf, type Making } from '../state/mod-making.ts';
import { STUDIO_ASK, STUDIO_SENT, useSessions } from '../state/sessions.ts';
import { DescribeField, type DescribeWords } from './DescribeField.tsx';
import { CheckIcon, CloseIcon } from './Icons.tsx';
import { Modal } from './Modal.tsx';
import { PictureField } from './PictureField.tsx';
import { useModPage } from './useModPage.tsx';
import { SureButton } from './Sure.tsx';

const IDEA_MS = 3500;
const SEED = 11;

const close = () => useSessions.getState().openBannerStudio(null);

const describeWords = (title: string, label: string): DescribeWords => {
  const { follow, asking, see } = t.addons.mods.describe;
  return { title, label, send: t.settings.bannerStudio.send, busy: t.settings.bannerStudio.changing, follow, asking, see };
};

function Ask() {
  const words = t.settings.bannerStudio;
  const [at, setAt] = useState(0);
  const [request, setRequest] = useState('');
  useEffect(() => { const timer = setInterval(() => setAt((now) => (now + 1) % words.ideas.length), IDEA_MS); return () => clearInterval(timer); }, [words]);
  const idea = words.ideas[at];
  const send = () => { if (request.trim()) useSessions.getState().describeMod(request.trim(), true); };
  return (
    <div className="cp-studio__stage" data-step="ask">
      <PictureField seed={SEED} drawing={false} />
      <div className="cp-studio__hello"><h3>{words.hello}</h3><p>{words.intro}</p></div>
      <div className="cp-flow__prompt">
        <DescribeField value={request} words={describeWords(idea, words.describe)} maxLength={MAX_MOD_REQUEST} idea={{ text: idea, use: words.useIdea }} onChange={setRequest} onSend={send} />
      </div>
    </div>
  );
}

function Strip({ mod }: { mod: ModInfo }) {
  const { page } = useModPage(mod, false, true);
  return <div className="cp-studio__strip" role="group" aria-label={mod.name}>{page}</div>;
}

function MakingBanner({ mod, making }: { mod: ModInfo | null; making: Making }) {
  const now = useNow(1000);
  const words = t.settings.bannerStudio, steps = t.addons.mods.making;
  const { step, state, session } = making;
  const { deleteMod, openSettings, send, setView, show } = useSessions.getState();
  const follow = () => { if (session) { openSettings(false); setView('focus'); show(session.id); } };
  const stop = () => {
    if (!mod) return;
    if (session) send({ t: 'close', sessionId: session.id });
    deleteMod(mod.id);
  };
  const said = state === 'stopped' ? steps.stopped : state === 'asking' && session ? askedBy(session) ?? words.waiting : words.doing[step];
  return (
    <>
      <div className="cp-studio__stage" data-step="making" data-state={state}>
        <PictureField seed={SEED} drawing={state === 'working'} />
        <div className="cp-studio__center">
          {mod?.making?.written ? <Strip mod={mod} /> : <div className="cp-studio__strip" data-empty />}
          <ol className="cp-making__steps">
            {steps.steps.map((name, index) => (
              <li key={name} data-step={index < step ? 'done' : index === step ? 'now' : 'next'} aria-current={index === step ? 'step' : undefined}><i /><span>{index < step && <CheckIcon />}{name}</span></li>
            ))}
          </ol>
        </div>
        {mod?.making && <p className="cp-studio__request" title={mod.making.request}><span>{mod.making.request}</span></p>}
      </div>
      <footer className="cp-studio__foot">
        <span role="status">{said}{state === 'working' && mod?.making && <time>{formatElapsed(Math.max(0, now - mod.making.at))}</time>}</span>
        {mod && <SureButton tone="quiet" label={state === 'stopped' ? words.remove : words.stop} icon={state === 'stopped' ? undefined : null} ask={state === 'stopped' ? { title: t.mods.dashboards.removeModQuestion(mod.name), said: t.mods.dashboards.removeModText, yes: t.mods.dashboards.removeMod, act: stop } : { title: t.common.sure.making, said: t.common.sure.makingText, yes: t.common.sure.makingYes, act: stop }} />}
        {session && <button type="button" className="cp-button" data-variant={state === 'asking' ? 'primary' : undefined} onClick={follow}>{state === 'asking' ? steps.reply : state === 'stopped' ? t.addons.mods.describe.see : steps.follow}</button>}
        {state === 'working' && <button type="button" className="cp-button" data-variant="primary" onClick={close}>{words.background}</button>}
      </footer>
    </>
  );
}

function ReadyBanner({ mod, shown, onShow }: { mod: ModInfo; shown: boolean; onShow: (id: string) => void }) {
  const now = useNow(1000);
  const words = t.settings.bannerStudio;
  const session = useSessions((s) => writerOf(mod, Object.values(s.sessions)));
  const change = useSessions((s) => (s.bannerChange?.id === mod.id ? s.bannerChange : null));
  const [request, setRequest] = useState('');
  const changing = isChanging(change, session, now);
  const { changeBanner, deleteMod } = useSessions.getState();
  const send = () => { if (request.trim() && changeBanner(mod.id, request.trim())) setRequest(''); };
  return (
    <>
      <div className="cp-studio__stage" data-step="ready">
        <PictureField seed={SEED} drawing={changing} />
        <div className="cp-studio__center"><Strip mod={mod} /><strong className="cp-studio__name">{mod.name}</strong></div>
        <div className="cp-flow__prompt">
          <DescribeField value={request} writer={changing ? { sessionId: session?.id ?? null, request: change?.text ?? words.changing, step: 'writing' } : null} words={describeWords(words.change, words.change)} maxLength={MAX_MOD_REQUEST} onChange={setRequest} onSend={send} />
        </div>
      </div>
      <footer className="cp-studio__foot">
        <SureButton tone="quiet" label={words.remove} ask={{ title: t.mods.dashboards.removeModQuestion(mod.name), said: t.mods.dashboards.removeModText, yes: t.mods.dashboards.removeMod, act: () => deleteMod(mod.id) }} />
        <span />
        <button type="button" className="cp-button" data-variant="primary" onClick={() => { if (!shown) onShow(mod.id); close(); }}>{shown ? words.done : words.show}</button>
      </footer>
    </>
  );
}

const STARTING: Making = { step: 0, state: 'working', session: null };

export function BannerStudio({ shownMod, onShow }: { shownMod: string | null; onShow: (id: string) => void }) {
  const at = useSessions((s) => s.bannerStudio);
  const mod = useSessions((s) => s.mods?.find((each) => each.id === s.bannerStudio) ?? null);
  const sessions = useSessions((s) => s.sessions);
  const known = useSessions((s) => s.modsInMaking.includes(s.bannerStudio ?? ''));
  const gone = at !== null && at !== STUDIO_ASK && at !== STUDIO_SENT && !mod && !known;
  useEffect(() => { if (gone) close(); }, [gone]);
  if (at === null || gone) return null;
  const making = mod?.draft ? makingOf(mod, Object.values(sessions), Date.now()) ?? { ...STARTING, state: 'stopped' as const } : STARTING;
  const words = t.settings.bannerStudio;
  return (
    <Modal title={words.title} look="showcase" onClose={close}>
      <div className="cp-studio">
        {at === STUDIO_ASK ? <Ask /> : mod && !mod.draft ? <ReadyBanner key={mod.id} mod={mod} shown={shownMod === mod.id} onShow={onShow} /> : <MakingBanner mod={mod} making={making} />}
        <button type="button" className="cp-icon-button cp-studio__close" aria-label={t.settings.close} title={t.settings.close} onClick={close}><CloseIcon /></button>
      </div>
    </Modal>
  );
}
