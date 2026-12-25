import { outTarget } from '../state/out.ts';

export const insetTitleBar = !outTarget && typeof window !== 'undefined' && !!window.openSpaceDesktop?.insetTitleBar;
export const isFullScreen = () => window.outerHeight >= screen.height;
