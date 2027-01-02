import { create } from 'zustand';
import { browserId, type PageElement } from '../../shared/browser.ts';
import type { ServerMessage } from '../../shared/protocol.ts';

type Pointed = Extract<ServerMessage, { t: 'pointedElement' }>;

interface PointingState {
  /** the browser an element is being pointed at in, by its id */
  browser: string | null;
  over: PageElement | null;
  picked: { browser: string; element: PageElement | null } | null;
  /** a question is on its way: the next waits for its answer */
  asking: boolean;
  start: (browser: string) => void;
  stop: () => void;
  asked: () => void;
  moved: () => void;
  taken: () => void;
  receive: (message: Pointed) => void;
}

const REST = { browser: null, over: null, picked: null, asking: false };

export const usePointing = create<PointingState>((set, get) => ({
  ...REST,
  start: (browser) => set({ ...REST, browser }),
  stop: () => set(REST),
  asked: () => set({ asking: true }),
  moved: () => set({ over: null }),
  taken: () => set({ picked: null }),
  receive: ({ sessionId, lane, pick, element }) => {
    const browser = browserId(sessionId, lane);
    if (get().browser !== browser) return;
    if (pick) set({ ...REST, picked: { browser, element } });
    else set({ over: element, asking: false });
  },
}));

/** The picture of a picked element, as a file to join to the message. */
export function pictureFile(element: PageElement, name: string): File | null {
  if (!element.picture) return null;
  try {
    const bytes = Uint8Array.from(atob(element.picture), (letter) => letter.charCodeAt(0));
    return new File([bytes], `${name}.jpg`, { type: 'image/jpeg' });
  } catch { return null; }
}
