import { useEffect, useState } from 'react';
import { DEFAULT_DEVICE_PERMISSIONS } from '../../shared/devices.ts';
import { DEFAULT_PUSH_DETAIL } from '../../shared/push.ts';
import type { Preferences } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { FoldersPicker, HabitsFields, LanguagePicker } from './PreferenceFields.tsx';
import { ShowcaseArt } from './ShowcaseArt.tsx';
import { ONBOARDING_SLIDES, Tour } from './Tour.tsx';
import { markNewsSeen } from './WhatsNewDialog.tsx';
import { CACHE_PREFERENCES } from '../../shared/cache.ts';

/**
 * The first start: the language, who the user is (their own character, their birthday), the folders sessions may run in,
 * how they like to work, and a tour of what Open Space does (Tour.tsx, which can be skipped). Nothing runs before it is done; everything stays changeable afterwards (the crew editor, the
 * settings). The language is saved at once and the page is mounted again in it, losing what was typed: so it comes first.
 */
export function Onboarding() {
  const claude = useSessions((s) => s.claude);
  const rootsLocked = useSessions((s) => s.rootsLocked);
  const lockedRoots = useSessions((s) => s.roots);
  const suggestions = useSessions((s) => s.rootSuggestions);
  const send = useSessions((s) => s.send);
  const language = useSessions((s) => s.language);
  const saveLanguage = useSessions((s) => s.setPreferences);
  const steps = t.settings.onboarding.steps;
  const [step, setStep] = useState(0);
  const [slide, setSlide] = useState(0);
  const [roots, setRoots] = useState<string[]>([]);
  const [preferences, setPreferences] = useState<Omit<Preferences, 'roots'>>({
    notifications: true, defaultFolder: '', model: 'opus', permissionMode: 'auto', agentNote: '', isolate: 'busy', autoPip: true, agentCursor: true, autoTag: false, autoTagRule: '', pipelineNews: true,
    // empty: the server's default (~/Journal), and no numbers file; changed later in the settings
    journalFolder: '',
    favoriteNotes: [],
    automataFolder: '',
    hooksAddress: '',
    copyOnSelect: false, effort: '', claude: {}, timeFormat: 'auto', timestamps: false, turnDuration: true, detailedActions: false, promptSuggestions: true, reduceMotion: false, windowStyle: 'classic', threadFont: 'ui', terminalThread: false, tagColors: false, remoteByDefault: false, phoneAccess: false, tailscaleTrust: false, devicePermissions: DEFAULT_DEVICE_PERMISSIONS, pushDetail: DEFAULT_PUSH_DETAIL, idleCompact: 0, accountsBrowser: 'shared', keptSites: [], defaultAccount: '', accountFallback: true, automataAccount: '', automataPaused: false, runPermissionMinutes: 10, codexWorker: true, codexModel: '', geminiWorker: true, geminiModel: '',
    ...CACHE_PREFERENCES,
  });

  useEffect(() => { send({ t: 'suggestRoots' }); }, [send]);
  // the folders holding the most projects come checked
  useEffect(() => {
    if (suggestions) setRoots((current) => (current.length ? current : suggestions.filter((folder) => folder.projects > 0).slice(0, 3).map((folder) => folder.path)));
  }, [suggestions]);

  const welcome = t.settings.onboarding.welcome;
  const chosenRoots = rootsLocked ? lockedRoots : roots;
  const canGoOn = step === 1 ? chosenRoots.length > 0 : true;
  const finish = () => {
    const defaultFolder = chosenRoots.includes(preferences.defaultFolder) ? preferences.defaultFolder : chosenRoots[0] ?? '';
    // the news of this version would only repeat the tour
    markNewsSeen();
    send({ t: 'onboard', preferences: { ...preferences, language, defaultFolder, roots: chosenRoots } });
  };
  const touring = step === steps.length - 1;
  const lastSlide = slide === ONBOARDING_SLIDES.length - 1;
  const next = () => {
    if (!canGoOn) return;
    if (!touring) setStep(step + 1);
    else if (lastSlide) finish();
    else setSlide(slide + 1);
  };
  const back = () => { if (touring && slide > 0) setSlide(slide - 1); else setStep(step - 1); };

  return (
    <main className="cp-onboarding" aria-labelledby="onboarding-title">
      <div className="cp-onboarding__card" data-touring={touring}>
        <ol className="cp-onboarding__steps" aria-label={t.settings.onboarding.stepsLabel}>
          {steps.map((label, index) => <li key={label} aria-current={index === step ? 'step' : undefined} data-done={index < step}>{label}</li>)}
        </ol>

        {step === 0 && (
          <section className="cp-onboarding__page">
            <div className="cp-onboarding__hero">
              <ShowcaseArt art="room" />
              <LanguagePicker language={language} onLanguage={(next) => saveLanguage({ language: next })} />
            </div>
            <h1 id="onboarding-title">{welcome.title}</h1>
            <p className="cp-onboarding__lead">{welcome.intro}</p>
            <p className="cp-muted">{welcome.setup[0]}<code>CLAUDE.md</code>{welcome.setup[1]}<code>claude</code>{welcome.setup[2]}</p>
            {claude?.found
              ? <p className="cp-onboarding__check" data-ok="true">{welcome.claudeFound(claude.version)}</p>
              : <p className="cp-onboarding__check" data-ok="false">{welcome.claudeMissing[0]}<code>npm install -g @anthropic-ai/claude-code</code>{welcome.claudeMissing[1]}<code>claude</code>{welcome.claudeMissing[2]}</p>}
            <p className="cp-muted">{welcome.fewSteps}</p>
          </section>
        )}

        {step === 1 && (
          <section className="cp-onboarding__page">
            <h1 id="onboarding-title">{t.settings.onboarding.folders.title}</h1>
            <p className="cp-muted">{t.settings.onboarding.folders.intro}</p>
            <FoldersPicker
              roots={chosenRoots} onRoots={setRoots} defaultFolder={preferences.defaultFolder} onDefaultFolder={(defaultFolder) => setPreferences({ ...preferences, defaultFolder })}
              suggestions={suggestions} locked={rootsLocked}
            />
          </section>
        )}

        {step === 2 && (
          <section className="cp-onboarding__page">
            <h1 id="onboarding-title">{t.settings.onboarding.habits.title}</h1>
            <HabitsFields habits={preferences} onHabits={(habits) => setPreferences({ ...preferences, ...habits })} />
          </section>
        )}

        {touring && <Tour index={slide} onIndex={setSlide} slides={ONBOARDING_SLIDES} />}

        <div className="cp-onboarding__actions">
          {touring && !lastSlide && <button type="button" className="cp-button cp-onboarding__skip" data-variant="quiet" onClick={finish}>{t.showcase.tour.skip}</button>}
          {step > 0 && <button type="button" className="cp-button" onClick={back}>{t.settings.onboarding.back}</button>}
          <button type="button" className="cp-button" data-variant="primary" disabled={!canGoOn} onClick={next}>
            {step === 0 ? t.settings.onboarding.start : touring ? (lastSlide ? t.settings.onboarding.finish : t.showcase.tour.next) : t.settings.onboarding.next}
          </button>
        </div>
      </div>
    </main>
  );
}
