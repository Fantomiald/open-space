// The picture of the simulators on a linked phone: sharp, light for a slow connection, or the one that suits it. The page
// of the computer itself always has the sharp one.
import { create } from 'zustand';
import { PICTURE_QUALITIES, type PictureQuality } from '../../shared/simulator.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';

const KEY = 'simulatorQuality';
const read = (): PictureQuality => { const saved = readPreference<unknown>(KEY, 'auto'); return PICTURE_QUALITIES.find((each) => each === saved) ?? 'auto'; };

interface QualityStore {
  quality: PictureQuality;
  /** it fell behind with the sharp one, since it was last shown */
  late: boolean;
  choose: (quality: PictureQuality) => void;
  fallBehind: () => void;
  startAfresh: () => void;
}

export const usePictureQuality = create<QualityStore>((set) => ({
  quality: read(),
  late: false,
  choose: (quality) => { writePreference(KEY, quality); set({ quality, late: false }); },
  fallBehind: () => set({ late: true }),
  startAfresh: () => set({ late: false }),
}));

/** What the page asks the server for. */
export const askedQuality = (linked: boolean, { quality, late }: Pick<QualityStore, 'quality' | 'late'>): PictureQuality =>
  (!linked ? 'sharp' : quality === 'auto' && late ? 'light' : quality);
