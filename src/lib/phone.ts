import { useMedia } from './media.ts';

// A touch screen without hover, small in either orientation: a phone, not a Mac window made narrow nor a tablet
const QUERY = '(hover: none) and (pointer: coarse) and (max-width: 40rem), (hover: none) and (pointer: coarse) and (max-height: 30rem)';

export const usePhone = () => useMedia(QUERY);

export const isPhone = () => window.matchMedia(QUERY).matches;
