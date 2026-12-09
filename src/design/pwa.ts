// The colours of Open Space installed on a phone, where tokens.css cannot be read: its manifest and theme-color meta
// (scripts/pwa.ts) and the page its service worker shows when the computer is out of reach (src/pwa/sw.ts). The same
// as tokens.css's default look: --color-surface-sunken, --color-text, --color-text-muted, --color-accent, --color-accent-text.
export const PWA_COLORS = {
  background: '#0a0c10',
  text: '#e7e9ec',
  muted: '#8a9099',
  accent: '#9aa8ff',
  accentText: '#0d1230',
} as const;
