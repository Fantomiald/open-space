import { memo, useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { type GeneratedPicture, providerName, TEXT_EXTENSIONS, type SentFile, type UploadedFile } from '../../shared/protocol.ts';
import { previewOf } from '../state/files.ts';
import { t } from '../i18n/index.ts';
import { permissionTitle } from '../state/labels.ts';
import { formatClock, formatDuration, formatSize } from '../lib/format.ts';
import { reducedMotion } from '../lib/motion.ts';
import { copyCodeOnClick } from './copyCode.ts';
import { copyWithLinks } from './copyLinks.ts';
import { useNow } from '../lib/useNow.ts';
import { AgentIcon, AlertIcon, ChevronDownIcon, CompactIcon, DownloadIcon, ExternalLinkIcon, FailedIcon, FileIcon, FileTextIcon, GlobeIcon, ImageIcon, MaximizeIcon, McpIcon, NewFileIcon, PauseIcon, PeerIcon, PencilIcon, PlanIcon, PlayIcon, QuestionIcon, ReadyIcon, RefreshIcon, RevealIcon, SearchIcon, SendIcon, StartingIcon, TerminalIcon, ToolIcon } from './Icons.tsx';
import { Viewer, type Viewed } from './Viewer.tsx';
import { Prose } from './Prose.tsx';
import { ActionBlock } from './ActionBlock.tsx';
import { DiffBlock } from './DiffBlock.tsx';
import { actionName, currentTurn, pageCopy, threadOf, turnPhase, turnWord, type Feed as FeedData, type FeedItem, type ThreadEntry, type ToolRun } from '../state/feed.ts';
import { canNow } from './useCan.ts';
import { AudioPlayer } from './AudioPlayer.tsx';
import { useSessions } from '../state/sessions.ts';
import { FeedSearch } from './FeedSearch.tsx';
import { BranchCardView, BranchNewsItem } from './BranchCard.tsx';
import { pageTitle } from './PagesView.tsx';
import { FeedSkeleton } from './Skeleton.tsx';

export type Subagent = FeedItem & { kind: 'subagent' };

export function AgentFace({ agent }: { agent: Subagent }) {
  return (
    <span className="cp-agent-face" data-status={agent.status}>
      <AgentIcon />
    </span>
  );
}

export function AgentTitle({ agent }: { agent: Subagent }) {
  if (!agent.task) return <span className="cp-feed__agent-name" data-alone="true" title={agent.name}>{agent.name}</span>;
  return <><span className="cp-feed__agent-name">{agent.name}</span><span className="cp-feed__agent-task">{agent.task}</span></>;
}

const ACTION_ICONS: Record<string, () => ReactNode> = {
  Read: FileTextIcon, Edit: PencilIcon, MultiEdit: PencilIcon, NotebookEdit: PencilIcon, Write: NewFileIcon, Bash: TerminalIcon, Grep: SearchIcon, Glob: RevealIcon,
  WebFetch: GlobeIcon, WebSearch: GlobeIcon, TodoWrite: PlanIcon, Task: AgentIcon, Agent: AgentIcon,
};

function actionResult(call: FeedItem & { kind: 'tool' }): ReactNode {
  const words = t.session.feed;
  if (call.ok === false) return <span className="cp-act__failed">{words.failed}</span>;
  if (call.ok === null) return null;
  if (call.diff) return <><span className="cp-act__added">+{call.diff.added}</span>{call.diff.removed > 0 && <span className="cp-act__removed">−{call.diff.removed}</span>}</>;
  if (call.output?.read) return words.lines(call.output.total);
  if ((call.tool === 'Grep' || call.tool === 'Glob') && call.output) return words.results(call.output.total);
  return null;
}

function ActionLine({ call }: { call: FeedItem & { kind: 'tool' } }) {
  const mcp = call.tool.startsWith('mcp__');
  const Shape = ACTION_ICONS[call.tool] ?? (mcp ? McpIcon : ToolIcon);
  const verb = actionVerb(call);
  const status = call.ok === null ? 'running' : call.ok ? 'done' : 'failed';
  return (
    <li className="cp-act" data-status={status}>
      <span className="cp-act__icon">{status === 'running' ? <StartingIcon /> : status === 'failed' ? <FailedIcon /> : <Shape />}</span>
      <span className="cp-act__verb">{verb}</span>
      {call.detail && <code className="cp-act__target">{call.detail}</code>}
      <span className="cp-act__result">{actionResult(call)}</span>
    </li>
  );
}

function actionVerb(call: FeedItem & { kind: 'tool' }): string {
  const verbs = t.session.feed.verbs;
  return call.tool === 'Write' && call.diff?.created ? verbs.created : verbs[call.tool] ?? actionName(call.tool);
}

function verbSummary(calls: readonly (FeedItem & { kind: 'tool' })[]): string {
  const counts = new Map<string, number>();
  for (const call of calls) counts.set(actionVerb(call), (counts.get(actionVerb(call)) ?? 0) + 1);
  return [...counts].sort((a, b) => b[1] - a[1]).map(([verb, count]) => (count > 1 ? `${verb} ×${count}` : verb)).join(', ');
}

function Tools({ run }: { run: ToolRun }) {
  const [open, setOpen] = useState(false);
  const words = t.session.feed;
  const only = run.tools.length === 1 ? run.tools[0] : undefined;
  if (only) return <li className="cp-feed__item" data-kind="tools"><ul className="cp-acts"><ActionLine call={only} /></ul></li>;
  const running = run.tools.findLast((tool) => tool.ok === null);
  const failed = run.tools.filter((tool) => tool.ok === false).length;
  const status = running ? 'running' : failed ? 'failed' : 'done';
  return (
    <li className="cp-feed__item" data-kind="tools">
      <button type="button" className="cp-act cp-act__run" data-status={status} aria-expanded={open} onClick={() => setOpen(!open)}>
        <span className="cp-act__icon">{running ? <StartingIcon /> : failed ? <FailedIcon /> : <ToolIcon />}</span>
        <span className="cp-act__verb">{words.actions(run.tools.length)}</span>
        {running
          ? <><span className="cp-act__summary">{actionVerb(running)}</span>{running.detail && <code className="cp-act__target">{running.detail}</code>}</>
          : <span className="cp-act__summary">{verbSummary(run.tools)}</span>}
        <span className="cp-act__result">{failed > 0 && <span className="cp-act__failed">{words.failures(failed)}</span>}<ChevronDownIcon /></span>
      </button>
      {open && <ul className="cp-acts cp-acts--open">{run.tools.map((tool) => <ActionLine key={tool.id} call={tool} />)}</ul>}
    </li>
  );
}

/** `speaker`: the session's name, shown on what its main agent says. `openAgent`: shows a sub-agent's own thread. */
/** A text file bigger than this is only offered for download: the viewer would choke on it. */
const MAX_READ_BYTES = 5_000_000;

/** A file a session sent: a picture or a text to open in large, any other file to download (its own name kept). */
export function SentFileView({ file, onView, caption }: { file: SentFile; onView: (image: Viewed) => void; caption: string }) {
  const words = t.session.feed.files;
  if (!file.stored) return <span className="cp-file" data-missing="true" title={words.missing}><FileCard name={file.title} meta={words.missing} icon={<FileIcon />} /></span>;
  const src = `/attachments/${file.stored}`;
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
function UploadedFileView({ file, onView }: { file: UploadedFile; onView: (viewed: Viewed) => void }) {
  const words = t.session.feed.files;
  const src = `/uploads/${file.id.split('/').map(encodeURIComponent).join('/')}`, download = `${src}?download`;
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
function ArtifactCard({ item, speaker, onView }: { item: FeedItem & { kind: 'artifact' }; speaker: string; onView: (viewed: Viewed) => void }) {
  const words = t.session.feed.artifact;
  const src = pageCopy(item);
  return (
    <li className="cp-feed__item" data-kind="artifact" data-named={item.author ? 'true' : undefined}>
      <span className="cp-feed__who">{item.author ?? speaker}</span>
      <div className="cp-artifact">
        {src && <PagePreview src={src} title={item.title} onOpen={() => onView({ src, alt: item.title, caption: item.title, kind: 'page', link: { href: item.url, label: t.session.feed.viewer.onClaude } })} />}
        <p className="cp-artifact__bar">
          <a className="cp-artifact__title" href={item.url} target="_blank" rel="noopener noreferrer" title={t.session.detail.openPage(pageTitle(item))}>{pageTitle(item)}</a>
          <a className="cp-icon-button" href={item.url} target="_blank" rel="noopener noreferrer" aria-label={words.onClaude} title={words.onClaude}><ExternalLinkIcon /></a>
        </p>
      </div>
    </li>
  );
}

/**
 * A video a session sent: its first frame with a play mark, a click plays it large; its name and a download button
 * under it. One the browser cannot play (a codec it lacks) is only offered for download.
 */
function SentVideo({ src, download, title, size, caption, onView }: { src: string; download: string; title: string; size: number; caption: string; onView: (viewed: Viewed) => void }) {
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

/** The time a message was written, when the settings show it (Preferences.timestamps). */
function Stamp({ at }: { at: number }) {
  const shown = useSessions((s) => s.preferences.timestamps);
  return shown ? <time className="cp-feed__time" dateTime={new Date(at).toISOString()}>{formatClock(at)}</time> : null;
}

/** One entry of the thread. Memoised: it follows the time format itself, which `formatClock` reads outside React. */
const Item = memo(function Item({ item, sessionId, speaker, openAgent, onView }: { item: ThreadEntry; sessionId: string; speaker: string; openAgent: (agentId: string) => void; onView: (image: Viewed) => void }) {
  useSessions((s) => s.preferences.timeFormat);
  const turnDuration = useSessions((s) => s.preferences.turnDuration);
  switch (item.kind) {
    case 'tools':
      return <Tools run={item} />;
    case 'diff':
      return item.call.diff ? <DiffBlock diff={item.call.diff} /> : null;
    case 'action':
      return <ActionBlock call={item.call} onView={onView} />;
    case 'user':
      return (
        <li className="cp-feed__item" data-kind="user">
          <span className="cp-feed__who">{t.session.feed.you}<Stamp at={item.at} /></span>
          {item.images.length > 0 && (
            <div className="cp-feed__images">
              {item.images.map((name) => (
                <button key={name} type="button" title={t.session.feed.imageTitle} onClick={() => onView({ src: `/attachments/${name}`, alt: t.session.feed.imageAlt, kind: 'image' })}>
                  <img src={`/attachments/${name}`} alt={t.session.feed.imageAlt} loading="lazy" />
                </button>
              ))}
            </div>
          )}
          {item.files.length > 0 && (
            <div className="cp-feed__files">
              {item.files.map((file) => <UploadedFileView key={file.id} file={file} onView={onView} />)}
            </div>
          )}
          {item.text && <Prose className="cp-feed__text" text={item.text} />}
        </li>
      );
    case 'assistant':
      return (
        <li className="cp-feed__item" data-kind="assistant" data-named={item.author ? 'true' : undefined}>
          <span className="cp-feed__who">{item.author ?? speaker}<Stamp at={item.at} /></span>
          <Prose className="cp-feed__text" text={item.text} />
        </li>
      );
    case 'subagent':
      return <SubagentLine item={item} openAgent={openAgent} />;
    case 'permission':
      return (
        <li className="cp-feed__item" data-kind="permission" data-status={item.status}>
          <div className="cp-act" data-status={item.status === 'pending' ? 'asking' : 'done'}>
            <span className="cp-act__icon">{item.question ? <QuestionIcon /> : <TerminalIcon />}</span>
            <span className="cp-act__verb">{item.author ? `${item.author} · ` : ''}{item.question ? t.session.feed.question : permissionTitle(item.tool)}</span>
            {item.detail && <code className="cp-act__target">{item.detail}</code>}
            <span className="cp-act__result cp-feed__flag">{(item.question ? t.session.feed.questionStatus : t.session.feed.permissionStatus)[item.status]}</span>
          </div>
        </li>
      );
    case 'peer':
      return <PeerMessage item={item} speaker={speaker} />;
    case 'turn':
      if (!item.ok && !item.stopped) return <li className="cp-feed__item" data-kind="turn" data-failed><FailedIcon />{turnLine(item)}</li>;
      return turnDuration ? <li className="cp-feed__item" data-kind="turn">{turnLine(item)}</li> : null;
    case 'notice':
      return <li className="cp-feed__item" data-kind="notice">{item.text}</li>;
    case 'branch':
      return <BranchNewsItem item={item} sessionId={sessionId} />;
    case 'files':
      if (item.generated) return <GeneratedPictures item={item} generated={item.generated} sessionId={sessionId} onView={onView} />;
      return (
        <li className="cp-feed__item" data-kind="files" data-named={item.author ? 'true' : undefined}>
          <span className="cp-feed__who">{item.author ?? speaker}</span>
          {item.caption && <p className="cp-feed__caption">{item.caption}</p>}
          <div className="cp-feed__files">{item.files.map((file) => <SentFileView key={`${file.title}:${file.stored ?? ''}`} file={file} caption={item.caption} onView={onView} />)}</div>
        </li>
      );
    case 'artifact':
      return <ArtifactCard item={item} speaker={speaker} onView={onView} />;
    case 'shell': {
      const words = t.session.feed.shell;
      const status = !item.done ? words.running : item.code === null ? (item.byUser ? words.stoppedByUser : words.stopped) : item.code === 0 ? formatDuration(item.ms) : words.exit(item.code);
      return (
        <li className="cp-feed__item" data-kind="shell" data-status={!item.done ? 'running' : item.code === 0 ? 'ok' : 'failed'}>
          <p className="cp-shell__command">
            <span className="cp-shell__prompt" aria-hidden="true">!</span><code>{item.command}</code><span className="cp-shell__status">{status}</span>
            {!item.done && canNow('stopShell') && (
              <button type="button" className="cp-icon-button cp-shell__stop" aria-label={words.stop} title={words.stop} onClick={() => useSessions.getState().send({ t: 'stopShell', sessionId, shellId: item.shellId })}><PauseIcon /></button>
            )}
          </p>
          {item.done && <pre className="cp-shell__output">{item.output || words.empty}</pre>}
          {item.done && <p className="cp-shell__note">{words.note}</p>}
        </li>
      );
    }
  }
});

function SubagentLine({ item, openAgent }: { item: Subagent; openAgent: (agentId: string) => void }) {
  const now = useNow(item.status === 'working' ? 1000 : 60_000);
  return (
    <li className="cp-feed__item" data-kind="subagent" data-status={item.status}>
      <div className="cp-act" data-status={item.status === 'working' ? 'running' : item.status === 'done' ? 'done' : 'failed'}>
        <span className="cp-act__icon">{item.status === 'working' ? <StartingIcon /> : item.status === 'done' ? <ReadyIcon /> : <FailedIcon />}</span>
        <button type="button" className="cp-feed__agent" onClick={() => openAgent(item.agentId)}>
          <AgentFace agent={item} />
          <AgentTitle agent={item} />
        </button>
        <span className="cp-act__result">{item.status === 'working' ? formatDuration(now - item.at) : t.session.feed.subagentStatus[item.status]}</span>
      </div>
      {item.image && item.status === 'working' && <PicturePlaceholder agent={item.name} />}
      {item.image && item.status === 'failed' && <PictureFailed reported={!!item.report} />}
      {item.report && (
        <details className="cp-fold">
          <summary className="cp-fold__summary">{t.session.feed.report}</summary>
          <Prose className="cp-feed__text" text={item.report} />
        </details>
      )}
    </li>
  );
}

function PicturePlaceholder({ agent }: { agent: string }) {
  const words = t.session.feed.image;
  return (
    <figure className="cp-picture" data-state="drawing" role="status">
      <figcaption className="cp-picture__caption"><ImageIcon />{words.placeholder}</figcaption>
      <span className="cp-sr-only">{words.drawing(agent)}</span>
      <span className="cp-picture__frame cp-skeleton" data-shape="picture" aria-hidden="true" />
    </figure>
  );
}

/** `reported`: the agent handed a report back; a run stopped by the user, or by a restart, has none. */
function PictureFailed({ reported }: { reported: boolean }) {
  const words = t.session.feed.image;
  return (
    <p className="cp-picture__failed" role="status">
      <AlertIcon />
      <span className="cp-picture__failed-text"><strong>{words.failed}</strong>{reported ? words.failedHint : words.stoppedHint}</span>
    </p>
  );
}

/** Pictures an agent made for the session (the generate_image tool): large, who made them and their size, then what to do with them. One an agent made in its own session has no prompt, nor a name that agent knows: no other version is asked of it from here. */
function GeneratedPictures({ item, generated, sessionId, onView }: { item: FeedItem & { kind: 'files' }; generated: GeneratedPicture; sessionId: string; onView: (image: Viewed) => void }) {
  const words = t.session.feed.image;
  const customName = useSessions((s) => s.preferences.customName);
  const by = words.by(providerName(generated.by, { customName }));
  return (
    <li className="cp-feed__item" data-kind="files" data-generated="true">
      {item.files.map((file) => {
        const src = file.stored ? `/attachments/${file.stored}` : null;
        const format = file.stored?.split('.').pop()?.toUpperCase();
        const meta = [generated.width && generated.height ? `${generated.width} × ${generated.height}` : null, format, formatSize(file.size)].filter(Boolean).join(' · ');
        const view = () => src && onView({ src, alt: generated.prompt || by, caption: by, kind: 'image', link: { href: `${src}?name=${encodeURIComponent(file.title)}`, label: words.download, download: file.title } });
        return (
          <figure className="cp-picture" key={`${file.title}:${file.stored ?? ''}`}>
            <figcaption className="cp-picture__caption"><ImageIcon /><span className="cp-picture__by">{by}</span><span className="cp-picture__meta">{meta}</span></figcaption>
            {src ? (
              <button type="button" className="cp-picture__frame" aria-label={words.expand} onClick={view}>
                <img src={src} alt={generated.prompt || by} loading="lazy" />
              </button>
            ) : <SentFileView file={file} caption={by} onView={onView} />}
            {src && (
              <span className="cp-picture__actions">
                <button type="button" className="cp-button" data-size="small" onClick={view}><MaximizeIcon />{words.expand}</button>
                <a className="cp-button" data-size="small" href={`${src}?name=${encodeURIComponent(file.title)}`} download={file.title}><DownloadIcon />{words.download}</a>
                {generated.prompt && <button type="button" className="cp-button" data-size="small" onClick={() => useSessions.getState().sendText(sessionId, words.againText(file.title))}><RefreshIcon />{words.again}</button>}
              </span>
            )}
          </figure>
        );
      })}
    </li>
  );
}

function PeerMessage({ item, speaker }: { item: FeedItem & { kind: 'peer' }; speaker: string }) {
  // a sub-agent telling how far it got: folded, the user unfolds it if they want to read it
  if (item.subagent) {
    return (
      <li className="cp-feed__item" data-kind="peer" data-subagent="true">
        <details className="cp-fold">
          <summary className="cp-fold__summary"><span className="cp-fold__label">{t.session.feed.subagentMessage(item.subagent.name)}</span><span className="cp-fold__preview">{item.text.split('\n')[0]}</span></summary>
          <Prose className="cp-feed__text" text={item.text} />
        </details>
      </li>
    );
  }
  return (
    <li className="cp-feed__item" data-kind="peer">
      <span className="cp-feed__peer">
        <PeerIcon />
        {item.from}<SendIcon /><span className="cp-feed__peer-to">{speaker}</span>
      </span>
      <Prose className="cp-feed__text" text={item.text} />
    </li>
  );
}

/**
 * A message being written that no longer fits above the bottom of the thread: its top is put back at the top, and the
 * thread stops following, so a long answer reads at the user's pace as it grows (going back down, or sending, follows
 * again). A short one, or the many short ones an agent writes between its actions, keeps the thread at the bottom.
 */
function draftOutgrew(thread: HTMLElement): boolean {
  const drafted = thread.querySelector<HTMLElement>('[data-draft="true"]');
  if (!drafted) return false;
  const above = thread.getBoundingClientRect().top - drafted.getBoundingClientRect().top;
  if (above <= 0) return false;
  thread.scrollTop -= above;
  return true;
}

/** this much of the thread hidden below, and the button to go down shows */
const BELOW_PX = 120;
/** What the pill counts as new while the user reads higher up: what was said or asked, not the tool calls. */
const UNREAD_KINDS: ReadonlySet<ThreadEntry['kind']> = new Set(['assistant', 'peer', 'permission', 'subagent', 'notice', 'files', 'artifact', 'branch']);

/** "Brewed for 10 s · done 22:53": how long the turn took and when it ended, like Claude Code's own line. */
function turnLine(item: FeedItem & { kind: 'turn' }) {
  const words = t.session.feed;
  const duration = formatDuration(item.ms);
  const time = formatClock(item.at);
  if (item.stopped) return words.turnStopped(duration, time);
  return item.ok ? words.turnDone(turnWord(item.startId, words.turnWords).done, duration, time) : words.turnFailed(duration, time);
}

/** The end of a working session's thread: its word of the turn, how long it has been at it, and what it is doing. */
function Working({ items, speaker, sessionId }: { items: readonly FeedItem[]; speaker: string; sessionId: string }) {
  const now = useNow(1000);
  const words = t.session.feed;
  const compacting = useSessions((s) => s.sessions[sessionId]?.compacting);
  if (compacting) {
    return (
      <li className="cp-feed__item" data-kind="typing">
        <span className="cp-feed__who">{speaker}</span>
        <span className="cp-feed__compacting"><CompactIcon />{words.compacting[compacting]}</span>
      </li>
    );
  }
  const turn = currentTurn(items);
  const phase = turnPhase(items);
  const doing = phase === 'thinking' ? words.phases.thinking : phase.tool;
  return (
    <li className="cp-feed__item" data-kind="typing">
      <span className="cp-feed__who">{speaker}</span>
      <span className="cp-feed__working">
        <span className="cp-feed__spinner" role="img" aria-label={words.thinking(speaker)}><StartingIcon /></span>
        {turn && <span className="cp-feed__working-text">{words.working(turnWord(turn.startId, words.turnWords).doing, formatDuration(now - turn.at), doing)}</span>}
      </span>
    </li>
  );
}

/**
 * The thread: the conversation (the user, the session's own agent, every question and permission, one line per
 * sub-agent), or one sub-agent's, with what it said and did (picked in SessionTabs). It sticks to the bottom while the user has not
 * scrolled up.
 */
/**
 * `working`: the session is at it, so its thread ends on a typing indicator until something arrives. `drafts`: the
 * messages still being written, by who writes them ("chef" or a sub-agent id), shown as they grow.
 */
export function Feed({ feed, sessionId, loading, speaker, working, drafts, agent, setAgent }: {
  feed: FeedData; sessionId: string; loading: boolean; speaker: string; working: boolean; drafts: Readonly<Record<string, string>>;
  agent: string | null; setAgent: (agentId: string | null) => void;
}) {
  // a picture, a page, a video or a text of the thread opened in large
  const [viewing, setViewing] = useState<Viewed | null>(null);
  const agents = useMemo(() => feed.items.filter((item): item is Subagent => item.kind === 'subagent'), [feed.items]);
  const shownAgent = agents.find((candidate) => candidate.agentId === agent);
  const detailed = useSessions((s) => s.preferences.detailedActions);
  const entries = useMemo(() => threadOf(feed.items, shownAgent ? shownAgent.agentId : null, detailed), [feed.items, shownAgent, detailed]);
  const scroller = useRef<HTMLDivElement>(null);
  const stuck = useRef(true);
  /** the user's last message, once the thread went down for it */
  const sentSeen = useRef<number | null>(null);
  const searching = useSessions((s) => s.searchOpen && s.selectedId === sessionId);
  const searchSeed = useSessions((s) => s.searchSeed);
  const draft = drafts[shownAgent ? shownAgent.agentId : 'chef'];
  // a message of the user's own brings the thread back down, like Claude Code
  const lastEntry = entries.at(-1);
  if (lastEntry?.kind === 'user' && lastEntry.id !== sentSeen.current) { sentSeen.current = lastEntry.id; stuck.current = true; }
  useEffect(() => {
    const el = scroller.current;
    if (el && stuck.current) el.scrollTop = el.scrollHeight;
  }, [entries.length, agent, working]);
  // scrolled up: how many entries the thread had then; what came since shows in a pill that brings the user down
  const [awayFrom, setAwayFrom] = useState<number | null>(null);
  const count = useRef(entries.length);
  count.current = entries.length;
  useEffect(() => { setAwayFrom(null); stuck.current = true; }, [agent]);
  // the thread has more below what is shown: a button brings the user down, with what came since when there is any
  const [below, setBelow] = useState(false);
  const measureBelow = useCallback((el: HTMLDivElement) => setBelow(el.scrollHeight - el.scrollTop - el.clientHeight > BELOW_PX), []);
  const unread = !below || awayFrom === null || stuck.current ? 0 : entries.slice(awayFrom).filter((entry) => UNREAD_KINDS.has(entry.kind)).length;
  // only the user's own scrolling counts: the thread's height changing (a message replacing its draft) scrolls it too
  const gesture = useRef(0);
  const onGesture = () => { gesture.current = Date.now(); };
  // the window resized (another view tiles the sessions differently), or an entry grew (a diff or an output under its
  // action): a thread at the bottom stays there, unless the user just unfolded something in it
  const list = useRef<HTMLUListElement>(null);
  const listShown = !loading && (entries.length > 0 || !!shownAgent);
  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const follow = () => {
      if (stuck.current) {
        el.scrollTop = el.scrollHeight;
        if (draftOutgrew(el)) { stuck.current = false; setAwayFrom(count.current + 1); }
      }
      measureBelow(el);
    };
    const box = new ResizeObserver(follow);
    box.observe(el);
    const content = new ResizeObserver(() => { if (Date.now() - gesture.current > 1000) follow(); });
    if (list.current) content.observe(list.current);
    return () => { box.disconnect(); content.disconnect(); };
  }, [listShown, measureBelow]);
  const onScroll = (el: HTMLDivElement) => {
    measureBelow(el);
    if (Date.now() - gesture.current > 1000) return;
    stuck.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
    if (stuck.current) setAwayFrom(null);
    else if (awayFrom === null) setAwayFrom(entries.length);
  };
  const toBottom = () => {
    stuck.current = true;
    setAwayFrom(null);
    const el = scroller.current;
    if (el) el.scrollTo({ top: el.scrollHeight, behavior: reducedMotion() ? 'auto' : 'smooth' });
  };
  return (
    <div className="cp-thread">
      {searching && <FeedSearch key={searchSeed} thread={scroller} version={entries} />}
      <div className="cp-feed" ref={scroller} onClick={(e) => copyCodeOnClick(e.target)} onCopy={copyWithLinks} onScroll={(e) => onScroll(e.currentTarget)} onWheel={onGesture} onTouchMove={onGesture} onKeyDown={onGesture} onPointerDown={onGesture} tabIndex={0} role="region" aria-label={t.session.feed.region}>
        {loading ? <FeedSkeleton label={t.session.feed.loading} /> : entries.length === 0 && !shownAgent ? <p className="cp-muted">{t.session.feed.empty}</p> : (
          <ul ref={list}>
            {shownAgent && (shownAgent.prompt || shownAgent.task).trim() && (
              <li className="cp-feed__item" data-kind="brief"><span className="cp-feed__who">{t.session.feed.mission}</span><p>{shownAgent.prompt || shownAgent.task}</p></li>
            )}
            {/* the last 300 entries, all of them while searching so nothing escapes the search */}
            {(searching ? entries : entries.slice(-300)).map((item) => <Item key={item.id} item={item} sessionId={sessionId} speaker={speaker} openAgent={setAgent} onView={setViewing} />)}
            {draft ? (
              <li className="cp-feed__item" data-kind="assistant" data-draft="true">
                <span className="cp-feed__who">{shownAgent ? shownAgent.name : speaker}</span>
                <Prose className="cp-feed__text" text={draft} />
              </li>
            ) : working && !shownAgent && <Working items={feed.items} speaker={speaker} sessionId={sessionId} />}
            {!shownAgent && !draft && <BranchCardView sessionId={sessionId} />}
            {shownAgent?.report && (
              <li className="cp-feed__item" data-kind="assistant" data-named="true">
                <span className="cp-feed__who">{t.session.feed.report}</span>
                <Prose className="cp-feed__text" text={shownAgent.report} />
              </li>
            )}
          </ul>
        )}
      </div>
      {viewing && <Viewer viewed={viewing} onClose={() => setViewing(null)} />}
      {unread > 0 ? (
        <button type="button" className="cp-thread__unread" onClick={toBottom}>
          {t.session.feed.unread(unread)}<ChevronDownIcon />
        </button>
      ) : below && (
        <button type="button" className="cp-thread__unread" data-bare="true" aria-label={t.session.feed.toBottom} title={t.session.feed.toBottom} onClick={toBottom}>
          <ChevronDownIcon />
        </button>
      )}
    </div>
  );
}
