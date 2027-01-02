import { useEffect, useRef, useState, type CSSProperties } from 'react';
import { t } from '../i18n/index.ts';
import { previewOf } from '../state/files.ts';
import { codeBlock, csvTable } from '../state/reading.ts';
import { PROSE_ACTIONS } from './proseActions.ts';
import { ChevronLeftIcon, ChevronRightIcon, CloseIcon, DownloadIcon } from './Icons.tsx';
import { Prose } from './Prose.tsx';

/** What the viewer shows: a picture, a page, a video, or a text file (Markdown rendered, or as it is). */
export type ViewedKind = 'image' | 'page' | 'pdf' | 'video' | 'markdown' | 'text' | 'code' | 'table';

/** Something of the thread to show in large; `link`: where the original is, by default `src` itself. */
export interface Viewed { src: string; alt: string; kind: ViewedKind; caption?: string; link?: { href: string; label: string; download?: string }; /** what it is shown with, itself included: the arrows go through them */ gallery?: Viewed[] }

/**
 * A picture, a page, a video or a text of the thread in large, over the page, on the native <dialog> (Escape and the
 * focus come with it): a click beside it or on the cross at its corner closes it; the original opens in a tab of its own (a published
 * page: on claude.ai, where it is the real one) or is downloaded.
 */
export function Viewer({ viewed: opened, onClose }: { viewed: Viewed; onClose: () => void }) {
  const gallery = opened.gallery ?? [];
  const [at, setAt] = useState(() => Math.max(0, gallery.findIndex((each) => each.src === opened.src && each.caption === opened.caption)));
  const viewed = gallery[at] ?? opened;
  const overlays = useSameShape(gallery);
  const [overlaid, setOverlaid] = useState(false);
  const step = (by: number) => setAt((current) => Math.min(gallery.length - 1, Math.max(0, current + by)));
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const element = dialog.current;
    if (element && !element.open) element.showModal();
    return () => element?.close();
  }, []);
  // Escape pressed in a page shown here stays in its frame: the page passes it on (ESCAPE_RELAY in server/src/web/http/)
  useEffect(() => {
    const onMessage = (event: MessageEvent) => {
      if (event.data === 'open-space:escape' && event.source === dialog.current?.querySelector('iframe')?.contentWindow) onClose();
    };
    window.addEventListener('message', onMessage);
    return () => window.removeEventListener('message', onMessage);
  }, [onClose]);
  const words = t.session.feed.viewer;
  return (
    <dialog ref={dialog} className="cp-viewer" aria-label={viewed.caption || viewed.alt} onClose={onClose} onClick={(e) => { if (e.target === dialog.current) onClose(); }} onKeyDown={(e) => { if (gallery.length > 1 && !overlaid && viewed.kind !== 'video' && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) { e.preventDefault(); step(e.key === 'ArrowLeft' ? -1 : 1); } }}>
      <figure className="cp-viewer__figure" data-kind={viewed.kind}>
        <div className="cp-viewer__stage">
          {overlaid ? <Overlay under={gallery[0]} over={gallery[1]} /> : <Shown viewed={viewed} />}
          <button type="button" className="cp-icon-button cp-viewer__close" aria-label={words.close} title={words.close} onClick={onClose} autoFocus><CloseIcon /></button>
          {!overlaid && gallery.length > 1 && at > 0 && <button type="button" className="cp-icon-button cp-viewer__step" data-to="previous" aria-label={words.previous} title={words.previous} onClick={() => step(-1)}><ChevronLeftIcon /></button>}
          {!overlaid && gallery.length > 1 && at < gallery.length - 1 && <button type="button" className="cp-icon-button cp-viewer__step" data-to="next" aria-label={words.next} title={words.next} onClick={() => step(1)}><ChevronRightIcon /></button>}
        </div>
        <figcaption className="cp-viewer__bar">
          <span className="cp-viewer__caption">{overlaid ? words.overlaySlide(gallery[0].caption ?? '', gallery[1].caption ?? '') : viewed.caption}</span>
          {overlays && <button type="button" className="cp-button" aria-pressed={overlaid} onClick={() => setOverlaid(!overlaid)}>{words.overlay}</button>}
          {!overlaid && gallery.length > 1 && <span className="cp-viewer__count">{at + 1} / {gallery.length}</span>}
          {(viewed.kind === 'image' || viewed.kind === 'video') && (
            <a className="cp-icon-button" href={viewed.src} download={savedName(viewed)} aria-label={t.session.feed.files.download} title={t.session.feed.files.download}><DownloadIcon /></a>
          )}
          <a className="cp-button" data-variant="quiet" href={viewed.link?.href ?? viewed.src} download={viewed.link?.download} target="_blank" rel="noopener noreferrer">{viewed.link?.label ?? words.original}</a>
        </figcaption>
      </figure>
    </dialog>
  );
}

