import { type KeyboardEvent, useCallback, useEffect, useState } from 'react';
import { t } from '../i18n/index.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { readToursSeen, type Seen, takeTour, type TourPage } from '../state/page-tour.ts';
import { useSessions } from '../state/sessions.ts';
import { PIECE_FILMS } from '../state/tour-films.ts';
import { askTour, tourPageOf, useTourAsked } from '../state/tour-open.ts';
import { FactoryFilm } from './FactoryFilm.tsx';
import { CloseIcon, QuestionIcon } from './Icons.tsx';
import { Modal } from './Modal.tsx';
import { PieceFilm } from './PieceFilm.tsx';

const SEEN_KEY = 'tours';
const SEEN: Seen = { read: () => readPreference(SEEN_KEY, []), write: (pages) => writePreference(SEEN_KEY, pages) };
const RETRY_MS = 400;
/** What the page is used with first: the keyboard goes there once its tour is over. */
const START = '.cp-shell .cp-wish input, .cp-shell .cp-search-field input';

/** The tour of a page: by itself the first time the page is open and nothing is over it, then by its question mark. */
export function PageTour() {
  const page = useSessions(tourPageOf);
  const aimed = useSessions((s) => !!(s.automatonId || s.teamId || s.teamAsk || s.modSettings));
  const asked = useTourAsked((s) => s.page);
  const [open, setOpen] = useState<TourPage | null>(null);

  useEffect(() => {
    if (!page || aimed || readToursSeen(SEEN.read()).includes(page)) return;
    const look = () => {
      if (document.querySelector('dialog[open], [popover]:popover-open')) return;
      window.clearInterval(timer);
      if (takeTour(page, SEEN)) setOpen(page);
    };
    const timer = window.setInterval(look, RETRY_MS);
    return () => window.clearInterval(timer);
  }, [page, aimed]);

  const shown = asked ?? open;
  const close = useCallback(() => { setOpen(null); useTourAsked.setState({ page: null }); }, []);
  useEffect(() => { if (shown && shown !== page) close(); }, [shown, page, close]);
  return shown && shown === page ? <Tour key={shown} page={shown} onClose={close} /> : null;
}

/** At the right of the name of a page: its tour again. */
export function TourButton() {
  const page = useSessions(tourPageOf);
  return page && <button type="button" className="cp-icon-button cp-tour-button" aria-label={t.tour.again} title={t.tour.again} onClick={() => askTour(page)}><QuestionIcon /></button>;
}

function Tour({ page, onClose }: { page: TourPage; onClose: () => void }) {
  const words = t.tour;
  const { title, note, steps } = words.pages[page];
  const [at, setAt] = useState(0);
  const last = at === steps.length - 1;
  const go = () => {
    if (!last) { setAt(at + 1); return; }
    onClose();
    requestAnimationFrame(() => document.querySelector<HTMLElement>(START)?.focus());
  };
  const onKey = (event: KeyboardEvent) => {
    const by = event.key === 'ArrowRight' || event.key === 'ArrowDown' ? 1 : event.key === 'ArrowLeft' || event.key === 'ArrowUp' ? -1 : 0;
    if (!by || event.metaKey || event.ctrlKey || event.altKey) return;
    event.preventDefault();
    setAt(Math.min(steps.length - 1, Math.max(0, at + by)));
  };
  return (
    <Modal title={title} onClose={onClose} look="showcase">
      <div className="cp-tour" onKeyDown={onKey}>
        <div className="cp-tour__words">
          <h2>{title}</h2>
          <p>{note}</p>
          <ol>
            {steps.map((step, index) => (
              <li key={step.title}>
                <button type="button" aria-current={index === at ? 'step' : undefined} onClick={() => setAt(index)}>
                  <b>{step.title}</b>{index === at && <span>{step.text}</span>}
                </button>
              </li>
            ))}
          </ol>
          <footer>
            {!last && <button type="button" className="cp-button" onClick={onClose}>{words.skip}</button>}
            <button type="button" className="cp-button" data-variant="primary" data-autofocus onClick={go}>{last ? words.go : words.next}</button>
          </footer>
        </div>
        <div className="cp-tour__picture">
          <div key={`${page}-${at}`} aria-hidden="true" className="cp-tour__scene" inert>{page === 'pipelines' ? <FactoryFilm step={at} /> : <PieceFilm plan={PIECE_FILMS[page][at]} />}</div>
          <button type="button" className="cp-icon-button cp-tour__close cp-own-close" aria-label={words.close} title={words.close} onClick={onClose}><CloseIcon /></button>
        </div>
      </div>
    </Modal>
  );
}
