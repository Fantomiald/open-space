import { useEffect, useMemo, useRef, useState } from 'react';
import { t } from '../i18n/index.ts';
import { folderName, formatAge } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { placeOf } from '../state/machines.ts';
import { useCan } from './useCan.ts';
import { useSessions } from '../state/sessions.ts';
import { branchLines, checkedByDefault, keyOf, loss, shownFiles, type BranchLine } from '../state/worktrees.ts';
import { CheckIcon, CleanIcon, CloseIcon, BranchIcon } from './Icons.tsx';
import { AwayNote, MachineBadge, useReach } from './MachineBadge.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { Modal } from './Modal.tsx';
import { SessionPin, StatusPin } from './SessionFace.tsx';

/** The face of a line: the session's own when there is one, else the crew member it was for, else a stranger's. */
function LineFace({ line }: { line: BranchLine }) {
  if (line.session) return <SessionPin session={line.session} resting={line.state === 'resting'} tile />;
  return <StatusPin status={null} tile />;
}

/**
 * The branches of a project (⌘K "Branches", the branch pill, the launcher's reminder): every worktree of Snowkite
 * and Claude Code, every os/* branch without one, with who it is for, how old, merged or not, and how its session is
 * doing. The merged ones nobody works on are checked; checking one with work turns the button red with what it would
 * lose. Nothing goes before the click on Clean.
 */
export function BranchesDialog() {
  const asked = useSessions((s) => s.branchesFor);
  return asked ? <BranchesPanel key={placeOf(asked.machine, asked.cwd)} {...asked} /> : null;
}

