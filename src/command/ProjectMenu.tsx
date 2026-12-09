import { useCallback, useRef, useState } from 'react';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { useProjects } from '../state/useProjects.ts';
import { CheckIcon, FolderIcon } from './Icons.tsx';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';

export function ProjectMenu() {
  const { projects, project } = useProjects();
  const setProject = useSessions((s) => s.setProject);
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, menu);
  if (projects.length < 2) return null;
  const words = t.common.header;
  const total = projects.reduce((sum, { count }) => sum + count, 0);
  const shown = projects.find((each) => each.folder === project);
  const waiting = projects.some((each) => each.waiting && each.folder !== project);
  const pick = (folder: string) => { setProject(folder); close(); };
  return (
    <div className="cp-project-menu" ref={box}>
      <button
        type="button" className="cp-project-menu__button" data-picked={shown ? true : undefined} data-waiting={waiting || undefined}
        aria-expanded={open} aria-haspopup="menu" aria-label={words.projects} title={shown ? shown.name : words.allProjectsTitle} onClick={() => setOpen(!open)}
      >
        <FolderIcon />{shown && <span>{shown.name}</span>}
      </button>
      {open && (
        <div ref={menu} className="cp-detail__menu" popover="manual" role="menu" aria-label={words.projects}>
          <button type="button" role="menuitemradio" aria-checked={project === ''} title={words.allProjectsTitle} onClick={() => pick('')}>
            <span className="cp-list__check">{project === '' && <CheckIcon />}</span>{words.allProjects}<span className="cp-project-menu__count">{total}</span>
          </button>
          {projects.map(({ folder, name, count, waiting: asks }) => (
            <button key={folder} type="button" role="menuitemradio" aria-checked={project === folder} title={words.projectTitle(folder, asks)} onClick={() => pick(folder)}>
              <span className="cp-list__check">{project === folder && <CheckIcon />}</span>{name}<span className="cp-project-menu__count" data-waiting={asks || undefined}>{count}</span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
