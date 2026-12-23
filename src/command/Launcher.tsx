import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { BRANCH_PREFIX, workSlug } from '../../shared/worktrees.ts';
import { providerCan, type Effort, type PermissionMode, type TuneChange, agentClis, agentOn, type WorkerCli } from '../../shared/protocol.ts';
import { newSessionProvider } from '../../shared/providers.ts';
import { useDefaultAccount } from './Accounts.tsx';
import { defaultFolder, folderName, formatAge, homeRelative } from '../lib/format.ts';
import { useProjects } from '../state/useProjects.ts';
import { useSessions } from '../state/sessions.ts';
import { agentName } from '../state/agent-name.ts';
import { can, isLimited } from '../state/scope.ts';
import { LAUNCHER_DRAFT, readDraft, writeDraft } from '../state/drafts.ts';
import { isolationOffer, occupants } from '../state/worktrees.ts';
import { BranchName } from './BranchCard.tsx';
import { Switch } from './Switch.tsx';
import { AddMenu, AttachmentStrip, DropOverlay } from './Attachments.tsx';
import { CommandField, useMentionable } from './CommandField.tsx';
import { useNamedTools } from './useNamedTools.ts';
import { t } from '../i18n/index.ts';
import { useAttachments } from './useAttachments.ts';
import { useShortcutText } from './useShortcut.ts';
import { BrandMark, BranchIcon, CleanIcon, CloseIcon, KeepIcon, PlusIcon, SearchIcon, SendIcon, SendUpIcon, InboxIcon } from './Icons.tsx';
import { Tooltip } from '../design/Tooltip.tsx';
import { sessionTagHues } from '../design/tag-colors.ts';
import { FolderMenu } from './FolderMenu.tsx';
import { Snippet } from './Snippet.tsx';
import { AUTO, type Who, WhoPicker } from './PersonPicker.tsx';
import { TuneMenu } from './TuneMenu.tsx';
import { ResumeSkeleton } from './Skeleton.tsx';
import { Fibre } from './Fibre.tsx';
import { SPLIT_HOME, useMedia, WIDE_LAYOUT } from '../lib/media.ts';

const RESUME_SHOWN = 6;

