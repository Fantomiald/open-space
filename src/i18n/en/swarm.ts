import { type Dictionary, plural } from '../index.ts';

export const swarm: Dictionary['swarm'] = {
  title: 'Swarm',
  label: 'Your agents, live',
  atWork: (count) => (count === 1 ? 'agent at work' : 'agents at work'),
  held: (pipelines, sessions) => `${plural(pipelines, 'pipeline', 'pipelines')}, ${plural(sessions, 'session', 'sessions')}`,
  waiting: (count) => `${count} waiting for you`,
  asks: 'Waiting for you',
  failed: 'Stopped on an error',
  sentBack: 'Sent back',
  done: 'Done',
  resting: (count) => `${count} at rest`,
  atRest: 'At rest',
  whole: 'See everything',
  hideNames: 'Hide names',
  showNames: 'Show names',
  talk: 'Pipeline conversation',
  launch: 'Launch a pipeline',
  start: 'Start something new',
  openSession: 'Open in Sessions',
  emptyTitle: 'No agents yet',
  emptyText: 'Press a “+”: a session at the top, a pipeline on either side.',
};
