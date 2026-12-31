import type { Preferences } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { AutomatonIcon, DashboardIcon, MessageIcon, PipelineIcon, SendUpIcon } from './Icons.tsx';

const TONES = ['permission', 'work', 'reply'] as const;

/** Snowkite in small at the top of the appearance: the page's own colours, with the conversation as it is set. */
export function LookPreview({ draft }: { draft: Preferences }) {
  const words = t.settings.prefs.rows.windowStyle.preview;
  return (
    <div className="cp-look" role="img" aria-label={words.label}>
      <div className="cp-look__window" aria-hidden="true">
        <span className="cp-look__rail"><i data-on="true"><MessageIcon /></i><i><PipelineIcon /></i><i><AutomatonIcon /></i><i><DashboardIcon /></i></span>
        <span className="cp-look__list">{words.sessions.map((name, at) => <span key={name} data-on={at === 0 || undefined}><i data-tone={TONES[at]} />{name}</span>)}</span>
        <span className="cp-look__frame">
          <b>{words.sessions[0]}</b>
          <span className="cp-look__thread" data-font={draft.threadFont} data-size={draft.threadSize} data-width={draft.threadWidth} data-terminal={draft.terminalThread || undefined}>
            <span className="cp-look__mine">{draft.terminalThread && <i>❯</i>}{draft.timestamps && !draft.terminalThread && <time>14:05</time>}<span>{words.mine}</span></span>
            <span className="cp-look__answer">{draft.terminalThread && <i>●</i>}<span>{words.answer}</span></span>
            {draft.turnDuration && <small>{words.took}</small>}
          </span>
          <span className="cp-look__field"><span>{t.composer.composer.placeholderShort}</span><SendUpIcon /></span>
        </span>
      </div>
    </div>
  );
}
