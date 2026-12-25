import { useEffect, useRef, useState } from 'react';
import { flushSync } from 'react-dom';
import { speechType } from '../../shared/dictation.ts';
import { type Microphone, openMicrophone } from '../lib/microphone.ts';
import { isPhone } from '../lib/phone.ts';
import { isTyping } from '../lib/typing.ts';
import { forgetModel, readModel, useDictationModel, warmModel } from '../state/dictation-model.ts';
import { closeSegments, heardSoFar, loudness, MAX_DICTATION_MS, openPlace, type Place, pushSample, RECOVERABLE_SECONDS, type Segment, SpeechCutter, waveHeight, writeDictated } from '../state/dictation.ts';
import { readDraft, writeDraft } from '../state/drafts.ts';
import { useSessions } from '../state/sessions.ts';

type Phase = 'idle' | 'starting' | 'recording' | 'transcribing';
type Note = 'denied' | 'absent' | 'failed' | 'empty' | 'cancelled' | 'model';
type Ending = 'write' | 'send' | 'cancel';

type Input = HTMLTextAreaElement | HTMLInputElement;

export interface DictationField {
  fieldId: string;
  text: string;
  setText: (text: string) => void;
  keep: (compose: (kept: string) => string) => void;
}
interface Take { segments: Segment[]; hearing: Map<Segment, Promise<void>>; rate: number; place: Place; abort: AbortController }

const PASSING_NOTE_MS: Partial<Record<Note, number>> = { empty: 4000, cancelled: 8000 };
const WAVE_HISTORY = 240;
const LAST_WORD_MS = 150;

class ModelGone extends Error {}

export const dictationSupported = () => typeof window !== 'undefined' && !!navigator.mediaDevices?.getUserMedia && typeof AudioWorkletNode !== 'undefined';

export const LAUNCHER_FIELD = 'launcher-field';

let finishOther: (() => void) | null = null;
let hideOther: (() => void) | null = null;

const areaOf = (fieldId: string) => document.getElementById(fieldId) as Input | null;

export const keepInDraft = (draftKey: string): DictationField['keep'] => (compose) => {
  writeDraft(draftKey, compose(readDraft(draftKey)));
  useSessions.setState((s) => ({ filledDrafts: { ...s.filledDrafts, [draftKey]: (s.filledDrafts[draftKey] ?? 0) + 1 } }));
};

const RUNNING = 'button.cp-dictation__confirm:not(:disabled)';
const MICROPHONE = 'button.cp-dictation__button';

export function toggleDictation(sessionId: string | null): boolean {
  const field = areaOf(sessionId ? `composer-field-${sessionId}` : LAUNCHER_FIELD);
  const focused = document.activeElement instanceof HTMLElement ? document.activeElement.closest('form') : null;
  const button = [
    document.querySelector<HTMLButtonElement>(RUNNING),
    focused?.querySelector<HTMLButtonElement>(MICROPHONE),
    field?.closest('.cp-detail')?.querySelector<HTMLButtonElement>(`.cp-question ${MICROPHONE}`),
    field?.form?.querySelector<HTMLButtonElement>(MICROPHONE),
  ].find(Boolean);
  button?.click();
  return !!button;
}

async function hear(segment: Segment, { rate, abort }: Take): Promise<void> {
  const response = await fetch('/transcribe', { method: 'POST', body: segment.speech, headers: { 'Content-Type': speechType(rate) }, credentials: 'same-origin', signal: abort.signal });
  if (response.status === 503) throw new ModelGone();
  if (!response.ok) throw new Error(String(response.status));
  segment.text = ((await response.json()) as { text: string }).text;
}

