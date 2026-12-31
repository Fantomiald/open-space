import { type ReactNode, useCallback, useEffect, useRef, useState } from 'react';
import { Tooltip } from '../design/Tooltip.tsx';
import type { MenuItem } from './MenuItems.tsx';
import { MenuItems } from './MenuItems.tsx';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';

export function PreviewBar({ children, className = '' }: { children?: ReactNode; className?: string }) {
  return <header className={`cp-panel-view__head cp-browser__bar cp-preview__bar ${className}`}>{children}</header>;
}

/** A button and the menu it opens: walked with the arrows, left with Escape, the focus back on the button. */
export function MenuButton({ label, icon, items, className = 'cp-icon-button', variant, align = 'end' }: { label: string; icon: ReactNode; items: readonly MenuItem[]; className?: string; variant?: 'create'; align?: 'start' | 'end' }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, menu, align);
  useEffect(() => {
    if (!open) return;
    menu.current?.querySelector<HTMLElement>('button')?.focus();
    return () => { if (document.activeElement === document.body) button.current?.focus(); };
  }, [open]);
  return (
    <div className="cp-menu-button" ref={box} onBlur={(event) => { if (event.relatedTarget && !event.currentTarget.contains(event.relatedTarget)) close(); }}>
      <Tooltip text={label}>
        <button ref={button} type="button" className={className} data-size={variant ? undefined : 'small'} data-variant={variant} aria-haspopup="menu" aria-expanded={open} aria-label={label} onClick={() => setOpen(!open)}>{icon}</button>
      </Tooltip>
      {open && (
        <div
          ref={menu} className="cp-detail__menu cp-menu-button__menu" popover="manual" role="menu"
          onKeyDown={(event) => {
            const step = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
            if (!step) return;
            event.preventDefault(); event.stopPropagation();
            const all = [...event.currentTarget.querySelectorAll<HTMLElement>('button:not(:disabled)')];
            all[(all.indexOf(document.activeElement as HTMLElement) + step + all.length) % all.length]?.focus();
          }}
        ><MenuItems close={close} items={items} /></div>
      )}
    </div>
  );
}
