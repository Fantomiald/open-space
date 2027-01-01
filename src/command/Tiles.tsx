import type { ReactNode } from 'react';

/** One of the tiles of a page (its tools, its mods), in a `Group` that holds tiles: it opens whole, but for what is done from it at its right. */
export function Tile({ name, line, label = name, logo, open, onOpen, children }: { name: string; line: string; /** what pressing it does, when it is not to open it */ label?: string; logo: ReactNode; open?: boolean; onOpen?: () => void; children?: ReactNode }) {
  return (
    <li className="cp-tile" data-open={open || undefined}>
      {onOpen && <button type="button" className="cp-tile__open" aria-expanded={open} aria-label={label} onClick={onOpen} />}
      {logo}
      <span className="cp-tile__text"><strong title={name}>{name}</strong><small>{line}</small></span>
      {children}
    </li>
  );
}
