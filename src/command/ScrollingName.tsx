import { useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react';

export function ScrollingName({ className, children }: { className: string; children: ReactNode }) {
  const box = useRef<HTMLSpanElement>(null);
  const track = useRef<HTMLSpanElement>(null);
  const [shift, setShift] = useState(0);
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
  const style = shift ? ({ '--shift': `${-shift}px`, '--scroll': `${Math.round(Math.max(600, (shift + 24) * 22) / 0.35)}ms` } as CSSProperties) : undefined;
  return (
    <span ref={box} className={`${className} cp-title`} data-overflow={shift > 0 || undefined} style={style}>
      <span ref={track} className="cp-title__track">{children}</span>
    </span>
  );
}
