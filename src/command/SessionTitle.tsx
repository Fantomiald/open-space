import { useLayoutEffect, useRef, useState, type CSSProperties } from 'react';
import type { SessionInfo } from '../../shared/protocol.ts';

function wordsOf(text: string) {
  let at = 0;
  let order = 0;
  return text.split(' ').map((word) => {
    const piece = { word, at, order };
    at += word.length + 1;
    order += 1;
    return piece;
  });
}

export function SessionTitle({ session, className }: { session: Pick<SessionInfo, 'name' | 'title'>; className: string }) {
  const text = session.title || session.name;
  const shownFirst = useRef(text);
  const changed = text !== shownFirst.current;
  const box = useRef<HTMLSpanElement>(null);
  const track = useRef<HTMLSpanElement>(null);
  const [shift, setShift] = useState(0);
  const [, settle] = useState(0);
  useLayoutEffect(() => {
    const outer = box.current;
    const inner = track.current;
    if (!outer || !inner) return;
    const measure = () => setShift(Math.max(0, Math.ceil(inner.scrollWidth - outer.clientWidth)));
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(outer);
    observer.observe(inner);
    return () => observer.disconnect();
  }, []);
  const style = shift ? ({ '--shift': `${-shift}px`, '--scroll': `${Math.round(Math.max(600, shift * 22) / 0.35)}ms` } as CSSProperties) : undefined;
  return (
    <span ref={box} className={`${className} cp-title`} data-overflow={shift > 0 || undefined} style={style} title={session.title ? session.name : undefined}>
      <span ref={track} className="cp-title__track">
        {changed ? (
          <span key={text} className="cp-title-reveal" onAnimationEnd={(event) => { if (event.target !== event.currentTarget.lastElementChild) return; shownFirst.current = text; settle((count) => count + 1); }}>
            {wordsOf(text).map((piece) => <span key={piece.at} style={{ '--word': piece.order } as CSSProperties}>{piece.order ? ` ${piece.word}` : piece.word}</span>)}
          </span>
        ) : text}
      </span>
    </span>
  );
}
