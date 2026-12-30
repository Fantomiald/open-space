import { useEffect, useRef, useState } from 'react';
import { MAIN_ACCOUNT } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { usePhone } from '../lib/phone.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { noticeShown } from '../state/notice-cards.ts';
import { attentionKind, isWorking, limitQuestionLines } from '../state/queue.ts';
import { isDevice, isLimited } from '../state/scope.ts';
import { useSessions } from '../state/sessions.ts';
import { starDue, withDay, withFinished, type StarPrompt } from '../state/star-prompt.ts';
import { notHidden } from '../state/teams.ts';
import { RestartButton } from './AppUpdateAction.tsx';
import { SignInButton } from './AccountAction.tsx';
import { accountName } from './Accounts.tsx';
import { AlertIcon, DownloadIcon, PhoneIcon, SparklesIcon } from './Icons.tsx';
import { LimitQuestionCard } from './LimitQuestion.tsx';
import { NoticeCard } from './NoticeCard.tsx';
import { readStar, saveStar, StarCard } from './StarPrompt.tsx';

const UPDATE_KEY = 'update-card';
const PHONE_KEY = 'phone-card';

export function NoticeCards() {
  const sessions = useSessions((s) => s.sessions);
  const seen = useSessions((s) => s.seen);
  const covered = useSessions((s) => s.settingsOpen || s.showcase !== null);
  const update = useSessions((s) => s.appUpdate);
  const scope = useSessions((s) => s.scope);
  const devices = useSessions((s) => s.devices.devices.length);
  const limitQuestions = useSessions((s) => s.limitQuestions);
  const accounts = useSessions((s) => s.accounts);
  const banner = useSessions((s) => s.mods?.find((mod) => mod.id === s.bannerReady) ?? null);
  const phone = usePhone();
  const [star, setStar] = useState(() => saveStar(withDay(readStar(), Date.now())));
  const [updateDismissed, setUpdateDismissed] = useState(() => readPreference(UPDATE_KEY, ''));
  const [phoneDone, setPhoneDone] = useState(() => readPreference(PHONE_KEY, false));
  const [armed, setArmed] = useState<string | null>(null);
  const [putOff, setPutOff] = useState<readonly string[]>([]);
  const working = useRef(new Set<string>());

  useEffect(() => {
    const finished: string[] = [];
    for (const session of Object.values(sessions).filter(notHidden)) {
      if (isWorking(session)) working.current.add(session.id);
      else if (working.current.delete(session.id) && session.state === 'wait' && !session.turnFailed) finished.push(session.id);
    }
    if (!finished.length) return;
    setStar(saveStar(withDay(finished.reduce(withFinished, readStar()), Date.now())));
    setArmed(finished[0]);
  }, [sessions]);

  useEffect(() => {
    setPutOff((ids) => { const kept = ids.filter((id) => accounts.some((account) => account.id === id && account.expired)); return kept.length === ids.length ? ids : kept; });
  }, [accounts]);

  const looked = armed !== null && (!sessions[armed] || attentionKind(sessions[armed], seen) !== 'finished');
  const blocked = Object.values(sessions).some((session) => { const kind = attentionKind(session, seen); return kind === 'permission' || kind === 'question'; });
  if (covered) return null;

  const limit = limitQuestionLines(limitQuestions, Object.values(sessions))[0];
  const expired = accounts.find((account) => account.expired && !putOff.includes(account.id));
  const ready = update?.state === 'ready' ? update.version : null;
  const shown = noticeShown({
    signedOut: !!expired, limit: !!limit, blocked,
    ready, updateDismissed, canRestart: !phone && isDevice(scope) && !isLimited(scope),
    phoneDone, phonePossible: !phone && !isDevice(scope), devices, looked, starDue: !phone && starDue(star, Date.now()),
  });

  const answerStar = (next: StarPrompt) => { setStar(saveStar(next)); setArmed(null); };
  const endPhone = () => { writePreference(PHONE_KEY, true); setPhoneDone(true); setArmed(null); };
  const dismissUpdate = () => { if (ready) { writePreference(UPDATE_KEY, ready); setUpdateDismissed(ready); setArmed(null); } };

  if (shown === 'signedOut' && expired) {
    const words = t.common.signedOutCard;
    const stopped = Object.values(sessions).filter((session) => !session.machine && session.signedOut && (session.account ?? MAIN_ACCOUNT) === expired.id).length;
    const later = () => setPutOff((ids) => [...ids, expired.id]);
    return (
      <NoticeCard key={expired.id} icon={<AlertIcon />} title={words.title(accountName(expired))} text={expired.failed ?? words.text(stopped)} close={words.close} onClose={later}>
        <SignInButton account={expired} primary />
        <button type="button" className="cp-button" onClick={later}>{words.later}</button>
      </NoticeCard>
    );
  }
  if (shown === 'limit' && limit) return <LimitQuestionCard key={limit.question.id} line={limit} />;
  if (banner) {
    const words = t.settings.bannerStudio;
    const { openBannerStudio, openSettings, setPreferences } = useSessions.getState();
    const later = () => useSessions.setState({ bannerReady: null });
    return (
      <NoticeCard key={banner.id} icon={<SparklesIcon />} title={words.ready} text={banner.name} close={t.settings.close} onClose={later}>
        <button type="button" className="cp-button" data-variant="primary" onClick={() => { setPreferences({ aquarium: true, bannerMod: banner.id }); later(); }}>{words.show}</button>
        <button type="button" className="cp-button" onClick={() => { openSettings(true, 'office', 'aquarium'); openBannerStudio(banner.id); }}>{words.editShort}</button>
      </NoticeCard>
    );
  }
  if (shown === 'update' && ready) {
    const words = t.common.appCard;
    return (
      <NoticeCard icon={<DownloadIcon />} title={words.title} text={words.text(ready)} close={words.close} onClose={dismissUpdate}>
        <RestartButton />
        <button type="button" className="cp-button" onClick={dismissUpdate}>{words.later}</button>
      </NoticeCard>
    );
  }
  if (shown === 'phone') {
    const words = t.common.phoneCard;
    return (
      <NoticeCard icon={<PhoneIcon />} title={words.title} text={words.text} close={words.close} onClose={endPhone}>
        <button type="button" className="cp-button" data-variant="primary" onClick={() => { endPhone(); useSessions.getState().openSettings(true, 'devices'); }}><PhoneIcon />{words.link}</button>
      </NoticeCard>
    );
  }
  return shown === 'star' ? <StarCard prompt={star} onAnswer={answerStar} /> : null;
}
