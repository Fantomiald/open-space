// A QR code drawn as SVG from src/lib/qr.ts: one path for the dark modules, inside the 4-module quiet zone the readers
// need. Always dark on light, whatever the theme (design/components.css): a phone's camera reads that best.
import { useMemo } from 'react';
import { encodeQr } from '../lib/qr.ts';

const QUIET = 4;

export function QrCode({ text, label }: { text: string; label: string }) {
  const modules = useMemo(() => encodeQr(text), [text]);
  if (!modules) return null;
  const size = modules.length + 2 * QUIET;
  const dark = modules.flatMap((row, y) => row.map((on, x) => (on ? `M${x + QUIET} ${y + QUIET}h1v1h-1z` : ''))).join('');
  return (
    <svg className="cp-qr" viewBox={`0 0 ${size} ${size}`} role="img" aria-label={label} shapeRendering="crispEdges">
      <rect className="cp-qr__ground" width={size} height={size} />
      <path className="cp-qr__modules" d={dark} />
    </svg>
  );
}
