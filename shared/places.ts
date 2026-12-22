// How many sessions may be alive at once: the bounds of the setting, the places kept for the sessions the user opens
// (runs of triggers and pipeline agents never take them), and when a number is heavy for the computer.

export const DEFAULT_MAX_LIVE = 12;
export const MIN_MAX_LIVE = 3;
export const MAX_MAX_LIVE = 40;
export const KEPT_PLACES = 2;
/** an estimate for one live session with its helper processes; one that compiles takes several times more */
export const SESSION_MEMORY_MB = 500;

/** How many of the `max` places runs and pipeline agents may take: all but the kept ones, and always one. */
export const sharedPlaces = (max: number): number => max - Math.min(KEPT_PLACES, max - 1);

/** `max` sessions would need more than half of the computer's memory. */
export const heavyFor = (max: number, totalMemoryBytes: number): boolean => max * SESSION_MEMORY_MB * 1024 * 1024 > totalMemoryBytes / 2;
