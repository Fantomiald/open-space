import { create } from 'zustand';
import { readPreference, writePreference } from '../lib/preferences.ts';

interface Shown { split: boolean; blanks: boolean }

export const useDiffView = create<Shown & { set: (shown: Partial<Shown>) => void }>((set) => ({
  split: readPreference('diffSplit', false),
  blanks: readPreference('diffBlanks', false),
  set: (shown) => {
    if (shown.split !== undefined) writePreference('diffSplit', shown.split);
    if (shown.blanks !== undefined) writePreference('diffBlanks', shown.blanks);
    set(shown);
  },
}));
