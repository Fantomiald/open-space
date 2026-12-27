//! The pictures and the logos a mod may wear, how a search finds them and how the arrows go from one to the other
//! (`src/lib/mod-icon-search.ts`).

use std::sync::LazyLock;

use rune::Key;
use snowkite_core::rules::js;
use snowkite_core::rules::worktrees::ascii_words;

use super::tools::{known_logo, names};

/// Each picture by its name in `shared/mods.ts`, in its order; in French then in English, its label, then the other
/// words that find it. Both languages are searched, whichever is shown.
const WORDS: [(&str, &str, &str); 102] = [
    ("puzzle", "Puzzle, pièce, module, extension", "Puzzle, piece, module, plugin, addon"),
    ("chart", "Courbe, graphique, statistiques, évolution", "Line chart, graph, stats, analytics"),
    ("bars", "Histogramme, barres, graphique, statistiques", "Bar chart, graph, stats, analytics"),
    ("coins", "Pièces, argent, monnaie, revenus, finances", "Coins, money, cash, revenue, finance"),
    ("timer", "Minuteur, chronomètre, durée, temps", "Timer, stopwatch, duration, time"),
    ("list", "Liste, énumération", "List, items"),
    ("bell", "Cloche, notification, rappel", "Bell, notification, reminder"),
    ("calendar", "Calendrier, agenda, date, planning, rendez-vous", "Calendar, agenda, date, schedule, appointment, event"),
    ("star", "Étoile, favori, note, avis", "Star, favorite, favourite, rating, review"),
    ("heart", "Cœur, coeur, amour, santé, favori", "Heart, love, health, like, favorite"),
    ("bolt", "Éclair, rapide, énergie, électricité, automatisation", "Lightning bolt, zap, fast, energy, power, automation"),
    ("globe", "Globe, monde, site web, internet, langue", "Globe, world, website, internet, language"),
    ("note", "Carnet, note, bloc-notes, écrire", "Notebook, note, notepad, write"),
    ("terminal", "Terminal, console, commande, shell", "Terminal, console, command, shell"),
    ("trophy", "Trophée, victoire, récompense, classement", "Trophy, win, award, ranking, leaderboard"),
    ("shield", "Bouclier, sécurité, protection", "Shield, security, protection"),
    ("message", "Message, bulle, discussion, conversation, commentaire", "Message, bubble, chat, conversation, comment"),
    ("hourglass", "Sablier, attente, temps", "Hourglass, waiting, pending, time"),
    ("pull-request", "Pull request, PR, merge request, git, revue de code", "Pull request, PR, merge request, git, code review"),
    ("branch", "Branche, git, version", "Branch, git, version"),
    ("merge", "Merge, fusion, git", "Merge, git"),
    ("commit", "Commit, git, historique", "Commit, git, history"),
    ("code", "Code, développement, programmation, balise", "Code, development, programming, developer"),
    ("bug", "Bug, erreur, insecte, débogage", "Bug, error, insect, debug, issue"),
    ("test", "Fiole, test, laboratoire, expérience, science", "Flask, test, laboratory, experiment, science"),
    ("robot", "Robot, agent, IA, bot, assistant", "Robot, agent, AI, bot, assistant"),
    ("workflow", "Workflow, flux, processus, automatisation, pipeline", "Workflow, flow, process, automation, pipeline"),
    ("webhook", "Webhook, API, intégration", "Webhook, API, integration"),
    ("server", "Serveur, hébergement, infrastructure", "Server, hosting, infrastructure"),
    ("database", "Base de données, BDD, données, SQL, stockage", "Database, DB, data, SQL, storage"),
    ("cloud", "Nuage, cloud, météo, hébergement", "Cloud, weather, hosting"),
    ("cpu", "Processeur, puce, CPU, performance", "Processor, chip, CPU, performance"),
    ("package", "Colis, paquet, livraison, stock, dépendance", "Package, parcel, delivery, stock, dependency"),
    ("rocket", "Fusée, lancement, déploiement, mise en ligne", "Rocket, launch, deploy, release"),
    ("plug", "Prise, connexion, branchement, électricité", "Plug, connection, power, electricity"),
    ("key", "Clé, clef, accès, mot de passe", "Key, access, password, secret"),
    ("lock", "Cadenas, verrou, sécurité, privé", "Lock, padlock, security, private"),
    ("wrench", "Clé à molette, outil, réglages, paramètres, maintenance", "Wrench, tool, settings, preferences, maintenance, repair"),
    ("activity", "Activité, pouls, surveillance, monitoring", "Activity, pulse, monitoring, health"),
    ("gauge", "Jauge, compteur, vitesse, performance", "Gauge, meter, speed, performance"),
    ("trend", "Tendance, hausse, croissance, progression, bourse", "Trend, growth, increase, progress, stocks"),
    ("pie", "Camembert, graphique, répartition, statistiques", "Pie chart, graph, share, stats"),
    ("target", "Cible, objectif, but", "Target, goal, objective"),
    ("table", "Tableau, tableur, grille, cellules", "Table, spreadsheet, grid, cells"),
    ("layers", "Calques, couches, pile, superposition", "Layers, stack, levels"),
    ("board", "Kanban, tableau, colonnes, projet", "Kanban, board, columns, project"),
    ("dashboard", "Tableau de bord, dashboard, vue d’ensemble", "Dashboard, overview, layout"),
    ("search", "Loupe, recherche, chercher, trouver", "Magnifier, search, find"),
    ("eye", "Œil, oeil, vue, voir, surveillance", "Eye, view, watch, visible"),
    ("alert", "Alerte, attention, avertissement, danger, incident", "Alert, warning, danger, incident"),
    ("inbox", "Boîte de réception, courrier, mail", "Inbox, incoming, email"),
    ("mail", "E-mail, courriel, courrier, lettre, enveloppe", "Email, mail, letter, envelope"),
    ("send", "Envoyer, avion en papier, envoi, newsletter", "Send, paper plane, newsletter"),
    ("tasks", "Tâches, à faire, cases à cocher, liste", "Tasks, to do, checklist, checkbox, list"),
    ("ticket", "Ticket, billet, place, support, événement", "Ticket, support, event, admission"),
    ("flag", "Drapeau, signaler, étape, jalon", "Flag, report, milestone"),
    ("pin", "Punaise, épingle, épingler", "Pin, pushpin, pinned"),
    ("tag", "Étiquette, tag, prix, catégorie", "Tag, label, price, category"),
    ("bookmark", "Marque-page, signet, favori, enregistrer", "Bookmark, favorite, saved"),
    ("clock", "Horloge, heure, temps, montre", "Clock, hour, time, watch"),
    ("alarm", "Réveil, alarme, rappel", "Alarm clock, wake up, reminder"),
    ("folder", "Dossier, répertoire, classeur", "Folder, directory"),
    ("file", "Fichier, document, page, contrat", "File, document, page, contract"),
    ("book", "Livre, lecture, documentation, manuel", "Book, reading, documentation, manual"),
    ("link", "Lien, URL, chaîne, adresse", "Link, URL, chain, address"),
    ("briefcase", "Mallette, travail, emploi, entreprise, métier", "Briefcase, work, job, business"),
    ("building", "Immeuble, entreprise, bureau, société, bâtiment", "Building, company, office"),
    ("user", "Personne, utilisateur, profil, compte, client", "Person, user, profile, account, customer"),
    ("users", "Groupe, équipe, utilisateurs, personnes, clients", "Group, team, users, people, customers"),
    ("bulb", "Ampoule, idée, lumière, astuce", "Light bulb, idea, lamp, tip"),
    ("brain", "Cerveau, IA, intelligence, réflexion, mémoire", "Brain, AI, intelligence, thinking, memory"),
    ("sparkles", "Étincelles, IA, magie, nouveau", "Sparkles, AI, magic, new"),
    ("palette", "Palette, couleurs, design, peinture, art", "Palette, colors, colours, design, paint, art"),
    ("image", "Image, photo, illustration, galerie", "Image, picture, photo, gallery"),
    ("camera", "Appareil photo, capture, photographie", "Camera, photo, screenshot, photography"),
    ("video", "Vidéo, caméra, film, visio, réunion", "Video, film, movie, meeting, call"),
    ("music", "Musique, chanson, son, audio", "Music, song, sound, audio"),
    ("headphones", "Casque, écouteurs, podcast, audio, support", "Headphones, headset, podcast, audio, support"),
    ("mic", "Micro, voix, enregistrement, dictée", "Microphone, voice, recording, dictation"),
    ("game", "Manette, jeu vidéo, console, gaming", "Gamepad, video game, controller, gaming"),
    ("phone", "Téléphone, mobile, smartphone, application", "Phone, mobile, smartphone, app"),
    ("monitor", "Écran, ordinateur, bureau, moniteur", "Monitor, screen, computer, desktop, display"),
    ("card", "Carte bancaire, paiement, CB, abonnement", "Credit card, payment, subscription, billing"),
    ("wallet", "Portefeuille, argent, budget, dépenses", "Wallet, money, budget, expenses"),
    ("receipt", "Reçu, facture, ticket de caisse, facturation, note de frais", "Receipt, invoice, bill, billing, expense"),
    ("cart", "Panier, chariot, courses, achats, commande, e-commerce", "Shopping cart, basket, purchase, order, e-commerce"),
    ("store", "Boutique, magasin, commerce, vente", "Store, shop, retail, sales"),
    ("gift", "Cadeau, anniversaire, surprise, offre", "Gift, present, birthday, offer"),
    ("home", "Maison, accueil, logement, domotique", "Home, house, housing, smart home"),
    ("sun", "Soleil, météo, jour, été, clair", "Sun, weather, day, summer, light"),
    ("moon", "Lune, nuit, sommeil, sombre", "Moon, night, sleep, dark"),
    ("fire", "Flamme, feu, série, tendance, calories", "Flame, fire, streak, hot, calories"),
    ("leaf", "Feuille, nature, plante, écologie, jardin", "Leaf, nature, plant, ecology, garden"),
    ("paw", "Patte, animal, chien, chat, vétérinaire", "Paw, animal, pet, dog, cat, vet"),
    ("coffee", "Café, tasse, pause, thé, boisson", "Coffee, cup, break, tea, drink"),
    ("food", "Couverts, repas, restaurant, cuisine, recette, nourriture", "Cutlery, food, meal, restaurant, kitchen, recipe"),
    ("fitness", "Muscle, sport, musculation, fitness, entraînement, gym", "Muscle, fitness, sport, workout, training, gym"),
    ("school", "Diplôme, école, études, formation, université", "Graduation cap, school, education, course, university, learning"),
    ("car", "Voiture, auto, véhicule, trajet, transport", "Car, vehicle, drive, transport"),
    ("plane", "Avion, voyage, vol, vacances, aéroport", "Plane, travel, flight, holiday, vacation, airport"),
    ("map", "Plan, carte, itinéraire, lieu", "Map, route, location, place"),
    ("compass", "Boussole, direction, exploration, navigation", "Compass, direction, explore, navigation"),
];

