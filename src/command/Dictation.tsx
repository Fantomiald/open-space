import { type PointerEvent, type RefObject, useEffect, useRef, useState } from 'react';
import { Tooltip } from '../design/Tooltip.tsx';
import { locale, t } from '../i18n/index.ts';
import { useNow } from '../lib/useNow.ts';
import { elapsedLabel, HOLD_MS, installCommand, loudness, MAX_DICTATION_MS, pushSample, WAVE_STEP_MS, waveHeight } from '../state/dictation.ts';
import { AlertIcon, CheckIcon, CloseIcon, CopyIcon, FailedIcon, MicIcon, MicOffIcon, ResetIcon } from './Icons.tsx';

type Phase = 'idle' | 'starting' | 'recording' | 'transcribing';
type Note = { kind: 'denied' | 'failed' | 'empty' } | { kind: 'missing'; missing: string[] };

interface Recording {
  recorder: MediaRecorder;
  stream: MediaStream;
  audio: AudioContext;
  frame: number;
  limit: number;
  cancelled: boolean;
}

const EMPTY_NOTE_MS = 4000;
const WAVE_HISTORY = 240;
const BAR = 2;
const BAR_GAP = 2;
const FADE_BARS = 8;

function release(current: Recording) {
  cancelAnimationFrame(current.frame);
  window.clearTimeout(current.limit);
  for (const track of current.stream.getTracks()) track.stop();
  void current.audio.close();
}
const supported = () => typeof window !== 'undefined' && !!navigator.mediaDevices?.getUserMedia && typeof MediaRecorder !== 'undefined';

export function useDictation(onText: (text: string) => void) {
  const [phase, setPhase] = useState<Phase>('idle');
  const [startedAt, setStartedAt] = useState(0);
  const [note, setNote] = useState<Note | null>(null);
  const recording = useRef<Recording | null>(null);
  const phaseRef = useRef<Phase>('idle');
  const wave = useRef<number[]>([]);
  const failed = useRef<Blob | null>(null);
  const request = useRef<AbortController | null>(null);
  const noteTimer = useRef(0);
  const text = useRef(onText);
  text.current = onText;

  const move = (next: Phase) => { phaseRef.current = next; setPhase(next); };
  const phaseNow = () => phaseRef.current;
  const show = (next: Note | null) => {
    window.clearTimeout(noteTimer.current);
    setNote(next);
    if (next?.kind === 'empty') noteTimer.current = window.setTimeout(() => setNote(null), EMPTY_NOTE_MS);
  };

  const transcribe = async (blob: Blob) => {
    move('transcribing');
    failed.current = null;
    const controller = new AbortController();
    request.current = controller;
    try {
      const response = await fetch(`/transcribe?locale=${encodeURIComponent(locale())}`, { method: 'POST', body: blob, credentials: 'same-origin', signal: controller.signal });
      if (response.status === 503) {
        const { missing } = (await response.json()) as { missing: string[] };
        show({ kind: 'missing', missing });
        return;
      }
      if (!response.ok) { failed.current = blob; show({ kind: 'failed' }); return; }
      const { text: heard } = (await response.json()) as { text: string };
      if (heard.trim()) text.current(heard);
      else show({ kind: 'empty' });
    } catch {
      if (!controller.signal.aborted) { failed.current = blob; show({ kind: 'failed' }); }
    } finally {
      if (request.current === controller) request.current = null;
      move('idle');
    }
  };

  const start = async () => {
    if (phaseRef.current !== 'idle') return;
    move('starting');
    show(null);
    failed.current = null;
    wave.current = [];
    let stream: MediaStream;
    try {
      stream = await navigator.mediaDevices.getUserMedia({ audio: true });
    } catch {
      move('idle');
      show({ kind: 'denied' });
      return;
    }
    if (phaseNow() !== 'starting') { for (const track of stream.getTracks()) track.stop(); return; }
    const recorder = new MediaRecorder(stream);
    const chunks: Blob[] = [];
    const audio = new AudioContext();
    const analyser = audio.createAnalyser();
    analyser.fftSize = 1024;
    audio.createMediaStreamSource(stream).connect(analyser);
    const samples = new Float32Array(analyser.fftSize);
    const current: Recording = { recorder, stream, audio, frame: 0, limit: 0, cancelled: false };
    let peak = 0;
    let stepAt = performance.now();
    const measure = (time: number) => {
      analyser.getFloatTimeDomainData(samples);
      peak = Math.max(peak, waveHeight(loudness(samples)));
      if (time - stepAt >= WAVE_STEP_MS) {
        wave.current = pushSample(wave.current, peak, WAVE_HISTORY);
        peak = 0;
        stepAt = time;
      }
      current.frame = requestAnimationFrame(measure);
    };
    recorder.ondataavailable = (event) => { if (event.data.size) chunks.push(event.data); };
    recorder.onstop = () => {
      release(current);
      if (recording.current === current) recording.current = null;
      if (current.cancelled || !chunks.length) { move('idle'); return; }
      void transcribe(new Blob(chunks, { type: recorder.mimeType }));
    };
    recording.current = current;
    recorder.start();
    current.limit = window.setTimeout(() => recorder.stop(), MAX_DICTATION_MS);
    current.frame = requestAnimationFrame(measure);
    setStartedAt(Date.now());
    move('recording');
  };

  const stop = (cancelled = false) => {
    if (phaseRef.current === 'starting') { move('idle'); return; }
    if (phaseRef.current === 'transcribing') { if (cancelled) request.current?.abort(); return; }
    const current = recording.current;
    if (!current || current.recorder.state === 'inactive') return;
    current.cancelled = cancelled;
    current.recorder.stop();
  };
  const stopRef = useRef(stop);
  stopRef.current = stop;

  const retry = () => {
    const blob = failed.current;
    if (!blob || phaseRef.current !== 'idle') return;
    show(null);
    void transcribe(blob);
  };

  useEffect(() => {
    if (phase === 'idle') return;
    const cancelOnEscape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      event.stopPropagation();
      stopRef.current(true);
    };
    window.addEventListener('keydown', cancelOnEscape, true);
    return () => window.removeEventListener('keydown', cancelOnEscape, true);
  }, [phase]);

  useEffect(() => () => {
    window.clearTimeout(noteTimer.current);
    request.current?.abort();
    const current = recording.current;
    if (!current) return;
    current.cancelled = true;
    current.recorder.onstop = null;
    if (current.recorder.state !== 'inactive') current.recorder.stop();
    release(current);
    recording.current = null;
  }, []);

  return { phase, startedAt, note, wave, start, stop, retry, dismiss: () => show(null) };
}

