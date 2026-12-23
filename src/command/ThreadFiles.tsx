import { useState, type ReactNode } from 'react';
import { TEXT_EXTENSIONS, type SentFile, type UploadedFile } from '../../shared/protocol.ts';
import type { PostPage } from '../../shared/teams.ts';
import { t } from '../i18n/index.ts';
import { formatSize } from '../lib/format.ts';
import { pageCopy } from '../state/feed.ts';
import { fileUrl } from '../state/machines.ts';
import { previewOf } from '../state/files.ts';
import { AudioPlayer } from './AudioPlayer.tsx';
import { DownloadIcon, ExternalLinkIcon, FileIcon, FileTextIcon, PlayIcon } from './Icons.tsx';
import { pageTitle } from './PagesView.tsx';
import { isVisual, ResultStrip } from './ResultCard.tsx';
import type { Viewed } from './Viewer.tsx';

type OnView = (viewed: Viewed) => void;

export function SentFiles({ files, caption, sessionId, onView }: { files: readonly SentFile[]; caption: string; sessionId: string; onView: OnView }) {
  if (files.length > 1 && files.every(isVisual)) return <div className="cp-result" data-plain="true"><ResultStrip files={files} labels={[]} sessionId={sessionId} onView={onView} /></div>;
  return <div className="cp-feed__files">{files.map((file) => <SentFileView key={`${file.title}:${file.stored ?? ''}`} file={file} caption={caption} sessionId={sessionId} onView={onView} />)}</div>;
}

export function UserFiles({ images, files, sessionId, onView }: { images: readonly string[]; files: readonly UploadedFile[]; sessionId: string; onView: OnView }) {
  const words = t.session.feed;
  return (
    <>
      {images.length > 0 && (
        <div className="cp-feed__images">
          {images.map((name) => {
            const src = fileUrl(sessionId, `/attachments/${name}`);
            return (
              <button key={name} type="button" title={words.imageTitle} onClick={() => onView({ src, alt: words.imageAlt, kind: 'image' })}>
                <img src={src} alt={words.imageAlt} loading="lazy" />
              </button>
            );
          })}
        </div>
      )}
      {files.length > 0 && <div className="cp-feed__files">{files.map((file) => <UploadedFileView key={file.id} file={file} sessionId={sessionId} onView={onView} />)}</div>}
    </>
  );
}

/** A text file bigger than this is only offered for download: the viewer would choke on it. */
const MAX_READ_BYTES = 5_000_000;

/** A file a session sent: a picture or a text to open in large, any other file to download (its own name kept). */
function SentFileView({ file, onView, caption, sessionId }: { file: SentFile; onView: OnView; caption: string; sessionId: string }) {
  const words = t.session.feed.files;
  if (!file.stored) return <span className="cp-file" data-missing="true" title={words.missing}><FileCard name={file.title} meta={words.missing} icon={<FileIcon />} /></span>;
  const src = fileUrl(sessionId, `/attachments/${file.stored}`);
  // older threads have no `video` mark: their stored name tells
  if (file.video || /\.(mp4|m4v|webm|mov)$/.test(file.stored)) return <SentVideo src={src} download={`${src}?name=${encodeURIComponent(file.title)}`} title={file.title} size={file.size} caption={caption} onView={onView} />;
  if (file.page) {
    const download = `${src}?name=${encodeURIComponent(file.title)}`;
    return (
      <div className="cp-artifact">
        <PagePreview src={src} title={file.title} onOpen={() => onView({ src, alt: file.title, caption: caption || file.title, kind: 'page', link: { href: download, label: words.download, download: file.title } })} />
        <p className="cp-artifact__bar">
          <span className="cp-artifact__title">{file.title}</span>
          <a className="cp-icon-button" href={download} download={file.title} aria-label={words.download} title={words.download}><DownloadIcon /></a>
        </p>
      </div>
    );
  }
  if (file.image) {
    return (
      <button type="button" className="cp-file__image" title={words.open} onClick={() => onView({ src, alt: file.title, caption: caption || file.title, kind: 'image' })}>
        <img src={src} alt={file.title} loading="lazy" />
      </button>
    );
  }
  if (previewOf(file.stored) === 'audio') return <AudioPlayer src={src} download={`${src}?name=${encodeURIComponent(file.title)}`} title={file.title} size={file.size} />;
  const extension = file.stored.split('.').pop() ?? '';
  if (TEXT_EXTENSIONS.has(extension) && file.size <= MAX_READ_BYTES) {
    const kind = extension === 'md' || extension === 'markdown' ? 'markdown' : 'text';
    const download = `${src}?name=${encodeURIComponent(file.title)}`;
    return (
      <button type="button" className="cp-file" title={words.read} onClick={() => onView({ src, alt: file.title, caption: caption || file.title, kind, link: { href: download, label: words.download, download: file.title } })}>
        <FileCard name={file.title} size={file.size} icon={<FileTextIcon />} />
      </button>
    );
  }
  return (
    <a className="cp-file" href={`${src}?name=${encodeURIComponent(file.title)}`} download={file.title} title={words.download}>
      <FileCard name={file.title} size={file.size} icon={<FileIcon />} download />
    </a>
  );
}

const FILE_TONES: Record<string, string> = {
  pdf: 'document', doc: 'document', docx: 'document', pages: 'document', key: 'document', ppt: 'document', pptx: 'document',
  csv: 'table', xls: 'table', xlsx: 'table', numbers: 'table', tsv: 'table', json: 'table', sql: 'table',
  zip: 'archive', gz: 'archive', tar: 'archive', rar: 'archive', '7z': 'archive', dmg: 'archive', pkg: 'archive', exe: 'archive', ipa: 'archive', apk: 'archive',
};

