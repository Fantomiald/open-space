import { type ReactNode, useEffect, useRef } from 'react';
import type { ModFileState, ModInfo } from '../../shared/mods.ts';
import { t } from '../i18n/index.ts';
import { filesToAsk } from '../state/mods.ts';
import { useSessions } from '../state/sessions.ts';
import { ModLogo } from './ModLogo.tsx';
import { PanelPart } from './Place.tsx';
import { useCan } from './useCan.ts';

/** The answer goes with each file as it is on screen: the server refuses it when one leads elsewhere by now. */
const answer = (mod: ModInfo, files: readonly ModFileState[], allow: boolean) =>
  useSessions.getState().send({ t: 'allowModFiles', id: mod.id, files: files.map(({ name, real }) => ({ name, real })), allow });

/** A file by its real path, whole, and what is said of it. */
function FileLine({ real, children }: { real: string; children?: ReactNode }) {
  return <span className="cp-mod-files__file"><code>{real}</code>{children}</span>;
}

/** Asked in place of a mod's page: may it read and change these files, outside its folder? The mod never draws over it. `onFit`: its height, null once it is gone. */
export function ModFilesChoice({ mod, onFit }: { mod: ModInfo; onFit: (height: number | null) => void }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const element = box.current;
    if (!element) return;
    // the window grows to show the answers too, as it does for a page's content; its borders take 2 px
    const watcher = new ResizeObserver(() => onFit(element.offsetHeight + 2));
    watcher.observe(element);
    return () => { watcher.disconnect(); onFit(null); };
  }, [onFit]);
  const words = t.mods.files, files = filesToAsk(mod);
  const asked = files.filter((file) => file.state === 'ask');
  return (
    <div className="cp-mod-files-ask">
      <div className="cp-mod-choice" ref={box}>
        <ModLogo official={mod.catalog?.id ?? null} icon={mod.icon} chosen={mod.logo} />
        <h3>{words.title(mod.name, asked.length)}</h3>
        <ul className="cp-mod-files">
          {files.map((file) => (
            <li key={file.name}>
              <FileLine real={file.real}>
                {file.label && <small>{file.label}</small>}
                {file.state !== 'ask' && <small>{words.states[file.state]}</small>}
              </FileLine>
            </li>
          ))}
        </ul>
        <p>{words.text(asked.length)}</p>
        <div className="cp-form__actions cp-mod-connect__ways">
          <button type="button" className="cp-button" onClick={() => answer(mod, asked, false)}>{words.notNow}</button>
          <button type="button" className="cp-button" data-variant="primary" onClick={() => answer(mod, asked, true)}>{words.allow}</button>
        </div>
      </div>
    </div>
  );
}

/** The files of a mod in its settings: what the user answered for each, changed at once. */
export function ModFilesField({ mod }: { mod: ModInfo }) {
  const answers = useCan('allowModFiles');
  const words = t.mods.files;
  if (!mod.fileStates.length) return null;
  return (
    <PanelPart title={words.row}>
      <ul className="cp-mod-files">
        {mod.fileStates.map((file) => {
          const allowed = file.state === 'allowed', act = allowed ? words.withdraw : words.allow;
          return (
            <li key={file.name}>
              <FileLine real={file.real}><small>{words.states[file.state]}</small></FileLine>
              {answers && file.state !== 'closed' && file.state !== 'missing' && (
                <button type="button" className="cp-button" data-variant={allowed ? 'quiet' : undefined} data-size="small" aria-label={words.actOn(act, file.real)} onClick={() => answer(mod, [file], !allowed)}>{act}</button>
              )}
            </li>
          );
        })}
      </ul>
    </PanelPart>
  );
}
