import { type CSSProperties, type RefObject, useCallback, useLayoutEffect, useRef, useState } from 'react';
import { signInCommand } from '../../shared/providers.ts';
import type { GeneratedPicture, ImageFailure, SentFile } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { formatSize } from '../lib/format.ts';
import { reducedMotion } from '../lib/motion.ts';
import type { DrawnPicture, PictureRun } from '../state/feed.ts';
import { agentName } from '../state/agent-name.ts';
import { fileUrl, machineOf } from '../state/machines.ts';
import { askedRatio, pictureRatio } from '../state/picture-ratio.ts';
import { useSessions } from '../state/sessions.ts';
import { AlertIcon, DownloadIcon, ImageIcon, MaximizeIcon, RefreshIcon, SettingsIcon, StopIcon } from './Icons.tsx';
import { PictureField } from './PictureField.tsx';
import { useCan, useCanSet } from './useCan.ts';
import type { Viewed } from './Viewer.tsx';

type OnView = (image: Viewed) => void;

const COLLAPSE_MS = 320;
const PROMPT_SHOWN = 160;

const ratioStyle = (ratio: number) => ({ '--ratio': ratio }) as CSSProperties;
const shortened = (prompt: string) => (prompt.length > PROMPT_SHOWN ? `${prompt.slice(0, PROMPT_SHOWN).trimEnd()}…` : prompt);

function useAgentName() {
  const agents = useSessions((s) => s.preferences.agents);
  return (by: GeneratedPicture['by']) => agentName(by, { agents });
}

export function PictureGallery({ runs, sessionId, openAgent, onView }: { runs: PictureRun[]; sessionId: string; openAgent: (agentId: string) => void; onView: OnView }) {
  const count = runs.reduce((total, run) => total + Math.max(1, run.image.pictures.length), 0);
  return (
    <li className="cp-feed__item" data-kind="files" data-generated="true">
      <div className="cp-pictures" data-many={count > 1 || undefined}>
        {runs.map((run) => <Run key={run.agentId} run={run} sessionId={sessionId} openAgent={openAgent} onView={onView} />)}
      </div>
    </li>
  );
}

export function SentPictures({ files, generated, sessionId, onView }: { files: SentFile[]; generated: GeneratedPicture; sessionId: string; onView: OnView }) {
  return (
    <li className="cp-feed__item" data-kind="files" data-generated="true">
      <div className="cp-pictures" data-many={files.length > 1 || undefined}>
        {files.map((file) => (
          <figure className="cp-picture" key={`${file.title}:${file.stored ?? ''}`} style={ratioStyle(pictureRatio(generated) ?? 1)}>
            <PictureCaption file={file} generated={generated} />
            <div className="cp-picture__frame"><PictureOpen picture={{ file, generated }} sessionId={sessionId} onView={onView} /></div>
            <PictureActions picture={{ file, generated }} sessionId={sessionId} onView={onView} />
          </figure>
        ))}
      </div>
    </li>
  );
}

function Run({ run, sessionId, openAgent, onView }: { run: PictureRun; sessionId: string; openAgent: (agentId: string) => void; onView: OnView }) {
  const [first, ...others] = run.image.pictures;
  const leftHeight = useRef(0);
  if (run.status !== 'working' && !first) return <PictureMissing run={run} leftHeight={leftHeight} sessionId={sessionId} openAgent={openAgent} />;
  return (
    <>
      <LivePicture run={run} picture={first} leftHeight={leftHeight} sessionId={sessionId} openAgent={openAgent} onView={onView} />
      {others.map((picture) => (
        <figure className="cp-picture" key={picture.file.stored ?? picture.file.title} style={ratioStyle(pictureRatio(picture.generated) ?? 1)}>
          <PictureCaption {...picture} />
          <div className="cp-picture__frame"><PictureOpen picture={picture} sessionId={sessionId} onView={onView} /></div>
          <PictureActions picture={picture} sessionId={sessionId} onView={onView} />
        </figure>
      ))}
    </>
  );
}

