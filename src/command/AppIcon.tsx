import { useState } from 'react';
import type { ComputerApp } from '../../shared/computer.ts';
import { MacAppsIcon } from './Icons.tsx';

/** The app's own icon, as the Finder draws it; its initial when macOS gives none. */
export function AppIcon({ sessionId, app, size }: { sessionId: string; app: ComputerApp | null; size: 'small' | 'medium' | 'large' }) {
  const src = app?.bundleId ? `/computer/${sessionId}/icon?app=${encodeURIComponent(app.bundleId)}` : null;
  const [broken, setBroken] = useState<string | null>(null);
  if (src && broken !== src) return <img className="cp-app-icon" data-size={size} src={src} alt="" draggable={false} onError={() => setBroken(src)} />;
  return <span className="cp-app-icon" data-size={size} data-letter aria-hidden="true">{app?.name.charAt(0).toUpperCase() || <MacAppsIcon />}</span>;
}
