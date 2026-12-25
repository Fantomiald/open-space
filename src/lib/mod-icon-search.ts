// The names of the pictures a mod may wear, how a search finds them and how the arrows go from one to the other
// (src/command/ModIconPicker.tsx). Pure.
import type { Language } from '../../shared/i18n.ts';
import { MOD_ICONS, type ModIcon } from '../../shared/mods.ts';
import { knownLogo, TOOL_LOGOS } from '../../shared/tool-logos.ts';
import { asciiWords } from '../../shared/worktrees.ts';

/** In each language, the icon's label, then the other words that find it. Both languages are searched, whichever is shown. */
const ICON_WORDS: Record<ModIcon, Record<Language, string>> = {
  puzzle: { fr: 'Puzzle, pièce, module, extension', en: 'Puzzle, piece, module, plugin, addon' },
  chart: { fr: 'Courbe, graphique, statistiques, évolution', en: 'Line chart, graph, stats, analytics' },
  bars: { fr: 'Histogramme, barres, graphique, statistiques', en: 'Bar chart, graph, stats, analytics' },
  coins: { fr: 'Pièces, argent, monnaie, revenus, finances', en: 'Coins, money, cash, revenue, finance' },
  timer: { fr: 'Minuteur, chronomètre, durée, temps', en: 'Timer, stopwatch, duration, time' },
  list: { fr: 'Liste, énumération', en: 'List, items' },
  bell: { fr: 'Cloche, notification, rappel', en: 'Bell, notification, reminder' },
  calendar: { fr: 'Calendrier, agenda, date, planning, rendez-vous', en: 'Calendar, agenda, date, schedule, appointment, event' },
  star: { fr: 'Étoile, favori, note, avis', en: 'Star, favorite, favourite, rating, review' },
  heart: { fr: 'Cœur, coeur, amour, santé, favori', en: 'Heart, love, health, like, favorite' },
  bolt: { fr: 'Éclair, rapide, énergie, électricité, automatisation', en: 'Lightning bolt, zap, fast, energy, power, automation' },
  globe: { fr: 'Globe, monde, site web, internet, langue', en: 'Globe, world, website, internet, language' },
  note: { fr: 'Carnet, note, bloc-notes, écrire', en: 'Notebook, note, notepad, write' },
  terminal: { fr: 'Terminal, console, commande, shell', en: 'Terminal, console, command, shell' },
  trophy: { fr: 'Trophée, victoire, récompense, classement', en: 'Trophy, win, award, ranking, leaderboard' },
  shield: { fr: 'Bouclier, sécurité, protection', en: 'Shield, security, protection' },
  message: { fr: 'Message, bulle, discussion, conversation, commentaire', en: 'Message, bubble, chat, conversation, comment' },
  hourglass: { fr: 'Sablier, attente, temps', en: 'Hourglass, waiting, pending, time' },
  'pull-request': { fr: 'Pull request, PR, merge request, git, revue de code', en: 'Pull request, PR, merge request, git, code review' },
  branch: { fr: 'Branche, git, version', en: 'Branch, git, version' },
  merge: { fr: 'Merge, fusion, git', en: 'Merge, git' },
  commit: { fr: 'Commit, git, historique', en: 'Commit, git, history' },
  code: { fr: 'Code, développement, programmation, balise', en: 'Code, development, programming, developer' },
  bug: { fr: 'Bug, erreur, insecte, débogage', en: 'Bug, error, insect, debug, issue' },
  test: { fr: 'Fiole, test, laboratoire, expérience, science', en: 'Flask, test, laboratory, experiment, science' },
  robot: { fr: 'Robot, agent, IA, bot, assistant', en: 'Robot, agent, AI, bot, assistant' },
  workflow: { fr: 'Workflow, flux, processus, automatisation, pipeline', en: 'Workflow, flow, process, automation, pipeline' },
  webhook: { fr: 'Webhook, API, intégration', en: 'Webhook, API, integration' },
  server: { fr: 'Serveur, hébergement, infrastructure', en: 'Server, hosting, infrastructure' },
  database: { fr: 'Base de données, BDD, données, SQL, stockage', en: 'Database, DB, data, SQL, storage' },
  cloud: { fr: 'Nuage, cloud, météo, hébergement', en: 'Cloud, weather, hosting' },
  cpu: { fr: 'Processeur, puce, CPU, performance', en: 'Processor, chip, CPU, performance' },
  package: { fr: 'Colis, paquet, livraison, stock, dépendance', en: 'Package, parcel, delivery, stock, dependency' },
  rocket: { fr: 'Fusée, lancement, déploiement, mise en ligne', en: 'Rocket, launch, deploy, release' },
  plug: { fr: 'Prise, connexion, branchement, électricité', en: 'Plug, connection, power, electricity' },
  key: { fr: 'Clé, clef, accès, mot de passe', en: 'Key, access, password, secret' },
  lock: { fr: 'Cadenas, verrou, sécurité, privé', en: 'Lock, padlock, security, private' },
  wrench: { fr: 'Clé à molette, outil, réglages, paramètres, maintenance', en: 'Wrench, tool, settings, preferences, maintenance, repair' },
  activity: { fr: 'Activité, pouls, surveillance, monitoring', en: 'Activity, pulse, monitoring, health' },
  gauge: { fr: 'Jauge, compteur, vitesse, performance', en: 'Gauge, meter, speed, performance' },
  trend: { fr: 'Tendance, hausse, croissance, progression, bourse', en: 'Trend, growth, increase, progress, stocks' },
  pie: { fr: 'Camembert, graphique, répartition, statistiques', en: 'Pie chart, graph, share, stats' },
  target: { fr: 'Cible, objectif, but', en: 'Target, goal, objective' },
  table: { fr: 'Tableau, tableur, grille, cellules', en: 'Table, spreadsheet, grid, cells' },
  layers: { fr: 'Calques, couches, pile, superposition', en: 'Layers, stack, levels' },
  board: { fr: 'Kanban, tableau, colonnes, projet', en: 'Kanban, board, columns, project' },
  dashboard: { fr: 'Tableau de bord, dashboard, vue d’ensemble', en: 'Dashboard, overview, layout' },
  search: { fr: 'Loupe, recherche, chercher, trouver', en: 'Magnifier, search, find' },
  eye: { fr: 'Œil, oeil, vue, voir, surveillance', en: 'Eye, view, watch, visible' },
  alert: { fr: 'Alerte, attention, avertissement, danger, incident', en: 'Alert, warning, danger, incident' },
  inbox: { fr: 'Boîte de réception, courrier, mail', en: 'Inbox, incoming, email' },
  mail: { fr: 'E-mail, courriel, courrier, lettre, enveloppe', en: 'Email, mail, letter, envelope' },
  send: { fr: 'Envoyer, avion en papier, envoi, newsletter', en: 'Send, paper plane, newsletter' },
  tasks: { fr: 'Tâches, à faire, cases à cocher, liste', en: 'Tasks, to do, checklist, checkbox, list' },
  ticket: { fr: 'Ticket, billet, place, support, événement', en: 'Ticket, support, event, admission' },
  flag: { fr: 'Drapeau, signaler, étape, jalon', en: 'Flag, report, milestone' },
  pin: { fr: 'Punaise, épingle, épingler', en: 'Pin, pushpin, pinned' },
  tag: { fr: 'Étiquette, tag, prix, catégorie', en: 'Tag, label, price, category' },
  bookmark: { fr: 'Marque-page, signet, favori, enregistrer', en: 'Bookmark, favorite, saved' },
  clock: { fr: 'Horloge, heure, temps, montre', en: 'Clock, hour, time, watch' },
  alarm: { fr: 'Réveil, alarme, rappel', en: 'Alarm clock, wake up, reminder' },
  folder: { fr: 'Dossier, répertoire, classeur', en: 'Folder, directory' },
  file: { fr: 'Fichier, document, page, contrat', en: 'File, document, page, contract' },
  book: { fr: 'Livre, lecture, documentation, manuel', en: 'Book, reading, documentation, manual' },
  link: { fr: 'Lien, URL, chaîne, adresse', en: 'Link, URL, chain, address' },
  briefcase: { fr: 'Mallette, travail, emploi, entreprise, métier', en: 'Briefcase, work, job, business' },
  building: { fr: 'Immeuble, entreprise, bureau, société, bâtiment', en: 'Building, company, office' },
  user: { fr: 'Personne, utilisateur, profil, compte, client', en: 'Person, user, profile, account, customer' },
  users: { fr: 'Groupe, équipe, utilisateurs, personnes, clients', en: 'Group, team, users, people, customers' },
  bulb: { fr: 'Ampoule, idée, lumière, astuce', en: 'Light bulb, idea, lamp, tip' },
  brain: { fr: 'Cerveau, IA, intelligence, réflexion, mémoire', en: 'Brain, AI, intelligence, thinking, memory' },
  sparkles: { fr: 'Étincelles, IA, magie, nouveau', en: 'Sparkles, AI, magic, new' },
  palette: { fr: 'Palette, couleurs, design, peinture, art', en: 'Palette, colors, colours, design, paint, art' },
  image: { fr: 'Image, photo, illustration, galerie', en: 'Image, picture, photo, gallery' },
  camera: { fr: 'Appareil photo, capture, photographie', en: 'Camera, photo, screenshot, photography' },
  video: { fr: 'Vidéo, caméra, film, visio, réunion', en: 'Video, film, movie, meeting, call' },
  music: { fr: 'Musique, chanson, son, audio', en: 'Music, song, sound, audio' },
  headphones: { fr: 'Casque, écouteurs, podcast, audio, support', en: 'Headphones, headset, podcast, audio, support' },
  mic: { fr: 'Micro, voix, enregistrement, dictée', en: 'Microphone, voice, recording, dictation' },
  game: { fr: 'Manette, jeu vidéo, console, gaming', en: 'Gamepad, video game, controller, gaming' },
  phone: { fr: 'Téléphone, mobile, smartphone, application', en: 'Phone, mobile, smartphone, app' },
  monitor: { fr: 'Écran, ordinateur, bureau, moniteur', en: 'Monitor, screen, computer, desktop, display' },
  card: { fr: 'Carte bancaire, paiement, CB, abonnement', en: 'Credit card, payment, subscription, billing' },
  wallet: { fr: 'Portefeuille, argent, budget, dépenses', en: 'Wallet, money, budget, expenses' },
  receipt: { fr: 'Reçu, facture, ticket de caisse, facturation, note de frais', en: 'Receipt, invoice, bill, billing, expense' },
  cart: { fr: 'Panier, chariot, courses, achats, commande, e-commerce', en: 'Shopping cart, basket, purchase, order, e-commerce' },
  store: { fr: 'Boutique, magasin, commerce, vente', en: 'Store, shop, retail, sales' },
  gift: { fr: 'Cadeau, anniversaire, surprise, offre', en: 'Gift, present, birthday, offer' },
  home: { fr: 'Maison, accueil, logement, domotique', en: 'Home, house, housing, smart home' },
  sun: { fr: 'Soleil, météo, jour, été, clair', en: 'Sun, weather, day, summer, light' },
  moon: { fr: 'Lune, nuit, sommeil, sombre', en: 'Moon, night, sleep, dark' },
  fire: { fr: 'Flamme, feu, série, tendance, calories', en: 'Flame, fire, streak, hot, calories' },
  leaf: { fr: 'Feuille, nature, plante, écologie, jardin', en: 'Leaf, nature, plant, ecology, garden' },
  paw: { fr: 'Patte, animal, chien, chat, vétérinaire', en: 'Paw, animal, pet, dog, cat, vet' },
  coffee: { fr: 'Café, tasse, pause, thé, boisson', en: 'Coffee, cup, break, tea, drink' },
  food: { fr: 'Couverts, repas, restaurant, cuisine, recette, nourriture', en: 'Cutlery, food, meal, restaurant, kitchen, recipe' },
  fitness: { fr: 'Muscle, sport, musculation, fitness, entraînement, gym', en: 'Muscle, fitness, sport, workout, training, gym' },
  school: { fr: 'Diplôme, école, études, formation, université', en: 'Graduation cap, school, education, course, university, learning' },
  car: { fr: 'Voiture, auto, véhicule, trajet, transport', en: 'Car, vehicle, drive, transport' },
  plane: { fr: 'Avion, voyage, vol, vacances, aéroport', en: 'Plane, travel, flight, holiday, vacation, airport' },
  map: { fr: 'Plan, carte, itinéraire, lieu', en: 'Map, route, location, place' },
  compass: { fr: 'Boussole, direction, exploration, navigation', en: 'Compass, direction, explore, navigation' },
};

