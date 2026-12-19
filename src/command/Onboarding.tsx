import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { DEFAULT_DEVICE_PERMISSIONS } from '../../shared/devices.ts';
import { LANGUAGES } from '../../shared/i18n.ts';
import { isFullPath } from '../../shared/paths.ts';
import { DEFAULT_PUSH_DETAIL } from '../../shared/push.ts';
import type { IsolateMode, PermissionMode, Preferences } from '../../shared/protocol.ts';
import { CACHE_PREFERENCES } from '../../shared/cache.ts';
import { t } from '../i18n/index.ts';
import { homeRelative } from '../lib/format.ts';
import { useSessions } from '../state/sessions.ts';
import {
  AutomatonIcon, BranchIcon, BrandMark, CheckIcon, ChevronDownIcon, DashboardIcon, FolderIcon, HandIcon, PencilIcon, PersonIcon, PipelineIcon,
  PlusIcon, PullRequestIcon, SendUpIcon, SessionsIcon, TerminalIcon, TuneIcon, UltracodeIcon,
} from './Icons.tsx';
import { Intro, introSkipped } from './Intro.tsx';
import { LANGUAGE_NAMES } from './PreferenceFields.tsx';
import { markNewsSeen } from './WhatsNewDialog.tsx';

const STEPS = ['check', 'folders', 'work', 'notify', 'launch'] as const;
const MODES: { mode: PermissionMode; icon: ReactNode }[] = [
  { mode: 'manual', icon: <HandIcon /> },
  { mode: 'acceptEdits', icon: <PencilIcon /> },
  { mode: 'auto', icon: <UltracodeIcon /> },
];
const MODELS = ['opus', 'sonnet', 'haiku'];
const REVEAL_MS = 520;
const SETTLE_MS = 200;
const LEAVE_MS = 520;

type Row = { key: string; icon: ReactNode; title: string; text: string; state: 'ok' | 'warn' | 'idle' | 'busy'; badge?: string; command?: string; action?: ReactNode };

