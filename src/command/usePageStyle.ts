import { useEffect } from 'react';
import { applyTagColors } from '../design/tag-colors.ts';
import { showStyle } from '../design/custom-style.ts';
import { watchStillness } from '../lib/motion.ts';
import { SOFT_FROM } from '../lib/wallpaper-light.ts';
import { useSessions } from '../state/sessions.ts';
import { lookOf, showWallpaper, useWallpaper } from '../state/wallpaper.ts';

export function usePageStyle() {
  const reduceMotion = useSessions((s) => s.preferences.reduceMotion);
  const windowStyle = useSessions((s) => s.preferences.windowStyle);
  const customColors = useSessions((s) => (s.preferences.windowStyle === 'custom' ? s.preferences.customStyles?.find((style) => style.id === s.preferences.customStyleId)?.colors : s.preferences.styleOverrides?.[s.preferences.windowStyle]));
  const threadSize = useSessions((s) => s.preferences.threadSize);
  const threadWidth = useSessions((s) => s.preferences.threadWidth);
  const threadFont = useSessions((s) => s.preferences.threadFont);
  const terminalThread = useSessions((s) => s.preferences.terminalThread);
  const saved = useSessions((s) => s.preferences);
  const tried = useWallpaper((s) => s.tried), shown = useWallpaper((s) => s.shown);
  const { id, version, opacity } = tried ?? lookOf(saved);
  const { wallpaper, wallpaperVersion, panelOpacity } = saved;
  // biome-ignore lint/correctness/useExhaustiveDependencies: what is tried gives way as soon as the settings say something else
  useEffect(() => useWallpaper.setState({ tried: null }), [wallpaper, wallpaperVersion, panelOpacity]);
  useEffect(() => { document.documentElement.dataset.motion = reduceMotion ? 'reduced' : 'full'; }, [reduceMotion]);
  useEffect(() => watchStillness((stillness) => { document.documentElement.dataset.still = stillness; }), []);
  useEffect(() => { applyTagColors(); }, []);
  useEffect(() => { document.documentElement.dataset.threadFont = threadFont; }, [threadFont]);
  useEffect(() => { document.documentElement.dataset.threadSize = threadSize; }, [threadSize]);
  useEffect(() => { document.documentElement.dataset.threadWidth = threadWidth; }, [threadWidth]);
  useEffect(() => { document.documentElement.dataset.thread = terminalThread ? 'terminal' : 'bubbles'; }, [terminalThread]);
  useEffect(() => {
    const root = document.documentElement;
    if (windowStyle === 'custom' && !customColors) showStyle('classic', null);
    else showStyle(windowStyle, customColors ?? null);
    void showWallpaper({ id, version, opacity }, root.dataset.scheme !== 'light');
    const meta = document.querySelector('meta[name="theme-color"]') ?? document.head.appendChild(Object.assign(document.createElement('meta'), { name: 'theme-color' }));
    meta.setAttribute('content', getComputedStyle(root).getPropertyValue('--color-surface-sunken').trim());
  }, [windowStyle, customColors, id, version, opacity, shown]);
  useEffect(() => {
    const root = document.documentElement;
    root.style.setProperty('--glass-share', `${opacity}%`);
    root.style.setProperty('--glass-soft', `${Math.min(100, Math.round(opacity / SOFT_FROM * 100))}%`);
    root.toggleAttribute('data-glass', opacity < 100);
    root.toggleAttribute('data-wallpaper', !!shown);
    if (!shown) return;
    root.style.setProperty('--wallpaper', `url("${shown.sharp}")`);
    root.style.setProperty('--wallpaper-soft', `url("${shown.soft}")`);
  }, [opacity, shown]);
}
