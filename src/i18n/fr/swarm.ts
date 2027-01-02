import { plural } from '../index.ts';

/** The Swarm page, drawn by the native window alone. */
export const swarm = {
  title: 'Swarm',
  label: 'Tes agents en direct',
  atWork: (count: number): string => (count === 1 ? 'agent au travail' : 'agents au travail'),
  held: (pipelines: number, sessions: number) => `${plural(pipelines, 'pipeline', 'pipelines')}, ${plural(sessions, 'session', 'sessions')}`,
  waiting: (count: number) => `${count} en attente de toi`,
  asks: 'En attente de toi',
  failed: 'Arrêté sur une erreur',
  sentBack: 'Renvoyé',
  done: 'Terminé',
  resting: (count: number) => `${count} au repos`,
  atRest: 'Au repos',
  whole: 'Tout voir',
  hideNames: 'Masquer les noms',
  showNames: 'Afficher les noms',
  talk: 'Conversation du pipeline',
  launch: 'Lancer un pipeline',
  start: 'Lancer quelque chose',
  openSession: 'Ouvrir dans Sessions',
  emptyTitle: 'Aucun agent pour l’instant',
  emptyText: 'Clique sur un « + »: une session en haut, un pipeline sur les côtés.',
};
