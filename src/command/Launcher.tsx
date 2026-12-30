import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { workSlug } from '../../shared/worktrees.ts';
import { providerCan, type Effort, type PermissionMode, type TuneChange, agentClis, agentOn, type Conversation, type WorkerCli } from '../../shared/protocol.ts';
import type { Ticket } from '../../shared/tickets.ts';
import { newSessionProvider } from '../../shared/providers.ts';
import { useDefaultAccount } from './Accounts.tsx';
import { defaultFolder, folderName, formatAge, homeRelative } from '../lib/format.ts';
import { useProjects } from '../state/useProjects.ts';
import { quotesOf, useQuotes, withQuotes } from '../state/quotes.ts';
import { useSessions } from '../state/sessions.ts';
import { Quotes } from './Quotes.tsx';
import { agentName } from '../state/agent-name.ts';
import { can, isLimited } from '../state/scope.ts';
import { LAUNCHER_DRAFT, readDraft } from '../state/drafts.ts';
import { awaySince, homeOf, onComputer, placeOf, projectFolder, startState, type Machine } from '../state/machines.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { isolationOffer, occupants } from '../state/worktrees.ts';
import { BranchName } from './BranchCard.tsx';
import { Switch } from './Switch.tsx';
import { AddMenu, AttachmentStrip, DropOverlay } from './Attachments.tsx';
import { CommandField, useMentionable } from './CommandField.tsx';
import { useDraftDictation } from './ComposerTools.tsx';
import { Dictation, DictationNote } from './Dictation.tsx';
import { LAUNCHER_FIELD } from './useDictation.ts';
import { useNamedTools } from './useNamedTools.ts';
import { t } from '../i18n/index.ts';
import { useAttachments } from './useAttachments.ts';
import { useDraft } from './useDraft.ts';
import { useShortcutText } from './useShortcut.ts';
import { BrandMark, BranchIcon, CleanIcon, CloseIcon, KeepIcon, PlusIcon, SearchIcon, SendIcon, SendUpIcon, InboxIcon, TicketIcon } from './Icons.tsx';
import { Tooltip } from '../design/Tooltip.tsx';
import { sessionTagHues } from '../design/tag-colors.ts';
import { FolderMenu } from './FolderMenu.tsx';
import { ProviderLogo } from './AgentBadge.tsx';
import { Segmented } from './Segmented.tsx';
import { Snippet } from './Snippet.tsx';
import { AUTO, type Who, WhoPicker } from './PersonPicker.tsx';
import { TuneMachine, TuneMenu } from './TuneMenu.tsx';
import { ResumeSkeleton } from './Skeleton.tsx';
import { Fibre } from './Fibre.tsx';
import { SPLIT_HOME, useMedia, WIDE_LAYOUT } from '../lib/media.ts';

const RESUME_SHOWN = 6;