/// How the logos' makers write their names, where a capital letter is not enough.
fn written(logo: &str) -> Option<&'static str> {
    Some(match logo {
        "circleci" => "CircleCI",
        "clickup" => "ClickUp",
        "github" => "GitHub",
        "gitlab" => "GitLab",
        "googleanalytics" => "Google Analytics",
        "googlecalendar" => "Google Calendar",
        "googlechrome" => "Google Chrome",
        "googledrive" => "Google Drive",
        "googletagmanager" => "Google Tag Manager",
        "growthbook" => "GrowthBook",
        "hubspot" => "HubSpot",
        "huggingface" => "Hugging Face",
        "mongodb" => "MongoDB",
        "mysql" => "MySQL",
        "n8n" => "n8n",
        "paypal" => "PayPal",
        "postgresql" => "PostgreSQL",
        "posthog" => "PostHog",
        "revenuecat" => "RevenueCat",
        "scrapegraph" => "ScrapeGraph",
        "sonarqube" => "SonarQube",
        "wordpress" => "WordPress",
        "1password" => "1Password",
        "admob" => "Google AdMob",
        "apollographql" => "Apollo GraphQL",
        "appstore" => "App Store",
        "arxiv" => "arXiv",
        "aws" => "AWS",
        "azure" => "Microsoft Azure",
        "betterstack" => "Better Stack",
        "bigquery" => "Google BigQuery",
        "browserstack" => "BrowserStack",
        "cal" => "Cal.com",
        "clickhouse" => "ClickHouse",
        "cockroachdb" => "Cockroach Labs",
        "dbt" => "dbt",
        "deepl" => "DeepL",
        "deepseek" => "DeepSeek",
        "digitalocean" => "DigitalOcean",
        "docusign" => "DocuSign",
        "duckdb" => "DuckDB",
        "duckduckgo" => "DuckDuckGo",
        "elevenlabs" => "ElevenLabs",
        "fal" => "fal",
        "fly" => "Fly.io",
        "gemini" => "Google Gemini",
        "gitbook" => "GitBook",
        "godot" => "Godot Engine",
        "googleads" => "Google Ads",
        "googlecloud" => "Google Cloud",
        "googledocs" => "Google Docs",
        "googlemaps" => "Google Maps",
        "googlemeet" => "Google Meet",
        "googleplay" => "Google Play",
        "googlesearchconsole" => "Google Search Console",
        "googlesheets" => "Google Sheets",
        "googleslides" => "Google Slides",
        "googletasks" => "Google Tasks",
        "homeassistant" => "Home Assistant",
        "ifttt" => "IFTTT",
        "jetbrains" => "JetBrains",
        "jfrog" => "JFrog",
        "jina" => "Jina AI",
        "kafka" => "Apache Kafka",
        "langchain" => "LangChain",
        "launchdarkly" => "LaunchDarkly",
        "lemonsqueezy" => "Lemon Squeezy",
        "linkedin" => "LinkedIn",
        "mailchimp" => "MailChimp",
        "mariadb" => "MariaDB",
        "mistral" => "Mistral AI",
        "monday" => "monday.com",
        "newrelic" => "New Relic",
        "nextjs" => "Next.js",
        "npm" => "npm",
        "onedrive" => "Microsoft OneDrive",
        "openai" => "OpenAI",
        "openrouter" => "OpenRouter",
        "openstreetmap" => "OpenStreetMap",
        "opentelemetry" => "OpenTelemetry",
        "outlook" => "Microsoft Outlook",
        "pagerduty" => "PagerDuty",
        "payload" => "Payload CMS",
        "planetscale" => "PlanetScale",
        "plausible" => "Plausible Analytics",
        "powerbi" => "Power BI",
        "prestashop" => "PrestaShop",
        "quickbooks" => "QuickBooks",
        "rabbitmq" => "RabbitMQ",
        "readthedocs" => "Read the Docs",
        "sendgrid" => "SendGrid",
        "shadcn" => "shadcn/ui",
        "sharepoint" => "Microsoft SharePoint",
        "sqlite" => "SQLite",
        "surveymonkey" => "SurveyMonkey",
        "tailwindcss" => "Tailwind CSS",
        "teams" => "Microsoft Teams",
        "tiktok" => "TikTok",
        "unrealengine" => "Unreal Engine",
        "whatsapp" => "WhatsApp",
        "woocommerce" => "WooCommerce",
        "workos" => "WorkOS",
        "youtube" => "YouTube",
        _ => return None,
    })
}

