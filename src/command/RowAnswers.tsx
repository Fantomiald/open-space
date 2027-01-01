import { useEffect, useState } from 'react';
import type { PermissionPrompt, SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { choiceLabel, rowAnswer } from '../state/row-answer.ts';
import { useSessions } from '../state/sessions.ts';
import { CheckIcon } from './Icons.tsx';
import { useAnswerButtons } from './useAnswerButtons.ts';
import { useCan } from './useCan.ts';

const GIVEN_MS = 1200;

interface Given { session: SessionInfo; prompt: PermissionPrompt; label: string }

/** `roomy`: no card beside the list says more, the command is shown in a box of its own. */
export function RowAnswers({ session: asking, layout, roomy, onOpen }: { session: SessionInfo | undefined; layout: string; roomy: boolean; onOpen: (id: string) => void }) {
  const [given, setGiven] = useState<Given | null>(null);
  useEffect(() => {
    if (!given) return;
    const timer = window.setTimeout(() => setGiven(null), GIVEN_MS);
    return () => window.clearTimeout(timer);
  }, [given]);
  const session = given?.session ?? asking;
  const prompt = given?.prompt ?? session?.permissions[0];
  if (!session || !prompt) return null;
  return <Answers key={prompt.requestId} session={session} prompt={prompt} layout={layout} roomy={roomy} given={given?.label} onGiven={(label) => setGiven({ session, prompt, label })} onOpen={() => onOpen(session.id)} />;
}

function Answers({ session, prompt, layout, roomy, given, onGiven, onOpen }: { session: SessionInfo; prompt: PermissionPrompt; layout: string; roomy: boolean; given: string | undefined; onGiven: (label: string) => void; onOpen: () => void }) {
  const buttons = useAnswerButtons(layout);
  const allows = useCan('answer', session);
  const replies = useCan('reply', session);
  const words = t.composer.permission;
  const answer = rowAnswer(prompt);
  if (!answer) return null;
  const gives = (label: string, send: () => boolean) => () => {
    if (buttons.disabled) return;
    const sent = send();
    buttons.sent(sent);
    if (sent) onGiven(label);
  };
  const button = (label: string, send: () => boolean, primary = false) => (
    <button key={label} type="button" className="cp-button" data-variant={primary ? 'primary' : undefined} data-given={given === label || undefined} disabled={given !== undefined || (buttons.armed && buttons.disabled)} onClick={gives(label, send)}>
      {given === label && <CheckIcon />}{choiceLabel(label)}
    </button>
  );
  const { answerPermission, answerQuestions } = useSessions.getState();
  if (answer.kind === 'permission' && allows) {
    return (
      <div className="cp-listed__answers" role="group" aria-label={words.label(prompt.tool)}>
        {roomy && <code className="cp-listed__command">{answer.command}</code>}
        {button(words.yes, () => answerPermission(session.id, prompt.requestId, 'allow'), true)}
        {button(words.no, () => answerPermission(session.id, prompt.requestId, 'deny'))}
      </div>
    );
  }
  if (answer.kind === 'choices' && replies) {
    const { question, options } = answer.question;
    return (
      <div className="cp-listed__answers" role="group" aria-label={question}>
        {options.map(({ label }) => button(label, () => answerQuestions(session.id, prompt.requestId, { [question]: label })))}
      </div>
    );
  }
  return (
    <div className="cp-listed__answers">
      <button type="button" className="cp-button" onClick={onOpen}>{answer.kind === 'open' && !answer.reads ? t.session.list.answer : t.session.list.readAndAnswer}</button>
    </div>
  );
}

/** The go that the steps of a pipeline wait for. */
export function RunGo({ run, members, title, layout }: { run: string; members: readonly string[]; title: string; layout: string }) {
  const buttons = useAnswerButtons(layout);
  const go = () => {
    if (buttons.disabled) return;
    for (const member of members) useSessions.getState().approveTeamMember(run, member);
    buttons.sent(true);
  };
  return <div className="cp-listed__answers"><button type="button" className="cp-button" data-variant="primary" title={title} disabled={buttons.armed && buttons.disabled} onClick={go}>{t.focus.giveGo}</button></div>;
}
