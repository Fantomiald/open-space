import { type MouseEvent, type PointerEvent, type RefObject, useEffect, useRef, useState } from 'react';
import type { DictationProblem } from '../../shared/dictation.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { shortcut } from '../lib/platform.ts';
import { useNow } from '../lib/useNow.ts';
import { elapsedLabel, HOLD_MS } from '../state/dictation.ts';
import { cancelInstall, installModel, megabytes, useDictationModel } from '../state/dictation-model.ts';
import { AlertIcon, CheckIcon, CloseIcon, DownloadIcon, FailedIcon, MicIcon, MicOffIcon, ResetIcon, SendUpIcon } from './Icons.tsx';
import { useShortcutText } from './useShortcut.ts';
import { dictationSupported, type DictationState } from './useDictation.ts';

const BAR = 2;
const BAR_GAP = 2;
const FADE_BARS = 8;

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
  const { phase, startedAt, wave, sending, start, stop } = dictation;
  const [held, setHeld] = useState(false);
  const pressedAt = useRef<number | null>(null);
  const holdTimer = useRef(0);
  const keys = useShortcutText('dictate');
  const now = useNow(phase === 'recording' ? 250 : 60_000);

  useEffect(() => { if (phase === 'idle') setHeld(false); }, [phase]);
  useEffect(() => () => window.clearTimeout(holdTimer.current), []);

  if (!dictationSupported()) return null;

  const press = (event: PointerEvent<HTMLButtonElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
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
        <Tooltip text={words.dictateHint(keys)}>
          <button
            type="button" className="cp-icon-button cp-dictation__button" aria-label={words.dictate} onPointerDown={press} onMouseDown={(event) => event.preventDefault()}
            onClick={(event) => { if (event.detail === 0) void start(); }}
          >
            <MicIcon />
          </button>
        </Tooltip>
      </div>
    );
  }

  const transcribing = phase === 'transcribing';
  const elapsed = elapsedLabel(phase === 'recording' ? now - startedAt : 0);
  const keepFocus = (event: MouseEvent) => event.preventDefault();
  return (
    <div className="cp-dictation" data-phase={phase} data-held={held || undefined}>
      <div className="cp-dictation__capsule" role="group" aria-label={transcribing ? words.transcribing : words.dictating(elapsed)}>
        {held ? (
          <span className="cp-dictation__mic" aria-hidden="true"><MicIcon /></span>
        ) : (
          <Tooltip text={`${transcribing ? words.cancelTranscription : words.dictateCancel} esc`}>
            <button type="button" className="cp-icon-button cp-dictation__cancel" aria-label={transcribing ? words.cancelTranscription : words.dictateCancel} onMouseDown={keepFocus} onClick={() => stop('cancel')}>
              <CloseIcon />
            </button>
          </Tooltip>
        )}
        {transcribing ? (
          <span className="cp-dictation__label" role="status">{sending ? words.transcribingToSend : words.transcribing}</span>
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
          <>
            <Tooltip text={`${words.dictateSend} ${shortcut('↵')}`}>
              <button type="button" className="cp-icon-button cp-dictation__send" aria-label={words.dictateSend} disabled={phase !== 'recording'} onMouseDown={keepFocus} onClick={() => stop('send')}>
                <SendUpIcon />
              </button>
            </Tooltip>
            <Tooltip text={`${words.dictateStop} ↵`}>
              <button type="button" className="cp-dictation__confirm" aria-label={words.dictateStop} disabled={phase !== 'recording'} onMouseDown={keepFocus} onClick={() => stop()}>
                <CheckIcon />
              </button>
            </Tooltip>
          </>
        )}
      </div>
    </div>
  );
}