export type DictationState = ReturnType<typeof useDictation>;

function Wave({ samples, live }: { samples: RefObject<number[]>; live: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const element = canvas.current;
    const context = element?.getContext('2d');
    if (!element || !context) return;
    let frame = 0;
    let drawn: number[] | null = null;
    const draw = () => {
      const { width, height } = element.getBoundingClientRect();
      const ratio = window.devicePixelRatio || 1;
      if (element.width !== Math.round(width * ratio) || element.height !== Math.round(height * ratio)) {
        element.width = Math.round(width * ratio);
        element.height = Math.round(height * ratio);
        drawn = null;
      }
      const history = samples.current;
      if (history !== drawn) {
        drawn = history;
        context.setTransform(ratio, 0, 0, ratio, 0, 0);
        context.clearRect(0, 0, width, height);
        context.fillStyle = getComputedStyle(element).color;
        const count = Math.floor((width + BAR_GAP) / (BAR + BAR_GAP));
        const shown = history.slice(-count);
        const scrolled = history.length > count;
        for (let index = 0; index < shown.length; index++) {
          const bar = Math.max(BAR, Math.round(shown[index] * height));
          context.globalAlpha = scrolled ? Math.min(1, (index + 1) / FADE_BARS) : 1;
          context.beginPath();
          context.roundRect(index * (BAR + BAR_GAP), (height - bar) / 2, BAR, bar, BAR / 2);
          context.fill();
        }
      }
      if (live) frame = requestAnimationFrame(draw);
    };
    draw();
    return () => cancelAnimationFrame(frame);
  }, [samples, live]);
  return <canvas ref={canvas} className="cp-dictation__wave" />;
}

