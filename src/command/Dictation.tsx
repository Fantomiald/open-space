import { type PointerEvent, useEffect, useRef, useState } from 'react';
import { Tooltip } from '../design/Tooltip.tsx';
import { locale, t } from '../i18n/index.ts';
import { useNow } from '../lib/useNow.ts';
import { DICTATION_LEVELS, elapsedLabel, HOLD_MS, levelOf, loudness, MAX_DICTATION_MS } from '../state/dictation.ts';
import { MicIcon, StartingIcon, FailedIcon } from './Icons.tsx';

type Phase = 'idle' | 'starting' | 'recording' | 'transcribing';

interface Recording {
  recorder: MediaRecorder;
  stream: MediaStream;
  audio: AudioContext;
  frame: number;
  limit: number;
  cancelled: boolean;
}

const NOTE_MS = 4000;
const BARS = Array.from({ length: DICTATION_LEVELS }, (_, index) => index + 1);

function release(current: Recording) {
  cancelAnimationFrame(current.frame);
  window.clearTimeout(current.limit);
  for (const track of current.stream.getTracks()) track.stop();
  void current.audio.close();
}
const supported = () => typeof window !== 'undefined' && !!navigator.mediaDevices?.getUserMedia && typeof MediaRecorder !== 'undefined';

function useDictation(onText: (text: string) => void) {
  const words = t.composer.composer;
  const [phase, setPhase] = useState<Phase>('idle');
  const [level, setLevel] = useState(0);
  const [startedAt, setStartedAt] = useState(0);
  const [note, setNote] = useState<{ text: string; detail?: string } | null>(null);
  const recording = useRef<Recording | null>(null);
  const phaseRef = useRef<Phase>('idle');
  const noteTimer = useRef(0);
  const text = useRef(onText);
  text.current = onText;

  const move = (next: Phase) => { phaseRef.current = next; setPhase(next); };
  const say = (text: string, detail?: string) => {
    window.clearTimeout(noteTimer.current);
    setNote({ text, detail });
    noteTimer.current = window.setTimeout(() => setNote(null), NOTE_MS);
  };

  const phaseNow = () => phaseRef.current;

  const transcribe = async (blob: Blob) => {
    move('transcribing');
    try {
      const response = await fetch(`/transcribe?locale=${encodeURIComponent(locale())}`, { method: 'POST', body: blob, credentials: 'same-origin' });
      if (response.status === 503) {
        const { missing } = (await response.json()) as { missing: string[] };
        say(words.dictationUnavailable(missing), words.dictationInstall(missing));
        return;
      }
      if (!response.ok) { say(words.dictationFailed); return; }
      const { text: heard } = (await response.json()) as { text: string };
      if (heard.trim()) text.current(heard);
      else say(words.dictationEmpty);
    } catch {
      say(words.dictationFailed);
    } finally {
      move('idle');
    }
  };

  const start = async () => {
    if (phaseRef.current !== 'idle') return;
    move('starting');
    setNote(null);
    let stream: MediaStream;
    try {
      stream = await navigator.mediaDevices.getUserMedia({ audio: true });
    } catch {
      move('idle');
      say(words.dictationDenied);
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
    const measure = () => {
      analyser.getFloatTimeDomainData(samples);
      setLevel(levelOf(loudness(samples)));
      current.frame = requestAnimationFrame(measure);
    };
    recorder.ondataavailable = (event) => { if (event.data.size) chunks.push(event.data); };
    recorder.onstop = () => {
      release(current);
      if (recording.current === current) recording.current = null;
      setLevel(0);
      if (current.cancelled || !chunks.length) { move('idle'); return; }
      void transcribe(new Blob(chunks, { type: recorder.mimeType }));
    };
    recording.current = current;
    recorder.start();
    current.limit = window.setTimeout(() => recorder.stop(), MAX_DICTATION_MS);
    measure();
    setStartedAt(Date.now());
    move('recording');
  };

  const stopRef = useRef<(cancelled?: boolean) => void>(() => {});
  const stop = (cancelled = false) => {
    if (phaseRef.current === 'starting') { move('idle'); return; }
    const current = recording.current;
    if (!current || current.recorder.state === 'inactive') return;
    current.cancelled = cancelled;
    current.recorder.stop();
  };

  stopRef.current = stop;

  useEffect(() => {
    if (phase !== 'recording') return;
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
    const current = recording.current;
    if (!current) return;
    current.cancelled = true;
    current.recorder.onstop = null;
    if (current.recorder.state !== 'inactive') current.recorder.stop();
    release(current);
    recording.current = null;
  }, []);

  return { phase, level, startedAt, note, start, stop };
}

export function Dictation({ onText }: { onText: (text: string) => void }) {
  const words = t.composer.composer;
  const { phase, level, startedAt, note, start, stop } = useDictation(onText);
  const pressedAt = useRef<number | null>(null);
  const now = useNow(phase === 'recording' ? 250 : 60_000);
  if (!supported()) return null;

  const recording = phase === 'recording' || phase === 'starting';
  const press = (event: PointerEvent<HTMLButtonElement>) => {
    if (event.button !== 0) return;
    if (recording) { stop(); return; }
    pressedAt.current = Date.now();
    void start();
  };
  const lift = () => {
    if (pressedAt.current !== null && Date.now() - pressedAt.current > HOLD_MS) stop();
    pressedAt.current = null;
  };
  const elapsed = elapsedLabel(phase === 'recording' ? now - startedAt : 0);
  const label = phase === 'transcribing' ? words.transcribing : recording ? words.dictateStop : words.dictate;

  return (
    <div className="cp-dictation" data-phase={phase}>
      <Tooltip text={recording ? words.dictateStop : words.dictateHint}>
        <button
          type="button" className="cp-icon-button cp-dictation__button" aria-label={label} aria-pressed={recording}
          disabled={phase === 'transcribing'} onPointerDown={press} onPointerUp={lift}
          onClick={(event) => { if (event.detail === 0) { if (recording) stop(); else void start(); } }}
        >
          {phase === 'transcribing' ? <StartingIcon /> : <MicIcon />}
        </button>
      </Tooltip>
      {phase === 'recording' && (
        <span className="cp-dictation__live" role="status" aria-label={words.dictating(elapsed)}>
          <span className="cp-dictation__level" data-level={level} aria-hidden="true">
            {BARS.map((bar) => <span key={bar} />)}
          </span>
          <span className="cp-dictation__time" aria-hidden="true">{elapsed}</span>
        </span>
      )}
      {note && <span className="cp-dictation__note" role="alert" title={note.detail ?? note.text}><FailedIcon /><span>{note.text}</span>{note.detail ? <span className="cp-sr-only">{note.detail}</span> : null}</span>}
    </div>
  );
}
