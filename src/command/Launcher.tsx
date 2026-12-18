import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { BRANCH_PREFIX, workSlug } from '../../shared/worktrees.ts';
import { providerCan, type Effort, type PermissionMode, type TuneChange, WORKER_CLIS, type WorkerCli } from '../../shared/protocol.ts';
import { newSessionProvider } from '../../shared/providers.ts';
import { useDefaultAccount } from './Accounts.tsx';
import { defaultFolder, folderName, formatAge, homeRelative } from '../lib/format.ts';
import { availability, stillFree } from '../state/availability.ts';
import { useProjects } from '../state/useProjects.ts';
import { useSessions } from '../state/sessions.ts';
import { can } from '../state/scope.ts';
import { LAUNCHER_DRAFT, readDraft, writeDraft } from '../state/drafts.ts';
import { branchPreview, isolationOffer, occupants } from '../state/worktrees.ts';
import { BranchName } from './BranchCard.tsx';
import { Switch } from './Switch.tsx';
import { AddMenu, AttachmentStrip, DropOverlay } from './Attachments.tsx';
import { CommandField, useMentionable } from './CommandField.tsx';
import { t } from '../i18n/index.ts';
import { useAttachments } from './useAttachments.ts';
import { useShortcutText } from './useShortcut.ts';
import { BranchIcon, CleanIcon, CloseIcon, KeepIcon, SearchIcon, SendIcon, SendUpIcon, TagIcon } from './Icons.tsx';
import { Tooltip } from '../design/Tooltip.tsx';
import { sessionTagHues } from '../design/tag-colors.ts';
import { FolderMenu } from './FolderMenu.tsx';
import { Snippet } from './Snippet.tsx';
import { AUTO, type Who, WhoPicker } from './PersonPicker.tsx';
import { CrewFaces, NameFace } from './SessionFace.tsx';
import { TuneMenu } from './TuneMenu.tsx';
import { usePhone } from '../lib/phone.ts';
import { useMedia, WIDE_LAYOUT } from '../lib/media.ts';

const RESUME_SHOWN = 6;

