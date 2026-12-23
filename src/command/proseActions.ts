import type { ClipboardEvent, MouseEvent } from 'react';
import { copyCodeOnClick } from './copyCode.ts';
import { copyWithLinks } from './copyLinks.ts';

export const PROSE_ACTIONS = {
  onClick: (event: MouseEvent) => copyCodeOnClick(event.target),
  onCopy: (event: ClipboardEvent) => copyWithLinks(event),
};
