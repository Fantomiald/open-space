import { useState } from 'react';
import { type Agent, agentFields, type LibraryAgent } from '../../shared/agents.ts';
import type { Team } from '../../shared/teams.ts';
import { t } from '../i18n/index.ts';
import { defaultFolder } from '../../shared/folders.ts';
import { agentOf, blankAgent, copyOfAgent, freeAgentName, ownAgent } from '../state/agents.ts';
import { NEW_AGENT } from '../state/team-writer.ts';
import { usualModel } from '../state/usual-agent.ts';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { DescribeField } from './DescribeField.tsx';
import { FiledSections, type useFiling, useSectionMenu } from './FiledSections.tsx';
import { MenuItems, type MenuItem } from './MenuItems.tsx';
import { useSessions } from '../state/sessions.ts';
import { AgentMark } from './AgentMark.tsx';
import { CloseIcon, DuplicateIcon, MoreIcon, ResetIcon } from './Icons.tsx';
import { Group } from './Group.tsx';
import { Row } from './PrefsRow.tsx';
import { Examples, PanelHead, PanelTitle } from './Place.tsx';
import { SaveNote } from './SaveNote.tsx';
import { ModelBadge, ModelSelect } from './TeamFlow.tsx';
import { useAutosave } from './useAutosave.ts';
import { SureButton } from './Sure.tsx';

/** What an agent is asked to write up: the one the user works with, on its own model. It saves nothing. */
export function AgentAsk() {
  const [request, setRequest] = useState('');
  const writer = useSessions((s) => s.teamWriters[NEW_AGENT]);
  const words = t.teams.agents.describe;
  const send = () => {
    const s = useSessions.getState(), text = request.trim(), model = usualModel(s);
    if (text && s.describeTeam(NEW_AGENT, text, { cwd: defaultFolder(s.roots, s.preferences.defaultFolder), text: words.prompt(text), permissionMode: s.preferences.permissionMode, ...(model ? { model } : {}) })) setRequest('');
  };
  return (
    <>
      <div className="cp-wish"><DescribeField value={request} writer={writer} words={words} onChange={setRequest} onSend={send} /></div>
      <Examples all={words.examples} onPick={setRequest} />
    </>
  );
}

/** The agents of the library under the sections of the user, and more to take. */
export function AgentTiles({ filing, wanted, onPick, onPropose }: { filing: ReturnType<typeof useFiling<LibraryAgent>>; /** in lower case */ wanted: string; onPick: (id: string) => void; onPropose?: (agent: Agent) => void }) {
  const agents = useSessions((s) => s.agents);
  const words = t.teams.agents;
  const sectionMenu = useSectionMenu(filing, words.title);
  const none = !filing.groups.some(({ items }) => items.length > 0);
  return (
    <>
      <nav aria-label={words.title} {...sectionMenu.area}>
        {none && wanted ? <p className="cp-prefs__empty">{t.teams.page.noAgentFound}</p> : <FiledSections filing={filing} name={words.title} role="group" face={(agent) => <AgentMark name={agent.name} about={[agent.role]} size="sm" />}>{(agent) => <AgentTile agent={agent} filing={filing.menuOf(agent.id)} onPick={onPick} />}</FiledSections>}
        {sectionMenu.node}
      </nav>
      {!wanted && onPropose && (
        <Group title={words.ready} holds="plain">
          <div className="cp-agents__ready">
            {words.templates.map(({ id, name, role, about, prompt }) => (
              <button key={id} type="button" onClick={() => onPropose({ ...blankAgent(freeAgentName(agents, name)), role, prompt })}>
                <AgentMark name={name} about={[role]} size="lg" />
                <span><strong>{name}</strong><small>{role}</small></span>
                <span>{about}</span>
              </button>
            ))}
          </div>
        </Group>
      )}
    </>
  );
}

function AgentTile({ agent, filing, onPick }: { agent: LibraryAgent; filing: readonly MenuItem[]; onPick: (id: string) => void }) {
  const { menu, close, openAt, triggers } = useContextMenu<string>();
  const words = t.teams.agents, more = t.session.detail.more;
  const note = agent.role !== agent.name ? agent.role : agent.modified ? words.modified : agent.preset ? words.provided : '';
  return (
    <div className="cp-tile cp-agents__tile" {...(filing.length ? triggers('tile') : {})}>
      {menu && <ContextMenu key={menu.id} menu={menu} label={agent.name} onClose={close}><MenuItems items={filing} close={close} /></ContextMenu>}
      <AgentMark name={agent.name} about={[agent.role]} size="lg" />
      <span className="cp-tile__text"><strong>{agent.name}</strong>{note && <small>{note}</small>}</span>
      {agent.model && <ModelBadge model={agent.model} />}
      <button type="button" className="cp-tile__open" aria-label={agent.name} onClick={() => onPick(agent.id)} />
      {filing.length > 0 && <button type="button" className="cp-icon-button cp-agents__more" aria-label={more} title={more} aria-haspopup="menu" onClick={(event) => openAt('tile', event)}><MoreIcon /></button>}
    </div>
  );
}

const draftKey = (agent: Agent) => JSON.stringify(agentFields(agent));