export function Launcher({ onClose, replacing }: { onClose?: () => void; replacing?: string }) {
  const roots = useSessions((s) => s.roots);
  const directories = useSessions((s) => s.directories);
  const found = useSessions((s) => s.conversations);
  const draft = useSessions((s) => s.newSession);
  const openNewSession = useSessions((s) => s.openNewSession);
  const createSession = useSessions((s) => s.createSession);
  const launchTeam = useSessions((s) => s.launchTeam);
  const send = useSessions((s) => s.send);
  const live = useSessions((s) => s.connection === 'live');
  const crew = useSessions((s) => s.crew);
  const sessions = useSessions((s) => s.sessions);
  const agents = useSessions((s) => s.agents);
  const scope = useSessions((s) => s.scope);
  const allTeams = useSessions((s) => s.teams.teams);
  const teams = useMemo(() => (can(scope, 'launchTeam') ? allTeams : []), [allTeams, scope]);
  const people = useMemo(() => availability(crew, Object.values(sessions)), [crew, sessions]);
  const recent = useMemo(() => [...new Set(Object.values(sessions).sort((a, b) => b.createdAt - a.createdAt).map((session) => session.cwd))], [sessions]);
  const mentionable = useMentionable();
  // someone asked for who got a session meanwhile is not asked for any more
  const [asked, setAsked] = useState<Who>(AUTO);
  const freePerson = stillFree(asked.kind === 'person' ? asked.name : null, people);
  const team = asked.kind === 'pipeline' ? teams.find((each) => each.id === asked.id) : undefined;
  const agent = asked.kind === 'agent' ? agents.find((each) => each.id === asked.id) : undefined;
  const who: Who = team || agent || freePerson ? asked : AUTO;

  const [folder, setFolder] = useState('');
  const preferences = useSessions((s) => s.preferences);
  const [model, setModel] = useState(preferences.model);
  const [effort, setEffort] = useState<Effort | undefined>(preferences.effort || undefined);
  const [ultracode, setUltracode] = useState(false);
  const [fastMode, setFastMode] = useState(false);
  const [permissionMode, setPermissionMode] = useState<PermissionMode>(preferences.permissionMode);
  const defaultAccount = useDefaultAccount();
  const [account, setAccount] = useState<string | null>(null);
  const workerStatus = useSessions((s) => s.workerStatus);
  const claudeFound = useSessions((s) => s.claude?.found !== false);
  const readyAgents = WORKER_CLIS.filter((cli) => workerStatus[cli] === 'ready');
  const startsOn = newSessionProvider(preferences, readyAgents, claudeFound);
  const [provider, setProvider] = useState<WorkerCli | 'claude'>(startsOn);
  useEffect(() => { setProvider(startsOn); }, [startsOn]);
  const [agentModel, setAgentModel] = useState('');
  const onAgent = provider !== 'claude';
  const chooseProvider = (next: WorkerCli | 'claude') => { setProvider(next); setAgentModel(''); if (next !== 'claude') setResumeId(null); };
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
  const attachments = useAttachments();
  // a project picked in the header is where a new session goes, while it is one the sessions may work in
  const { project } = useProjects();
  const startFolder = defaultFolder(roots, project || preferences.defaultFolder);
  const cwd = team ? team.cwd : folder.trim() || startFolder;
  const conversations = found && found.cwd === cwd && found.query === wanted ? found.list : null;
  const phone = usePhone();
  const wide = useMedia(WIDE_LAYOUT);
  const folded = phone || (!wide && !onClose);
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
    if (draft.person) setAsked({ kind: 'person', name: draft.person });
    if (folded) setExpanded(true);
    else field.current?.focus();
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
  };

  const message = text.trim();
  const ready = team ? message !== '' : !attachments.preparing;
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
    const name = agent ? { agent: agent.id } : freePerson ? { name: freePerson } : {};
    // the text and the pictures stay when they could not leave (too long, not connected)
    if (!createSession({ cwd, model, ...(effort && providerCan(provider, 'effort') ? { effort } : {}), ...(ultracode && providerCan(provider, 'ultracode') ? { ultracode } : {}), ...(fastMode && providerCan(provider, 'fastMode') ? { fastMode } : {}), permissionMode, ...name, ...(message ? { text: message } : {}), ...(images.length ? { images } : {}), ...(files.length ? { files } : {}), ...(resumeId ? { resumeId } : {}), ...isolate, account: account ?? defaultAccount, ...(!resuming ? { provider, ...(onAgent && agentModel ? { providerModel: agentModel } : {}) } : {}) })) return;
    done();
  };

  const words = t.composer.launcher;
  const quickKeys = useShortcutText('quickSession');
  const branchWords = t.branches.launcher;
  // the branch it will get: with someone asked for, the name the server will give; else the work's part only
  const slug = workSlug(text);
  const preview = freePerson ? branchPreview(freePerson, text) : `${BRANCH_PREFIX}…${slug ? `-${slug}` : ''}`;
  const tidy = !resuming && !team && repo && repo.merged >= 3;
  const startLabel = team ? words.startPipeline : resuming ? words.resume : words.start;
  const pickConversation = (id: string, name?: string) => {
    if (resumeId === id) { setResumeId(null); return; }
    setResumeId(id);
    if (name && people.some((person) => person.member.name === name)) setAsked({ kind: 'person', name });
    field.current?.focus();
  };
  const shown = !folded || expanded;
  const insert = (mark: string) => {
    setText(mark === '/' ? (text.startsWith('/') ? text : `/${text}`) : text === '' || /\s$/.test(text) ? `${text}${mark}` : `${text} ${mark}`);
    requestAnimationFrame(() => field.current?.focus());
  };
  const sendButton = folded ? (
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
  const isolateRow = repo && (
          <section className="cp-isolate" data-on={isolated} aria-label={branchWords.title}>
            <span className="cp-isolate__icon" aria-hidden="true"><BranchIcon /></span>
            <div className="cp-isolate__text">
              <strong className="cp-isolate__title">{branchWords.title}</strong>
              <p>
                {taken.length ? branchWords.busy(taken[0].name, taken.length - 1, folderName(repo.root)) : branchWords.alone}
                {isolated && (
                  <> {branchWords.startsOn(freePerson)} <BranchName name={preview} />{branchWords.from}{' '}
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
          <button type="button" className="cp-icon-button" data-variant={phone ? 'outlined' : undefined} aria-label={words.close} onClick={() => setExpanded(false)}><CloseIcon /></button>
          <h2>{words.label}</h2>
        </div>
      )}
      {onClose && !folded && <button type="button" className="cp-icon-button cp-launcher__close" aria-label={words.close} title={words.close} onClick={onClose}><CloseIcon /></button>}

      <form className="cp-launcher__page" onSubmit={(e) => { e.preventDefault(); start(); }}>
        {!folded && (
          <div className="cp-launcher__intro">
            <CrewFaces />
            <h2>{words.title}</h2>
            {replacing && <p>{words.replaces(replacing)}</p>}
          </div>
        )}

        <div className="cp-launcher__box" onFocus={() => { if (folded) setExpanded(true); }}>
          <AttachmentStrip attachments={attachments} />
          <CommandField
            provider={provider}
            ref={field} id="launcher-field" label={words.fieldLabel} value={text} onChange={setText} onSubmit={() => { if (message || attachments.items.length || resuming) start(); }}
            onPaste={attachments.onPaste} people={mentionable} paths={{ cwd }}
            placeholder={resuming ? words.placeholderResume : words.placeholder}
          />
          {shown && (
            <div className="cp-launcher__options">
              {!team && <AddMenu attachments={attachments} onCommands={() => insert('/')} onMention={() => insert('@')} />}
              {folded ? folderMenu : <span className="cp-launcher__where-inline">{folderMenu}</span>}
              {(people.length > 0 || agents.length > 0 || teams.length > 0) && <WhoPicker people={people} agents={agents} teams={teams} chosen={who} onChoose={chooseWho} />}
              {!team && (
                <TuneMenu
                  tuning={onAgent ? { model: agentModel, permissionMode } : { model, effort, ultracode, fastMode, permissionMode }} cwd={cwd} onChange={tune}
                  isolation={canIsolate && !(repo && (offer.shown || isolated)) ? { isolated, onChange: chooseIsolated } : undefined} account={{ id: account ?? defaultAccount, onChange: setAccount }}
                  provider={resuming ? undefined : { value: provider, onChange: chooseProvider }}
                />
              )}
              {!folded && sendButton}
            </div>
          )}
          {folded && !expanded && sendButton}
        </div>

        {!folded && (
          <div className="cp-launcher__under">
            <div className="cp-launcher__where">
              {folderMenu}
              {repo?.branch && <span className="cp-launcher__branch"><BranchIcon />{repo.branch}</span>}
            </div>
            {shown && repo && canIsolate && (offer.shown || isolated) && isolateRow}
            <p className="cp-launcher__hint"><kbd className="cp-kbd">{quickKeys}</kbd> {words.startNowShort(folderName(startFolder))}</p>
          </div>
        )}
        {folded && shown && repo && canIsolate && (offer.shown || isolated) && isolateRow}
        {shown && tidy && (
          <p className="cp-launcher__tidy">
            <CleanIcon />{branchWords.tidy(repo.merged, folderName(repo.root))} <button type="button" className="cp-link" onClick={() => openBranches(cwd)}>{branchWords.tidyAction}</button>
          </p>
        )}

        {shown && !team && providerCan(provider, 'resumeList') && (
          <section className="cp-resume" aria-label={words.conversationsOf(homeRelative(cwd))}>
            <div className="cp-resume__head">
              <h3>{words.resume}</h3>
              <label className="cp-resume__find">
                <SearchIcon />
                <input type="search" value={query} placeholder={words.searchMessages} aria-label={words.searchConversations} autoComplete="off" spellCheck={false} onChange={(e) => setQuery(e.target.value)} />
              </label>
            </div>
            {!conversations ? (
              <p className="cp-resume__status cp-muted" role="status"><span className="cp-resume__spinner" aria-hidden="true" />{wanted ? words.searchingWords(homeRelative(cwd)) : words.searching(homeRelative(cwd))}</p>
            ) : conversations.length === 0 ? (
              <p className="cp-resume__status cp-muted">{wanted ? words.noMatch(wanted, homeRelative(cwd)) : words.noConversation(homeRelative(cwd))}</p>
            ) : (
              <ul className="cp-resume__list">
                {(allShown || wanted ? conversations : conversations.slice(0, RESUME_SHOWN)).map((conversation) => {
                  const heading = resumeHeading(conversation);
                  return (
                  <li key={conversation.id}>
                    <button type="button" className="cp-resume__item" aria-pressed={resumeId === conversation.id} onClick={() => pickConversation(conversation.id, conversation.name)}>
                      <NameFace name={conversation.name ?? heading} stranger={conversation.id} />
                      <span className="cp-resume__title">{heading}</span>
                      <span className="cp-resume__when">
                        {conversation.tags && <ResumeTags tags={conversation.tags} />}
                        {conversation.archived && <span className="cp-tag cp-resume__archived" title={words.archivedTitle}><KeepIcon />{words.archived}</span>}
                        {formatAge(Date.now() - conversation.updatedAt)}
                      </span>
                      {conversation.match ? <span className="cp-resume__preview"><Snippet {...conversation.match} /></span>
                        : conversation.preview && !conversation.preview.startsWith(heading) && <span className="cp-resume__preview">{conversation.preview}</span>}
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
        {folded && expanded && <div className="cp-launcher__foot">{sendButton}</div>}
      </form>
    </aside>
  );
}

function resumeHeading({ name, title, preview }: { name?: string; title: string; preview?: string }): string {
  if (!name || !title.startsWith(`${name} · `)) return title;
  return preview?.startsWith(title.slice(name.length + 3)) ? name : title;
}

/** The tags a conversation's session had when it left, as its session showed them. */
function ResumeTags({ tags }: { tags: readonly string[] }) {
  const hues = sessionTagHues(tags);
  return tags.map((tag, index) => <span key={tag} className="cp-tag cp-resume__tag" data-hue={hues[index]}><TagIcon />{tag}</span>);
}
