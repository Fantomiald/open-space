import { useLayoutEffect, useRef, type RefObject } from 'react';

let leaving: { text: string; open: Set<string> } | null = null;

const sectionsOf = (root: HTMLElement) => [...root.querySelectorAll('details')];
const keyOf = (section: HTMLElement, index: number) => `${index}:${section.querySelector('summary')?.textContent ?? ''}`;

export function useOpenSections(root: RefObject<HTMLElement | null>, text: string, html: string) {
  const open = useRef(new Set<string>());
  const latest = useRef(text);

  useLayoutEffect(() => {
    const element = root.current;
    if (!element) return;
    if (leaving && latest.current.startsWith(leaving.text.trimEnd())) open.current = leaving.open;
    const onToggle = ({ target }: Event) => {
      if (!(target instanceof HTMLDetailsElement)) return;
      const key = keyOf(target, sectionsOf(element).indexOf(target));
      if (target.open) open.current.add(key);
      else open.current.delete(key);
    };
    element.addEventListener('toggle', onToggle, true);
    return () => {
      element.removeEventListener('toggle', onToggle, true);
      if (!open.current.size) return;
      leaving = { text: latest.current, open: open.current };
      queueMicrotask(() => { leaving = null; });
    };
  }, [root]);

  useLayoutEffect(() => {
    latest.current = text;
    if (!root.current || !open.current.size) return;
    sectionsOf(root.current).forEach((section, index) => { if (open.current.has(keyOf(section, index))) section.open = true; });
  }, [root, text, html]);
}