function LivePicture({ run, picture, leftHeight, sessionId, openAgent, onView }: { run: PictureRun; picture: DrawnPicture | undefined; leftHeight: RefObject<number>; sessionId: string; openAgent: (agentId: string) => void; onView: OnView }) {
  const words = t.session.feed.image;
  const nameOf = useAgentName();
  const [revealed, setRevealed] = useState(!!picture);
  const onRevealed = useCallback(() => setRevealed(true), []);
  const name = nameOf(run.image.by);
  const given = run.image.failures.at(-1);
  const figure = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    const shown = figure.current;
    return () => { leftHeight.current = shown?.offsetHeight ?? 0; };
  }, [leftHeight]);
  return (
    <figure ref={figure} className="cp-picture" data-state={!picture ? 'drawing' : revealed ? 'shown' : 'revealing'} style={ratioStyle((picture && pictureRatio(picture.generated)) ?? askedRatio(run.prompt))}>
      {picture ? <PictureCaption {...picture} /> : (
        <figcaption className="cp-picture__caption">
          <ImageIcon />
          <button type="button" className="cp-picture__by" title={words.details} onClick={() => openAgent(run.agentId)}><span role="status">{run.image.drawing ? words.drawing(name) : words.preparing(name)}</span></button>
          <span className="cp-picture__prompt" title={run.prompt}>{run.prompt}</span>
        </figcaption>
      )}
      <div className="cp-picture__frame">
        {picture && <PictureOpen picture={picture} sessionId={sessionId} onView={onView} />}
        {!revealed && <PictureField seed={run.id} drawing={run.image.drawing} picture={picture ? sourceOf(sessionId, picture.file) : null} onRevealed={onRevealed} />}
      </div>
      {picture
        ? <PictureActions picture={picture} sessionId={sessionId} onView={onView} />
        : (
          <span className="cp-picture__actions">
            <StopDrawing sessionId={sessionId} workerId={run.agentId} />
            {given && <span className="cp-picture__relay" title={given.reason}>{words.relay[given.cause](nameOf(given.by))}</span>}
          </span>
        )}
    </figure>
  );
}

function StopDrawing({ sessionId, workerId }: { sessionId: string; workerId: string }) {
  if (!useCan('stopWorker')) return null;
  return <button type="button" className="cp-button" data-size="small" title={t.session.feed.image.stopTitle} onClick={() => useSessions.getState().send({ t: 'stopWorker', sessionId, workerId })}><StopIcon />{t.session.feed.image.stop}</button>;
}

const sourceOf = (sessionId: string, file: SentFile) => (file.stored ? fileUrl(sessionId, `/attachments/${file.stored}`) : null);
const downloadOf = (sessionId: string, file: SentFile) => fileUrl(sessionId, `/attachments/${file.stored}?name=${encodeURIComponent(file.title)}`);

function PictureCaption({ file, generated }: DrawnPicture) {
  const by = t.session.feed.image.by(useAgentName()(generated.by));
  const format = file.stored?.split('.').pop()?.toUpperCase();
  const meta = [generated.width && generated.height ? `${generated.width} × ${generated.height}` : null, format, formatSize(file.size)].filter(Boolean).join(' · ');
  return <figcaption className="cp-picture__caption"><ImageIcon /><span className="cp-picture__by">{by}</span><span className="cp-picture__meta">{meta}</span></figcaption>;
}

function useOpenPicture({ file, generated }: DrawnPicture, sessionId: string, onView: OnView) {
  const words = t.session.feed.image;
  const by = words.by(useAgentName()(generated.by));
  const src = sourceOf(sessionId, file);
  const alt = generated.prompt || by;
  return { src, alt, open: () => { if (src) onView({ src, alt, caption: by, kind: 'image', link: { href: downloadOf(sessionId, file), label: words.download, download: file.title } }); } };
}

function PictureOpen({ picture, sessionId, onView }: { picture: DrawnPicture; sessionId: string; onView: OnView }) {
  const { src, alt, open } = useOpenPicture(picture, sessionId, onView);
  if (!src) return <span className="cp-picture__lost">{t.session.feed.image.lost}</span>;
  return <button type="button" className="cp-picture__open" aria-label={t.session.feed.image.expand} onClick={open}><img src={src} alt={alt} loading="lazy" /></button>;
}

