import { useLayoutEffect, useRef, useState } from 'react';
import type { PermissionDecision, PermissionPrompt as Prompt, SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { permissionTitle, requestTitle } from '../state/labels.ts';
import { useSessions } from '../state/sessions.ts';
import { EditDiff } from './DiffBlock.tsx';
import { SessionPin } from './SessionFace.tsx';
import { useAnswerButtons } from './useAnswerButtons.ts';

const MAX_REASON = 2000;

/** A tool call waiting for yes / no / always, with the exact command or path it is about. Mount with `key={prompt.requestId}`. */
export function PermissionPrompt({ sessionId, prompt, more, session, inCard = false }: { sessionId: string; prompt: Prompt; more?: number; session?: SessionInfo; inCard?: boolean }) {
  const answerPermission = useSessions((s) => s.answerPermission);
  const buttons = useAnswerButtons();
  const words = t.composer.permission;
  const [why, setWhy] = useState<string | null>(null);
  const answer = (decision: PermissionDecision, reason?: string) => buttons.sent(answerPermission(sessionId, prompt.requestId, decision, reason));
  const scope = prompt.canAlways && prompt.always?.length ? words.alwaysScope(prompt.always) : null;
  return (
    <div className="cp-permission" role="group" aria-label={words.label(permissionTitle(prompt.tool))}>
      <div className="cp-permission__what">
        {session && <SessionPin session={session} />}
        <strong>{requestTitle(prompt.tool)}</strong>
        {more ? <span className="cp-muted">{words.morePending(more)}</span> : null}
      </div>
      {prompt.reason && <p className="cp-permission__reason">{prompt.reason}</p>}
      {prompt.cause && <p className="cp-permission__cause">{prompt.cause}</p>}
      {prompt.diff ? <div className="cp-permission__diff"><EditDiff diff={prompt.diff} /></div> : <Detail text={prompt.detail} counted={inCard} />}
      {why !== null && (
        <form className="cp-permission__why" onSubmit={(e) => { e.preventDefault(); if (!buttons.disabled) answer('deny', why.trim() || undefined); }}>
          <input
            autoFocus value={why} maxLength={MAX_REASON} aria-label={words.why} placeholder={words.why} onChange={(e) => setWhy(e.target.value)}
            onKeyDown={(e) => { if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); setWhy(null); } }}
          />
          <div>
            <button type="submit" className="cp-button" data-variant="primary" disabled={buttons.disabled}>{words.no}</button>
            <button type="button" className="cp-button" onClick={() => setWhy(null)}>{words.whyCancel}</button>
          </div>
        </form>
      )}
      <div className="cp-permission__actions" hidden={why !== null}>
        <button type="button" className="cp-button" data-variant="primary" disabled={buttons.disabled} onClick={() => answer('allow')}>{words.yes}</button>
        <button type="button" className="cp-button" disabled={buttons.disabled} onClick={() => answer('deny')}>{words.no}</button>
        {prompt.canAlways && (
          <button type="button" className="cp-button" disabled={buttons.disabled} title={scope ?? words.alwaysTitle} onClick={() => answer('always')}>
            {words.always}
          </button>
        )}
        <button type="button" className="cp-button" data-variant="quiet" disabled={buttons.disabled} onClick={() => setWhy('')}>{words.noBecause}</button>
      </div>
      {scope && <p className="cp-permission__always">{scope}</p>}
    </div>
  );
}

function Detail({ text, counted }: { text: string; counted: boolean }) {
  const box = useRef<HTMLPreElement>(null);
  const [below, setBelow] = useState(0);
  const count = () => {
    const { current } = box;
    if (!current || !counted) return;
    setBelow(Math.round((current.scrollHeight - current.clientHeight - current.scrollTop) / Number.parseFloat(getComputedStyle(current).lineHeight)));
  };
  useLayoutEffect(count);
  return (
    <>
      <pre ref={box} className="cp-permission__detail" onScroll={count}>{text}</pre>
      {below > 0 && <p className="cp-permission__below">{t.composer.permission.linesBelow(below)}</p>}
    </>
  );
}