export function Onboarding() {
  const [introDone, setIntroDone] = useState(introSkipped);
  const [step, setStep] = useState(0);
  const [leaving, setLeaving] = useState(false);
  const claude = useSessions((s) => s.claude);
  const account = useSessions((s) => s.claudeAccount);
  const forges = useSessions((s) => s.forges);
  const git = useSessions((s) => s.setupGit);
  const send = useSessions((s) => s.send);
  const models = useSessions((s) => s.models);
  const language = useSessions((s) => s.language);
  const setPreferences = useSessions((s) => s.setPreferences);
  const rootsLocked = useSessions((s) => s.rootsLocked);
  const lockedRoots = useSessions((s) => s.roots);
  const suggestions = useSessions((s) => s.rootSuggestions);

  const [roots, setRoots] = useState<string[]>([]);
  const [added, setAdded] = useState<string[]>([]);
  const [defaultFolder, setDefaultFolder] = useState('');
  const [mode, setMode] = useState<PermissionMode>('auto');
  const [model, setModel] = useState('opus');
  const [isolate, setIsolate] = useState<IsolateMode>('busy');
  const [allowed, setAllowed] = useState(false);
  const [prompt, setPrompt] = useState('');

  useEffect(() => { send({ t: 'suggestRoots' }); send({ t: 'checkSetup' }); }, [send]);
  useEffect(() => {
    if (suggestions) setRoots((current) => (current.length ? current : suggestions.filter((folder) => folder.projects > 0).slice(0, 3).map((folder) => folder.path)));
  }, [suggestions]);

  const chosen = rootsLocked ? lockedRoots : roots;
  const home = chosen.includes(defaultFolder) ? defaultFolder : chosen[0] ?? '';
  const words = t.onboarding;

  const finish = (text?: string) => {
    if (leaving) return;
    setLeaving(true);
    markNewsSeen();
    const preferences: Preferences = {
      notifications: true, defaultFolder: home, model, permissionMode: mode, agentNote: '', isolate, autoPip: true, agentCursor: true, autoTag: false, autoTagRule: '', pipelineNews: true,
      journalFolder: '', favoriteNotes: [], automataFolder: '', hooksAddress: '',
      copyOnSelect: false, effort: '', claude: {}, timeFormat: 'auto', timestamps: false, turnDuration: true, detailedActions: false, promptSuggestions: true, reduceMotion: false, windowStyle: 'classic', threadFont: 'ui', terminalThread: false, tagColors: false, aquarium: true, remoteByDefault: false, phoneAccess: false, tailscaleTrust: false, devicePermissions: DEFAULT_DEVICE_PERMISSIONS, pushDetail: DEFAULT_PUSH_DETAIL, idleCompact: 0, accountsBrowser: 'shared', keptSites: [], defaultAccount: '', accountFallback: true, automataAccount: '', automataPaused: false, runPermissionMinutes: 10, codexWorker: true, codexModel: '', geminiWorker: true, geminiModel: '',
      ...CACHE_PREFERENCES,
      language, roots: chosen,
    };
    window.setTimeout(() => {
      send({ t: 'onboard', preferences });
      if (!text || !home) return;
      const stop = useSessions.subscribe((state) => {
        if (!state.onboarded) return;
        stop();
        state.createSession({ cwd: home, model, permissionMode: mode, text });
      });
    }, LEAVE_MS);
  };

  const ready = step !== 1 || chosen.length > 0;
  const next = () => { if (ready && step < STEPS.length - 1) setStep(step + 1); };
  const back = () => { if (step > 0) setStep(step - 1); };
  useEffect(() => {
    if (!introDone || leaving) return;
    const onKey = (event: KeyboardEvent) => {
      const typing = event.target instanceof HTMLElement && event.target.closest('input, textarea, select');
      if (typing) return;
      if (event.key === 'Enter') { event.preventDefault(); next(); }
      if (event.key === 'ArrowLeft') back();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  const github = forges?.find((forge) => forge.forge === 'github');
  const rows: Row[] = [
    claude === null ? { key: 'claude', icon: <TerminalIcon />, title: words.check.claude, text: '', state: 'busy' }
      : claude.found ? { key: 'claude', icon: <TerminalIcon />, title: words.check.claude, text: words.check.claudeFound(claude.version ?? ''), state: 'ok' }
        : { key: 'claude', icon: <TerminalIcon />, title: words.check.claude, text: words.check.claudeMissing, state: 'warn', badge: words.check.toInstall, command: 'npm install -g @anthropic-ai/claude-code' },
    !claude?.found ? { key: 'account', icon: <PersonIcon />, title: words.check.account, text: claude ? words.check.accountWaits : '', state: claude ? 'idle' : 'busy', badge: words.check.waiting }
      : account === null || account.busy ? { key: 'account', icon: <PersonIcon />, title: words.check.account, text: '', state: 'busy' }
        : account.loggedIn ? { key: 'account', icon: <PersonIcon />, title: words.check.account, text: words.check.accountOn(planName(account.plan)), state: 'ok' }
          : { key: 'account', icon: <PersonIcon />, title: words.check.account, text: words.check.accountOff, state: 'warn', action: <button type="button" className="cp-onb__small" onClick={() => send({ t: 'claudeLogin' })}>{words.check.signIn}</button> },
    git === undefined ? { key: 'git', icon: <BranchIcon />, title: words.check.git, text: '', state: 'busy' }
      : git ? { key: 'git', icon: <BranchIcon />, title: words.check.git, text: words.check.gitFound(git), state: 'ok' }
        : { key: 'git', icon: <BranchIcon />, title: words.check.git, text: words.check.gitMissing, state: 'warn', badge: words.check.toInstall, command: 'xcode-select --install' },
    forges === null ? { key: 'gh', icon: <PullRequestIcon />, title: words.check.gh, text: '', state: 'busy' }
      : github?.version ? { key: 'gh', icon: <PullRequestIcon />, title: words.check.gh, text: words.check.ghFound(github.version.split(' ')[0]!), state: 'ok' }
        : { key: 'gh', icon: <PullRequestIcon />, title: words.check.gh, text: words.check.ghMissing, state: 'idle', badge: words.check.absent, command: 'brew install gh' },
  ];
  const [shown, setShown] = useState(0);
  const [settled, setSettled] = useState(0);
  const known = rows.map((row) => (row.state === 'busy' ? '0' : '1')).join('');
  useEffect(() => {
    if (!introDone || step !== 0) return;
    if (shown === settled && shown < known.length) { const timer = window.setTimeout(() => setShown(shown + 1), shown ? SETTLE_MS : 300); return () => clearTimeout(timer); }
    if (settled < shown && known[settled] === '1') { const timer = window.setTimeout(() => setSettled(settled + 1), REVEAL_MS); return () => clearTimeout(timer); }
  }, [introDone, step, shown, settled, known]);
  const checked = settled === rows.length;
  const checkTitle = !checked ? words.check.title : claude?.found ? words.check.ready : words.check.missing;

  const modelChoices = MODELS.map((value) => ({ value, label: models.find((choice) => choice.value === value)?.label ?? value[0]!.toUpperCase() + value.slice(1) }));

  return (
    <div className="cp-onb" data-intro={!introDone || undefined}>
      {!introDone && <Intro onDone={() => setIntroDone(true)} />}
      <div className="cp-onb__app" data-on={introDone || undefined} data-leaving={leaving || undefined}>
        <nav className="cp-onb__rail" aria-hidden="true">
          <BrandMark />
          <i data-here><SessionsIcon /></i><i><PipelineIcon /></i><i><AutomatonIcon /></i><i><DashboardIcon /></i>
        </nav>
        <main className="cp-onb__stage" aria-labelledby="onboarding-title">
          <header className="cp-onb__top">
            <p className="cp-onb__crumb"><b>{words.label}</b>{words.count(step + 1, STEPS.length)}</p>
            <label className="cp-onb__lang">
              <select value={language} onChange={(event) => setPreferences({ language: event.target.value as Preferences['language'] })} aria-label={t.settings.language}>
                {LANGUAGES.map((option) => <option key={option} value={option} lang={option}>{LANGUAGE_NAMES[option]}</option>)}
              </select>
              <ChevronDownIcon />
            </label>
          </header>

          <div className="cp-onb__steps">
            <Step index={0} step={step}>
              <Orb lit={!checked}><BrandMark /></Orb>
              <h1 id={step === 0 ? 'onboarding-title' : undefined}>{checkTitle}</h1>
              <p className="cp-onb__lead">{words.check.lead}</p>
              <div className="cp-onb__card cp-onb__checks">
                <span className="cp-onb__wire" data-running={!checked || undefined} aria-hidden="true" />
                {rows.map((row, index) => {
                  const state = index >= shown ? 'hidden' : index >= settled ? 'busy' : row.state;
                  return (
                    <div key={row.key} className="cp-onb__check" data-state={state}>
                      <span className="cp-onb__icon">{row.icon}</span>
                      <div>
                        <b>{row.title}</b>
                        <small>{state === 'busy' ? words.check.checking : state === 'hidden' ? '' : row.text}</small>
                        {state !== 'busy' && state !== 'hidden' && row.command && <Command text={row.command} />}
                      </div>
                      <span className="cp-onb__status">
                        {state === 'busy' && <span className="cp-onb__spin" />}
                        {state === 'ok' && <Tick />}
                        {(state === 'warn' || state === 'idle') && (row.action ?? (row.badge && <span className="cp-onb__badge" data-warn={state === 'warn' || undefined}>{row.badge}</span>))}
                      </span>
                    </div>
                  );
                })}
              </div>
            </Step>

            <Step index={1} step={step}>
              <Orb><FolderIcon /></Orb>
              <h1 id={step === 1 ? 'onboarding-title' : undefined}>{words.folders.title}</h1>
              <p className="cp-onb__lead">{words.folders.lead}</p>
              <Folders
                active={step === 1} roots={chosen} locked={rootsLocked} added={added} home={home}
                onToggle={(folder) => setRoots(roots.includes(folder) ? roots.filter((root) => root !== folder) : [...roots, folder])}
                onAdd={(folder) => { setAdded((current) => (current.includes(folder) ? current : [...current, folder])); setRoots((current) => (current.includes(folder) ? current : [...current, folder])); }}
                onHome={(folder) => { setDefaultFolder(folder); setRoots((current) => (current.includes(folder) ? current : [...current, folder])); }}
              />
            </Step>

            <Step index={2} step={step}>
              <Orb><TuneIcon /></Orb>
              <h1 id={step === 2 ? 'onboarding-title' : undefined}>{words.work.title}</h1>
              <p className="cp-onb__lead">{words.work.lead}</p>
              <div className="cp-onb__modes" role="radiogroup" aria-label={words.work.title}>
                {MODES.map(({ mode: each, icon }) => (
                  <button key={each} type="button" role="radio" aria-checked={mode === each} className="cp-onb__mode" data-beam={mode === each || undefined} onClick={() => setMode(each)}>
                    <span className="cp-onb__icon">{icon}</span>
                    <b>{words.work.modes[each as keyof typeof words.work.modes].title}{each === 'auto' && <em>{words.work.recommended}</em>}</b>
                    <p>{words.work.modes[each as keyof typeof words.work.modes].text}</p>
                  </button>
                ))}
              </div>
              <div className="cp-onb__card cp-onb__rows" data-wide>
                <div className="cp-onb__row">
                  <div><b>{words.work.model}</b><small>{words.work.modelHint}</small></div>
                  <Segmented value={model} choices={modelChoices} onChange={setModel} label={words.work.model} active={step === 2} />
                </div>
                <div className="cp-onb__row">
                  <div><b>{words.work.isolate}</b><small>{words.work.isolateHint}</small></div>
                  <Switch on={isolate !== 'never'} label={words.work.isolate} onChange={(on) => setIsolate(on ? 'busy' : 'never')} />
                </div>
              </div>
            </Step>

            <Step index={3} step={step}>
              <Desk active={step === 3} />
              <h1 id={step === 3 ? 'onboarding-title' : undefined}>{words.notify.title}</h1>
              <p className="cp-onb__lead">{words.notify.lead}</p>
              <div className="cp-onb__card cp-onb__rows">
                <div className="cp-onb__row">
                  <div><b>{words.notify.notifications}</b><small>{words.notify.notificationsHint}</small></div>
                  <button type="button" className="cp-onb__allow" data-done={allowed || undefined} onClick={() => { setAllowed(true); send({ t: 'testNotification' }); }}>
                    {allowed && <CheckIcon />}{allowed ? words.notify.allowed : words.notify.allow}
                  </button>
                </div>
                <div className="cp-onb__row">
                  <div><b>{words.notify.sound}</b><small>{words.notify.soundHint}</small></div>
                  <SoundSwitch />
                </div>
              </div>
            </Step>

            <Step index={4} step={step}>
              <Orb><CheckIcon /></Orb>
              <h1 id={step === 4 ? 'onboarding-title' : undefined}>{words.launch.title}</h1>
              <p className="cp-onb__lead">{words.launch.lead}</p>
              <form className="cp-onb__composer" data-beam onSubmit={(event) => { event.preventDefault(); if (prompt.trim()) finish(prompt.trim()); }}>
                <textarea
                  value={prompt} onChange={(event) => setPrompt(event.target.value)} placeholder={words.launch.placeholder} aria-label={words.launch.placeholder} rows={2}
                  onKeyDown={(event) => { if (event.key === 'Enter' && !event.shiftKey) { event.preventDefault(); if (prompt.trim()) finish(prompt.trim()); } }}
                  ref={(field) => { if (field && step === 4 && document.activeElement !== field) window.setTimeout(() => field.focus(), 420); }}
                />
                <div className="cp-onb__composer-bar">
                  <span className="cp-onb__chips">
                    <span className="cp-onb__chip"><FolderIcon /><code>{home ? homeRelative(home) : '…'}</code></span>
                    <span className="cp-onb__chip">{modelChoices.find((choice) => choice.value === model)?.label}</span>
                    <span className="cp-onb__chip">{words.work.modes[mode as keyof typeof words.work.modes]?.title}</span>
                  </span>
                  <button type="submit" className="cp-onb__go" disabled={!prompt.trim() || !home} aria-label={words.launch.start}><SendUpIcon /></button>
                </div>
              </form>
              <div className="cp-onb__ideas">
                {words.launch.ideas.map((idea) => <button key={idea} type="button" className="cp-onb__idea" onClick={() => setPrompt(idea)}>{idea}</button>)}
              </div>
            </Step>
          </div>

          <footer className="cp-onb__foot">
            <button type="button" className="cp-onb__button" data-quiet hidden={step === 0} onClick={back}>{words.back}</button>
            <span className="cp-onb__dots" aria-hidden="true">{STEPS.map((name, index) => <i key={name} data-here={index === step || undefined} data-done={index < step || undefined} />)}</span>
            {step < STEPS.length - 1
              ? <button type="button" className="cp-onb__button" disabled={!ready || (step === 0 && !checked)} onClick={next}>{words.next} <kbd>⏎</kbd></button>
              : <button type="button" className="cp-onb__button" data-quiet onClick={() => finish()}>{words.launch.later}</button>}
          </footer>
        </main>
      </div>
    </div>
  );
}

const planName = (plan?: string) => (plan ? plan[0]!.toUpperCase() + plan.slice(1) : '');

function Step({ index, step, children }: { index: number; step: number; children: ReactNode }) {
  return <section className="cp-onb__step" data-here={index === step || undefined} data-past={index < step || undefined} aria-hidden={index !== step} inert={index !== step}>{children}</section>;
}

function Orb({ lit, children }: { lit?: boolean; children: ReactNode }) {
  return <span className="cp-onb__orb" data-beam={lit || undefined} aria-hidden="true">{children}</span>;
}

function Tick() {
  return <svg className="cp-onb__tick" viewBox="0 0 20 20" aria-hidden="true"><circle cx="10" cy="10" r="10" /><path d="m6 10.2 2.6 2.6L14 7.4" /></svg>;
}

function Command({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <span className="cp-onb__command">
      <code>{text}</code>
      <button type="button" className="cp-onb__small" onClick={() => { void navigator.clipboard?.writeText(text); setCopied(true); }}>{copied ? t.onboarding.check.copied : t.onboarding.check.copy}</button>
    </span>
  );
}

function Switch({ on, label, onChange }: { on: boolean; label: string; onChange: (on: boolean) => void }) {
  return <button type="button" role="switch" aria-checked={on} aria-label={label} className="cp-onb__switch" onClick={() => onChange(!on)} />;
}

function SoundSwitch() {
  const sound = useSessions((s) => s.sound);
  const toggleSound = useSessions((s) => s.toggleSound);
  return <Switch on={sound} label={t.onboarding.notify.sound} onChange={toggleSound} />;
}

function Segmented({ value, choices, onChange, label, active }: { value: string; choices: { value: string; label: string }[]; onChange: (value: string) => void; label: string; active: boolean }) {
  const box = useRef<HTMLDivElement>(null);
  const knob = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    const on = box.current?.querySelector<HTMLElement>('[aria-checked="true"]');
    if (!on || !knob.current) return;
    knob.current.style.setProperty('--left', `${on.offsetLeft}px`);
    knob.current.style.setProperty('--width', `${on.offsetWidth}px`);
  }, [value, active]);
  return (
    <div ref={box} className="cp-onb__segmented" role="radiogroup" aria-label={label}>
      <span ref={knob} className="cp-onb__knob" aria-hidden="true" />
      {choices.map((choice) => <button key={choice.value} type="button" role="radio" aria-checked={choice.value === value} onClick={() => onChange(choice.value)}>{choice.label}</button>)}
    </div>
  );
}

function Folders({ active, roots, locked, added, home, onToggle, onAdd, onHome }: {
  active: boolean; roots: string[]; locked: boolean; added: string[]; home: string;
  onToggle: (folder: string) => void; onAdd: (folder: string) => void; onHome: (folder: string) => void;
}) {
  const suggestions = useSessions((s) => s.rootSuggestions);
  const [typing, setTyping] = useState(false);
  const [path, setPath] = useState('');
  const [failed, setFailed] = useState(false);
  const words = t.onboarding.folders;
  if (locked) return <div className="cp-onb__card cp-onb__folders"><p className="cp-onb__note">{words.locked}</p>{roots.map((root) => <FolderRow key={root} path={root} detail="" on home={root === home} />)}</div>;
  const listed = [...(suggestions ?? []).map((folder) => folder.path), ...added.filter((folder) => !suggestions?.some((suggestion) => suggestion.path === folder))];
  const picker = window.openSpaceDesktop?.pickFolder;
  const add = async () => {
    setFailed(false);
    if (!picker) { setTyping(true); return; }
    try { const folder = await picker(); if (folder) onAdd(folder); } catch { setFailed(true); setTyping(true); }
  };
  const submit = () => {
    const folder = path.trim().replace(/(?<=[^\\/:])[\\/]+$/, '');
    if (!isFullPath(folder)) return;
    onAdd(folder);
    setPath('');
    setTyping(false);
  };
  return (
    <div className="cp-onb__card cp-onb__folders">
      <span className="cp-onb__scan" data-done={(active && suggestions !== null) || undefined} aria-hidden="true" />
      {suggestions === null && <p className="cp-onb__note">{words.searching}</p>}
      <div className="cp-onb__list">
      {listed.map((folder, index) => {
        const projects = suggestions?.find((suggestion) => suggestion.path === folder)?.projects;
        return (
          <FolderRow
            key={folder} path={folder} order={index} on={roots.includes(folder)} home={folder === home}
            detail={projects === undefined || projects < 0 ? words.added : words.projects(projects)}
            onToggle={() => onToggle(folder)} onHome={() => onHome(folder)}
          />
        );
      })}
      </div>
      {typing ? (
        <div className="cp-onb__add">
          <PlusIcon />
          <input autoFocus value={path} onChange={(event) => setPath(event.target.value)} placeholder={words.pathPlaceholder} aria-label={words.add}
            onKeyDown={(event) => { if (event.key === 'Enter') { event.preventDefault(); submit(); } if (event.key === 'Escape') setTyping(false); }} />
        </div>
      ) : (
        <button type="button" className="cp-onb__add" onClick={() => { void add(); }}><PlusIcon />{words.add}</button>
      )}
      {failed && <p className="cp-onb__note" role="alert">{words.browseFailed}</p>}
    </div>
  );
}

function FolderRow({ path, detail, on, home, order = 0, onToggle, onHome }: { path: string; detail: string; on: boolean; home: boolean; order?: number; onToggle?: () => void; onHome?: () => void }) {
  const words = t.onboarding.folders;
  return (
    <div className="cp-onb__folder" data-on={on || undefined} style={{ '--order': order } as CSSProperties}>
      <button type="button" role="checkbox" aria-checked={on} aria-label={path} className="cp-onb__box" disabled={!onToggle} onClick={onToggle}><CheckIcon /></button>
      <span className="cp-onb__folder-icon"><FolderIcon /></span>
      <div><b title={path}>{homeRelative(path)}</b>{detail && <small>{detail}</small>}</div>
      {onHome && <button type="button" className="cp-onb__home" data-home={home || undefined} onClick={onHome}>{home ? words.isDefault : words.makeDefault}</button>}
    </div>
  );
}

function Desk({ active }: { active: boolean }) {
  const [shown, setShown] = useState(false);
  useEffect(() => {
    if (!active) { setShown(false); return; }
    const first = window.setTimeout(() => setShown(true), 500);
    const loop = window.setInterval(() => { setShown(false); window.setTimeout(() => setShown(true), 900); }, 4200);
    return () => { clearTimeout(first); clearInterval(loop); };
  }, [active]);
  const words = t.onboarding.notify.sample;
  return (
    <div className="cp-onb__desk" aria-hidden="true">
      <div className="cp-onb__menubar" />
      <div className="cp-onb__note-card" data-in={shown || undefined}>
        <span className="cp-onb__app-icon"><BrandMark /></span>
        <div><b>{words.title}<span>{words.when}</span></b><p>{words.text}</p></div>
        <span className="cp-onb__note-actions"><i>{words.reply}</i><i>{words.open}</i></span>
      </div>
    </div>
  );
}