/** How the logos' makers write their names, where a capital letter is not enough. */
const LOGO_LABELS: Readonly<Record<string, string>> = {
  circleci: 'CircleCI', clickup: 'ClickUp', github: 'GitHub', gitlab: 'GitLab', googleanalytics: 'Google Analytics', googlecalendar: 'Google Calendar',
  googlechrome: 'Google Chrome', googledrive: 'Google Drive', googletagmanager: 'Google Tag Manager', growthbook: 'GrowthBook', hubspot: 'HubSpot',
  huggingface: 'Hugging Face', mongodb: 'MongoDB', mysql: 'MySQL', n8n: 'n8n', paypal: 'PayPal', postgresql: 'PostgreSQL', posthog: 'PostHog',
  revenuecat: 'RevenueCat', scrapegraph: 'ScrapeGraph', sonarqube: 'SonarQube', wordpress: 'WordPress',
  '1password': '1Password', admob: 'Google AdMob', apollographql: 'Apollo GraphQL', appstore: 'App Store', arxiv: 'arXiv', aws: 'AWS',
  azure: 'Microsoft Azure', betterstack: 'Better Stack', bigquery: 'Google BigQuery', browserstack: 'BrowserStack', cal: 'Cal.com', clickhouse: 'ClickHouse',
  cockroachdb: 'Cockroach Labs', dbt: 'dbt', deepl: 'DeepL', deepseek: 'DeepSeek', digitalocean: 'DigitalOcean', docusign: 'DocuSign',
  duckdb: 'DuckDB', duckduckgo: 'DuckDuckGo', elevenlabs: 'ElevenLabs', fal: 'fal', fly: 'Fly.io', gemini: 'Google Gemini',
  gitbook: 'GitBook', godot: 'Godot Engine', googleads: 'Google Ads', googlecloud: 'Google Cloud', googledocs: 'Google Docs', googlemaps: 'Google Maps',
  googlemeet: 'Google Meet', googleplay: 'Google Play', googlesearchconsole: 'Google Search Console', googlesheets: 'Google Sheets', googleslides: 'Google Slides', googletasks: 'Google Tasks',
  homeassistant: 'Home Assistant', ifttt: 'IFTTT', jetbrains: 'JetBrains', jfrog: 'JFrog', jina: 'Jina AI', kafka: 'Apache Kafka',
  langchain: 'LangChain', launchdarkly: 'LaunchDarkly', lemonsqueezy: 'Lemon Squeezy', linkedin: 'LinkedIn', mailchimp: 'MailChimp', mariadb: 'MariaDB',
  mistral: 'Mistral AI', monday: 'monday.com', newrelic: 'New Relic', nextjs: 'Next.js', npm: 'npm', onedrive: 'Microsoft OneDrive',
  openai: 'OpenAI', openrouter: 'OpenRouter', openstreetmap: 'OpenStreetMap', opentelemetry: 'OpenTelemetry', outlook: 'Microsoft Outlook', pagerduty: 'PagerDuty',
  payload: 'Payload CMS', planetscale: 'PlanetScale', plausible: 'Plausible Analytics', powerbi: 'Power BI', prestashop: 'PrestaShop', quickbooks: 'QuickBooks',
  rabbitmq: 'RabbitMQ', readthedocs: 'Read the Docs', sendgrid: 'SendGrid', shadcn: 'shadcn/ui', sharepoint: 'Microsoft SharePoint', sqlite: 'SQLite',
  surveymonkey: 'SurveyMonkey', tailwindcss: 'Tailwind CSS', teams: 'Microsoft Teams', tiktok: 'TikTok', unrealengine: 'Unreal Engine', whatsapp: 'WhatsApp',
  woocommerce: 'WooCommerce', workos: 'WorkOS', youtube: 'YouTube',
};
const LOGO_NAMES = Object.keys(TOOL_LOGOS).sort();