export function Launcher({ onClose, replacing }: { onClose?: () => void; replacing?: string }) {
  // the computer the session will run on, remembered: this one, or a machine linked to it (one unlinked since: this one)
  const machines = useSessions((s) => s.machines);
  const [picked, setPicked] = useState(() => readPreference('launch-machine', ''));
  const chosen = machines[picked];
  const machine = chosen?.id;
  const away = chosen && startState(chosen) ? chosen : undefined;
  const reachable = !away;
  // its folders, settings, agents and Claude Code, never this computer's in their place
  const roots = useSessions((s) => homeOf(s, { machine }).roots);
  const directories = useSessions((s) => homeOf(s, { machine }).directories);
  const found = useSessions((s) => s.conversations);
  const draft = useSessions((s) => s.newSession);
  const openNewSession = useSessions((s) => s.openNewSession);
  const section = useSessions((s) => s.preferences.listSections?.sections.find((each) => each.id === s.newSessionSection));
  const createSession = useSessions((s) => s.createSession);
  const launchTeam = useSessions((s) => s.launchTeam);
  const send = useSessions((s) => s.send);
  const live = useSessions((s) => s.connection === 'live');
  const sessions = useSessions((s) => s.sessions);
  const agents = useSessions((s) => s.agents);
  const scope = useSessions((s) => s.scope);
  const allTeams = useSessions((s) => s.teams.teams);
  // pipelines and the crew are this computer's
  const teams = useMemo(() => (!machine && can(scope, 'launchTeam') ? allTeams : []), [allTeams, scope, machine]);
  const recent = useMemo(() => [...new Set(onComputer(Object.values(sessions), machine).sort((a, b) => b.createdAt - a.createdAt).map((session) => session.cwd))], [sessions, machine]);
  const mentionable = useMentionable(undefined, machine);
  const [asked, setAsked] = useState<Who>(AUTO);
  const team = asked.kind === 'pipeline' ? teams.find((each) => each.id === asked.id) : undefined;
  const agent = !machine && asked.kind === 'agent' ? agents.find((each) => each.id === asked.id) : undefined;
  const who: Who = team || agent ? asked : AUTO;

  // a folder typed or picked is one of the computer it was picked on
  const [folderPick, setFolderPick] = useState<{ machine?: string; path: string }>({ path: '' });
  const folder = folderPick.machine === machine ? folderPick.path : '';
  const setFolder = (path: string) => setFolderPick({ machine, path });
  const local = useSessions((s) => s.preferences);
  const preferences = useSessions((s) => homeOf(s, { machine }).preferences) ?? local;
  const [model, setModel] = useState(preferences.model);
  const [effort, setEffort] = useState<Effort | undefined>(preferences.effort || undefined);
  const [ultracode, setUltracode] = useState(false);
  const [agentChoices, setAgentChoices] = useState<Partial<Record<WorkerCli, Record<string, string>>>>({});
  const [fastMode, setFastMode] = useState(false);
  const [permissionMode, setPermissionMode] = useState<PermissionMode>(preferences.permissionMode);
  const defaultAccount = useDefaultAccount();
  const [account, setAccount] = useState<string | null>(null);
  const workerStatus = useSessions((s) => homeOf(s, { machine }).workerStatus);
  const claudeFound = useSessions((s) => homeOf(s, { machine }).claude?.found !== false);
  const limited = useSessions((s) => isLimited(s.scope));
  const readyAgents = limited ? [] : agentClis(preferences).filter((cli) => workerStatus[cli] === 'ready' && agentOn(cli, preferences));
  const startsOn = newSessionProvider(preferences, readyAgents, claudeFound);
  const [chosenProvider, setChosenProvider] = useState<WorkerCli | 'claude' | null>(null);
  const provider = chosenProvider === 'claude' || (chosenProvider && readyAgents.includes(chosenProvider)) ? chosenProvider : startsOn;
  const [agentPick, setAgentPick] = useState<{ provider: WorkerCli | 'claude'; model: string } | null>(null);
  const agentModel = agentPick?.provider === provider ? agentPick.model : '';
  const setAgentModel = (model: string) => setAgentPick({ provider, model });
  const onAgent = provider !== 'claude';
  const namedTools = useNamedTools(account ?? defaultAccount, provider === 'claude' ? null : provider, machine);
  const chooseProvider = (next: WorkerCli | 'claude') => { setChosenProvider(next); setAgentPick(null); if (next !== 'claude') setResumed(null); };
  // the settings arrive with the server's hello, maybe after the launcher showed
  useEffect(() => { setModel(preferences.model); setEffort(preferences.effort || undefined); setPermissionMode(preferences.permissionMode); }, [machine, preferences.model, preferences.effort, preferences.permissionMode]);
  // kept while a session is open in its place: going back finds it again
  const launcherDraft = useDraft(LAUNCHER_DRAFT);
  const { text, setText } = launcherDraft;
  const dictation = useDraftDictation(launcherDraft, LAUNCHER_DRAFT, LAUNCHER_FIELD);
  const [resumed, setResumed] = useState<Conversation | null>(null);
  const [everywhere, setEverywhere] = useState(false);
  const resumeId = resumed?.id ?? null;
  const resumes = providerCan(provider, 'resumeList');
  const [ticket, setTicket] = useState<Ticket | null>(null);
  // words to find in the folder's conversations (their messages, not only their titles)
  const [query, setQuery] = useState('');
  const [allShown, setAllShown] = useState(false);
  const wanted = query.trim();
  const field = useRef<HTMLTextAreaElement>(null);
  const resumeBox = useResumeHeight();
  const attachments = useAttachments('launcher', machine);
  // a project picked in the header is where a new session goes, while it is one the sessions may work in
  const { project } = useProjects();
  const startFolder = defaultFolder(roots, projectFolder(project, machine) || preferences.defaultFolder);
  const cwd = team ? team.cwd : folder.trim() || startFolder;
  /** the folder as the page keys it: the same path on two computers is two folders */
  const place = placeOf(machine, cwd);
  const conversations = found && found.cwd === place && found.query === wanted && found.everywhere === everywhere ? found.list : null;
  const wide = useMedia(WIDE_LAYOUT);
  const split = useMedia(SPLIT_HOME);
  const folded = !wide && !onClose && !split;
  const [expanded, setExpanded] = useState(false);

  // the folder's repository, asked for once the user stops typing it: whether to offer a branch of its own
  const repo = useSessions((s) => s.folderRepos[place]);
  const openBranches = useSessions((s) => s.openBranches);
  useEffect(() => {
    if (!cwd || !live || !reachable) return;
    const timer = window.setTimeout(() => send({ t: 'folderInfo', cwd, machine }), 250);
    return () => window.clearTimeout(timer);
  }, [cwd, machine, reachable, live, send]);
  const taken = useMemo(() => (repo ? occupants(onComputer(Object.values(sessions), machine), repo) : []), [repo, sessions, machine]);
  const offer = isolationOffer(preferences.isolate, repo, taken.length);
  const [isolateChoice, setIsolateChoice] = useState<{ cwd: string; isolated: boolean } | null>(null);
  const [base, setBase] = useState<{ cwd: string; branch: string } | null>(null);
  const [choosingBase, setChoosingBase] = useState(false);
  const resuming = resumeId !== null;
  const canIsolate = !resuming && !team && !!repo?.branch;
  const isolated = canIsolate && (isolateChoice?.cwd === place ? isolateChoice.isolated : offer.checked);
  const startBase = base?.cwd === place && repo?.branches.includes(base.branch) ? base.branch : repo?.branch ?? '';
  const chooseIsolated = (next: boolean) => setIsolateChoice({ cwd: place, isolated: next });

  // `roots` is new at each word of a machine back from away, which forgot the folders it had listed
  useEffect(() => { if (live && reachable) send({ t: 'directories', machine }); }, [machine, reachable, roots, live, send]);

  const chooseMachine = useCallback((id: string) => {
    writePreference('launch-machine', id);
    setPicked(id);
    setResumed(null); setAsked(AUTO); setChosenProvider(null); setAgentPick(null); setAgentChoices({}); setQuery(''); setAllShown(false);
  }, []);

  // a request for a new session (N, the palette, the room) lands here: the field takes the focus and the command asked for
  useEffect(() => {
    if (!draft) return;
    const path = draft.resumeIn || draft.folder;
    if ((path || draft.machine) && draft.machine !== machine) chooseMachine(draft.machine ?? '');
    if (path) setFolderPick({ machine: draft.machine, path });
    if (draft.command) { setText(draft.command); setTicket(draft.ticket ?? null); }
    if (folded) setExpanded(true);
    field.current?.focus({ preventScroll: true });
    openNewSession(null);
  }, [draft, folded, machine, openNewSession, setText, chooseMachine]);

  // the folder's conversations, asked for once the user stops typing it or the words to find
  useEffect(() => {
    if (!cwd || !live || !reachable || team || !resumes) return;
    setResumed(null);
    const timer = window.setTimeout(() => send({ t: 'conversations', cwd, machine, ...(wanted ? { query: wanted } : {}), ...(everywhere ? { everywhere: true as const } : {}) }), 250);
    return () => window.clearTimeout(timer);
  }, [cwd, machine, reachable, wanted, live, send, team, resumes, everywhere]);

  const tune = (change: TuneChange) => {
    if (change.model !== undefined) (onAgent ? setAgentModel : setModel)(change.model);
    if (change.effort !== undefined && providerCan(provider, 'effort')) setEffort(change.effort || undefined);
    if (change.ultracode !== undefined && providerCan(provider, 'ultracode')) setUltracode(change.ultracode);
    if (change.fastMode !== undefined && providerCan(provider, 'fastMode')) setFastMode(change.fastMode);
    if (change.permissionMode !== undefined) setPermissionMode(change.permissionMode);
    if (change.options && provider !== 'claude') setAgentChoices({ ...agentChoices, [provider]: { ...agentChoices[provider], ...change.options } });
  };

  const quotes = useQuotes(quotesOf(LAUNCHER_DRAFT));
  const message = withQuotes(text.trim(), quotes, attachments.pictures, true);
  // asked of the machine and not there yet: what was typed stays, and is not asked twice
  const waiting = useSessions((s) => !!machine && s.machineStart?.machine === machine);
  const ready = !waiting && (team ? message !== '' : !attachments.preparing && (message !== '' || attachments.items.length > 0 || resuming));
  const why = away ? whyAway(away) : '';
  const chooseWho = (next: Who) => {
    setAsked(next);
    const chosen = next.kind === 'agent' ? agents.find((each) => each.id === next.id) : undefined;
    if (chosen?.model) setModel(chosen.model);
    if (chosen?.effort) setEffort(chosen.effort);
  };
  const done = () => { setText(''); useQuotes.getState().clear(LAUNCHER_DRAFT); attachments.clear(); setResumed(null); setTicket(null); setAsked(AUTO); setExpanded(false); };
  const start = () => {
    if (!ready) return;
    if (away) { useSessions.getState().toast('error', why); return; }
    if (!cwd) return;
    if (team) { if (!live) return; if (launchTeam(team.id, message)) done(); return; }
    const images = attachments.uploads;
    const files = attachments.files;
    const isolate = isolated ? { isolate: startBase && startBase !== repo?.branch ? { base: startBase } : {} } : {};
    const name = agent ? { agent: agent.id } : {};
    // the text and the pictures stay when they could not leave (too long, not connected)
    if (!createSession({ cwd: resumed?.cwd ?? cwd, model, ...(effort && providerCan(provider, 'effort') ? { effort } : {}), ...(ultracode && providerCan(provider, 'ultracode') ? { ultracode } : {}), ...(fastMode && providerCan(provider, 'fastMode') ? { fastMode } : {}), permissionMode, ...name, ...(message ? { text: message } : {}), ...(images.length ? { images } : {}), ...(files.length ? { files } : {}), ...(resumeId ? { resumeId } : {}), ...(ticket ? { ticket } : {}), ...isolate, ...(machine ? {} : { account: account ?? defaultAccount }), ...(!resuming || resumed?.provider ? { provider, ...(onAgent && agentModel ? { providerModel: agentModel } : {}), ...(provider !== 'claude' && agentChoices[provider] ? { providerOptions: agentChoices[provider] } : {}) } : {}) }, machine, machine ? clearSent() : undefined)) return;
    if (!machine) done();
  };
  /** For a machine, once the session shows there: takes away what left with it, and nothing written or attached since. */
  const clearSent = () => {
    const sent = attachments.items.map((item) => item.id);
    return () => {
      if (readDraft(LAUNCHER_DRAFT) === text) setText('');
      useQuotes.getState().clear(LAUNCHER_DRAFT);
      attachments.drop(sent);
      setResumed(null); setTicket(null); setAsked(AUTO); setExpanded(false);
    };
  };

  const words = t.composer.launcher;
  const searched = everywhere ? words.allFolders : homeRelative(cwd);
  const quickKeys = useShortcutText('quickSession');
  const branchWords = t.branches.launcher;
  // the branch it will get: with someone asked for, the name the server will give; else the work's part only
  const slug = workSlug(text);
  const preview = `${preferences.branchPrefix}…${slug ? `-${slug}` : ''}`;
  const tidy = !resuming && !team && repo && repo.merged >= 3;
  const startLabel = team ? words.startPipeline : resuming ? words.resume : words.start;
  const pickConversation = (conversation: Conversation) => {
    if (resumeId === conversation.id) { setResumed(null); return; }
    setResumed(conversation);
    if ((conversation.provider ?? 'claude') !== provider) { setChosenProvider(conversation.provider ?? 'claude'); setAgentPick(null); }
    field.current?.focus({ preventScroll: true });
  };
  const shown = !folded || expanded;
  const insert = (mark: string) => {
    setText(mark === '/' ? (text.startsWith('/') ? text : `/${text}`) : text === '' || /\s$/.test(text) ? `${text}${mark}` : `${text} ${mark}`);
    requestAnimationFrame(() => field.current?.focus({ preventScroll: true }));
  };
  const sendButton = folded && !expanded ? (
    <button type="submit" className="cp-launcher__send" disabled={!ready} title={team && !message ? words.pipelineTask : undefined}>
      <span className="cp-launcher__send-label">{startLabel}</span><SendIcon />
    </button>
  ) : team || resuming ? (
    <button type="submit" className="cp-launcher__send" data-labelled disabled={!ready} title={team && !message ? words.pipelineTask : undefined}>
      <span className="cp-launcher__send-label">{startLabel}</span><SendUpIcon />
    </button>
  ) : (
    <Tooltip text={`${startLabel} ↵`}>
      <button type="submit" className="cp-launcher__send cp-composer__send" aria-label={startLabel} disabled={!ready}><SendUpIcon /></button>
    </Tooltip>
  );

  const computers = Object.values(machines);
  let note = why;
  if (waiting && chosen) note = away ? words.startingAway(chosen.name) : words.startingOn(chosen.name);
  const folderMenu = (
    <>
      {computers.length > 0 && (
        <span className="cp-chip cp-launcher__machine" data-select data-away={away ? true : undefined}>
          <select aria-label={words.computer} title={why || undefined} value={machine ?? ''} onChange={(e) => chooseMachine(e.target.value)}>
            <option value="">{words.thisComputer}</option>
            {computers.map((each) => (
              <option key={each.id} value={each.id} disabled={each.state !== 'online' && each.id !== machine}>
                {each.state === 'online' ? each.name : `${each.name} (${words.machineOption[each.state]})`}
              </option>
            ))}
          </select>
        </span>
      )}
      {/* none to show for a machine not heard from */}
      {(!machine || cwd) && <FolderMenu
        key={machine ?? ''} directories={directories} recent={recent} value={team ? team.cwd : folder} startFolder={team ? team.cwd : startFolder} quickKeys={machine ? '' : quickKeys}
        onChange={setFolder} disabled={!!team || !!away} title={team ? words.pipelineFolder : why || undefined}
      />}
    </>
  );
  const ticketChip = ticket && (
    <button type="button" className="cp-launcher__section cp-launcher__ticket" title={words.leaveTicket} aria-label={`${words.onTicket(ticket.key)}, ${words.leaveTicket}`} onClick={() => { setTicket(null); field.current?.focus(); }}><TicketIcon />{ticket.key}<CloseIcon /></button>
  );
  const sectionChip = section && (
    <button type="button" className="cp-launcher__section" title={words.leaveSection} aria-label={`${words.inSection(section.name)}, ${words.leaveSection}`} onClick={() => useSessions.setState({ newSessionSection: null })}>
      <InboxIcon /><span>{section.name}</span><CloseIcon />
    </button>
  );
  const isolateRow = repo && (
          <section className="cp-isolate" data-on={isolated} aria-label={branchWords.title}>
            <span className="cp-isolate__icon" aria-hidden="true"><BranchIcon /></span>
            <div className="cp-isolate__text">
              <strong className="cp-isolate__title">{branchWords.title}</strong>
              <p>
                {taken.length ? branchWords.busy(taken[0].name, taken.length - 1, folderName(repo.root)) : branchWords.alone}
                {isolated && (
                  <> {branchWords.startsOn(null)} <BranchName name={preview} />{branchWords.from}{' '}
                    {choosingBase ? (
                      <span className="cp-chip" data-select>
                        <select aria-label={branchWords.base} value={startBase} autoFocus onChange={(e) => { setBase({ cwd: place, branch: e.target.value }); setChoosingBase(false); }} onBlur={() => setChoosingBase(false)}>
                          {repo.branches.map((branch) => <option key={branch} value={branch}>{branch}</option>)}
                        </select>
                      </span>
                    ) : <BranchName name={startBase} />}
                    .{repo.branches.length > 1 && !choosingBase && <> <button type="button" className="cp-link" title={branchWords.changeTitle} onClick={() => setChoosingBase(true)}>{branchWords.change}</button></>}
                  </>
                )}
              </p>
              {isolated && repo.dirty > 0 && <p className="cp-isolate__dirty">{branchWords.dirty(repo.dirty, folderName(repo.root))}</p>}
            </div>
            <Switch checked={isolated} onChange={chooseIsolated} label={branchWords.title} />
          </section>
  );

  return (
    <aside className="cp-launcher" data-redesign aria-label={words.label} data-expanded={folded ? expanded : undefined} {...attachments.dropTarget}>
      <DropOverlay attachments={attachments} />
      {folded && expanded && (
        <div className="cp-launcher__bar">
          <button type="button" className="cp-icon-button" aria-label={words.close} onClick={() => setExpanded(false)}><CloseIcon /></button>
          <h2>{words.label}</h2>
        </div>
      )}
      {onClose && !folded && <button type="button" className="cp-icon-button cp-launcher__close" aria-label={words.close} title={words.close} onClick={onClose}><CloseIcon /></button>}

      <form className="cp-launcher__page" onSubmit={(e) => { e.preventDefault(); start(); }}>
        {!folded && (
          <div className="cp-launcher__intro">
            <span className="cp-launcher__mark" aria-hidden="true"><BrandMark /><Fibre /></span>
            <h2>{words.title}</h2>
            {replacing && <p>{words.replaces(replacing)}</p>}
          </div>
        )}

        <div className="cp-launcher__box" onFocus={() => { if (folded) setExpanded(true); }}>
          <DictationNote dictation={dictation} />
          <Quotes field={LAUNCHER_DRAFT} attachments={attachments} />
          <AttachmentStrip attachments={attachments} apart={quotes} />
          <CommandField
            provider={provider}
            ref={field} id={LAUNCHER_FIELD} label={words.fieldLabel} value={text} onChange={setText} onSubmit={() => { if (message || attachments.items.length || resuming) start(); }}
            onPaste={attachments.onPaste} people={mentionable} tools={namedTools} paths={{ cwd, machine }}
            placeholder={resuming ? words.placeholderResume : words.placeholder}
          />
          {shown && (
            <div className="cp-launcher__options" data-dictating={dictation.phase !== 'idle' || undefined}>
              {!team && <AddMenu attachments={attachments} onCommands={() => insert('/')} onMention={() => insert('@')} />}
              <Dictation dictation={dictation} />
              {folded ? folderMenu : <span className="cp-launcher__where-inline">{folderMenu}</span>}
              {!machine && (agents.length > 0 || teams.length > 0) && <WhoPicker agents={agents} teams={teams} chosen={who} onChoose={chooseWho} />}
              {!team && (
                <TuneMachine value={machine}><TuneMenu
                  tuning={onAgent ? { model: agentModel, permissionMode, chosen: agentChoices[provider] } : { model, effort, ultracode, fastMode, permissionMode }} cwd={cwd} onChange={tune}
                  isolation={canIsolate && !(repo && (offer.shown || isolated)) ? { isolated, onChange: chooseIsolated } : undefined} account={machine ? undefined : { id: account ?? defaultAccount, onChange: setAccount }}
                  provider={resuming || limited ? undefined : { value: provider, onChange: chooseProvider }}
                /></TuneMachine>
              )}
              {sendButton}
            </div>
          )}
          {folded && !expanded && sendButton}
        </div>
        {note && <p className="cp-launcher__away" role="status">{note}</p>}
        {folded && !expanded && <button type="button" className="cp-launcher__fab" aria-label={words.label} onClick={() => field.current?.focus()}><PlusIcon /></button>}

        {!folded && (
          <div className="cp-launcher__under">
            <div className="cp-launcher__where">
              {folderMenu}
              {repo?.branch && <span className="cp-launcher__branch"><BranchIcon />{repo.branch}</span>}
              {sectionChip}
            </div>
            {ticketChip}
            {shown && repo && canIsolate && (offer.shown || isolated) && isolateRow}
            {!machine && <p className="cp-launcher__hint"><kbd className="cp-kbd">{quickKeys}</kbd> {words.startNowShort}</p>}
          </div>
        )}
        {folded && shown && sectionChip}
        {folded && shown && ticketChip}
        {folded && shown && repo && canIsolate && (offer.shown || isolated) && isolateRow}
        {shown && tidy && (
          <p className="cp-launcher__tidy">
            <CleanIcon />{branchWords.tidy(repo.merged, folderName(repo.root))} <button type="button" className="cp-link" onClick={() => openBranches(cwd, machine)}>{branchWords.tidyAction}</button>
          </p>
        )}

        {shown && !team && !away && providerCan(provider, 'resumeList') && (
          <section ref={resumeBox.list} className="cp-resume" aria-label={words.conversationsOf(searched)}>
            <div className="cp-resume__head">
              <h3>{words.resume}</h3>
              <Segmented label={words.resumeWhere} value={everywhere ? 'all' : 'folder'} onChange={(where) => { setEverywhere(where === 'all'); setAllShown(false); }} items={[{ key: 'folder', label: words.resumeFolder }, { key: 'all', label: words.resumeEverywhere }]} />
              <label className="cp-resume__find">
                <SearchIcon />
                <input type="search" value={query} placeholder={words.searchMessages} aria-label={words.searchConversations} autoComplete="off" spellCheck={false} onChange={(e) => setQuery(e.target.value)} />
              </label>
            </div>
            {!conversations ? (
              <ResumeSkeleton label={wanted ? words.searchingWords(searched) : words.searching(searched)} />
            ) : conversations.length === 0 ? (
              <p className="cp-resume__status cp-muted">{wanted ? words.noMatch(wanted, searched) : words.noConversation(searched)}</p>
            ) : (
              <ul className="cp-resume__list">
                {(allShown || wanted ? conversations : conversations.slice(0, RESUME_SHOWN)).map((conversation) => {
                  const heading = resumeHeading(conversation);
                  return (
                  <li key={conversation.id}>
                    <button type="button" className="cp-resume__item" aria-pressed={resumeId === conversation.id} onClick={() => pickConversation(conversation)}>
                      <span className="cp-resume__title">{heading}</span>
                      <span className="cp-resume__when">
                        {conversation.provider && <span className="cp-resume__agent" role="img" aria-label={agentName(conversation.provider, preferences)} title={agentName(conversation.provider, preferences)}><ProviderLogo provider={conversation.provider} /></span>}
                        {everywhere && conversation.cwd && <span className="cp-resume__folder" title={homeRelative(conversation.cwd)}>{folderName(conversation.cwd)}</span>}
                        {conversation.tags && <ResumeTags tags={conversation.tags} />}
                        {conversation.archived && <span className="cp-tag cp-resume__archived" title={words.archivedTitle}><KeepIcon />{words.archived}</span>}
                        {formatAge(Date.now() - conversation.updatedAt)}
                      </span>
                      {conversation.match && <span className="cp-resume__preview"><Snippet {...conversation.match} /></span>}
                    </button>
                  </li>
                  );
                })}
              </ul>
            )}
            {conversations && !allShown && !wanted && conversations.length > RESUME_SHOWN && (
              <button type="button" className="cp-link cp-resume__more" onClick={() => setAllShown(true)}>{words.seeOthers(conversations.length - RESUME_SHOWN)}</button>
            )}
          </section>
        )}
        {shown && !team && !away && !providerCan(provider, 'resumeList') && (
          <section ref={resumeBox.note} className="cp-resume" data-agent aria-label={words.resume}>
            <div className="cp-resume__head"><h3>{words.resume}</h3></div>
            <p className="cp-resume__status cp-muted">{words.resumeOnAgent(agentName(provider, preferences))}</p>
          </section>
        )}
      </form>
    </aside>
  );
}

