import type { ReactNode } from 'react';
import { withDictated } from '../state/dictation.ts';
import { AddMenu } from './Attachments.tsx';
import { Dictation, type DictationState, useDictation } from './Dictation.tsx';
import type { Attachments } from './useAttachments.ts';
import type { useDraft } from './useDraft.ts';

type Draft = ReturnType<typeof useDraft>;

export function useDraftDictation({ setText, focus }: Draft) {
  return useDictation((heard) => { setText((current) => withDictated(current, heard)); focus(); });
}

export function ComposerTools({ attachments, draft: { setText, focus }, dictation, onCommands, children }: { attachments: Attachments; draft: Draft; dictation: DictationState; onCommands: () => void; children?: ReactNode }) {
  const mention = () => {
    setText((current) => (current === '' || /\s$/.test(current) ? `${current}@` : `${current} @`));
    focus();
  };
  return (
    <div className="cp-composer__tools" data-dictating={dictation.phase !== 'idle' || undefined}>
      <AddMenu attachments={attachments} onCommands={onCommands} onMention={mention} />
      <Dictation dictation={dictation} />
      {children}
    </div>
  );
}
