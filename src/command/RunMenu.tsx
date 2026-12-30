import { useState } from 'react';
import type { TeamRun } from '../../shared/teams.ts';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { runState } from '../state/teams.ts';
import { PencilIcon, PipelineIcon, PlayIcon, PowerIcon, RestIcon, StopIcon } from './Icons.tsx';
import { Modal } from './Modal.tsx';
import { useCan } from './useCan.ts';

export function useSwitchOffRun(onOff: (run: TeamRun) => void) {
  const [asked, setAsked] = useState<TeamRun | null>(null);
  const close = () => setAsked(null);
  const words = t.teams.salon, detail = t.session.detail;
  const confirm = (run: TeamRun) => {
    if (!useSessions.getState().send({ t: 'forgetTeamRun', runId: run.id })) return;
    close();
    onOff(run);
  };
  return {
    switchOff: setAsked,
    dialog: asked && (
      <Modal look="question" title={words.switchOffQuestion(asked.teamName || t.teams.list.lead)} onClose={close}>
        <p className="cp-muted">{words.switchOffText}</p>
        <div className="cp-form__actions">
          <button type="button" className="cp-button" onClick={close}>{detail.cancel}</button>
          <button type="button" className="cp-button" data-variant="destroy" data-autofocus onClick={() => confirm(asked)}>{detail.switchOff}</button>
        </div>
      </Modal>
    ),
  };
}

export function RunClosingItems({ run, close, onOff, onSwitchOff }: { run: TeamRun; close: () => void; onOff: (run: TeamRun) => void; onSwitchOff: (run: TeamRun) => void }) {
  const known = useSessions((s) => s.teams.teams.some((team) => team.id === run.teamId));
  const stops = useCan('stopTeamRun'), forgets = useCan('forgetTeamRun');
  const { openTeams, send } = useSessions.getState();
  const words = t.teams.salon, detail = t.session.detail;
  const pick = (action: () => void) => () => { close(); action(); };
  return (
    <>
      {known && <button type="button" role="menuitem" onClick={pick(() => openTeams(true, run.teamId))}><PipelineIcon />{words.editFlow}</button>}
      {!run.ended && stops && <button type="button" role="menuitem" title={words.restTitle} onClick={pick(() => { if (send({ t: 'stopTeamRun', runId: run.id })) onOff(run); })}><RestIcon />{detail.rest}</button>}
      {forgets && <button type="button" role="menuitem" data-variant="danger" onClick={pick(() => onSwitchOff(run))}><PowerIcon />{detail.switchOff}</button>}
    </>
  );
}

export function RunMenuItems({ run, close, onRename, onOff, onSwitchOff }: { run: TeamRun; close: () => void; onRename: () => void; onOff: (run: TeamRun) => void; onSwitchOff: (run: TeamRun) => void }) {
  const resting = useSessions((s) => runState(run, s.sessions, s.seen) === 'resting');
  const renames = useCan('renameTeamRun'), halts = useCan('haltTeamRun');
  const { haltTeamRun, continueTeamRun } = useSessions.getState();
  const words = t.teams.run;
  const pick = (action: () => void) => () => { close(); action(); };
  return (
    <>
      <hr className="cp-list__menu-line" />
      {renames && <button type="button" role="menuitem" onClick={pick(onRename)}><PencilIcon />{t.session.detail.rename}</button>}
      {!run.ended && !resting && halts && (run.halted
        ? <button type="button" role="menuitem" onClick={pick(() => continueTeamRun(run.id))}><PlayIcon />{words.continue}</button>
        : <button type="button" role="menuitem" title={words.stopHint} onClick={pick(() => haltTeamRun(run.id))}><StopIcon />{words.stop}</button>)}
      <RunClosingItems run={run} close={close} onOff={onOff} onSwitchOff={onSwitchOff} />
    </>
  );
}