/** Why no session can start on a machine for now. */
function whyAway(machine: Machine): string {
  const words = t.composer.launcher;
  const state = startState(machine) ?? 'connecting';
  if (state === 'offline') return words.offline(machine.name, awaySince(machine) ?? '');
  return words[state](machine.name);
}

/**
 * The Resume list's last height, kept by the sentence that replaces it on an agent: the launcher, centred, does not jump
 * under the settings menu when the agent changes there.
 */
function useResumeHeight() {
  const list = useRef<HTMLElement>(null);
  const note = useRef<HTMLElement>(null);
  const height = useRef(0);
  useLayoutEffect(() => {
    if (list.current) height.current = list.current.offsetHeight;
    if (note.current && height.current) note.current.style.setProperty('--resume-height', `${height.current}px`);
  });
  return { list, note };
}

function resumeHeading({ name, title }: { name?: string; title: string }): string {
  return name && title.startsWith(`${name} · `) ? title.slice(name.length + 3) : title;
}

/** The tags a conversation's session had when it left, as its session showed them. */
function ResumeTags({ tags }: { tags: readonly string[] }) {
  const hues = sessionTagHues(tags, useSessions((s) => s.preferences.savedTags));
  return tags.map((tag, index) => <span key={tag} className="cp-tag cp-resume__tag" data-hue={hues[index]}>{tag}</span>);
}
