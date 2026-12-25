import { useEffect, useLayoutEffect, useState } from 'react';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { useMedia, WIDE_LAYOUT } from '../lib/media.ts';
import { isFullScreen } from '../lib/title-bar.ts';
import { selectSessionsCovered, useSessions } from '../state/sessions.ts';
import { FoldListIcon, UnfoldListIcon } from './Icons.tsx';

export function TitleBar() {
  const listHidden = useSessions((s) => s.listHidden);
  const hideList = useSessions((s) => s.hideList);
  const covered = useSessions(selectSessionsCovered);
  const ready = useSessions((s) => s.claude !== null && s.onboarded);
  const wide = useMedia(WIDE_LAYOUT);
  const [fullScreen, setFullScreen] = useState(isFullScreen);
  useEffect(() => {
    const update = () => setFullScreen(isFullScreen());
    window.addEventListener('resize', update);
    return () => window.removeEventListener('resize', update);
  }, []);
  const hasButton = ready && wide && !covered;
  const place = !fullScreen ? 'inset' : hasButton && listHidden ? 'full' : null;
  useLayoutEffect(() => {
    if (place) document.documentElement.dataset.titlebar = place;
    else delete document.documentElement.dataset.titlebar;
  }, [place]);
  const label = listHidden ? t.session.list.showList : t.session.list.hideList;
  return (
    <div className="cp-titlebar">
      {hasButton && (
        <Tooltip text={label}>
          <button type="button" className="cp-titlebar__list" aria-label={label} onClick={() => hideList(!listHidden)}>
            {listHidden ? <UnfoldListIcon /> : <FoldListIcon />}
          </button>
        </Tooltip>
      )}
    </div>
  );
}
