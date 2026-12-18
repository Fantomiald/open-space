import { useState } from 'react';
import { type Agent, agentFields, type LibraryAgent, MONSTERS, monsterLook, withSpecies } from '../../shared/agents.ts';
import type { Species } from '../../shared/look.ts';
import type { Team } from '../../shared/teams.ts';
import { MONSTER_SKINS } from '../design/people-palette.ts';
import { t } from '../i18n/index.ts';
import { chibiHead } from '../room/chibi.ts';
import { agentOf, copyOfAgent, ownAgent } from '../state/agents.ts';
import { useSessions } from '../state/sessions.ts';
import { Swatches } from './CrewDialog.tsx';
import { CloseIcon, DuplicateIcon, RemoveIcon, ResetIcon, ShuffleIcon, PipelineIcon } from './Icons.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { PageHead } from './PageHead.tsx';
import { SaveNote } from './SaveNote.tsx';
import { ModelBadge, ModelSelect } from './TeamFlow.tsx';
import { useAutosave } from './useAutosave.ts';

export function AgentRow({ agent, current, onPick }: { agent: LibraryAgent; current: boolean; onPick: (id: string) => void }) {
  return (
    <button type="button" className="cp-agents__row" aria-current={current ? 'page' : undefined} onClick={() => onPick(agent.id)}>
      <img src={chibiHead(agent.look)} alt="" width={28} height={28} />
      <span><b>{agent.name}</b>{agent.role && <small>{agent.role}</small>}</span>
      {agent.modified && <span className="cp-style-option__edited" title={t.teams.agents.modified} />}
      {agent.model && <ModelBadge model={agent.model} />}
    </button>
  );
}

export function AgentList({ shown, onPick }: { shown: string | null; onPick: (id: string) => void }) {
  const agents = useSessions((s) => s.agents);
  const words = t.teams.agents;
  const own = agents.filter((agent) => !agent.preset);
  return (
    <nav className="cp-agents__list" aria-label={words.title}>
      <p className="cp-agents__group">{t.teams.pipes.add.provided}</p>
      {agents.filter((agent) => agent.preset).map((agent) => <AgentRow key={agent.id} agent={agent} current={shown === agent.id} onPick={onPick} />)}
      {own.length > 0 && <p className="cp-agents__group">{words.mine}</p>}
      {own.map((agent) => <AgentRow key={agent.id} agent={agent} current={shown === agent.id} onPick={onPick} />)}
    </nav>
  );
}

const draftKey = (agent: Agent) => JSON.stringify(agentFields(agent));

