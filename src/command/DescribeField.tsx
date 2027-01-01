import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { isWriting, type Writer } from '../state/team-writer.ts';
import { Fibre } from './Fibre.tsx';
import { SendUpIcon, SparklesIcon, StartingIcon } from './Icons.tsx';

export interface DescribeWords { title: string; label?: string; send: string; busy?: string; follow?: string; asking?: string; see?: string }

export function DescribeField({ value, writer, words = t.teams.describe, maxLength, named, idea, onChange, onSend }: {
  value: string; writer?: Writer | null; words?: DescribeWords; maxLength?: number; named?: boolean; idea?: { text: string; use: string }; onChange: (value: string) => void; onSend: () => void;
}) {
  const session = useSessions((s) => (writer?.sessionId ? s.sessions[writer.sessionId] : undefined));
  const { openSettings, setView, show } = useSessions.getState();
  const writing = isWriting(writer);
  const asking = writing && session?.state === 'perm';
  const busy = writing && !asking;
  const follow = () => { if (session) { openSettings(false); setView('focus'); show(session.id); } };
  const answered = !writing && !value && session && (writer?.step === 'unchanged' || writer?.step === 'failed');
  return (
    <div className="cp-teams__describe" data-busy={busy || undefined} aria-busy={busy || undefined}>
      <SparklesIcon />
      <input value={writing ? writer?.request ?? '' : value} readOnly={writing} placeholder={words.title} aria-label={words.label ?? words.title} maxLength={maxLength} autoComplete="off" data-autofocus={idea ? true : undefined}
        onChange={(e) => onChange(e.target.value)} onKeyDown={(e) => { if (e.key === 'Tab' && !e.shiftKey && idea && !value && !writing) { e.preventDefault(); onChange(idea.text); return; } if (e.key === 'Enter' && !e.nativeEvent.isComposing && !writing) { e.preventDefault(); onSend(); } }} />
      {busy && <span className="cp-sr-only" role="status">{words.busy}</span>}
      {busy && <button type="button" className="cp-icon-button cp-describe__busy" aria-label={words.follow} title={words.follow} disabled={!session} onClick={follow}><StartingIcon /></button>}
      {asking && <button type="button" className="cp-button cp-describe__see" onClick={follow}>{words.asking}</button>}
      {answered && <button type="button" className="cp-button cp-describe__see" onClick={follow}>{words.see}</button>}
      {!writing && named && <button type="button" className="cp-button" data-variant="primary" disabled={!value.trim()} onClick={onSend}>{words.send}</button>}
      {!writing && !named && <button type="button" className="cp-icon-button cp-teams__send" data-ready={!!value.trim() || undefined} disabled={!value.trim()} aria-label={words.send} title={words.send} onClick={onSend}><SendUpIcon /></button>}
      {!writing && idea && !value && <button type="button" className="cp-describe__idea" title={idea.use} aria-label={idea.use} onClick={() => onChange(idea.text)}><kbd className="cp-kbd">Tab</kbd></button>}
      {busy && <Fibre />}
    </div>
  );
}