/** Whether the gallery is two pictures of the same proportions, which can be laid one over the other. */
function useSameShape(gallery: readonly Viewed[]): boolean {
  const [same, setSame] = useState(false);
  const sources = gallery.length === 2 && gallery.every((each) => each.kind === 'image') ? gallery.map((each) => each.src).join(' ') : '';
  useEffect(() => {
    setSame(false);
    if (!sources) return;
    let gone = false;
    const ratios = sources.split(' ').map(async (src) => {
      const image = new Image();
      image.src = src;
      await image.decode();
      return image.naturalWidth / image.naturalHeight;
    });
    Promise.all(ratios).then(([first, second]) => { if (!gone) setSame(Math.abs(first / second - 1) < SAME_RATIO); }, () => undefined);
    return () => { gone = true; };
  }, [sources]);
  return same;
}

const SAME_RATIO = 0.02;

function Overlay({ under, over }: { under: Viewed; over: Viewed }) {
  const [at, setAt] = useState(50);
  return (
    <div className="cp-viewer__overlay" style={{ '--overlay-at': `${at}%` } as CSSProperties}>
      <img src={under.src} alt={under.alt} draggable={false} />
      <img src={over.src} alt={over.alt} draggable={false} />
      <input type="range" min={0} max={100} value={at} aria-label={t.session.feed.viewer.overlaySlide(under.caption ?? '', over.caption ?? '')} onChange={(e) => setAt(Number(e.target.value))} />
    </div>
  );
}

/** The file's title when it has an extension ("cover.png"), else the stored name (a pasted screenshot's alt is just "Image"). */
const savedName = (viewed: Viewed) => (/\.\w+$/.test(viewed.alt) ? viewed.alt : viewed.src.split('/').pop()?.split('?')[0]);

function Shown({ viewed }: { viewed: Viewed }) {
  switch (viewed.kind) {
    case 'page': return <iframe src={viewed.src} title={viewed.alt} sandbox="allow-scripts allow-popups allow-popups-to-escape-sandbox allow-forms" />;
    // Chromium's own PDF viewer, which a sandboxed frame would refuse
    case 'pdf': return <iframe src={viewed.src} title={viewed.alt} />;
    case 'video': return <Film key={viewed.src} viewed={viewed} />;
    case 'markdown': case 'text': case 'code': case 'table': return <TextFile src={viewed.src} name={viewed.alt} kind={viewed.kind} />;
    case 'image': return <ZoomableImage key={viewed.src} src={viewed.src} alt={viewed.alt} />;
  }
}

function Film({ viewed }: { viewed: Viewed }) {
  const [playable, setPlayable] = useState(true);
  const words = t.session.feed;
  if (!playable) return <div className="cp-viewer__text"><p className="cp-muted">{previewOf(viewed.alt) === 'audio' ? words.files.unplayable : words.viewer.noVideo}</p></div>;
  // biome-ignore lint/a11y/useMediaCaption: a video Claude made has no captions to give
  return <video src={viewed.src} controls autoPlay playsInline onError={() => setPlayable(false)} />;
}

const MAX_SCALE = 8;
const CLICK_SCALE = 2.5;
/** how far the pointer may move, in px, for a press to still be a click rather than a drag */
const CLICK_SLOP = 4;

/**
 * A picture that zooms where the pointer is, like any image viewer: the wheel or a trackpad pinch zooms in and out,
 * a drag moves it once zoomed, a click goes from fit to zoomed and back.
 */
