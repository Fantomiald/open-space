import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { DEFAULT_DEVICE_PERMISSIONS } from '../../shared/devices.ts';
import { LANGUAGES } from '../../shared/i18n.ts';
import { isFullPath } from '../../shared/paths.ts';
import { DEFAULT_PUSH_DETAIL } from '../../shared/push.ts';
import { DEFAULT_APP_PREFERENCES } from '../../shared/app-preferences.ts';
import { DEFAULT_LAYOUT_PREFERENCES, DEFAULT_WORKER_PREFERENCES, type IsolateMode, type Preferences, type WorkerDetails, agentChange, agentClis, agentModel as agentModelOf } from '../../shared/protocol.ts';
import { askModes as askModesOf, isBuiltIn, providerOrder, type AskMode, type BuiltInCli, type WorkerCli } from '../../shared/providers.ts';
import { CACHE_PREFERENCES } from '../../shared/cache.ts';
import { t } from '../i18n/index.ts';
import { capitalized, homeRelative } from '../lib/format.ts';
import { IS_WINDOWS } from '../lib/platform.ts';
import { useSessions } from '../state/sessions.ts';
import { askModeFor, installCommand, type SetupAgent, setupAgents, type SetupCli, setupDefault, signInLine } from '../state/setup-agents.ts';
import {
  AutomatonIcon, BrandMark, CheckIcon, ClaudeIcon, ChevronDownIcon, McpIcon, FolderIcon, HandIcon, PencilIcon, PipelineIcon, PlusIcon, SessionsIcon, SearchIcon, ModsIcon, SettingsIcon, TuneIcon, GuardIcon,
} from './Icons.tsx';
import { Intro, INTRO_COLORS, introSkipped } from './Intro.tsx';
import { LANGUAGE_NAMES } from './PreferenceFields.tsx';
import { markNewsSeen } from './WhatsNewDialog.tsx';
import { AgentLogo } from './AgentBadge.tsx';
import { Fibre } from './Fibre.tsx';
import { agentName } from '../state/agent-name.ts';
import { agentOffers, catalogAgent, lacksNode, withAgent } from '../state/agent-catalog.ts';
import { AgentCatalogDialog, NodeText } from './AgentCatalog.tsx';

const STEPS = ['check', 'folders', 'work', 'notify', 'launch'] as const;
const MODE_ICONS: Record<AskMode, ReactNode> = { manual: <HandIcon />, acceptEdits: <PencilIcon />, auto: <GuardIcon /> };
const MODELS = ['opus', 'sonnet', 'haiku'];
const REVEAL_MS = 420;
const SETTLE_MS = 80;
const LEAVE_MS = 520;
const ANSWER_MS = 3000;

const ALSO_HERE = 4;

