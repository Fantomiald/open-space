import { useCallback, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type PointerEvent, type ReactNode } from 'react';
import { t } from '../i18n/index.ts';
import { menuPlace, type Point } from '../lib/submenu.ts';
import { followInTopLayer } from './top-layer.ts';
import { useDismiss } from './useDismiss.ts';

const LONG_PRESS_MS = 450;
const STILL_PX = 10;
const ITEMS = 'button[role^="menuitem"]:not(:disabled)';

interface OpenMenu<Target> { target: Target; at: Point; keyboard: boolean; anchor: HTMLElement; id: number }

/**
 * The menu of a right click, a long press or Shift+F10. `beside`: it opens beside its element instead of at the pointer;
 * 'focused' does so from the keyboard only, beside the focused button, for an element that holds several (the rail).
 */
export function useContextMenu<Target>() {
  const [menu, setMenu] = useState<OpenMenu<Target> | null>(null);
  const press = useRef<{ timer: number; x: number; y: number } | null>(null);
  const pressed = useRef(false);
  const count = useRef(0);
  const wasOpen = useRef(false);
  const close = useCallback(() => setMenu(null), []);
  const endPress = useCallback(() => { if (press.current) window.clearTimeout(press.current.timer); press.current = null; }, []);
  useEffect(() => endPress, [endPress]);

  const openAt = (target: Target, event: MouseEvent | globalThis.MouseEvent) => {
    event.preventDefault();
    event.stopPropagation();
    count.current += 1;
    setMenu({ target, at: { x: event.clientX, y: event.clientY }, keyboard: false, anchor: event.currentTarget as HTMLElement, id: count.current });
  };

  /** A button that opens it at its right, and closes it again. */
  const openBeside = (target: Target) => ({
    onPointerDown: () => { wasOpen.current = menu !== null; },
    onClick: (event: MouseEvent<HTMLElement>) => {
      const keyboard = event.detail === 0;
      if (wasOpen.current && !keyboard) { wasOpen.current = false; return; }
      const box = event.currentTarget.getBoundingClientRect();
      count.current += 1;
      setMenu({ target, at: { x: box.right + 8, y: box.top }, keyboard, anchor: event.currentTarget, id: count.current });
    },
  });

  const triggers = (target: Target, beside: boolean | 'focused' = false) => {
    const open = (anchor: HTMLElement, at: Point, keyboard: boolean) => {
      const byFocus = beside === 'focused' && keyboard;
      const focused = byFocus && anchor.contains(document.activeElement) ? document.activeElement : null;
      const box = (focused ?? anchor).getBoundingClientRect();
      const place = beside === true || byFocus ? { x: box.right + 8, y: box.top } : keyboard ? { x: box.left + 16, y: box.bottom } : at;
      count.current += 1;
      setMenu({ target, at: place, keyboard, anchor, id: count.current });
    };
    return {
      onContextMenu: (event: MouseEvent<HTMLElement>) => {
        if ((event.target as Element).closest('input, textarea')) return;
        event.preventDefault();
        event.stopPropagation();
        endPress();
        if (!pressed.current) open(event.currentTarget, { x: event.clientX, y: event.clientY }, event.button !== 2 && !event.ctrlKey);
      },
      onKeyDown: (event: KeyboardEvent<HTMLElement>) => {
        if (event.key !== 'F10' || !event.shiftKey) return;
        event.preventDefault();
        event.stopPropagation();
        open(event.currentTarget, { x: 0, y: 0 }, true);
      },
      onPointerDown: (event: PointerEvent<HTMLElement>) => {
        pressed.current = false;
        if (event.pointerType !== 'touch' || (event.target as Element).closest('input, textarea')) return;
        event.stopPropagation();
        endPress();
        const anchor = event.currentTarget, at = { x: event.clientX, y: event.clientY };
        press.current = { ...at, timer: window.setTimeout(() => { press.current = null; pressed.current = true; open(anchor, at, false); }, LONG_PRESS_MS) };
      },
      onPointerMove: (event: PointerEvent<HTMLElement>) => {
        if (press.current && Math.hypot(event.clientX - press.current.x, event.clientY - press.current.y) > STILL_PX) endPress();
      },
      onPointerUp: endPress,
      onPointerCancel: endPress,
      onClickCapture: (event: MouseEvent<HTMLElement>) => {
        if (!pressed.current) return;
        pressed.current = false;
        event.preventDefault();
        event.stopPropagation();
      },
    };
  };
  return { menu, close, triggers, openAt, openBeside };
}

/** The keys of a menu: the arrows go along its items, Tab leaves it. */
export function moveInMenu(event: KeyboardEvent<HTMLElement>, onClose: () => void) {
  event.stopPropagation();
  if (event.key === 'Tab') { event.preventDefault(); onClose(); return; }
  if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
  event.preventDefault();
  const list = (event.target as Element).closest('[role="menu"]') ?? event.currentTarget;
  const items = [...list.querySelectorAll<HTMLElement>(ITEMS)].filter((item) => item.closest('[role="menu"]') === list);
  const index = items.indexOf(document.activeElement as HTMLElement);
  const step = event.key === 'ArrowDown' ? 1 : -1;
  items[index < 0 ? (step > 0 ? 0 : items.length - 1) : (index + step + items.length) % items.length]?.focus();
}

export function ContextMenu({ menu, label, onClose, children }: { menu: Pick<OpenMenu<unknown>, 'at' | 'keyboard' | 'anchor'>; label?: string; onClose: () => void; children: ReactNode }) {
  const panel = useRef<HTMLDivElement>(null);
  const { at, keyboard, anchor } = menu;
  useDismiss(true, panel, onClose);
  useLayoutEffect(() => {
    const element = panel.current;
    if (!element) return;
    const stop = followInTopLayer(element, () => {
      const place = menuPlace(at, { width: element.offsetWidth, height: element.offsetHeight }, { width: window.innerWidth, height: window.innerHeight });
      element.style.setProperty('--menu-right', `${Math.round(window.innerWidth - place.left - element.offsetWidth)}px`);
      element.style.setProperty('--menu-top', `${Math.round(place.top)}px`);
    });
    anchor.dataset.menu = 'open';
    const before = document.activeElement;
    if (keyboard) element.querySelector<HTMLElement>(ITEMS)?.focus();
    else element.focus();
    return () => {
      stop();
      delete anchor.dataset.menu;
      const now = document.activeElement;
      if (before instanceof HTMLElement && before.isConnected && (!now || now === document.body || element.contains(now))) before.focus({ preventScroll: true });
    };
  }, [at, keyboard, anchor]);
  return (
    <div
      ref={panel} className="cp-detail__menu cp-context-menu" popover="manual" role="menu" aria-label={label ?? t.session.detail.more} tabIndex={-1}
      onKeyDown={(event) => moveInMenu(event, onClose)} onContextMenu={(event) => { event.preventDefault(); event.stopPropagation(); }}
    >
      {children}
    </div>
  );
}
