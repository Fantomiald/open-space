import type { OpenedFile } from '../../shared/terminal.ts';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import type { Choice } from './GitParts.tsx';
import { ChoiceMenu } from './GitParts.tsx';
import { ExternalLinkIcon } from './Icons.tsx';
import { useCan } from './useCan.ts';

export function useEditorChoices(sessionId: string, fileOf: () => OpenedFile): Choice[] {
  const editors = useSessions((s) => s.editors);
  const session = useSessions((s) => s.sessions[sessionId]);
  const opens = useCan('openIn', session) && !session?.machine;
  if (!opens) return [];
  return editors.map((editor) => ({
    key: editor.id, label: t.session.detail.openInEditor(editor.name), icon: <ExternalLinkIcon />,
    run: () => { useSessions.getState().send({ t: 'openIn', sessionId, target: editor.id, file: fileOf() }); },
  }));
}

export function EditorMenu({ sessionId, fileOf }: { sessionId: string; fileOf: () => OpenedFile }) {
  const choices = useEditorChoices(sessionId, fileOf);
  if (choices.length === 0) return null;
  if (choices.length > 1) return <ChoiceMenu className="cp-icon-button" label={t.session.detail.openIn} choices={choices} trigger={<ExternalLinkIcon />} />;
  return <button type="button" className="cp-icon-button" data-size="small" aria-label={choices[0].label} title={choices[0].label} onClick={choices[0].run}><ExternalLinkIcon /></button>;
}