function PictureActions({ picture, sessionId, onView }: { picture: DrawnPicture; sessionId: string; onView: OnView }) {
  const words = t.session.feed.image;
  const { src, open } = useOpenPicture(picture, sessionId, onView);
  const { file, generated } = picture;
  if (!src) return null;
  return (
    <span className="cp-picture__actions">
      <button type="button" className="cp-button" data-size="small" title={words.expand} aria-label={words.expand} onClick={open}><MaximizeIcon /><span className="cp-picture__label">{words.expand}</span></button>
      <a className="cp-button" data-size="small" title={words.download} aria-label={words.download} href={downloadOf(sessionId, file)} download={file.title}><DownloadIcon /><span className="cp-picture__label">{words.download}</span></a>
      {generated.prompt && <button type="button" className="cp-button" data-size="small" title={words.again} aria-label={words.again} onClick={() => useSessions.getState().sendText(sessionId, words.againText(file.title))}><RefreshIcon /></button>}
    </span>
  );
}

function adviceFor(failure: ImageFailure | undefined, name: string): string {
  const words = t.session.feed.image;
  if (!failure) return words.advice.stopped;
  if (failure.cause === 'signedOut') return words.advice.signedOut(signInCommand(failure.by), name);
  return words.advice[failure.cause];
}

function PictureMissing({ run, leftHeight, sessionId, openAgent }: { run: PictureRun; leftHeight: RefObject<number>; sessionId: string; openAgent: (agentId: string) => void }) {
  const words = t.session.feed.image;
  const nameOf = useAgentName();
  // the setting that picks who draws is this computer's: nothing to choose for a session of a machine
  const canChoose = useCanSet('imageAgent') && !machineOf(sessionId);
  const box = useRef<HTMLDivElement>(null);
  const failures = run.report ? run.image.failures : [];
  const last = failures.at(-1);
  const needsSetting = last?.cause === 'limit' || last?.cause === 'signedOut';
  useLayoutEffect(() => {
    const from = leftHeight.current;
    leftHeight.current = 0;
    if (!from || !box.current || reducedMotion()) return;
    box.current.animate([{ height: `${from}px` }, { height: `${box.current.offsetHeight}px` }], { duration: COLLAPSE_MS, easing: 'cubic-bezier(0.2, 0.7, 0.3, 1)' });
  }, [leftHeight]);
  return (
    <div className="cp-picture__missing" data-cause={last?.cause ?? 'stopped'} role="status" ref={box}>
      {last ? <AlertIcon /> : <StopIcon />}
      <div className="cp-picture__missing-text">
        <strong>{!last ? words.stopped : failures.length > 1 ? words.nobody : words.failed[last.cause](nameOf(last.by))}</strong>
        {failures.length > 1
          ? failures.map((failure) => <p key={failure.by} className="cp-picture__reason"><b>{nameOf(failure.by)}</b>{failure.cause === 'signedOut' ? words.notSignedIn : failure.reason}</p>)
          : last && last.cause !== 'signedOut' && <p className="cp-picture__reason">{last.reason}</p>}
        <p>{adviceFor(last, last ? nameOf(last.by) : '')}</p>
        <span className="cp-picture__actions">
          <button type="button" className="cp-button" data-size="small" onClick={() => useSessions.getState().sendText(sessionId, words.retryText(shortened(run.prompt)))}><RefreshIcon />{words.retry}</button>
          {needsSetting && canChoose && <button type="button" className="cp-button" data-size="small" onClick={() => useSessions.getState().openSettings(true, 'accounts', 'imageAgent')}><SettingsIcon />{words.choose}</button>}
          {last && <button type="button" className="cp-button" data-size="small" data-variant="quiet" onClick={() => openAgent(run.agentId)}>{words.details}</button>}
        </span>
      </div>
    </div>
  );
}