export function Dictation({ dictation }: { dictation: DictationState }) {
  const words = t.composer.composer;
  const { phase, startedAt, wave, start, stop } = dictation;
  const [held, setHeld] = useState(false);
  const pressedAt = useRef<number | null>(null);
  const holdTimer = useRef(0);
  const byKeyboard = useRef(false);
  const confirm = useRef<HTMLButtonElement>(null);
  const now = useNow(phase === 'recording' ? 250 : 60_000);

  useEffect(() => {
    if (phase === 'recording' && byKeyboard.current) confirm.current?.focus({ preventScroll: true });
    if (phase === 'idle') { byKeyboard.current = false; setHeld(false); }
  }, [phase]);

  useEffect(() => () => window.clearTimeout(holdTimer.current), []);

  if (!supported()) return null;

  const press = (event: PointerEvent<HTMLButtonElement>) => {
    if (event.button !== 0) return;
    pressedAt.current = Date.now();
    holdTimer.current = window.setTimeout(() => { if (pressedAt.current !== null) setHeld(true); }, HOLD_MS);
    const lift = () => {
      window.removeEventListener('pointerup', lift);
      window.removeEventListener('pointercancel', lift);
      window.clearTimeout(holdTimer.current);
      if (pressedAt.current !== null && Date.now() - pressedAt.current > HOLD_MS) stop();
      pressedAt.current = null;
    };
    window.addEventListener('pointerup', lift);
    window.addEventListener('pointercancel', lift);
    void start();
  };

  if (phase === 'idle') {
    return (
      <div className="cp-dictation" data-phase={phase}>
        <Tooltip text={words.dictateHint}>
          <button
            type="button" className="cp-icon-button cp-dictation__button" aria-label={words.dictate} onPointerDown={press}
            onClick={(event) => { if (event.detail === 0) { byKeyboard.current = true; void start(); } }}
          >
            <MicIcon />
          </button>
        </Tooltip>
      </div>
    );
  }

  const transcribing = phase === 'transcribing';
  const elapsed = elapsedLabel(phase === 'recording' ? now - startedAt : 0);
  return (
    <div className="cp-dictation" data-phase={phase} data-held={held || undefined}>
      <div className="cp-dictation__capsule" role="group" aria-label={transcribing ? words.transcribing : words.dictating(elapsed)}>
        {held ? (
          <span className="cp-dictation__mic" aria-hidden="true"><MicIcon /></span>
        ) : (
          <Tooltip text={transcribing ? words.cancelTranscription : words.dictateCancel}>
            <button type="button" className="cp-icon-button cp-dictation__cancel" aria-label={transcribing ? words.cancelTranscription : words.dictateCancel} onClick={() => stop(true)}>
              <CloseIcon />
            </button>
          </Tooltip>
        )}
        {transcribing ? (
          <span className="cp-dictation__label" role="status">{words.transcribing}</span>
        ) : (
          <>
            <span className="cp-dictation__dot" aria-hidden="true" />
            <span className="cp-dictation__time" aria-hidden="true">{elapsed}</span>
          </>
        )}
        <span className="cp-dictation__track" aria-hidden="true"><Wave samples={wave} live={!transcribing} /></span>
        {transcribing ? null : held ? (
          <span className="cp-dictation__hint">{words.dictateRelease}</span>
        ) : (
          <Tooltip text={words.dictateStop}>
            <button ref={confirm} type="button" className="cp-dictation__confirm" aria-label={words.dictateStop} disabled={phase !== 'recording'} onClick={() => stop()}>
              <CheckIcon />
            </button>
          </Tooltip>
        )}
      </div>
    </div>
  );
}

export function DictationNote({ dictation }: { dictation: DictationState }) {
  const words = t.composer.composer;
  const { note, retry, dismiss } = dictation;
  const [copied, setCopied] = useState(false);
  if (!note) return null;
  const command = note.kind === 'missing' ? installCommand(note.missing) : '';
  const copy = () => { void navigator.clipboard?.writeText(command).then(() => setCopied(true)); };
  const view = {
    denied: { level: 'rising', icon: <MicOffIcon />, title: words.dictationDenied, detail: words.dictationDeniedHelp },
    failed: { level: 'high', icon: <FailedIcon />, title: words.dictationFailed, detail: '' },
    empty: { level: 'rising', icon: <MicIcon />, title: words.dictationEmpty, detail: words.dictationEmptyHelp },
    missing: { level: 'high', icon: <AlertIcon />, title: note.kind === 'missing' ? words.dictationUnavailable(note.missing) : '', detail: words.dictationOnMac },
  }[note.kind];
  return (
    <div className="cp-compact-hint cp-dictation-note" data-level={view.level} role="alert">
      {view.icon}
      <span title={command ? `${view.detail} ${command}` : view.detail || undefined}>
        <strong>{view.title}</strong>{command ? <code>{command}</code> : view.detail ? <span>{view.detail}</span> : null}
      </span>
      {note.kind === 'failed' && (
        <button type="button" className="cp-button" data-size="small" title={words.dictationKept} onClick={retry}><ResetIcon />{words.dictationRetry}</button>
      )}
      {note.kind === 'missing' && (
        <button type="button" className="cp-button" data-size="small" onClick={copy}>{copied ? <CheckIcon /> : <CopyIcon />}{copied ? words.dictationCopied : words.dictationCopy}</button>
      )}
      <Tooltip text={words.dictationHide}>
        <button type="button" className="cp-icon-button" aria-label={words.dictationHide} onClick={() => { setCopied(false); dismiss(); }}>
          <CloseIcon />
        </button>
      </Tooltip>
    </div>
  );
}
