import { useRef, useState, type CSSProperties } from 'react';
import { t } from '../i18n/index.ts';
import { formatSize } from '../lib/format.ts';
import { DownloadIcon, PauseIcon, PlayIcon } from './Icons.tsx';

const clock = (seconds: number) => {
  const whole = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(whole / 3600), minutes = Math.floor((whole % 3600) / 60), rest = String(whole % 60).padStart(2, '0');
  return hours ? `${hours}:${String(minutes).padStart(2, '0')}:${rest}` : `${minutes}:${rest}`;
};

/** A sound in a thread, played where it is: play and pause, where it is in it, and its download. One plays at a time. */
export function AudioPlayer({ src, download, title, size }: { src: string; download: string; title: string; size: number }) {
  const words = t.session.feed.files;
  const audio = useRef<HTMLAudioElement>(null);
  const [playing, setPlaying] = useState(false);
  const [time, setTime] = useState(0);
  const [duration, setDuration] = useState(0);
  const [failed, setFailed] = useState(false);

  const toggle = () => {
    const element = audio.current;
    if (!element) return;
    if (!element.paused) { element.pause(); return; }
    for (const other of document.querySelectorAll<HTMLAudioElement>('.cp-audio audio')) if (other !== element) other.pause();
    element.play().catch(() => setFailed(true));
  };

  return (
    <div className="cp-audio" data-failed={failed || undefined}>
      {/* biome-ignore lint/a11y/useMediaCaption: a sound sent in a thread has no captions to give */}
      <audio
        ref={audio} src={src} preload="metadata"
        onPlay={() => setPlaying(true)} onPause={() => setPlaying(false)} onEnded={() => setPlaying(false)} onError={() => setFailed(true)}
        onTimeUpdate={(event) => setTime(event.currentTarget.currentTime)}
        onLoadedMetadata={(event) => setDuration(Number.isFinite(event.currentTarget.duration) ? event.currentTarget.duration : 0)}
      />
      <button type="button" className="cp-icon-button cp-audio__play" disabled={failed} aria-label={playing ? words.pause : words.listen} title={playing ? words.pause : words.listen} onClick={toggle}>
        {playing ? <PauseIcon /> : <PlayIcon />}
      </button>
      <div className="cp-audio__body">
        <span className="cp-audio__title">{title}</span>
        <input
          type="range" className="cp-audio__seek" min={0} max={duration} step={0.1} value={Math.min(time, duration)} disabled={!duration} aria-label={words.seek}
          style={{ '--played': `${duration ? (Math.min(time, duration) / duration) * 100 : 0}%` } as CSSProperties}
          onChange={(event) => { const element = audio.current; if (element) { element.currentTime = Number(event.target.value); setTime(element.currentTime); } }}
        />
        <span className="cp-audio__time">{failed ? words.unplayable : `${clock(time)} / ${duration ? clock(duration) : '-'} · ${formatSize(size)}`}</span>
      </div>
      <a className="cp-icon-button" href={download} download={title} aria-label={words.download} title={words.download}><DownloadIcon /></a>
    </div>
  );
}
