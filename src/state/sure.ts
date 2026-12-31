import { create } from 'zustand';

/** What is asked before something goes for good: the question, what goes with it, and the button that does it. */
export interface Sure { title: string; said?: string; yes: string; /** nothing is lost by it: its button is not red */ harmless?: boolean; act: () => void }

export const useSure = create<{ asked: Sure | null }>(() => ({ asked: null }));

export const askSure = (asked: Sure) => useSure.setState({ asked });
