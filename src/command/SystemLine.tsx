import type { ReactNode } from 'react';
import { formatClock } from '../lib/format.ts';

export function SystemLine({ kind, icon, at, title, children }: { kind: string; icon: ReactNode; at: number; title?: string; children: ReactNode }) {
  return (
    <div className="cp-chat__event cp-pipes__relay" data-kind={kind}>
      <span title={title}>{icon}{children}<time>{formatClock(at)}</time></span>
    </div>
  );
}