function BranchesPanel({ cwd, machine }: { cwd: string; machine?: string }) {
  const list = useSessions((s) => s.branchLists[placeOf(machine, cwd)]);
  const sessions = useSessions((s) => s.sessions);
  const openBranches = useSessions((s) => s.openBranches);
  const send = useSessions((s) => s.send);
  // a phone lists the branches; cleaning them needs the desktop's leave (Settings > Devices)
  const cleans = useCan('cleanBranches', { machine });
  const reach = useReach(machine);
  // a machine back after a cut is asked again; one removed takes its panel with it
  const reached = useRef(reach);
  useEffect(() => {
    if (!reach || reach === reached.current) return;
    reached.current = reach;
    send({ t: 'branches', cwd, machine });
  }, [reach, cwd, machine, send]);
  const removed = useSessions((s) => !!machine && !s.machines[machine]);
  useEffect(() => { if (removed) openBranches(null); }, [removed, openBranches]);
  const now = useNow(60_000);
  const lines = useMemo(() => (list ? branchLines(list.rows, Object.values(sessions), machine) : []), [list, sessions, machine]);
  const [checked, setChecked] = useState<Set<string> | null>(null);
  const [cleaning, setCleaning] = useState(false);
  // refused as a whole (the error shows as a toast): the button can be used again
  const refused = useSessions((s) => s.toasts.findLast((toast) => toast.kind === 'error')?.id);
  useEffect(() => { setCleaning(false); }, [refused]);
  // a new answer (opened, or after cleaning): the merged ones are checked again
  useEffect(() => { if (list) { setChecked(checkedByDefault(branchLines(list.rows, Object.values(useSessions.getState().sessions), machine))); setCleaning(false); } }, [list, machine]);
  const words = t.branches.panel;
  const repo = list?.root ? folderName(list.root) : folderName(cwd);
  const close = () => openBranches(null);
  const chosen = checked ?? new Set<string>();
  const picked = lines.filter((line) => chosen.has(keyOf(line)));
  const lost = loss(lines, chosen);
  const losing = lost.commits > 0 || lost.files > 0 || lost.unknown;
  const toggle = (line: BranchLine) => {
    if (line.locked) return;
    const next = new Set(chosen);
    if (next.has(keyOf(line))) next.delete(keyOf(line)); else next.add(keyOf(line));
    setChecked(next);
  };
  const clean = () => {
    if (!picked.length) return;
    setCleaning(true);
    // what was seen of each: one that got work since is left by the server
    send({ t: 'cleanBranches', cwd, machine, branches: picked.map(({ row }) => ({ branch: row.branch, folder: row.folder, head: row.head, dirty: row.dirty, localFiles: row.localFiles, unread: row.unread })) });
  };

  return (
    <Modal title={words.title(repo)} onClose={close} look="sheet">
      <div className="cp-branches">
        <header className="cp-branches__head">
          <h2>{words.title(repo)}</h2>
          <MachineBadge session={{ machine }} since={false} />
          <button type="button" className="cp-icon-button cp-own-close" aria-label={words.close} title={words.close} onClick={close}><CloseIcon /></button>
        </header>
        <AwayNote machine={machine} className="cp-muted cp-branches__empty" />
        {!list ? reach !== null && <p className="cp-muted cp-branches__empty">{words.loading}</p>
          : !list.root ? <EmptyState icon={<BranchIcon />} title={t.common.empty.notRepo} text={words.notRepo} />
            : lines.length === 0 ? <EmptyState icon={<CleanIcon />} title={t.common.empty.branches} text={words.empty} /> : (
              <ul className="cp-branches__list" aria-label={words.list}>
                {lines.map((line) => {
                  const { row } = line;
                  const on = chosen.has(keyOf(line));
                  const label = row.branch || folderName(row.folder ?? '');
                  const who = line.name ?? (row.claude ? words.claude : words.nobody);
                  const state = line.state === 'working' && row.ahead ? words.ahead(row.ahead)
                    : line.state === 'resting' && on ? `${words.sessions.resting}, ${words.rebranched(row.base)}`
                      : line.state === 'ready' && on ? `${words.sessions.ready}, ${words.rebranched(row.base)}` : words.sessions[line.state];
                  return (
                    <li key={keyOf(line)}>
                      <button
                        type="button" role="checkbox" className="cp-branches__row" aria-checked={on} aria-disabled={line.locked || undefined}
                        aria-label={words.check(label)} title={line.locked ? (line.state === 'working' ? words.locked : words.inUse) : undefined} onClick={() => toggle(line)}
                      >
                        <span className="cp-branches__check" aria-hidden="true">{on && <CheckIcon />}</span>
                        <LineFace line={line} />
                        <span className="cp-branches__text">
                          <span className="cp-branches__line">
                            <code className="cp-branch-name">{row.branch || words.noBranch}</code>
                            {line.locked ? <span className="cp-state-pill" data-tone="working">{line.state === 'working' ? words.states.working : words.states.inUse}</span>
                              : row.merged ? <span className="cp-state-pill" data-tone="merged">{words.states.merged}</span> : null}
                            {!line.locked && row.ahead > 0 && <span className="cp-state-pill" data-tone="ahead">{words.states.ahead(row.ahead)}</span>}
                            {!line.locked && row.dirty > 0 && <span className="cp-state-pill" data-tone="dirty">{words.states.dirty}</span>}
                            {!line.locked && !!row.localFiles?.length && <span className="cp-state-pill" data-tone="dirty" title={shownFiles(row.localFiles)}>{words.states.local(row.localFiles.length)}</span>}
                            {!line.locked && row.unread && <span className="cp-state-pill" data-tone="dirty">{words.states.unread}</span>}
                          </span>
                          <span className="cp-branches__who">{who} · {state}</span>
                        </span>
                        <span className="cp-branches__age">{row.at ? formatAge(now - row.at) : ''}</span>
                      </button>
                    </li>
                  );
                })}
              </ul>
            )}
        {list?.failed && list.failed.length > 0 && <p className="cp-branches__failed" role="alert">{words.failed(list.failed.join(', '))}</p>}
        <footer className="cp-branches__foot">
          <span className="cp-branches__meta" data-losing={losing || undefined}>
            {losing ? [words.lost(lost.commits, lost.files), lost.unknown ? words.lostUnknown : ''].filter(Boolean).join(', ') : picked.some((line) => line.row.folder) ? words.folders(picked.filter((line) => line.row.folder).length) : ''}
          </span>
          {cleans && (
            <button type="button" className="cp-button" data-variant={losing ? 'danger' : 'primary'} disabled={!picked.length || cleaning} onClick={clean}>
              <CleanIcon />{words.clean(picked.length)}
            </button>
          )}
        </footer>
      </div>
    </Modal>
  );
}