function FileCard({ name, size, meta, icon, download }: { name: string; size?: number; meta?: string; icon: ReactNode; download?: boolean }) {
  const extension = name.includes('.') ? name.split('.').pop()?.toUpperCase() : undefined;
  return (
    <>
      <span className="cp-file__icon" data-tone={FILE_TONES[extension?.toLowerCase() ?? '']} aria-hidden="true">{icon}</span>
      <span className="cp-file__body">
        <span className="cp-file__name" title={name}>{name}</span>
        <span className="cp-file__meta">{meta ?? [extension, size === undefined ? undefined : formatSize(size)].filter(Boolean).join(' · ')}</span>
      </span>
      {download && <span className="cp-file__action" aria-hidden="true"><DownloadIcon /></span>}
    </>
  );
}

/** A file the user sent with a message: a video with its first frame, a picture, a PDF, a sound or a text to open in large, any other file to download. */
function UploadedFileView({ file, sessionId, onView }: { file: UploadedFile; sessionId: string; onView: OnView }) {
  const words = t.session.feed.files;
  const src = fileUrl(sessionId, `/uploads/${file.id.split('/').map(encodeURIComponent).join('/')}`), download = `${src}?download`;
  const preview = previewOf(file.name);
  if (preview === 'video') return <SentVideo src={src} download={download} title={file.name} size={file.size} caption="" onView={onView} />;
  if (preview === 'audio') return <AudioPlayer src={src} download={download} title={file.name} size={file.size} />;
  if (preview === 'image') {
    return (
      <button type="button" className="cp-file__image" title={words.open} onClick={() => onView({ src, alt: file.name, caption: file.name, kind: 'image' })}>
        <img src={src} alt={file.name} loading="lazy" />
      </button>
    );
  }
  const extension = file.name.split('.').pop()?.toLowerCase() ?? '';
  const readable = TEXT_EXTENSIONS.has(extension) && file.size <= MAX_READ_BYTES;
  const kind = preview === 'pdf' ? 'pdf' : readable ? (extension === 'md' || extension === 'markdown' ? 'markdown' : 'text') : null;
  if (!kind) {
    return <a className="cp-file" href={download} download={file.name} title={words.download}><FileCard name={file.name} size={file.size} icon={<FileIcon />} download /></a>;
  }
  return (
    <button type="button" className="cp-file" title={words.open} onClick={() => onView({ src, alt: file.name, caption: file.name, kind, link: { href: download, label: words.download, download: file.name } })}>
      <FileCard name={file.name} size={file.size} icon={<FileTextIcon />} />
    </button>
  );
}

/** A live preview of a page (a sandboxed copy, laid out wide and scaled down): a click shows it large. */
function PagePreview({ src, title, onOpen }: { src: string; title: string; onOpen: () => void }) {
  const words = t.session.feed.artifact;
  return (
    <div className="cp-artifact__preview">
      <iframe src={src} title={title} sandbox="allow-scripts" loading="lazy" tabIndex={-1} />
      <button type="button" className="cp-artifact__open" aria-label={words.open(title)} title={words.enlarge} onClick={onOpen} />
    </div>
  );
}

/** A page a session published on claude.ai: its preview (claude.ai cannot be framed elsewhere), and its address there. */
export function PageCard({ page, sessionId, onView }: { page: PostPage; sessionId: string; onView: OnView }) {
  const words = t.session.feed.artifact;
  const src = pageCopy(page, sessionId);
  return (
    <div className="cp-artifact">
      {src && <PagePreview src={src} title={page.title} onOpen={() => onView({ src, alt: page.title, caption: page.title, kind: 'page', link: { href: page.url, label: t.session.feed.viewer.onClaude } })} />}
      <p className="cp-artifact__bar">
        <a className="cp-artifact__title" href={page.url} target="_blank" rel="noopener noreferrer" title={t.session.detail.openPage(pageTitle(page))}>{pageTitle(page)}</a>
        <a className="cp-icon-button" href={page.url} target="_blank" rel="noopener noreferrer" aria-label={words.onClaude} title={words.onClaude}><ExternalLinkIcon /></a>
      </p>
    </div>
  );
}

/**
 * A video a session sent: its first frame with a play mark, a click plays it large; its name and a download button
 * under it. One the browser cannot play (a codec it lacks) is only offered for download.
 */
function SentVideo({ src, download, title, size, caption, onView }: { src: string; download: string; title: string; size: number; caption: string; onView: OnView }) {
  const words = t.session.feed.files;
  const [playable, setPlayable] = useState(true);
  return (
    <div className="cp-video">
      {playable && (
        <button type="button" className="cp-video__open" title={words.play} onClick={() => onView({ src, alt: title, caption: caption || title, kind: 'video', link: { href: download, label: words.download, download: title } })}>
          {/* "#t=0.1": a first frame to show, rather than a black one */}
          <video src={`${src}#t=0.1`} preload="metadata" muted playsInline tabIndex={-1} onError={() => setPlayable(false)} />
          <span className="cp-video__play" aria-hidden="true"><PlayIcon /></span>
        </button>
      )}
      <p className="cp-artifact__bar">
        <span className="cp-artifact__title">{title}</span>
        <span className="cp-file__size">{formatSize(size)}</span>
        <a className="cp-icon-button" href={download} download={title} aria-label={words.download} title={words.download}><DownloadIcon /></a>
      </p>
    </div>
  );
}
