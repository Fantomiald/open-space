import { useState, type ReactNode } from 'react';
import type { PermissionPrompt } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { permissionTitle } from '../state/labels.ts';
import { ChevronDownIcon, ChevronRightIcon } from './Icons.tsx';

export function FoldArrow({ folded, onToggle }: { folded: boolean; onToggle: () => void }) {
  const label = folded ? t.composer.permission.unfold : t.composer.permission.fold;
  return (
    <button type="button" className="cp-icon-button cp-fold__arrow" data-size="small" aria-expanded={!folded} aria-label={label} title={label} onClick={onToggle}>
      {folded ? <ChevronRightIcon /> : <ChevronDownIcon />}
    </button>
  );
}

/** Stands right before a card of the dock, which stays mounted and hidden while folded. Mount with the key of the request. */
export function Fold({ mark, title, about }: { mark?: ReactNode; title: string; about: string }) {
  const [folded, setFolded] = useState(false);
  if (!folded) return <div className="cp-fold"><FoldArrow folded={false} onToggle={() => setFolded(true)} /></div>;
  return (
    <button type="button" className="cp-fold" data-folded="true" aria-expanded={false} onClick={() => setFolded(false)}>
      {mark}<strong>{title}</strong><span>{about}</span><ChevronRightIcon />
    </button>
  );
}

/** What a request says in a few words, for its line. */
export function summaryOf(prompt: PermissionPrompt): { title: string; about: string } {
  if (prompt.secrets) return { title: t.composer.secrets.asksCount(prompt.secrets.length + (prompt.keys?.stored.length ?? 0)), about: prompt.detail };
  const first = prompt.questions?.[0];
  if (first) return { title: t.composer.question.question, about: first.question };
  return { title: permissionTitle(prompt.tool), about: prompt.detail };
}
