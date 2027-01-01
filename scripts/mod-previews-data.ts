// What the pictures of the catalogue show: made-up work, in both languages. The day is always the same one.

export const NOW = Date.UTC(2026, 11, 23, 11, 0);
export type Language = 'fr' | 'en';

const MINUTE = 60_000, HOUR = 60 * MINUTE;
const ago = (span: number) => NOW - span;

/** What one of them answers: the data Snowkite gives a page, what its service says, and what it saved. */
export interface Answers { data?: Record<string, unknown>; calls?: Record<string, unknown>; store?: Record<string, unknown> }
export interface Shot {
  /** how wide the page is */
  width: number;
  /** how much of that width fills the picture */
  seen?: number;
  /** what the picture starts at, and how far over it */
  from: string;
  over?: number;
  /** pressed first: a list rather than a board */
  list?: boolean;
  answers: (say: (fr: string, en: string) => string) => Answers;
}

const connection = { connected: true, through: 'account', at: '1' };

function work(repo: string, number: number, title: string, author: string, updatedAt: number, added: number, removed: number, more: object) {
  return {
    kind: 'pull', url: `https://example.com/${repo}/${number}`, repo: `acme/${repo}`, number, title, author, avatar: null, body: '', labels: [], updatedAt, createdAt: updatedAt, added, removed,
    files: 4, comments: 0, threads: 0, checks: 'none', review: 'none', state: 'open', conflicts: false, branch: '', base: 'main', folder: '/work', assigned: false, ...more,
  };
}

const STATES = { todo: ['À faire', 'To do', 'todo'], doing: ['En cours', 'In progress', 'doing'], review: ['En revue', 'In review', 'doing'] } as const;
const tickets = (say: (fr: string, en: string) => string, all: [string, string, keyof typeof STATES, string, string, number, string][]) => ({
  more: false,
  tickets: all.map(([key, title, state, level, label, points, person], order) => {
    const [fr, en, category] = STATES[state];
    return {
      id: key, key, title, url: '', status: { id: state, name: say(fr, en), category, order: Object.keys(STATES).indexOf(state) }, priority: { id: level, name: level, level },
      person: { id: person, name: person, me: false }, labels: [{ id: label, name: label }], points, pointLabel: null, kind: null, order,
    };
  }),
});

function issue(id: number, type: string, message: string, project: string, place: string, level: string, span: number, days: number[], person: string | null) {
  return {
    id: String(id), shortId: `SHOP-${id}`, type, message, project: { id: project, slug: project }, place, level, status: 'open', lastSeen: ago(span), firstSeen: ago(20 * 24 * HOUR), count: 0, users: 0,
    days: days.map((count, at) => ({ at: ago((days.length - 1 - at) * 24 * HOUR), count })), assignee: person && { key: person, name: person },
  };
}

const SPENT = [6, 9, 3, 1.4, 10, 13, 11, 15, 7.5, 2.1, 0, 13.4, 16, 10.8, 13, 18.4, 4.6, 0, 15.2, 20, 14, 17.6, 21.4, 6.8, 3.2, 19, 22.8, 16.4, 24.1, 11.6];
const TURNS = 3118;