fn terms(words: &'static str) -> impl Iterator<Item = &'static str> {
    words.split(',').map(str::trim)
}

/// What a search may start with to find the term: it from each of its words on, without spaces (`pullrequest`,
/// `request`).
fn starts_of(term: &str) -> Vec<String> {
    let words = ascii_words(term);
    (0..words.len()).map(|at| words[at..].concat()).collect()
}

/// The names of the pictures, in the order they are shown.
pub fn mod_icons() -> impl Iterator<Item = &'static str> {
    WORDS.iter().map(|(name, ..)| *name)
}

/// What a picture is called in a `language` (`fr`, or English); empty for a name that is not known.
pub fn icon_label(name: &str, language: &str) -> &'static str {
    let found = WORDS.iter().find(|(each, ..)| *each == name);
    found.and_then(|(_, fr, en)| terms(if language == "fr" { fr } else { en }).next()).unwrap_or_default()
}

pub fn logo_label(name: &str) -> String {
    written(name).map_or_else(|| name.chars().take(1).flat_map(char::to_uppercase).chain(name.chars().skip(1)).collect(), str::to_owned)
}

/// The pictures with a word that starts as the search does, its final "s" aside; all of them for an empty one.
pub fn icons_named(search: &str) -> Vec<&'static str> {
    static STARTS: LazyLock<Vec<(&str, Vec<String>)>> = LazyLock::new(|| {
        let starts = |(name, fr, en): &(&'static str, &'static str, &'static str)| (*name, [*name].into_iter().chain(terms(fr)).chain(terms(en)).flat_map(starts_of).collect());
        WORDS.iter().map(starts).collect()
    });
    if js::trim(search).is_empty() {
        return mod_icons().collect();
    }
    let asked = ascii_words(search).concat();
    let asked = asked.strip_suffix('s').filter(|kept| kept.len() >= 3).unwrap_or(&asked);
    if asked.is_empty() {
        return vec![];
    }
    STARTS.iter().filter(|(_, starts)| starts.iter().any(|start| start.starts_with(asked))).map(|(name, _)| *name).collect()
}

