import { createContext, type ReactNode, useContext, useState } from 'react';
import { createPortal } from 'react-dom';
import { PlusIcon } from './Icons.tsx';

const ActionPlace = createContext<HTMLElement | null>(null);

/** The top of a page that is read: its name, a line on what it is for, and what is done there at the right. */
export function SheetHead({ title, beside, note, children }: { title: string; /** right after its name */ beside?: ReactNode; note?: ReactNode; children?: ReactNode }) {
  return (
    <header className="cp-sheet__head">
      {beside ? <div className="cp-sheet__name"><h2>{title}</h2>{beside}</div> : <h2>{title}</h2>}
      {children && <span className="cp-sheet__actions">{children}</span>}
      {note && <p>{note}</p>}
    </header>
  );
}

/**
 * A group of a page: its title, how many it holds, what is said of it under it, and its block. What it does is laid at
 * the right of the title (`GroupAction`). `holds`: tiles side by side (Tiles.tsx), or what draws its own surfaces.
 */
export function Group({ id, title, count, note, holds = 'block', children }: { id?: string; title: string; count?: number; note?: ReactNode; holds?: 'block' | 'tiles' | 'plain'; children: ReactNode }) {
  const [place, setPlace] = useState<HTMLElement | null>(null);
  return (
    <section className="cp-group" id={id} aria-label={title}>
      <header className="cp-group__head">
        <h4 className="cp-group__title">{title}</h4>
        {count !== undefined && <span className="cp-group__count">{count}</span>}
        <span ref={setPlace} className="cp-group__action" />
        {note && <p className="cp-group__note">{note}</p>}
      </header>
      <ActionPlace value={place}>{holds === 'tiles' ? <ul className="cp-tiles">{children}</ul> : holds === 'plain' ? children : <div className="cp-block">{children}</div>}</ActionPlace>
    </section>
  );
}

/** What is done with a group, at the right of its title; where it stands when it is shown out of its group (a search). */
export function GroupAction({ children }: { children: ReactNode }) {
  const place = useContext(ActionPlace);
  return place ? createPortal(children, place) : <span className="cp-group__action">{children}</span>;
}

/** What makes a new one of what a page or a group holds: the only button that does. */
export function CreateButton({ label, title, busy, disabled, pressed, onClick }: { label: string; title?: string; busy?: boolean; disabled?: boolean; pressed?: boolean; onClick: () => void }) {
  return <button type="button" className="cp-button" data-variant="create" title={title} disabled={disabled} aria-busy={busy || undefined} aria-pressed={pressed} onClick={onClick}><PlusIcon /><span>{label}</span></button>;
}