/** One agent beside the others. `proposed`: written up and not saved yet, only its button saves it. */
export function AgentPage({ id, fresh, proposed = false, onPick, onMission, close }: { id: string; fresh: Agent | null; proposed?: boolean; onPick: (id: string | null, fresh?: Agent) => void; onMission: (teamId: string) => void; close: () => void }) {
  const agents = useSessions((s) => s.agents);
  const teams = useSessions((s) => s.teams.teams);
  const { saveAgent, removeAgent, resetAgent } = useSessions.getState();
  const words = t.teams.agents;
  const stored = agentOf(agents, id);
  const [draft, setDraft] = useState<Agent>(() => (stored ? ownAgent(stored) : fresh!));
  const [skill, setSkill] = useState('');

  const save = (current: Agent): string | null => {
    const name = current.name.trim();
    if (!name) return words.noName;
    return saveAgent({ ...current, name }) ? null : t.teams.noServer;
  };
  const [problem, setProblem] = useState<string | null>(null);
  const { status, start } = useAutosave(draft, (current) => (proposed ? null : save(current)), draftKey);
  const keep = () => { const why = save(draft); setProblem(why); if (!why) onPick(draft.id, draft); };
  const storedKey = stored ? draftKey(ownAgent(stored)) : null;
  const [seenKey, setSeenKey] = useState(storedKey);
  if (storedKey !== seenKey) {
    setSeenKey(storedKey);
    if (stored && status.state === 'saved' && storedKey !== draftKey(draft)) {
      const latest = ownAgent(stored);
      setDraft(latest);
      start(latest);
    }
  }

  const edit = (changes: Partial<Agent>) => setDraft((current) => ({ ...current, ...changes }));
  const missions = teams.filter((team: Team) => team.members.some((each) => each.agent === id));
  const addSkill = () => {
    const clean = skill.trim().replace(/^\//, '');
    if (clean && !draft.skills.includes(clean)) edit({ skills: [...draft.skills, clean] });
    setSkill('');
  };
  const duplicate = () => {
    const copy = copyOfAgent({ ...draft, preset: false, modified: false }, agents);
    if (saveAgent(copy)) onPick(copy.id, copy);
  };

  return (
    <>
      <PanelHead onClose={close}>
        {proposed && <button type="button" className="cp-button" data-variant="quiet" onClick={close}>{t.teams.cancel}</button>}
        {proposed && <button type="button" className="cp-button" data-variant="primary" onClick={keep}>{words.save}</button>}
        {!proposed && <SaveNote status={status} />}
        {!proposed && <button type="button" className="cp-button" onClick={duplicate}><DuplicateIcon />{words.duplicate}</button>}
        {stored?.preset && stored.modified && (
          <button type="button" className="cp-button" data-variant="quiet" title={words.resetHint} onClick={() => resetAgent(id)}><ResetIcon />{words.reset}</button>
        )}
        {stored && !stored.preset && <SureButton bare label={words.remove} ask={{ title: t.common.sure.delete(stored.name), said: missions.length ? words.usedIn(missions.map((team) => team.name).join(', ')) : t.common.sure.role, yes: t.common.sure.deleteYes, act: () => { removeAgent(id); onPick(null); } }} />}
      </PanelHead>
      <PanelTitle mark={<AgentMark name={draft.name} about={[draft.role]} size="lg" />} name={draft.name.trim() || words.newName} note={draft.role !== draft.name ? draft.role : undefined} />
      {proposed && <p className="cp-agents__review">{words.review}</p>}
      {problem && <p className="cp-trigger__error cp-agents__problem" role="alert">{problem}</p>}
      <div className="cp-slide__body">
        <div className="cp-pipes__agent">
          <div className="cp-block">
            <Row id="agent-name" title={words.name} hint={words.nameHint}>
              <input value={draft.name} maxLength={40} placeholder={words.rolePlaceholder} aria-label={words.name} onChange={(e) => edit({ name: e.target.value, role: e.target.value })} />
            </Row>
            <Row id="agent-model" title={words.model} hint={words.modelHint}><ModelSelect value={draft.model} onChange={(model) => edit({ model })} /></Row>
            <Row id="agent-prompt" wide title={words.prompt} hint={words.promptHint}>
              <textarea rows={9} value={draft.prompt} placeholder={words.promptPlaceholder} aria-label={words.prompt} onChange={(e) => edit({ prompt: e.target.value })} />
            </Row>
            <Row id="agent-skills" wide title={words.skills} hint={words.skillsHint}>
              {draft.skills.length > 0 && (
                <div className="cp-agents__chips">
                  {draft.skills.map((each) => (
                    <span key={each} className="cp-agents__chip"><code>/{each}</code>
                      <button type="button" className="cp-icon-button" aria-label={words.removeSkill(each)} title={words.removeSkill(each)} onClick={() => edit({ skills: draft.skills.filter((other) => other !== each) })}><CloseIcon /></button>
                    </span>
                  ))}
                </div>
              )}
              <input value={skill} placeholder={words.skillPlaceholder} spellCheck={false} aria-label={words.skills}
                onChange={(e) => setSkill(e.target.value)} onBlur={addSkill} onKeyDown={(e) => { if (e.key === 'Enter') { e.preventDefault(); addSkill(); } }} />
            </Row>
          </div>
          {missions.length > 0 && (
            <Group title={words.missions} count={missions.length}>
              {missions.map((team) => (
                <Row key={team.id} id={`agent-mission-${team.id}`} title={team.name} hint={team.note || undefined}>
                  <button type="button" className="cp-button" onClick={() => onMission(team.id)}>{t.recap.open}</button>
                </Row>
              ))}
            </Group>
          )}
        </div>
      </div>
    </>
  );
}