export const SHOTS: Record<string, Shot> = {
  github: {
    width: 747, from: '#board',
    answers: (say) => ({
      data: { connection, sessions: [] },
      calls: {
        work: {
          failed: [],
          items: [
            work('shop', 485, say('Appliquer un code promo au panier', 'Apply a promo code to the cart'), 'Ana', ago(12 * MINUTE), 204, 41, { lists: ['mine'], checks: 'failure' }),
            work('api', 1198, say('Export des commandes en CSV', 'Export the orders as CSV'), 'Ana', ago(5 * HOUR), 88, 12, { lists: ['mine'], threads: 2 }),
            work('mobile', 88, say('Notifications de suivi de colis', 'Parcel tracking notifications'), 'Ana', ago(9 * HOUR), 430, 60, { lists: ['mine'], state: 'draft' }),
            work('shop', 479, say('Images du catalogue en AVIF', 'Catalogue pictures in AVIF'), 'Ana', ago(26 * HOUR), 35, 30, { lists: ['mine'] }),
            work('shop', 471, say('Panier partagé', 'Shared cart'), 'Ana', ago(28 * HOUR), 12, 4, { lists: ['mine'], review: 'approved', checks: 'success' }),
          ],
        },
      },
    }),
  },
  gitlab: {
    width: 747, from: '#board',
    answers: (say) => ({
      data: { connection, sessions: [] },
      calls: {
        work: {
          failed: [],
          items: [
            work('shop', 482, say('Recalcule la TVA quand le pays change', 'Compute VAT again when the country changes'), 'Léo', ago(24 * MINUTE), 148, 36, { lists: ['review'], checks: 'success' }),
            work('mobile', 91, say('Écran de paiement en mode sombre', 'Payment screen in dark mode'), 'Tom', ago(3 * HOUR), 312, 120, { lists: ['review'], checks: 'pending' }),
            work('api', 1204, say('Limite les essais de connexion par adresse', 'Limit sign-in attempts per address'), 'Nina', ago(22 * HOUR), 64, 8, { lists: ['review'], review: 'changes_requested' }),
            work('shop', 477, say('Regroupe les emails de livraison dans un seul envoi quand la commande part en plusieurs colis le même jour', 'Group the delivery emails in one message when the order leaves in several parcels on the same day'), 'Sam', ago(50 * HOUR), 520, 210, { lists: ['review'], conflicts: true }),
            work('shop', 470, say('Tri par note', 'Sort by rating'), 'Sam', ago(52 * HOUR), 20, 10, { lists: ['review'], review: 'approved', checks: 'success' }),
          ],
        },
      },
    }),
  },
  jira: {
    width: 645, from: '#board',
    answers: (say) => ({
      data: { connection },
      calls: {
        tickets: tickets(say, [
          ['SHOP-214', say('Appliquer un code promo au panier', 'Apply a promo code to the cart'), 'todo', 'high', say('Paiement', 'Payment'), 5, 'Léa Martin'],
          ['SHOP-219', say('Trier les produits par note', 'Sort products by rating'), 'todo', 'low', say('Catalogue', 'Catalog'), 2, 'Tom Bernard'],
          ['SHOP-211', say('Le total oublie les frais de port', 'The total forgets shipping'), 'doing', 'urgent', say('Paiement', 'Payment'), 3, 'Léa Martin'],
          ['SHOP-207', say('Suivi de livraison dans le compte', 'Delivery tracking in the account'), 'doing', 'normal', say('Compte', 'Account'), 8, 'Inès Robert'],
          ['SHOP-198', say('Emails de commande en anglais', 'Order emails in English'), 'review', 'normal', 'Emails', 3, 'Tom Bernard'],
        ]),
      },
    }),
  },
  linear: {
    width: 480, from: '#groups', over: 8, list: true,
    answers: (say) => ({
      data: { connection },
      calls: {
        tickets: tickets(say, [
          ['APP-88', say('Widget des tâches du jour', 'Widget for today’s tasks'), 'todo', 'high', 'Mobile', 5, 'Léa Martin'],
          ['APP-93', say('Partager une note par lien', 'Share a note by link'), 'todo', 'normal', 'Web', 5, 'Inès Robert'],
          ['APP-96', say('Raccourcis clavier', 'Keyboard shortcuts'), 'todo', 'low', 'Web', 2, 'Tom Bernard'],
          ['APP-85', say('Synchronisation hors ligne', 'Offline sync'), 'doing', 'urgent', 'Mobile', 8, 'Léa Martin'],
          ['APP-81', say('Reprendre un import coupé', 'Resume an interrupted import'), 'doing', 'high', 'API', 3, 'Tom Bernard'],
        ]),
      },
    }),
  },
  kanban: {
    width: 800, from: 'os-board',
    answers: (say) => {
      const task = (id: string, column: string, title: string, tags: string[], due: string, done: number, steps: number, priority = 'normal') => ({
        id, column, title, tags, due, priority, text: '', subtasks: Array.from({ length: steps }, (_, at) => ({ id: `s${at}`, title: 's', done: at < done })),
      });
      const [product, technical] = [say('Produit', 'Product'), say('Technique', 'Technical')];
      return {
        store: {
          tasks: [
            task('1', 'todo', say('Préparer la page de tarifs', 'Prepare the pricing page'), [product], '2026-12-26', 1, 3, 'high'),
            task('2', 'todo', say('Choisir les captures du site', 'Pick the website screenshots'), ['Design'], '2026-12-29', 0, 0),
            task('3', 'doing', say('Accélérer l’ouverture de l’app', 'Make the app open faster'), [technical], '', 2, 4, 'urgent'),
            task('4', 'doing', say('Refaire l’écran d’accueil', 'Redo the home screen'), ['Design', product], '2026-12-24', 3, 5),
            task('5', 'review', say('Email de bienvenue', 'Welcome email'), [product], '', 0, 0),
            task('6', 'done', say('Nouveau logo', 'New logo'), ['Design'], '', 0, 0),
          ],
        },
      };
    },
  },
  costs: {
    width: 552, seen: 552, from: 'os-stats', over: 10,
    answers: () => ({
      data: {
        sessions: [], quota: { fiveHour: 0.62, resetsAt: Date.UTC(2026, 11, 23, 14, 16), windows: [] },
        costs: { scanning: false, today: SPENT.at(-1), days: SPENT.map((usd) => ({ day: '', usd, turns: TURNS / SPENT.length })), models: [], projects: [] },
      },
    }),
  },
  sentry: {
    width: 480, from: '#list', over: 8,
    answers: () => ({
      data: { connection },
      calls: {
        setup: { organization: 'acme', organizations: ['acme'], environments: [], projects: [], me: null, writes: true },
        figures: { fresh: null, mine: null, received: null },
        members: [], notes: [],
        issues: [
          issue(1, 'TypeError', "Cannot read properties of undefined (reading 'total')", 'web', 'InvoiceSummary', 'error', 12 * MINUTE, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 12, 360], null),
          issue(2, 'TimeoutError', 'Payment provider did not answer in 30 s', 'api', 'POST /checkout', 'error', 42 * MINUTE, [3, 2, 3, 3, 3, 3, 4, 3, 3, 5, 7, 8, 9, 14], 'Léa Martin'),
          issue(3, 'ChunkLoadError', 'Loading chunk 214 failed', 'web', 'router', 'warning', 3 * HOUR, [1, 1, 0, 5, 1, 0, 0, 6, 1, 1, 0, 1, 1, 4], 'Inès Robert'),
          issue(4, 'UniqueViolation', 'duplicate key value violates "users_email"', 'api', 'POST /signup', 'warning', 2 * HOUR, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 3, 5], null),
          issue(5, 'PermissionDenied', 'Camera access was not granted', 'mobile', 'AvatarPicker', 'warning', 5 * HOUR, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 1, 1], 'Léa Martin'),
        ],
      },
    }),
  },
};