export function useDictation(field: DictationField) {
  const [phase, setPhase] = useState<Phase>('idle');
  const [startedAt, setStartedAt] = useState(0);
  const [note, setNote] = useState<Note | null>(null);
  const [sending, setSending] = useState(false);
  const wave = useRef<number[]>([]);
  const phaseRef = useRef<Phase>('idle');
  const sendAfter = useRef(false);
  const microphone = useRef<Microphone | null>(null);
  const cutter = useRef<SpeechCutter | null>(null);
  const take = useRef<Take | null>(null);
  const attempt = useRef(0);
  const limit = useRef(0);
  const noteTimer = useRef(0);
  const mounted = useRef(false);
  const latest = useRef(field);
  latest.current = field;

  const hideRef = useRef(() => { window.clearTimeout(noteTimer.current); setNote(null); });

  const move = (next: Phase) => { phaseRef.current = next; setPhase(next); };
  const phaseNow = () => phaseRef.current;
  const askToSend = (wanted: boolean) => { sendAfter.current = wanted; setSending(wanted); };
  const show = (next: Note | null) => {
    window.clearTimeout(noteTimer.current);
    if (next && hideOther !== hideRef.current) { hideOther?.(); hideOther = hideRef.current; }
    setNote(next);
    const passing = next && PASSING_NOTE_MS[next];
    if (passing) noteTimer.current = window.setTimeout(() => setNote(null), passing);
  };

  const write = (current: Take, heard: string) => {
    const { text, setText, keep } = latest.current;
    if (!mounted.current) {
      keep((kept) => {
        const next = writeDictated(kept, current.place, heard);
        current.place = next.place;
        return next.text;
      });
      return;
    }
    const input = areaOf(latest.current.fieldId);
    const caret = input?.selectionStart ?? text.length;
    const next = writeDictated(text, current.place, heard);
    current.place = next.place;
    if (next.text === text) return;
    flushSync(() => setText(next.text));
    const at = caret < next.place.before.length ? caret : Math.max(next.place.before.length, caret + next.text.length - text.length);
    input?.setSelectionRange(at, at);
  };

  const listenTo = (current: Take, segment: Segment) => {
    const hearing = hear(segment, current).then(() => {
      if (take.current === current && phaseNow() === 'recording') write(current, heardSoFar(current.segments));
    });
    hearing.catch(() => {});
    current.hearing.set(segment, hearing);
    return hearing;
  };

  const release = () => {
    window.clearTimeout(limit.current);
    microphone.current?.close();
    microphone.current = null;
    if (finishOther === finishRef.current) finishOther = null;
  };

  const close = (current: Take) => {
    release();
    if (!cutter.current) return;
    current.segments = closeSegments(current.segments, cutter.current.finish(), current.rate);
    cutter.current = null;
  };

  const end = () => { askToSend(false); move('idle'); };

  const finish = async (current: Take) => {
    if (!current.segments.length) { show('empty'); end(); return; }
    try {
      await Promise.all(current.segments.filter(({ text }) => text === null).map((segment) =>
        (current.hearing.get(segment) ?? Promise.reject(new Error('not asked yet'))).catch((error: unknown) => {
          if (current.abort.signal.aborted || error instanceof ModelGone) throw error;
          return listenTo(current, segment);
        })));
      if (take.current !== current || current.abort.signal.aborted) return;
      const heard = heardSoFar(current.segments);
      write(current, heard);
      const send = sendAfter.current && !!heard && mounted.current;
      if (!heard) show('empty');
      take.current = null;
      flushSync(end);
      settle(current, send);
    } catch (error) {
      if (take.current !== current || current.abort.signal.aborted) return;
      if (error instanceof ModelGone) { await forgetModel(); show('model'); } else show('failed');
      end();
    }
  };

  const settle = ({ place }: Take, send: boolean) => {
    const input = areaOf(latest.current.fieldId);
    if (!input || !mounted.current) return;
    if (send) { input.form?.requestSubmit(); return; }
    if (finishOther || isPhone() || (isTyping(document.activeElement) && document.activeElement !== input)) return;
    const typing = document.activeElement === input;
    input.focus({ preventScroll: true });
    const at = input.value.length - place.after.length;
    if (!typing) input.setSelectionRange(at, at);
  };

  const start = async () => {
    if (phaseRef.current !== 'idle') return;
    const { text } = latest.current;
    const input = areaOf(latest.current.fieldId);
    const caret = input && document.activeElement === input ? (input.selectionStart ?? 0) + text.length - input.value.length : text.length;
    if (input && !isPhone()) input.focus({ preventScroll: true });
    const mine = ++attempt.current;
    const waiting = () => mine === attempt.current && phaseNow() === 'starting';
    move('starting');
    show(null);
    wave.current = [];
    const known = useDictationModel.getState().model;
    const model = known?.state === 'ready' ? known : await readModel();
    if (!waiting()) return;
    if (model?.state !== 'ready') { move('idle'); show(model ? 'model' : 'failed'); take.current = null; return; }
    warmModel();
    let stream: MediaStream;
    try {
      stream = await navigator.mediaDevices.getUserMedia({ audio: true });
    } catch (error) {
      if (waiting()) { move('idle'); show((error as DOMException).name === 'NotFoundError' ? 'absent' : 'denied'); }
      return;
    }
    const cut = { current: null as SpeechCutter | null };
    const onSamples = (samples: Float32Array) => {
      const current = take.current;
      if (!cut.current || cut.current !== cutter.current || !current) return;
      wave.current = pushSample(wave.current, waveHeight(loudness(samples)), WAVE_HISTORY);
      const speech = cut.current.push(samples);
      if (!speech) return;
      const segment: Segment = { speech, text: null };
      current.segments.push(segment);
      void listenTo(current, segment).catch(() => {});
    };
    let opened: Microphone;
    try {
      opened = await openMicrophone(stream, onSamples, () => stopRef.current());
    } catch {
      if (waiting()) { move('idle'); show('failed'); }
      return;
    }
    if (!waiting() || !mounted.current) { opened.close(); return; }
    finishOther?.();
    finishOther = finishRef.current;
    microphone.current = opened;
    cut.current = new SpeechCutter(opened.rate);
    cutter.current = cut.current;
    take.current = { segments: [], hearing: new Map(), rate: opened.rate, place: openPlace(text, caret), abort: new AbortController() };
    limit.current = window.setTimeout(() => stopRef.current(), MAX_DICTATION_MS);
    setStartedAt(Date.now());
    move('recording');
  };

  const undo = (current: Take) => {
    close(current);
    current.abort.abort();
    write(current, '');
    end();
    const seconds = current.segments.reduce((length, { speech }) => length + speech.length, 0) / current.rate;
    show(seconds >= RECOVERABLE_SECONDS ? 'cancelled' : null);
  };

  const stop = (ending: Ending = 'write') => {
    if (phaseRef.current === 'starting') { move('idle'); return; }
    const current = take.current;
    if (!current) return;
    if (phaseRef.current === 'idle') return;
    if (ending === 'cancel') { undo(current); return; }
    if (phaseRef.current === 'transcribing') { if (ending === 'send') askToSend(true); return; }
    askToSend(ending === 'send');
    move('transcribing');
    window.setTimeout(() => {
      if (take.current !== current || current.abort.signal.aborted) return;
      close(current);
      void finish(current);
    }, LAST_WORD_MS);
  };
  const stopRef = useRef(stop);
  stopRef.current = stop;
  const finishRef = useRef(() => stopRef.current());

  const again = () => {
    if (phaseRef.current !== 'idle') return;
    const current = take.current;
    if (!current) { void start(); return; }
    show(null);
    current.abort = new AbortController();
    current.hearing.clear();
    move('transcribing');
    void finish(current);
  };

  const recover = () => {
    if (take.current) take.current.place = openPlace(latest.current.text, latest.current.text.length);
    again();
  };

  useEffect(() => {
    if (phase === 'idle') return;
    const onKey = (event: KeyboardEvent) => {
      if ((event.key !== 'Escape' && event.key !== 'Enter') || event.isComposing || event.shiftKey || event.altKey) return;
      const target = event.target instanceof HTMLElement ? event.target : null;
      const input = areaOf(latest.current.fieldId);
      const elsewhere = target !== input && (isTyping(target) || !!target?.closest('.cp-terminal, button, a'));
      if (elsewhere || document.querySelector('dialog[open]')) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      if (event.repeat) return;
      if (event.key === 'Escape') { stopRef.current('cancel'); return; }
      if (phaseRef.current === 'starting') return;
      stopRef.current(event.metaKey || event.ctrlKey || phaseRef.current === 'transcribing' ? 'send' : 'write');
    };
    const form = areaOf(latest.current.fieldId)?.form;
    const onSubmit = (event: SubmitEvent) => {
      if (phaseRef.current === 'idle') return;
      event.preventDefault();
      event.stopImmediatePropagation();
      stopRef.current('send');
    };
    window.addEventListener('keydown', onKey, true);
    form?.addEventListener('submit', onSubmit, true);
    return () => {
      window.removeEventListener('keydown', onKey, true);
      form?.removeEventListener('submit', onSubmit, true);
    };
  }, [phase]);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      if (hideOther === hideRef.current) hideOther = null;
      window.clearTimeout(noteTimer.current);
      stopRef.current();
    };
  }, []);

  return { phase, startedAt, note, wave, sending, start, stop, retry: again, recover, dismiss: () => show(null) };
}

export type DictationState = ReturnType<typeof useDictation>;