export function DictationNote({ dictation }: { dictation: DictationState }) {
  const words = t.composer.composer;
  const { note, retry, recover, dismiss } = dictation;
  if (!note) return null;
  if (note === 'model') return <ModelNote dictation={dictation} />;
  const view = {
    denied: { level: 'rising', icon: <MicOffIcon />, title: words.dictationDenied, detail: words.dictationDeniedHelp },
    absent: { level: 'rising', icon: <MicOffIcon />, title: words.dictationAbsent, detail: words.dictationAbsentHelp },
    failed: { level: 'high', icon: <FailedIcon />, title: words.dictationFailed, detail: '' },
    empty: { level: 'rising', icon: <MicIcon />, title: words.dictationEmpty, detail: words.dictationEmptyHelp },
    cancelled: { level: 'calm', icon: <MicOffIcon />, title: words.dictationCancelled, detail: '' },
  }[note];
  return (
    <div className="cp-compact-hint cp-dictation-note" data-level={view.level} role="alert">
      {view.icon}
      <span title={view.detail || undefined}><strong>{view.title}</strong>{view.detail && <span>{view.detail}</span>}</span>
      {note === 'failed' && <button type="button" className="cp-button" data-size="small" title={words.dictationKept} onClick={retry}><ResetIcon />{words.dictationRetry}</button>}
      {note === 'cancelled' && <button type="button" className="cp-button" data-size="small" onClick={recover}><ResetIcon />{words.dictationRecover}</button>}
      <HideNote onClick={dismiss} />
    </div>
  );
}

function HideNote({ onClick }: { onClick: () => void }) {
  const words = t.composer.composer;
  return (
    <Tooltip text={words.dictationHide}>
      <button type="button" className="cp-icon-button" aria-label={words.dictationHide} onClick={onClick}><CloseIcon /></button>
    </Tooltip>
  );
}

function ModelNote({ dictation: { start, dismiss } }: { dictation: DictationState }) {
  const words = t.composer.composer;
  const model = useDictationModel((s) => s.model);
  if (!model) return null;
  if (model.state === 'ready') {
    return (
      <div className="cp-compact-hint cp-dictation-note" data-level="ready" role="status">
        <CheckIcon />
        <span><strong>{words.modelReady}</strong></span>
        <button type="button" className="cp-button" data-size="small" onClick={() => void start()}><MicIcon />{words.dictate}</button>
        <HideNote onClick={dismiss} />
      </div>
    );
  }
  if (model.state === 'installing') {
    const share = Math.floor((model.received / model.total) * 100);
    return (
      <div className="cp-compact-hint cp-dictation-note" data-level="installing">
        <DownloadIcon />
        <span><strong>{words.modelInstalling}</strong><span className="cp-dictation-note__count">{words.modelProgress(megabytes(model.received), megabytes(model.total))}</span></span>
        {model.canInstall && <button type="button" className="cp-button" data-size="small" onClick={cancelInstall}>{words.modelCancel}</button>}
        <HideNote onClick={dismiss} />
        <progress className="cp-dictation-note__progress" value={model.received} max={model.total} aria-label={`${words.modelInstalling}, ${share} %`} />
      </div>
    );
  }
  const problems: Record<DictationProblem, string> = { network: words.modelNetwork, disk: words.modelDisk(megabytes(model.total)), damaged: words.modelDamaged, node: words.modelNodeHelp };
  const failed = model.problem === 'node' ? words.modelNode : words.modelFailed;
  return (
    <div className="cp-compact-hint cp-dictation-note" data-level={model.problem ? 'high' : 'install'} role={model.problem ? 'alert' : 'status'}>
      {model.problem ? <AlertIcon /> : <MicIcon />}
      <span>
        <strong>{model.problem ? failed : words.modelMissing}</strong>
        <span>{model.problem ? problems[model.problem] : model.canInstall ? words.modelHelp(megabytes(model.total)) : words.modelElsewhere}</span>
      </span>
      {model.canInstall && (
        <button type="button" className="cp-button" data-size="small" onClick={installModel}>
          {model.problem ? <ResetIcon /> : <DownloadIcon />}{model.problem ? words.dictationRetry : words.modelInstall}
        </button>
      )}
      <HideNote onClick={dismiss} />
    </div>
  );
}
