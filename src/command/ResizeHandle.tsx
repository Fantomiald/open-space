import type { PointerEvent as ReactPointerEvent } from 'react';

export function ResizeHandle({ className, label, onMove, onEnd, onReset }: {
  className: string;
  label: string;
  onMove: (x: number) => void;
  onEnd: () => void;
  onReset: () => void;
}) {
  const start = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    const root = document.documentElement;
    root.dataset.resizing = 'x';
    const move = (moved: PointerEvent) => onMove(moved.clientX);
    const stop = () => {
      delete root.dataset.resizing;
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', stop);
      window.removeEventListener('pointercancel', stop);
      onEnd();
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', stop);
    window.addEventListener('pointercancel', stop);
  };
  return <div className={`cp-resize-handle ${className}`} role="separator" aria-orientation="vertical" aria-label={label} title={label} onPointerDown={start} onDoubleClick={onReset} />;
}