export function AgentPage({ id, fresh, onPick, onMission, close }: { id: string; fresh: Agent | null; onPick: (id: string | null, fresh?: Agent) => void; onMission: (teamId: string) => void; close: () => void }) {
  const agents = useSessions((s) => s.agents);
  const teams = useSessions((s) => s.teams.teams);
  const { saveAgent, removeAgent, resetAgent } = useSessions.getState();
  const words = t.teams.agents;
  const stored = agentOf(agents, id);
  const [draft, setDraft] = useState<Agent>(() => (stored ? ownAgent(stored) : fresh!));
  const [skill, setSkill] = useState('');
  const [confirmRemove, setConfirmRemove] = useState(false);

  const save = (current: Agent): string | null => {
    const name = current.name.trim();
    if (!name) return words.noName;
    return saveAgent({ ...current, name }) ? null : t.teams.noServer;
  };
  const { status, start } = useAutosave(draft, save, draftKey);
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
  const look = draft.look;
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
      <PageHead picture={<img src={chibiHead(look)} alt="" width={36} height={36} />} title={draft.name.trim() || words.newName} intro={draft.role} close={close}>
        <SaveNote status={status} />
      </PageHead>
      <div className="cp-prefs__content cp-agents__content">
        <div className="cp-agents__page">
          <div className="cp-agents__main cp-teams__fields">
            <label><span>{words.name}</span><input value={draft.name} maxLength={40} onChange={(e) => edit({ name: e.target.value })} /></label>
            <label><span>{words.role}</span><input value={draft.role} maxLength={60} placeholder={words.rolePlaceholder} onChange={(e) => edit({ role: e.target.value })} /></label>
            <label className="cp-teams__wide"><span>{words.prompt}</span><textarea rows={9} value={draft.prompt} placeholder={words.promptPlaceholder} onChange={(e) => edit({ prompt: e.target.value })} /></label>
          </div>
          <div className="cp-agents__side cp-teams__fields">
            <section className="cp-teams__wide cp-agents__box cp-agents__look" aria-label={words.look}>
              <img src={chibiHead(look)} alt="" width={112} height={112} />
              <button type="button" className="cp-button" data-size="small" onClick={() => edit({ look: monsterLook() })}><ShuffleIcon />{words.newHead}</button>
              <label><span>{words.species}</span>
                <select value={look.species ?? ''} onChange={(e) => edit({ look: withSpecies(look, e.target.value as Species) })}>
                  {[...MONSTERS, ...(look.species && !MONSTERS.includes(look.species) ? [look.species] : [])].map((species) => <option key={species} value={species}>{words.speciesNames[species]}</option>)}
                </select>
              </label>
              <Swatches label={words.color} colours={MONSTER_SKINS} value={look.skin} onPick={(skin) => edit({ look: { ...look, skin } })} />
            </section>
            <section className="cp-teams__wide cp-agents__box" aria-label={words.model}><h4>{words.model}</h4><ModelSelect value={draft.model} onChange={(model) => edit({ model })} /></section>
            <section className="cp-teams__wide cp-agents__box" aria-label={words.skills}>
              <h4>{words.skills}</h4>
              <div className="cp-agents__chips">
                {draft.skills.map((each) => (
                  <span key={each} className="cp-agents__chip"><code>/{each}</code>
                    <button type="button" className="cp-icon-button" aria-label={words.removeSkill(each)} title={words.removeSkill(each)} onClick={() => edit({ skills: draft.skills.filter((other) => other !== each) })}><CloseIcon /></button>
                  </span>
                ))}
              </div>
              <input value={skill} placeholder={words.skillPlaceholder} spellCheck={false} aria-label={words.skills}
                onChange={(e) => setSkill(e.target.value)} onBlur={addSkill} onKeyDown={(e) => { if (e.key === 'Enter') { e.preventDefault(); addSkill(); } }} />
            </section>
            <section className="cp-teams__wide cp-agents__box" aria-label={words.missions}>
              <h4>{words.missions}</h4>
              {missions.length ? (
                <ul className="cp-agents__missions">
                  {missions.map((team) => <li key={team.id}><button type="button" onClick={() => onMission(team.id)}>{team.name}{team.note && <small>{team.note}</small>}</button></li>)}
                </ul>
              ) : <EmptyState icon={<PipelineIcon />} title={t.common.empty.missions.title} text={t.common.empty.missions.text} />}
            </section>
            <div className="cp-teams__wide cp-agents__actions">
              <button type="button" className="cp-button" data-variant="quiet" onClick={duplicate}><DuplicateIcon />{words.duplicate}</button>
              {stored?.preset && stored.modified && (
                <button type="button" className="cp-button" data-variant="quiet" title={words.resetHint} onClick={() => resetAgent(id)}><ResetIcon />{words.reset}</button>
              )}
              {stored && !stored.preset && (confirmRemove
                ? <button type="button" className="cp-button" data-variant="danger" onClick={() => { removeAgent(id); onPick(null); }} onBlur={() => setConfirmRemove(false)}><RemoveIcon />{words.confirmRemove}</button>
                : <button type="button" className="cp-button" data-variant="quiet" data-tone="danger" onClick={() => setConfirmRemove(true)}><RemoveIcon />{words.remove}</button>)}
            </div>
            {confirmRemove && missions.length > 0 && <p className="cp-trigger__error cp-teams__wide" role="alert">{words.usedIn(missions.map((team) => team.name).join(', '))}</p>}
          </div>
        </div>
      </div>
    </>
  );
}
