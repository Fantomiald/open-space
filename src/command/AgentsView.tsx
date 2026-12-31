import { useState } from 'react';
import { type Agent, agentFields, type LibraryAgent } from '../../shared/agents.ts';
import type { Team } from '../../shared/teams.ts';
import { t } from '../i18n/index.ts';
import { agentOf, copyOfAgent, ownAgent } from '../state/agents.ts';
import { useSessions } from '../state/sessions.ts';
import { AgentMark } from './AgentMark.tsx';
import { CloseIcon, DuplicateIcon, ResetIcon, PipelineIcon } from './Icons.tsx';
import { Group } from './Group.tsx';
import { EmptyState, Row } from './PrefsRow.tsx';
import { PageHead } from './PageHead.tsx';
import { SaveNote } from './SaveNote.tsx';
import { ModelBadge, ModelSelect } from './TeamFlow.tsx';
import { useAutosave } from './useAutosave.ts';
import { SureButton } from './Sure.tsx';

export function AgentRow({ agent, current, onPick }: { agent: LibraryAgent; current: boolean; onPick: (id: string) => void }) {
  return (
    <button type="button" className="cp-agents__row" aria-current={current ? 'page' : undefined} onClick={() => onPick(agent.id)}>
      <AgentMark name={agent.name} about={[agent.role]} />
      <span><b>{agent.name}</b></span>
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

export function AgentPage({ id, fresh, onPick, onMission, close, back }: { id: string; fresh: Agent | null; onPick: (id: string | null, fresh?: Agent) => void; onMission: (teamId: string) => void; close?: () => void; back?: () => void }) {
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
      <PageHead picture={<AgentMark name={draft.name} about={[draft.role]} />} title={draft.name.trim() || words.newName} intro={draft.role !== draft.name ? draft.role : ''} close={close} back={back}>
        <SaveNote status={status} />
        <button type="button" className="cp-button" onClick={duplicate}><DuplicateIcon />{words.duplicate}</button>
        {stored?.preset && stored.modified && (
          <button type="button" className="cp-button" data-variant="quiet" title={words.resetHint} onClick={() => resetAgent(id)}><ResetIcon />{words.reset}</button>
        )}
        {stored && !stored.preset && <SureButton bare label={words.remove} ask={{ title: t.common.sure.delete(stored.name), said: missions.length ? words.usedIn(missions.map((team) => team.name).join(', ')) : t.common.sure.role, yes: t.common.sure.deleteYes, act: () => { removeAgent(id); onPick(null); } }} />}
      </PageHead>
      <div className="cp-sheet__scroll">
        <div className="cp-sheet">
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
          <Group title={words.missions} count={missions.length || undefined}>
            {missions.length ? missions.map((team) => (
              <Row key={team.id} id={`agent-mission-${team.id}`} title={team.name} hint={team.note || undefined}>
                <button type="button" className="cp-button" onClick={() => onMission(team.id)}>{t.recap.open}</button>
              </Row>
            )) : <EmptyState icon={<PipelineIcon />} title={t.common.empty.missions.title} text={t.common.empty.missions.text} />}
          </Group>
        </div>
      </div>
    </>
  );
}
