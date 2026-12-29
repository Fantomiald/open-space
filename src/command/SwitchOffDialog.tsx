import type { SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { backgroundWork } from '../state/labels.ts';
import { useCan } from './useCan.ts';
import { useSessions } from '../state/sessions.ts';
import { BranchName } from './BranchCard.tsx';
import { KeepIcon, MergeIcon, RemoveIcon } from './Icons.tsx';
import { Modal } from './Modal.tsx';
import { displayName } from '../state/queue.ts';
import { hasNews, shownFiles } from '../state/worktrees.ts';

/**
 * Switching off a session whose branch has work on it: what is there, and three ways out. Merge then switch off (the
 * session does its part, then Snowkite merges and it switches off), keep the branch (its work committed as wip, its
 * folder removed), or throw it all away. Nothing is lost without one of them.
 */
export function SwitchOffDialog({ session, onClose }: { session: SessionInfo; onClose: () => void }) {
  const send = useSessions((s) => s.send);
  const closeOpen = useSessions((s) => s.closeOpen);
  const worktree = session.worktree;
  // a phone without the branches keeps the branch: merging or throwing it away is the desktop's (server/src/devices/linked/device_scope.rs)
  const branches = useCan('branch', session);
  if (!worktree) return null;
  const words = t.branches.switchOff;
  const status = worktree.status;
  const localFiles = status?.localFiles ?? [];
  const merges = branches && (!status || hasNews(status));
  const switchOff = (branch: 'merge' | 'keep' | 'discard') => {
    // not sent (nothing connected there): the question stays, the session too
    if (!send({ t: 'forget', sessionId: session.id, branch })) return;
    onClose();
    // merging first: the session stays open until it is merged, to follow it
    if (branch !== 'merge') closeOpen(session.id);
  };
  const busy = backgroundWork(session);
  return (
    <Modal title={words.title(displayName(session))} onClose={onClose}>
      <p className="cp-muted">{words.branch} <BranchName name={worktree.branch} />{status && !hasNews(status) ? words.nothing : words.has(status?.ahead ?? 0, status?.dirty ?? 0)}</p>
      {localFiles.length > 0 && <p className="cp-muted">{t.branches.localFiles(shownFiles(localFiles))}</p>}
      {busy.length > 0 && <p className="cp-muted">{t.session.detail.stopsWith(busy.join(', '))}</p>}
      {worktree.borrowed && <p className="cp-muted">{words.desktop}</p>}
      <div className="cp-choices">
        {merges && (
          <button type="button" className="cp-choice" data-variant="primary" data-autofocus onClick={() => switchOff('merge')}>
            <MergeIcon /><strong>{words.merge}</strong><span>{words.mergeText(worktree.base)}</span>
          </button>
        )}
        <button type="button" className="cp-choice" data-autofocus={!merges || undefined} onClick={() => switchOff('keep')}>
          <KeepIcon /><strong>{localFiles.length ? words.keepFolder : words.keep}</strong><span>{localFiles.length ? words.keepFolderText : words.keepText}</span>
        </button>
        {branches && (
          <button type="button" className="cp-choice" data-variant="danger" onClick={() => switchOff('discard')}>
            <RemoveIcon /><strong>{words.discard}</strong><span>{words.discardText}</span>
          </button>
        )}
      </div>
      <div className="cp-form__actions">
        <button type="button" className="cp-button" data-variant="quiet" onClick={onClose}>{words.cancel}</button>
      </div>
    </Modal>
  );
}
