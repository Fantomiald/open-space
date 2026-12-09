import { useEffect } from 'react';
import { applyGlassOpacity } from '../design/glass.ts';
import { applyTagColors } from '../design/tag-colors.ts';
import { GLASS_OPACITY } from '../../shared/protocol.ts';
import { useSessions } from '../state/sessions.ts';

/** The look the settings give the page: motion, glass, tag colours and window style (Open Space's page and the windows out). */
export function usePageStyle() {
  const reduceMotion = useSessions((s) => s.preferences.reduceMotion);
  const glassOpacity = useSessions((s) => (s.mode === 'focus' ? GLASS_OPACITY.max : s.preferences.glassOpacity));
  const windowStyle = useSessions((s) => s.preferences.windowStyle);
  const tagColors = useSessions((s) => s.preferences.tagColors);
  const threadFont = useSessions((s) => s.preferences.threadFont);
  const terminalThread = useSessions((s) => s.preferences.terminalThread);
  useEffect(() => { document.documentElement.dataset.motion = reduceMotion ? 'reduced' : 'full'; }, [reduceMotion]);
  useEffect(() => { applyGlassOpacity(glassOpacity); }, [glassOpacity]);
  useEffect(() => { applyTagColors(tagColors); }, [tagColors]);
  useEffect(() => { document.documentElement.dataset.threadFont = threadFont; }, [threadFont]);
  useEffect(() => { document.documentElement.dataset.thread = terminalThread ? 'terminal' : 'bubbles'; }, [terminalThread]);
  useEffect(() => {
    const root = document.documentElement;
    root.dataset.windowStyle = windowStyle;
    const meta = document.querySelector('meta[name="theme-color"]') ?? document.head.appendChild(Object.assign(document.createElement('meta'), { name: 'theme-color' }));
    meta.setAttribute('content', getComputedStyle(root).getPropertyValue('--color-surface-sunken').trim());
  }, [windowStyle]);
}