export function Launcher({ onClose, replacing }: { onClose?: () => void; replacing?: string }) {
  const roots = useSessions((s) => s.roots);
  const directories = useSessions((s) => s.directories);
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
  const teams = useMemo(() => (can(scope, 'launchTeam') ? allTeams : []), [allTeams, scope]);
  const recent = useMemo(() => [...new Set(Object.values(sessions).sort((a, b) => b.createdAt - a.createdAt).map((session) => session.cwd))], [sessions]);
  const mentionable = useMentionable();
  const [asked, setAsked] = useState<Who>(AUTO);
  const team = asked.kind === 'pipeline' ? teams.find((each) => each.id === asked.id) : undefined;
  const agent = asked.kind === 'agent' ? agents.find((each) => each.id === asked.id) : undefined;
  const who: Who = team || agent ? asked : AUTO;

  const [folder, setFolder] = useState('');
  const preferences = useSessions((s) => s.preferences);
  const [model, setModel] = useState(preferences.model);
  const [effort, setEffort] = useState<Effort | undefined>(preferences.effort || undefined);
  const [ultracode, setUltracode] = useState(false);
  const [agentChoices, setAgentChoices] = useState<Partial<Record<WorkerCli, Record<string, string>>>>({});
  const [fastMode, setFastMode] = useState(false);
  const [permissionMode, setPermissionMode] = useState<PermissionMode>(preferences.permissionMode);
  const defaultAccount = useDefaultAccount();
  const [account, setAccount] = useState<string | null>(null);
  const workerStatus = useSessions((s) => s.workerStatus);
  const claudeFound = useSessions((s) => s.claude?.found !== false);
  const limited = useSessions((s) => isLimited(s.scope));
  const readyAgents = limited ? [] : agentClis(preferences).filter((cli) => workerStatus[cli] === 'ready' && agentOn(cli, preferences));
  const startsOn = newSessionProvider(preferences, readyAgents, claudeFound);
  const [chosenProvider, setChosenProvider] = useState<WorkerCli | 'claude' | null>(null);
  const provider = chosenProvider === 'claude' || (chosenProvider && readyAgents.includes(chosenProvider)) ? chosenProvider : startsOn;
  const [agentPick, setAgentPick] = useState<{ provider: WorkerCli | 'claude'; model: string } | null>(null);
  const agentModel = agentPick?.provider === provider ? agentPick.model : '';
  const setAgentModel = (model: string) => setAgentPick({ provider, model });
  const onAgent = provider !== 'claude';
  const namedTools = useNamedTools(account ?? defaultAccount, provider === 'claude' ? null : provider);
  const chooseProvider = (next: WorkerCli | 'claude') => { setChosenProvider(next); setAgentPick(null); if (next !== 'claude') setResumeId(null); };
  // the settings arrive with the server's hello, maybe after the launcher showed
  useEffect(() => { setModel(preferences.model); setEffort(preferences.effort || undefined); setPermissionMode(preferences.permissionMode); }, [preferences.model, preferences.effort, preferences.permissionMode]);
  // kept while a session is open in its place: going back finds it again
  const [text, setTyped] = useState(() => readDraft(LAUNCHER_DRAFT));
  const setText = useCallback((value: string) => { writeDraft(LAUNCHER_DRAFT, value); setTyped(value); }, []);
  const [resumeId, setResumeId] = useState<string | null>(null);
  // words to find in the folder's conversations (their messages, not only their titles)
  const [query, setQuery] = useState('');
  const [allShown, setAllShown] = useState(false);
  const wanted = query.trim();
  const field = useRef<HTMLTextAreaElement>(null);
  const resumeBox = useResumeHeight();
  const attachments = useAttachments('launcher');
  // a project picked in the header is where a new session goes, while it is one the sessions may work in
  const { project } = useProjects();
  const startFolder = defaultFolder(roots, project || preferences.defaultFolder);
  const cwd = team ? team.cwd : folder.trim() || startFolder;
  const conversations = found && found.cwd === cwd && found.query === wanted ? found.list : null;
  const wide = useMedia(WIDE_LAYOUT);
  const split = useMedia(SPLIT_HOME);
  const folded = !wide && !onClose && !split;
  const [expanded, setExpanded] = useState(false);

  // the folder's repository, asked for once the user stops typing it: whether to offer a branch of its own
  const repo = useSessions((s) => s.folderRepos[cwd]);
  const openBranches = useSessions((s) => s.openBranches);
  useEffect(() => {
    if (!cwd || !live) return;
    const timer = window.setTimeout(() => send({ t: 'folderInfo', cwd }), 250);
    return () => window.clearTimeout(timer);
  }, [cwd, live, send]);
  const taken = useMemo(() => (repo ? occupants(Object.values(sessions), repo) : []), [repo, sessions]);
  const offer = isolationOffer(preferences.isolate, repo, taken.length);
  const [isolateChoice, setIsolateChoice] = useState<{ cwd: string; isolated: boolean } | null>(null);
  const [base, setBase] = useState<{ cwd: string; branch: string } | null>(null);
  const [choosingBase, setChoosingBase] = useState(false);
  const resuming = resumeId !== null;
  const canIsolate = !resuming && !team && !!repo?.branch;
  const isolated = canIsolate && (isolateChoice?.cwd === cwd ? isolateChoice.isolated : offer.checked);
  const startBase = base?.cwd === cwd && repo?.branches.includes(base.branch) ? base.branch : repo?.branch ?? '';
  const chooseIsolated = (next: boolean) => setIsolateChoice({ cwd, isolated: next });

  useEffect(() => { if (live) send({ t: 'directories' }); }, [live, send]);

  // a request for a new session (N, the palette, the room) lands here: the field takes the focus and the command asked for
  useEffect(() => {
    if (!draft) return;
    if (draft.resumeIn || draft.folder) setFolder(draft.resumeIn || draft.folder || '');
    if (draft.command) setText(draft.command);
    if (folded) setExpanded(true);
    field.current?.focus();
    openNewSession(null);
  }, [draft, folded, openNewSession, setText]);

  // the folder's conversations, asked for once the user stops typing it or the words to find
  useEffect(() => {
    if (!cwd || !live || team || !providerCan(provider, 'resumeList')) return;
    setResumeId(null);
    const timer = window.setTimeout(() => send({ t: 'conversations', cwd, ...(wanted ? { query: wanted } : {}) }), 250);
    return () => window.clearTimeout(timer);
  }, [cwd, wanted, live, send, team, provider]);

  const tune = (change: TuneChange) => {
    if (change.model !== undefined) (onAgent ? setAgentModel : setModel)(change.model);
    if (change.effort !== undefined && providerCan(provider, 'effort')) setEffort(change.effort || undefined);
    if (change.ultracode !== undefined && providerCan(provider, 'ultracode')) setUltracode(change.ultracode);
    if (change.fastMode !== undefined && providerCan(provider, 'fastMode')) setFastMode(change.fastMode);
    if (change.permissionMode !== undefined) setPermissionMode(change.permissionMode);
    if (change.options && provider !== 'claude') setAgentChoices({ ...agentChoices, [provider]: { ...agentChoices[provider], ...change.options } });
  };

  const message = text.trim();
  const ready = team ? message !== '' : !attachments.preparing && (message !== '' || attachments.items.length > 0 || resuming);
  const chooseWho = (next: Who) => {
    setAsked(next);
    const chosen = next.kind === 'agent' ? agents.find((each) => each.id === next.id) : undefined;
    if (chosen?.model) setModel(chosen.model);
    if (chosen?.effort) setEffort(chosen.effort);
  };
  const done = () => { setText(''); attachments.clear(); setResumeId(null); setAsked(AUTO); setExpanded(false); };
  const start = () => {
    if (!ready || !cwd) return;
    if (team) { if (!live) return; if (launchTeam(team.id, message)) done(); return; }
    const images = attachments.uploads;
    const files = attachments.files;
    const isolate = isolated ? { isolate: startBase && startBase !== repo?.branch ? { base: startBase } : {} } : {};
    const name = agent ? { agent: agent.id } : {};
    // the text and the pictures stay when they could not leave (too long, not connected)
    if (!createSession({ cwd, model, ...(effort && providerCan(provider, 'effort') ? { effort } : {}), ...(ultracode && providerCan(provider, 'ultracode') ? { ultracode } : {}), ...(fastMode && providerCan(provider, 'fastMode') ? { fastMode } : {}), permissionMode, ...name, ...(message ? { text: message } : {}), ...(images.length ? { images } : {}), ...(files.length ? { files } : {}), ...(resumeId ? { resumeId } : {}), ...isolate, account: account ?? defaultAccount, ...(!resuming ? { provider, ...(onAgent && agentModel ? { providerModel: agentModel } : {}), ...(provider !== 'claude' && agentChoices[provider] ? { providerOptions: agentChoices[provider] } : {}) } : {}) })) return;
    done();
  };

  const words = t.composer.launcher;
  const quickKeys = useShortcutText('quickSession');
  const branchWords = t.branches.launcher;
  // the branch it will get: with someone asked for, the name the server will give; else the work's part only
  const slug = workSlug(text);
  const preview = `${BRANCH_PREFIX}…${slug ? `-${slug}` : ''}`;
  const tidy = !resuming && !team && repo && repo.merged >= 3;
  const startLabel = team ? words.startPipeline : resuming ? words.resume : words.start;
  const pickConversation = (id: string) => {
    if (resumeId === id) { setResumeId(null); return; }
    setResumeId(id);
    field.current?.focus();
  };
  const shown = !folded || expanded;
  const insert = (mark: string) => {
    setText(mark === '/' ? (text.startsWith('/') ? text : `/${text}`) : text === '' || /\s$/.test(text) ? `${text}${mark}` : `${text} ${mark}`);
    requestAnimationFrame(() => field.current?.focus());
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

  const folderMenu = (
    <FolderMenu
      directories={directories} recent={recent} value={team ? team.cwd : folder} startFolder={team ? team.cwd : startFolder} quickKeys={quickKeys}
      onChange={setFolder} disabled={!!team} title={team ? words.pipelineFolder : undefined}
    />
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
                        <select aria-label={branchWords.base} value={startBase} autoFocus onChange={(e) => { setBase({ cwd, branch: e.target.value }); setChoosingBase(false); }} onBlur={() => setChoosingBase(false)}>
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
          <AttachmentStrip attachments={attachments} />
          <CommandField
            provider={provider}
            ref={field} id="launcher-field" label={words.fieldLabel} value={text} onChange={setText} onSubmit={() => { if (message || attachments.items.length || resuming) start(); }}
            onPaste={attachments.onPaste} people={mentionable} tools={namedTools} paths={{ cwd }}
            placeholder={resuming ? words.placeholderResume : words.placeholder}
          />
          {shown && (
            <div className="cp-launcher__options">
              {!team && <AddMenu attachments={attachments} onCommands={() => insert('/')} onMention={() => insert('@')} />}
              {folded ? folderMenu : <span className="cp-launcher__where-inline">{folderMenu}</span>}
              {(agents.length > 0 || teams.length > 0) && <WhoPicker agents={agents} teams={teams} chosen={who} onChoose={chooseWho} />}
              {!team && (
                <TuneMenu
                  tuning={onAgent ? { model: agentModel, permissionMode, chosen: agentChoices[provider] } : { model, effort, ultracode, fastMode, permissionMode }} cwd={cwd} onChange={tune}
                  isolation={canIsolate && !(repo && (offer.shown || isolated)) ? { isolated, onChange: chooseIsolated } : undefined} account={{ id: account ?? defaultAccount, onChange: setAccount }}
                  provider={resuming || limited ? undefined : { value: provider, onChange: chooseProvider }}
                />
              )}
              {sendButton}
            </div>
          )}
          {folded && !expanded && sendButton}
        </div>
        {folded && !expanded && <button type="button" className="cp-launcher__fab" aria-label={words.label} onClick={() => field.current?.focus()}><PlusIcon /></button>}

        {!folded && (
          <div className="cp-launcher__under">
            <div className="cp-launcher__where">
              {folderMenu}
              {repo?.branch && <span className="cp-launcher__branch"><BranchIcon />{repo.branch}</span>}
              {sectionChip}
            </div>
            {shown && repo && canIsolate && (offer.shown || isolated) && isolateRow}
            <p className="cp-launcher__hint"><kbd className="cp-kbd">{quickKeys}</kbd> {words.startNowShort}</p>
          </div>
        )}
        {folded && shown && sectionChip}
        {folded && shown && repo && canIsolate && (offer.shown || isolated) && isolateRow}
        {shown && tidy && (
          <p className="cp-launcher__tidy">
            <CleanIcon />{branchWords.tidy(repo.merged, folderName(repo.root))} <button type="button" className="cp-link" onClick={() => openBranches(cwd)}>{branchWords.tidyAction}</button>
          </p>
        )}

        {shown && !team && providerCan(provider, 'resumeList') && (
          <section ref={resumeBox.list} className="cp-resume" aria-label={words.conversationsOf(homeRelative(cwd))}>
            <div className="cp-resume__head">
              <h3>{words.resume}</h3>
              <label className="cp-resume__find">
                <SearchIcon />
                <input type="search" value={query} placeholder={words.searchMessages} aria-label={words.searchConversations} autoComplete="off" spellCheck={false} onChange={(e) => setQuery(e.target.value)} />
              </label>
            </div>
            {!conversations ? (
              <ResumeSkeleton label={wanted ? words.searchingWords(homeRelative(cwd)) : words.searching(homeRelative(cwd))} />
            ) : conversations.length === 0 ? (
              <p className="cp-resume__status cp-muted">{wanted ? words.noMatch(wanted, homeRelative(cwd)) : words.noConversation(homeRelative(cwd))}</p>
            ) : (
              <ul className="cp-resume__list">
                {(allShown || wanted ? conversations : conversations.slice(0, RESUME_SHOWN)).map((conversation) => {
                  const heading = resumeHeading(conversation);
                  return (
                  <li key={conversation.id}>
                    <button type="button" className="cp-resume__item" aria-pressed={resumeId === conversation.id} onClick={() => pickConversation(conversation.id)}>
                      <span className="cp-resume__title">{heading}</span>
                      <span className="cp-resume__when">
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
        {shown && !team && !providerCan(provider, 'resumeList') && (
          <section ref={resumeBox.note} className="cp-resume" data-agent aria-label={words.resume}>
            <div className="cp-resume__head"><h3>{words.resume}</h3></div>
            <p className="cp-resume__status cp-muted">{words.resumeOnAgent(agentName(provider, preferences))}</p>
          </section>
        )}
      </form>
    </aside>
  );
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
  const hues = sessionTagHues(tags);
  return tags.map((tag, index) => <span key={tag} className="cp-tag cp-resume__tag" data-hue={hues[index]}>{tag}</span>);
}
