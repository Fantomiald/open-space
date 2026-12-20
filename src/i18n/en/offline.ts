import type { offline as fr } from '../fr/offline.ts';

export const offline: typeof fr = {
  title: 'Computer out of reach',
  text: 'Atrium can’t reach your computer. Check that it’s on, that Atrium is running and that Tailscale is connected on both sides.',
  retry: 'Try again',
};