function ZoomableImage({ src, alt }: { src: string; alt: string }) {
  const image = useRef<HTMLImageElement>(null);
  const [view, setView] = useState<ImageView>({ scale: 1, x: 0, y: 0 });
  const [drag, setDrag] = useState<{ pointerX: number; pointerY: number; x: number; y: number; moved: boolean } | null>(null);

  const zoomAt = (pointerX: number, pointerY: number, scale: (current: number) => number) =>
    setView((current) => zoomedView(current, image.current?.getBoundingClientRect(), pointerX, pointerY, scale(current.scale)));

  // React's wheel listener is passive, so it could not stop the page from scrolling
  useEffect(() => {
    const element = image.current;
    if (!element) return;
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      // a pinch comes as a wheel with ctrlKey and small steps
      const speed = event.ctrlKey ? 0.01 : 0.002;
      setView((current) => zoomedView(current, element.getBoundingClientRect(), event.clientX, event.clientY, current.scale * Math.exp(-event.deltaY * speed)));
    };
    element.addEventListener('wheel', onWheel, { passive: false });
    return () => element.removeEventListener('wheel', onWheel);
  }, []);

  const zoomed = view.scale > 1;
  return (
    <img
      ref={image}
      src={src}
      alt={alt}
      className="cp-viewer__zoomable"
      data-zoomed={zoomed}
      data-dragging={drag?.moved === true}
      draggable={false}
      style={{ '--view-x': `${view.x}px`, '--view-y': `${view.y}px`, '--view-scale': view.scale } as CSSProperties}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        setDrag({ pointerX: e.clientX, pointerY: e.clientY, x: view.x, y: view.y, moved: false });
      }}
      onPointerMove={(e) => {
        if (!drag) return;
        const moved = drag.moved || Math.hypot(e.clientX - drag.pointerX, e.clientY - drag.pointerY) > CLICK_SLOP;
        if (moved !== drag.moved) setDrag({ ...drag, moved });
        if (moved && zoomed) setView((current) => ({ ...current, x: drag.x + e.clientX - drag.pointerX, y: drag.y + e.clientY - drag.pointerY }));
      }}
      onPointerUp={(e) => {
        if (drag && !drag.moved) zoomAt(e.clientX, e.clientY, (scale) => (scale > 1 ? 1 : CLICK_SCALE));
        setDrag(null);
      }}
      onPointerCancel={() => setDrag(null)}
    />
  );
}

type ImageView = { scale: number; x: number; y: number };

/** The view at `scale` that keeps the image point under the pointer where it is; the transform's origin is the image's top left corner. */
function zoomedView(current: ImageView, rect: DOMRect | undefined, pointerX: number, pointerY: number, scale: number): ImageView {
  const next = Math.min(MAX_SCALE, Math.max(1, scale));
  if (!rect || next === 1) return { scale: 1, x: 0, y: 0 };
  const imageX = (pointerX - rect.left) / current.scale;
  const imageY = (pointerY - rect.top) / current.scale;
  return { scale: next, x: current.x + pointerX - imageX * next - rect.left, y: current.y + pointerY - imageY * next - rect.top };
}

type Read = { status: 'loading' } | { status: 'read'; text: string } | { status: 'failed' };

/** A text file of a conversation, fetched and shown in a sheet that scrolls; Markdown, a code and a table go through Prose (escaped). */
function TextFile({ src, name, kind }: { src: string; name: string; kind: 'markdown' | 'text' | 'code' | 'table' }) {
  const [read, setRead] = useState<Read>({ status: 'loading' });
  useEffect(() => {
    let current = true;
    fetch(src)
      .then((response) => (response.ok ? response.text() : Promise.reject(new Error(String(response.status)))))
      .then((text) => { if (current) setRead({ status: 'read', text }); }, () => { if (current) setRead({ status: 'failed' }); });
    return () => { current = false; };
  }, [src]);
  const words = t.session.feed.viewer;
  if (read.status !== 'read') return <div className="cp-viewer__text"><p className="cp-muted">{read.status === 'loading' ? words.loading : words.unreadable}</p></div>;
  // too long to be drawn: as it is written
  const drawn = kind === 'markdown' ? read.text : kind === 'code' ? codeBlock(name, read.text) : kind === 'table' ? csvTable(read.text) : null;
  return drawn !== null
    ? <div className="cp-viewer__text" {...PROSE_ACTIONS}><Prose className="cp-viewer__prose" text={drawn} /></div>
    : <pre className="cp-viewer__text" data-plain="true">{read.text}</pre>;
}