const terms = (words: string) => words.split(',').map((term) => term.trim());

/** What a search may start with to find the term: it from each of its words on, without spaces ("pullrequest", "request"). */
const startsOf = (term: string) => asciiWords(term).map((_, at, words) => words.slice(at).join(''));

const ICON_STARTS = MOD_ICONS.map((name) => ({ name, starts: [name, ...terms(ICON_WORDS[name].fr), ...terms(ICON_WORDS[name].en)].flatMap(startsOf) }));

export const iconLabel = (name: ModIcon, language: Language) => terms(ICON_WORDS[name][language])[0];

export const logoLabel = (name: string) => LOGO_LABELS[name] ?? `${name[0].toUpperCase()}${name.slice(1)}`;

/** The icons with a word that starts as the search does, its final "s" aside; all of them for an empty one. */
export function iconsNamed(search: string): ModIcon[] {
  if (!search.trim()) return [...MOD_ICONS];
  const asked = asciiWords(search).join('').replace(/(?<=...)s$/, '');
  return asked ? ICON_STARTS.filter(({ starts }) => starts.some((start) => start.startsWith(asked))).map(({ name }) => name) : [];
}

/** The logos whose name holds the search, or that it names otherwise ("jira" for Atlassian); all of them for an empty one. */
export function logosNamed(search: string): string[] {
  if (!search.trim()) return LOGO_NAMES;
  const asked = asciiWords(search).join('');
  const known = knownLogo(search);
  return asked ? LOGO_NAMES.filter((name) => name.includes(asked) || name === known) : [];
}

export interface Cell { left: number; top: number }

/** The cell a key goes to from the one at `at`, by where they are drawn; null for a key that does not move. */
export function cellReached(key: string, at: number, cells: readonly Cell[]): number | null {
  if (key === 'Home') return 0;
  if (key === 'End') return cells.length - 1;
  if (key === 'ArrowRight') return (at + 1) % cells.length;
  if (key === 'ArrowLeft') return (at - 1 + cells.length) % cells.length;
  if (key !== 'ArrowDown' && key !== 'ArrowUp') return null;
  const { left, top } = cells[at];
  const away = (cell: Cell) => (key === 'ArrowDown' ? cell.top - top : top - cell.top);
  const beyond = cells.filter((cell) => away(cell) > 0);
  if (!beyond.length) return at;
  const row = Math.min(...beyond.map(away));
  const aside = (cell: Cell) => Math.abs(cell.left - left);
  return cells.indexOf(beyond.filter((cell) => away(cell) === row).reduce((nearest, cell) => (aside(cell) < aside(nearest) ? cell : nearest)));
}
