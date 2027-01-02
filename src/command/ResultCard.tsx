import { useState, type CSSProperties, type ReactNode } from 'react';
import type { CheckStatus, ResultCheck, ResultInfo, SentFile } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { pageCopy } from '../state/feed.ts';
import { fileUrl } from '../state/machines.ts';
import { AlertIcon, CheckIcon, ChevronDownIcon, FailedIcon, ImageIcon, MaximizeIcon, PendingIcon, PlayIcon, TerminalIcon } from './Icons.tsx';
import type { Viewed } from './Viewer.tsx';

type OnView = (viewed: Viewed) => void;

const CHECK_ICONS: Record<CheckStatus, () => ReactNode> = { passed: CheckIcon, failed: FailedIcon, stale: AlertIcon, unseen: PendingIcon };

export const isVisual = (file: SentFile) => !!file.stored && (file.image || !!file.video || !!file.page);

function viewedOf(sessionId: string, file: SentFile, label: string): Viewed {
  const stored = fileUrl(sessionId, `/attachments/${file.stored}`), download = `${stored}?name=${encodeURIComponent(file.title)}`;
  const link = { href: download, label: t.session.feed.files.download, download: file.title };
  const src = (file.page && pageCopy({ bundle: file.bundle ?? null, stored: file.stored }, sessionId)) || stored;
  return { src, alt: file.title, caption: label, kind: file.page ? 'page' : file.video ? 'video' : 'image', ...(file.image ? {} : { link }) };
}

export function ResultStrip({ files, labels, sessionId, onView }: { files: readonly SentFile[]; labels: readonly string[]; sessionId: string; onView: OnView }) {
  // their proportions, known as they load: two side by side are of one height
  const [ratios, setRatios] = useState<Record<number, number>>({});
  const labelOf = (index: number) => labels[index] || files[index].title;
  const shown = files.flatMap((file, index) => (isVisual(file) ? [{ file, label: labelOf(index) }] : []));
  const gallery = shown.map(({ file, label }) => viewedOf(sessionId, file, label));
  return (
    <ul className="cp-result__strip" data-fit={files.length < 3 ? files.length : undefined}>
      {files.map((file, index) => {
        const at = shown.findIndex((each) => each.file === file);
        return (
          <li key={`${labelOf(index)}:${file.stored ?? file.title}`} className="cp-result__item" style={ratios[at] ? { '--ratio': ratios[at] } as CSSProperties : undefined}>
            {at < 0 ? <span className="cp-result__lost">{t.session.feed.files.missing}</span> : (
              <button type="button" className="cp-result__open" aria-label={t.session.feed.artifact.open(labelOf(index))} onClick={() => onView({ ...gallery[at], gallery })}>
                <Thumb viewed={gallery[at]} onRatio={(ratio) => setRatios((known) => ({ ...known, [at]: ratio }))} />
              </button>
            )}
            <span className="cp-result__label" title={labelOf(index)}>{labelOf(index)}</span>
          </li>
        );
      })}
    </ul>
  );
}

function Thumb({ viewed, onRatio }: { viewed: Viewed; onRatio: (ratio: number) => void }) {
  const measure = (width: number, height: number) => { if (width && height) onRatio(width / height); };
  if (viewed.kind === 'page') return <span className="cp-result__page"><iframe src={viewed.src} title={viewed.caption} sandbox="allow-scripts" loading="lazy" tabIndex={-1} /></span>;
  if (viewed.kind === 'video') return <><video src={`${viewed.src}#t=0.1`} preload="metadata" muted playsInline tabIndex={-1} onLoadedMetadata={({ currentTarget: film }) => measure(film.videoWidth, film.videoHeight)} /><span className="cp-video__play" aria-hidden="true"><PlayIcon /></span></>;
  return <img src={viewed.src} alt="" loading="lazy" onLoad={({ currentTarget: image }) => measure(image.naturalWidth, image.naturalHeight)} />;
}

function Check({ check }: { check: ResultCheck }) {
  const words = t.session.feed.result;
  const [open, setOpen] = useState(false);
  const { output, status } = check;
  const Shape = CHECK_ICONS[status];
  const tests = output?.tests && status !== 'stale' ? words.tests(output.tests.passed, output.tests.failed) : words.status[status];
  const row = <><Shape />{check.label ? <span className="cp-result__check-name" title={check.command}>{check.label}</span> : <code title={check.command}>{check.command}</code>}{check.fixed && <span className="cp-result__fixed">{words.fixed}</span>}<span className="cp-result__note">{tests}</span></>;
  if (!output?.lines.length) return <li data-status={status}><div className="cp-result__check">{row}</div></li>;
  const hidden = output.total - output.lines.length - (output.end?.length ?? 0);
  const written = output.end ? [...output.lines, ...(hidden > 0 ? [`… ${words.more(hidden)}`] : []), ...output.end] : output.lines;
  return (
    <li data-status={status}>
      <button type="button" className="cp-result__check" aria-expanded={open} onClick={() => setOpen(!open)}>{row}<ChevronDownIcon /></button>
      {open && <pre className="cp-result__output"><span className="cp-result__command">{`$ ${check.command}\n`}</span>{written.join('\n')}</pre>}
    </li>
  );
}

export function ResultCard({ files, result, sessionId, version = 1, replaced, onView }: { files: readonly SentFile[]; result: ResultInfo; sessionId: string; version?: number; replaced?: boolean; onView: OnView }) {
  const words = t.session.feed.result;
  const [open, setOpen] = useState(false);
  const failed = result.checks.some((check) => check.status === 'failed');
  const Shape = files.length ? ImageIcon : failed ? FailedIcon : TerminalIcon;
  const heading = <><Shape /><span className="cp-result__title" title={result.title}>{result.title}</span>{(version > 1 || replaced) && <span className="cp-result__version">v{version}</span>}</>;
  if (replaced && !open) {
    return (
        <button type="button" className="cp-result cp-result__old" aria-expanded={false} onClick={() => setOpen(true)}>{heading}<span className="cp-result__note">{words.replaced}</span><ChevronDownIcon /></button>
    );
  }
  const first = files.findIndex(isVisual);
  const gallery = files.flatMap((file, index) => (isVisual(file) ? [viewedOf(sessionId, file, result.labels[index] || file.title)] : []));
  return (
      <section className="cp-result" data-text={!files.length || undefined} aria-label={result.title}>
        <header className="cp-result__head">
          {heading}
          {first >= 0 && <button type="button" className="cp-icon-button" aria-label={t.session.feed.files.open} title={t.session.feed.files.open} onClick={() => onView({ ...gallery[0], gallery })}><MaximizeIcon /></button>}
        </header>
        {files.length > 0 && <ResultStrip files={files} labels={result.labels} sessionId={sessionId} onView={onView} />}
        {result.checks.length > 0 && <ul className="cp-result__checks" aria-label={words.checks}>{result.checks.map((check) => <Check key={check.command} check={check} />)}</ul>}
      </section>
  );
}