export function Onboarding() {
  const [introDone, setIntroDone] = useState(introSkipped);
  const [step, setStep] = useState(0);
  const [leaving, setLeaving] = useState(false);
  const claude = useSessions((s) => s.claude);
  const workerStatus = useSessions((s) => s.workerStatus);
  const needsNode = useSessions((s) => s.needsNode);
  const storedPreferences = useSessions((s) => s.preferences);
  const workerDetails = useSessions((s) => s.workerDetails);
  const account = useSessions((s) => s.claudeAccount);
  const git = useSessions((s) => s.setupGit);
  const checks = useSessions((s) => s.setupChecks);
  const send = useSessions((s) => s.send);
  const models = useSessions((s) => s.models);
  const language = useSessions((s) => s.language);
  const setPreferences = useSessions((s) => s.setPreferences);
  const rootsLocked = useSessions((s) => s.rootsLocked);
  const lockedRoots = useSessions((s) => s.roots);
  const suggestions = useSessions((s) => s.rootSuggestions);

  const [saved] = useState(() => useSessions.getState().preferences);
  const returning = saved.roots.length > 0;
  const [roots, setRoots] = useState<string[]>(saved.roots);
  const [added, setAdded] = useState<string[]>(saved.roots);
  const [defaultFolder, setDefaultFolder] = useState(saved.defaultFolder);
  const [mode, setMode] = useState<AskMode>(returning && saved.permissionMode !== 'plan' ? saved.permissionMode : 'auto');
  const [model, setModel] = useState(returning && MODELS.includes(saved.model) ? saved.model : 'opus');
  const [agentModel, setAgentModel] = useState<Partial<Record<SetupCli, string>>>(() => Object.fromEntries(agentClis(saved).map((cli) => [cli, agentModelOf(cli, saved)])));
  const [picked, setPicked] = useState<SetupCli | null>(null);
  const [opened, setOpened] = useState<SetupCli | null>(null);
  const [checksBefore, setChecksBefore] = useState(checks);
  const [isolate, setIsolate] = useState<IsolateMode>(returning ? saved.isolate : 'busy');
  const [allowed, setAllowed] = useState(false);

  useEffect(() => { send({ t: 'suggestRoots' }); send({ t: 'checkSetup' }); }, [send]);
  useEffect(() => {
    if (suggestions) setRoots((current) => (current.length ? current : suggestions.filter((folder) => folder.projects > 0).slice(0, 3).map((folder) => folder.path)));
  }, [suggestions]);

  const chosen = rootsLocked ? lockedRoots : roots;
  const home = chosen.includes(defaultFolder) ? defaultFolder : chosen[0] ?? '';
  const words = t.onboarding;

  const agents = setupAgents({ claude, account, status: workerStatus, preferences: storedPreferences });
  const catalogFound = useSessions((s) => s.catalogFound);
  const [catalog, setCatalog] = useState(false);
  const alsoHere = agentOffers({ preferences: storedPreferences, status: workerStatus, catalogFound }).filter((offer) => offer.state === 'here').slice(0, ALSO_HERE);
  const addFromCatalog = (cli: WorkerCli) => {
    const entry = catalogAgent(cli);
    if (entry && !isBuiltIn(cli)) useSessions.getState().setPreferences(withAgent(storedPreferences, { id: cli, name: entry.name, command: entry.command }));
  };
  const readyAgents = agents.filter((agent) => agent.state === 'ready');
  const chosenAgent = setupDefault(agents, picked, saved);
  const agent = chosenAgent ?? 'claude';
  const nameOf = (cli: SetupCli) => (cli === 'claude' ? 'Claude Code' : agentName(cli, storedPreferences));
  const wantsNode = (cli: SetupCli) => cli !== 'claude' && lacksNode(cli, { status: workerStatus, needsNode });
  const known = checks > checksBefore;
  const [shown, setShown] = useState(0);
  const [settled, setSettled] = useState(0);
  const checked = known && settled >= agents.length;
  const blocked = checked && !chosenAgent;
  const askModes = askModesOf(agent);
  const askMode = askModeFor(askModes, mode);

  const checkAgain = () => {
    setChecksBefore(checks);
    setShown(0);
    setSettled(0);
    setOpened(null);
    send({ t: 'checkSetup' });
  };

  const finish = () => {
    if (leaving) return;
    setLeaving(true);
    markNewsSeen();
    const preferences: Preferences = {
      notifications: true, defaultFolder: home, model, permissionMode: askMode, agentNote: '', isolate, autoPip: true, agentCursor: true, autoTag: false, autoTagRule: '', gitSuggest: true, gitStyle: 'repo', gitRule: '', gitPullRule: '', gitReview: true, gitMerge: '', savedTags: [], autoTagFallback: 'suggest', sectionsByTag: true, ...DEFAULT_LAYOUT_PREFERENCES, pipelineNews: true, absenceRecap: true,
      journalFolder: '', favoriteNotes: [], automataFolder: '', hooksAddress: '',
      copyOnSelect: false, effort: '', claude: {}, timeFormat: 'auto', timestamps: false, turnDuration: true, detailedActions: false, promptSuggestions: true, reduceMotion: false, windowStyle: 'classic', threadFont: 'ui', terminalThread: false, aquarium: true, remoteByDefault: false, phoneAccess: false, tailscaleTrust: false, devicePermissions: DEFAULT_DEVICE_PERMISSIONS, pushDetail: DEFAULT_PUSH_DETAIL, idleCompact: 0, accountsBrowser: 'shared', keptSites: [], defaultAccount: '', accountFallback: true, automataAccount: '', automataPaused: false, runPermissionMinutes: 10, ...DEFAULT_WORKER_PREFERENCES,  defaultProvider: agent, providerFallback: false, providerFallbackOrder: providerOrder(storedPreferences), agents: storedPreferences.agents, imageAgent: 'off', imageRelay: true, ...(agent !== 'claude' && agentChange(agent, storedPreferences, { model: agentModel[agent] ?? '' })),
      ...CACHE_PREFERENCES,
      ...DEFAULT_APP_PREFERENCES,
      language, roots: chosen,
    };
    window.setTimeout(() => {
      send({ t: 'onboard', preferences });
      // accepted, this screen is gone by then; refused, it comes back for another try
      window.setTimeout(() => setLeaving(false), ANSWER_MS);
    }, LEAVE_MS);
  };

  const ready = step === 0 ? checked && !blocked : step !== 1 || chosen.length > 0;
  const next = () => { if (ready && step < STEPS.length - 1) setStep(step + 1); };
  const back = () => { if (step > 0) setStep(step - 1); };
  useEffect(() => {
    if (!introDone || leaving) return;
    const onKey = (event: KeyboardEvent) => {
      const typing = event.target instanceof HTMLElement && event.target.closest('input, textarea, select');
      if (typing) return;
      if (event.key === 'Enter') { event.preventDefault(); if (step === STEPS.length - 1) finish(); else if (step === 0 && blocked) checkAgain(); else next(); }
      const move = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0;
      if (move && step === 0 && checked && readyAgents.length > 1) {
        const at = readyAgents.findIndex((each) => each.cli === agent);
        setPicked(readyAgents[(at + move + readyAgents.length) % readyAgents.length]!.cli);
        setOpened(null);
      } else if (event.key === 'ArrowLeft') back();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  useEffect(() => {
    if (!introDone || step !== 0) return;
    if (shown === settled && shown < agents.length) { const timer = window.setTimeout(() => setShown(shown + 1), shown ? SETTLE_MS : 300); return () => clearTimeout(timer); }
    if (settled < shown && known) { const timer = window.setTimeout(() => setSettled(settled + 1), REVEAL_MS); return () => clearTimeout(timer); }
  }, [introDone, step, shown, settled, known, agents.length]);

  const signedOut = agents.find((each) => each.state === 'signedOut');
  const shownAgent = agents.find((each) => each.cli === (opened ?? (blocked ? signedOut?.cli : null)));
  const [checkTitle, checkLead] = !checked ? [words.check.title, words.check.lead]
    : readyAgents.length > 1 ? [words.check.which, words.check.whichLead]
      : chosenAgent ? [words.check.ready, words.check.readyLead(nameOf(agent))]
        : signedOut ? [words.check.connect(nameOf(signedOut.cli)), words.check.connectLead]
          : [words.check.install, words.check.installLead];

  const modelChoices = MODELS.map((value) => ({ value, label: models.find((choice) => choice.value === value)?.label ?? value[0]!.toUpperCase() + value.slice(1) }));

  return (
    <div className="cp-onb" style={INTRO_COLORS} data-intro={!introDone || undefined}>
      {!introDone && <Intro onDone={() => setIntroDone(true)} />}
      <div className="cp-onb__app" data-on={introDone || undefined} data-leaving={leaving || undefined}>
        <nav className="cp-onb__rail" aria-hidden="true">
          <div className="cp-onb__rail-card">
            <BrandMark />
            <hr />
            <i data-here><SessionsIcon /></i><i><PipelineIcon /></i><i><AutomatonIcon /></i><i><McpIcon /></i><i><ModsIcon /></i>
          </div>
          <div className="cp-onb__rail-card">
            <i><SearchIcon /></i><i><SettingsIcon /></i>
          </div>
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
              <p className="cp-onb__lead">{checkLead}</p>
              <div className="cp-onb__agents" role="radiogroup" aria-label={words.check.which} data-blocked={blocked || undefined} data-none={(blocked && !signedOut) || undefined}>
                {agents.map((each, index) => (
                  <AgentTile
                    key={each.cli} agent={each} name={nameOf(each.cli)} text={wantsNode(each.cli) ? words.check.needsNode : stateText(each, account?.plan, workerDetails)}
                    state={index >= shown ? 'hidden' : index >= settled ? 'busy' : each.state}
                    chosen={checked && each.cli === chosenAgent} open={checked && each.cli === shownAgent?.cli}
                    onClick={() => {
                      if (!checked) return;
                      if (each.state === 'ready') { setPicked(each.cli); setOpened(null); } else setOpened(opened === each.cli ? null : each.cli);
                    }}
                  />
                ))}
              </div>
              {checked && (
                <div className="cp-onb__more">
                  {alsoHere.length > 0 && <span>{words.check.alsoHere}</span>}
                  {alsoHere.map(({ cli, name }) => (
                    <button key={cli} type="button" aria-label={words.check.addAgent(name)} title={words.check.addAgent(name)} onClick={() => addFromCatalog(cli)}><AgentLogo cli={cli} />{name}<PlusIcon /></button>
                  ))}
                  <button type="button" data-link onClick={() => setCatalog(true)}>{words.check.others}</button>
                </div>
              )}
              <div className="cp-onb__detail" aria-live="polite">
                {checked && (shownAgent && shownAgent.state !== 'ready' ? <AgentHelp key={shownAgent.cli} agent={shownAgent} needsNode={wantsNode(shownAgent.cli)} onCheck={blocked ? undefined : checkAgain} name={nameOf(shownAgent.cli)} busy={!!account?.busy} onSignIn={() => send({ t: 'claudeLogin' })} />
                  : git === null ? <Help title={words.check.gitMissing} text={words.check.gitWhy}><Command text={IS_WINDOWS ? 'winget install Git.Git' : 'xcode-select --install'} /></Help>
                    : chosenAgent && chosenAgent !== 'claude' && <p key={chosenAgent} className="cp-onb__only">{words.check.claudeOnly(nameOf(chosenAgent))}</p>)}
              </div>
            </Step>

            <Step index={1} step={step}>
              <Orb><FolderIcon /></Orb>
              <h1 id={step === 1 ? 'onboarding-title' : undefined}>{words.folders.title}</h1>
              <p className="cp-onb__lead">{words.folders.lead}</p>
              <Folders
                roots={chosen} locked={rootsLocked} added={added} home={home}
                onToggle={(folder) => setRoots(roots.includes(folder) ? roots.filter((root) => root !== folder) : [...roots, folder])}
                onAdd={(folder) => { setAdded((current) => (current.includes(folder) ? current : [...current, folder])); setRoots((current) => (current.includes(folder) ? current : [...current, folder])); }}
                onHome={(folder) => { setDefaultFolder(folder); setRoots((current) => (current.includes(folder) ? current : [...current, folder])); }}
              />
              {!ready && step === 1 && <p className="cp-onb__why" role="status">{words.folders.needOne}</p>}
            </Step>

            <Step index={2} step={step}>
              <Orb><TuneIcon /></Orb>
              <h1 id={step === 2 ? 'onboarding-title' : undefined}>{words.work.title}</h1>
              <p className="cp-onb__lead">{words.work.lead}</p>
              <div className="cp-onb__modes" data-count={askModes.length} role="radiogroup" aria-label={words.work.title}>
                {askModes.map((each) => {
                  const { title, text } = { ...words.work.modes[each], ...(agent === 'codex' && each !== 'acceptEdits' && { text: words.work.codexModes[each] }) };
                  return (
                    <button key={each} type="button" role="radio" aria-checked={askMode === each} className="cp-onb__mode" onClick={() => setMode(each)}>
                      <span className="cp-onb__icon">{MODE_ICONS[each]}</span>
                      <b>{title}{each === 'auto' && <em>{words.work.recommended}</em>}</b>
                      <p>{text}</p>
                    </button>
                  );
                })}
              </div>
              <div className="cp-onb__card cp-onb__rows" data-wide>
                <div className="cp-onb__row">
                  <div><b>{words.work.model}</b><small>{agent === 'claude' ? words.work.modelHint : words.work.agentModelHint(nameOf(agent))}</small></div>
                  {agent === 'claude' ? <Segmented value={model} choices={modelChoices} onChange={setModel} label={words.work.model} active={step === 2} />
                    : <AgentModel value={agentModel[agent] ?? ''} models={workerDetails[agent]?.models ?? []} name={nameOf(agent)} onChange={(value) => setAgentModel({ ...agentModel, [agent]: value })} />}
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
            </Step>
          </div>

          <footer className="cp-onb__foot">
            {blocked && step === 0 ? <button type="button" className="cp-onb__button" data-quiet onClick={() => setStep(1)}>{words.check.without}</button>
              : <button type="button" className="cp-onb__button" data-quiet hidden={step === 0} onClick={back}>{words.back}</button>}
            <span className="cp-onb__dots" aria-hidden="true">{STEPS.map((name, index) => <i key={name} data-here={index === step || undefined} data-done={index < step || undefined} />)}</span>
            {blocked && step === 0 ? <button type="button" className="cp-onb__button" onClick={checkAgain}>{words.check.again}</button> : step < STEPS.length - 1
              ? <button type="button" className="cp-onb__button" disabled={!ready} onClick={next}>{words.next} <kbd>⏎</kbd></button>
              : <button type="button" className="cp-onb__button" onClick={finish}>{words.launch.open} <kbd>⏎</kbd></button>}
          </footer>
          {catalog && <AgentCatalogDialog onClose={() => setCatalog(false)} />}
        </main>
      </div>
    </div>
  );
}

function stateText({ cli, state }: SetupAgent, claudePlan: string | undefined, details: Partial<Record<SetupCli, WorkerDetails>>): string {
  const words = t.onboarding.check;
  if (state !== 'ready') return words[state];
  if (cli === 'claude') return claudePlan ? words.plan(capitalized(claudePlan)) : words.connected;
  const plan = details[cli]?.plan;
  return cli === 'codex' && plan ? `ChatGPT ${capitalized(plan)}` : words.connected;
}

function AgentTile({ agent, name, text, state, chosen, open, onClick }: { agent: SetupAgent; name: string; text: string; state: SetupAgent['state'] | 'hidden' | 'busy'; chosen: boolean; open: boolean; onClick: () => void }) {
  const pickable = state === 'ready';
  return (
    <button type="button" className="cp-onb__agent" data-agent={agent.cli} data-provider={agent.cli} data-state={state} data-open={open || undefined} onClick={onClick} {...(pickable ? { role: 'radio', 'aria-checked': chosen } : { 'aria-expanded': open })}>
      {agent.cli === 'claude' ? <ClaudeIcon /> : <AgentLogo cli={agent.cli} />}
      <b>{name}</b>
      <small>{state === 'busy' ? t.onboarding.check.checking : state === 'hidden' ? '' : text}</small>
      {chosen && <span className="cp-onb__spot"><CheckIcon /></span>}
      {state === 'busy' && <Fibre />}
    </button>
  );
}

function Help({ title, text, children }: { title: string; text: ReactNode; children: ReactNode }) {
  return <div className="cp-onb__how"><div><b>{title}</b><small>{text}</small></div>{children}</div>;
}

const isSetup = (cli: SetupCli): cli is BuiltInCli | 'claude' => cli === 'claude' || isBuiltIn(cli);

/** `onCheck`: only while the foot of the page does not already offer to check again. */
function AgentHelp({ agent: { cli, state }, needsNode, name, busy, onCheck, onSignIn }: { agent: SetupAgent; needsNode: boolean; name: string; busy: boolean; onCheck?: () => void; onSignIn: () => void }) {
  const words = t.onboarding.check;
  if (needsNode) return <Help title={words.needsNode} text={<NodeText text={t.common.accounts.agents.needsNode(name)} />}>{onCheck && <button type="button" className="cp-onb__allow" onClick={onCheck}>{words.again}</button>}</Help>;
  if (state === 'missing') return <Help title={isSetup(cli) ? words.needs[cli] : name} text={isSetup(cli) ? words.after[cli] : ''}><Command text={installCommand(cli, IS_WINDOWS)} /></Help>;
  if (cli === 'claude') return <Help title={words.connect(name)} text={words.browser}><button type="button" className="cp-onb__allow" disabled={busy} onClick={onSignIn}>{words.signIn}</button></Help>;
  if (!isBuiltIn(cli)) return <Help title={words.connect(name)} text={words.customSignIn}>{null}</Help>;
  return <Help title={words.connect(name)} text={cli === 'kimi' ? words.after.kimi : words.terminal}><Command text={signInLine(cli)} /></Help>;
}

function AgentModel({ value, models, name, onChange }: { value: string; models: WorkerDetails['models']; name: string; onChange: (model: string) => void }) {
  const words = t.onboarding.work;
  if (!models.length) return <span className="cp-onb__fixed">{words.agentDefault(name)}</span>;
  return (
    <span className="cp-onb__select">
      <select value={value} onChange={(event) => onChange(event.target.value)} aria-label={words.model}>
        <option value="">{words.agentDefault(name)}</option>
        {models.map((model) => <option key={model.id} value={model.id}>{model.name}</option>)}
      </select>
      <ChevronDownIcon />
    </span>
  );
}

function Step({ index, step, children }: { index: number; step: number; children: ReactNode }) {
  return <section className="cp-onb__step" data-here={index === step || undefined} data-past={index < step || undefined} aria-hidden={index !== step} inert={index !== step}>{children}</section>;
}

function Orb({ lit, children }: { lit?: boolean; children: ReactNode }) {
  return <span className="cp-onb__orb" data-beam={lit || undefined} aria-hidden="true">{children}{lit && <Fibre />}</span>;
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

function Folders({ roots, locked, added, home, onToggle, onAdd, onHome }: {
  roots: string[]; locked: boolean; added: string[]; home: string;
  onToggle: (folder: string) => void; onAdd: (folder: string) => void; onHome: (folder: string) => void;
}) {
  const suggestions = useSessions((s) => s.rootSuggestions);
  const [typing, setTyping] = useState(false);
  const [path, setPath] = useState('');
  const words = t.onboarding.folders;
  if (locked) return <div className="cp-onb__card cp-onb__folders"><p className="cp-onb__note">{words.locked}</p>{roots.map((root) => <FolderRow key={root} path={root} detail="" on home={root === home} />)}</div>;
  const listed = [...(suggestions ?? []).map((folder) => folder.path), ...added.filter((folder) => !suggestions?.some((suggestion) => suggestion.path === folder))];
  const submit = () => {
    const folder = path.trim().replace(/(?<=[^\\/:])[\\/]+$/, '');
    if (!isFullPath(folder)) return;
    onAdd(folder);
    setPath('');
    setTyping(false);
  };
  return (
    <div className="cp-onb__card cp-onb__folders">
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
        <button type="button" className="cp-onb__add" onClick={() => setTyping(true)}><PlusIcon />{words.add}</button>
      )}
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
    let again: number | undefined;
    const loop = window.setInterval(() => { setShown(false); again = window.setTimeout(() => setShown(true), 900); }, 4200);
    return () => { clearTimeout(first); clearTimeout(again); clearInterval(loop); };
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
