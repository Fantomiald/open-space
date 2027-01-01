import { create } from 'zustand';
import type { TourPage } from './page-tour.ts';
import type { useSessions } from './sessions.ts';

/** What was asked for by hand: the tour of a page by its question mark, the first steps by the menu of the list. */
export const useTourAsked = create<{ page: TourPage | null; firstSteps: number }>(() => ({ page: null, firstSteps: 0 }));

export const askTour = (page: TourPage) => useTourAsked.setState({ page });
export const askFirstSteps = () => useTourAsked.setState(({ firstSteps }) => ({ firstSteps: firstSteps + 1 }));

type Shown = Pick<ReturnType<typeof useSessions.getState>, 'view' | 'automataOpen' | 'teamsOpen' | 'addons' | 'recapOpen' | 'modPage' | 'settingsOpen'>;

/** The page in sight that has a tour. */
export function tourPageOf(s: Shown): TourPage | null {
  if (s.settingsOpen || s.modPage) return null;
  if (s.view === 'dashboards') return 'dashboards';
  if (s.recapOpen) return null;
  if (s.teamsOpen) return 'pipelines';
  if (s.automataOpen) return 'automata';
  return s.addons;
}