/// The logos whose name holds the search, or that it names otherwise ("jira" for Atlassian); all of them for an empty
/// one. In the order of the alphabet.
pub fn logos_named(search: &str) -> Vec<&'static str> {
    let mut logos: Vec<&str> = names().collect();
    logos.sort_unstable();
    if js::trim(search).is_empty() {
        return logos;
    }
    let (asked, known) = (ascii_words(search).concat(), known_logo(search, None));
    logos.retain(|name| !asked.is_empty() && (name.contains(&asked) || known == Some(name)));
    logos
}

/// Where a cell is drawn: its left and its top.
pub type Cell = (f32, f32);

/// The cell a key goes to from the one at `at`, by where they are drawn; none for a key that does not move.
pub fn cell_reached(key: &Key, at: usize, cells: &[Cell]) -> Option<usize> {
    let (left, top) = *cells.get(at)?;
    let away = |cell: &Cell| if *key == Key::Down { cell.1 - top } else { top - cell.1 };
    match key {
        Key::Home => Some(0),
        Key::End => Some(cells.len() - 1),
        Key::Right => Some((at + 1) % cells.len()),
        Key::Left => Some((at + cells.len() - 1) % cells.len()),
        Key::Down | Key::Up => {
            let row = cells.iter().map(away).filter(|away| *away > 0.0).min_by(f32::total_cmp);
            let aside = |cell: &Cell| (cell.0 - left).abs();
            let nearest = cells.iter().enumerate().filter(|(_, cell)| Some(away(cell)) == row).min_by(|(_, a), (_, b)| aside(a).total_cmp(&aside(b)));
            Some(nearest.map_or(at, |(found, _)| found))
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
