import type { ReactNode } from 'react';
import { AddMenu } from './Attachments.tsx';
import { Dictation } from './Dictation.tsx';
import { type DictationState, keepInDraft, useDictation } from './useDictation.ts';
import type { Attachments } from './useAttachments.ts';
import type { useDraft } from './useDraft.ts';

type Draft = ReturnType<typeof useDraft>;

export const useDraftDictation = ({ text, setText }: Draft, draftKey: string, fieldId: string) => useDictation({ text, setText, fieldId, keep: keepInDraft(draftKey) });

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
