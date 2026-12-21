import { useRef, useState, type CSSProperties } from 'react';
import type { SessionInfo } from '../../shared/protocol.ts';
import { ScrollingName } from './ScrollingName.tsx';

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
  const [, settle] = useState(0);
  return (
    <ScrollingName className={className}>
      {changed ? (
        <span key={text} className="cp-title-reveal" onAnimationEnd={(event) => { if (event.target !== event.currentTarget.lastElementChild) return; shownFirst.current = text; settle((count) => count + 1); }}>
          {wordsOf(text).map((piece) => <span key={piece.at} style={{ '--word': piece.order } as CSSProperties}>{piece.order ? ` ${piece.word}` : piece.word}</span>)}
        </span>
      ) : text}
    </ScrollingName>
  );
}
