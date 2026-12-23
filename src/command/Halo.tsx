import type { ReactNode } from 'react';
import { PictureField } from './PictureField.tsx';

/** The dots of a picture being drawn, in a ring around an icon `around` pixels wide: grey at rest, in the colour of work while `busy`. */
export function Halo({ busy, around, children }: { busy: boolean; around: number; children: ReactNode }) {
  return <div className="cp-halo"><PictureField seed={around} drawing={busy} around={around} />{children}</div>;
}
