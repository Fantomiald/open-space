# Versions

## 3.6.1

- Les fichiers d'une conversation montrent ce qu'ils contiennent: PDF, pages web, vidéos, documents Office et code. Un clic les ouvre dans Snowkite.
- Liste des sessions: chaque section a son propre tri, au clic droit. Une icône à côté de son nombre le rappelle.
- Règles de tags: une règle peut attendre qu'une pull request soit en production, accepter n'importe quelle branche, et suivre la moins avancée quand il y en a plusieurs.
- Fermer un onglet: un seul menu pour celui-ci, tous les autres ou ceux qui sont au calme.
- Swarm: un badge dit qui a fini, qui s'est arrêté et qui t'attend.
- Correction: sur Mac, ⌘W, ⌘T et ⌘1 à ⌘9 agissent bien sur les onglets.

## 3.6.0

- Swarm, une nouvelle page dans l'app: tes pipelines, tes sessions et leurs sous-agents en direct autour du logo. Un clic ouvre la conversation sans quitter la vue, le clic droit donne le reste. Masque les noms ou passe en plein écran pour la partager.
- Les onglets au clavier, comme dans un navigateur: ⌘T nouvelle demande, ⌘W fermer, ⌘⇧T rouvrir le dernier fermé, ⌘1 à ⌘9 aller à un onglet, Ctrl Tab le suivant. Sous Windows et Linux, Ctrl à la place de ⌘.
- Un double clic renomme un onglet, et un nom trop long défile jusqu'au bout sous la souris.
- Simulateur: montre un élément de l'écran à ton agent, comme dans le navigateur.
- Les icônes du rail ont toutes le même poids, et les panneaux latéraux ont les leurs.
- Correction: les onglets restent en haut de la page pendant qu'un agent se sert d'une app du Mac.

## 3.5.1

- Tags: les couleurs reviennent, chacun la sienne. « Couleur sur les tags », dans Réglages > Tags et sections, les coupe.
- Encoche: le rond « en cours » tourne tout le temps, sans rien demander au processeur sur Mac.
- Liste des sessions: les sous-agents sont juste sous le nom, et une session sur un autre ordinateur a une icône, ou une ligne qui dit depuis quand il est hors ligne.
- Automates, pipelines et agents: plier une section sur une page ne la plie plus sur les autres.
- Correction: l'encoche ne reste plus noire et vide quand la souris bouge pendant qu'elle s'ouvre, et rien ne dépasse à gauche une fois ouverte.
- Correction: dans un menu, un nom trop long se coupe au lieu de sortir du cadre.
- Correction: les liens d'un mod s'ouvrent dans le navigateur.

## 3.5.0

- Pipelines, automates, outils, mods et tableaux de bord ont une nouvelle page: décris ce que tu veux et un agent le construit, ou pars d'un modèle prêt à lancer.
- Une courte visite en images sur chaque page montre à quoi elle sert. Passe-la quand tu veux, le « ? » à côté du titre la rouvre.
- Pipelines: l'onglet Lancements suit tout ce qui tourne. Ouvre un lancement pour voir ses agents travailler en direct, et donne ton feu vert d'un clic.
- Ton agent par défaut sert partout: automates, pipelines et agents partent sur Codex, Gemini ou un autre si tu l'as choisi, et chaque session fait écrire ses titres, tags et messages de commit par son propre agent.
- Agents: décris l'agent qu'il te faut, il arrive écrit, prêt à relire avant de l'enregistrer.
- Liste des sessions: autorise, refuse ou réponds sans ouvrir la session. Automates, pipelines, agents et mods se rangent aussi dans des sections.
- Les pages s'ouvrent en onglets à côté de tes sessions. Sous les pages du rail, « … » ouvre celles que tu as masquées.
- Un début guidé propose les premières choses à faire, et se ferme pour de bon.
- Fenêtres plus petites, menus et infobulles plus calmes, logos en couleur pour tes outils.
- Encoche: elle s'ouvre une seule fois par demande, et reste là, repliée, quand Snowkite est devant.
- Apps du Mac: éditeurs de code, terminaux et Réglages Système s'autorisent pour toute la session. Les gestionnaires de mots de passe demandent toujours.
- Ce qui attend au-dessus du champ de message se replie sur une ligne.
- Correction: le compte choisi à une limite d'usage reprend aussi une session qui a du travail en arrière-plan, et un refus est dit.
- Correction: sur téléphone, les réglages gardent leurs marges.

## 3.4.2

- Windows, avec tes projets dans WSL: Snowkite installe et lance son serveur dans ta distribution. Sessions, agents, git et dossiers sont ceux de Linux. Lance `setx SNOWKITE_WSL Ubuntu`, puis rouvre l'app.
- Windows et Linux: Ctrl avec +, - et 0 règle le zoom de la fenêtre.
- Une session lancée au clavier reste sélectionnée, et une session en onglet peut recevoir son premier tag.
- Un dossier qui n'existe pas est refusé et nommé, sans perdre les autres réglages changés en même temps.
- L'encoche garde sur une seule ligne les agents ouverts par un pipeline.
- Correction: un commit refusé se relance même s'il contient un fichier supprimé.
- Correction: une longue demande d'accord ne pousse plus le champ de message hors de l'écran, et un mot très long passe à la ligne.
- Correction: une session ouverte avec une image seule prend un vrai titre.
- Correction, Windows: `os-secret run` et `os-secret file` marchent de nouveau dans Git Bash.

Merci à JbPons et à alexvlrt pour leur code.

## 3.4.1

- Encoche: repliée, elle porte le logo et compte les agents de chaque état: qui t'attend, qui s'est arrêté, qui a fini, qui travaille. Elle s'efface quand tu es dans Snowkite, et s'ouvre au survol sur la liste.
- Premier lancement: retrouve tes projets d'Orca, T3 Code, Cursor, Windsurf et VS Code, reprends une conversation de Claude ou de Codex, et choisis ton thème en le voyant.
- Nouvelle session: le dossier, le champ et les conversations à reprendre sont alignés, et un lien collé se lit par ses mots.
- Pendant qu'un agent travaille, un seul bouton pour envoyer. « Couper et envoyer » est à côté des messages en attente.
- Correction: Cmd et + agrandit de nouveau sur Mac, aussi dans une fenêtre sortie.

## 3.4.0

- Tes agents dans l'encoche de ton Mac: qui travaille, qui a fini, qui t'attend. Autorise, réponds ou lance une session sans changer d'app. Sans encoche, sous Windows et Linux aussi, c'est une petite pastille. Elle se règle ou s'éteint dans Réglages > Général.
- Mémoire partagée: Claude, Codex et Gemini suivent les mêmes règles et gardent les mêmes notes sur un projet. À allumer dans Réglages > Mémoire, où tu peux aussi lire, corriger et supprimer chaque note.
- Pipelines: un agent peut en recruter d'autres pendant un lancement. Il découpe le travail, choisit combien il en faut et leur modèle, et la suite les attend tous.
- Mac: choisis l'icône de Snowkite dans le Dock, parmi cinq.
- Chaque colonne est un bloc: la liste, chaque session, les pipelines et les réglages.
- Correction: un clic dans le champ de message ne sélectionne et ne copie plus rien tout seul. Sous Windows, un double-clic prend le mot sans l'espace qui le suit.
- Correction: une demande posée au-dessus du champ de message reste à sa place, et un nom trop long défile jusqu'au bout.

## 3.3.0

- Nouveau design: chaque page a la même mise en page, les mêmes boutons et les mêmes champs. La navigation est posée sur le fond, ton travail dans un cadre.
- « Aujourd'hui »: une page d'accueil qui dit ce qui t'attend, ce qui tourne et ce qui est fini. Le logo en haut à gauche l'ouvre.
- Sessions en onglets: les onglets, les tags, la pull request, Git et les outils tiennent sur une seule barre.
- Thèmes sombres: le fond, la page, les blocs et les champs se distinguent mieux.
- Apparence: un aperçu de Snowkite suit tes réglages en direct.
- Pipelines et automates: range-les dans tes propres sections, avec un clic droit ou en les glissant. Un agent peut aussi le faire.
- Démarrage allégé: un pipeline, son lead compris, ou un automate peut partir sans les outils de Claude Code dont il n'a pas besoin.
- Supprimer demande toujours confirmation, dans la même petite fenêtre partout.
- Les mods GitHub, GitLab, Jira, Linear, Sentry et Coûts s'ouvrent tout de suite sur leurs dernières données.
- À propos: chaque bouton de mise à jour est à côté de ce qu'il met à jour.
- Correction, macOS 27.2: Snowkite refusait le navigateur et les autres programmes de ton ordinateur (erreur 403).
- Correction, Mac: ⌘` passe aussi par une conversation, un mod ou un navigateur sorti dans sa fenêtre.
- Correction, Mac: le bouton qui replie la liste ne touche plus les boutons de la fenêtre, à tous les zooms.
- Si tu lies plusieurs ordinateurs, mets-les tous à jour: une version plus ancienne refuse un pipeline qui coupe des outils.

Merci à JbPons et à gcazin pour leur code.

## 3.2.0

- Fond d'écran: une image derrière l'app, parmi cinq fournies, en clair et en sombre, ou la tienne. Règle l'opacité des panneaux, le texte reste lisible.
- Thèmes: quatre styles clairs de plus (GitHub Light, Catppuccin Latte, Rosé Pine Dawn, Gruvbox Light), et un thème VS Code s'importe depuis son fichier.
- Bannière: « Crée la tienne ». Décris-la, un agent la fabrique. Tu peux aussi demander à une session de changer tout le style de l'app.
- Un bouton à côté du dossier dit où travaille la session: sur tes fichiers, ou dans une copie à part, depuis une branche, un worktree, une pull request ou une issue.
- Écris pendant que Claude travaille: il lit ton message à sa prochaine étape, sans s'arrêter. « Couper et envoyer » l'interrompt. Les autres agents le reçoivent à la fin du tour.
- Refuse une demande en disant pourquoi. « Toujours dans cette session » tient après un redémarrage, et la liste se vide depuis le menu de la session.
- Reprends une conversation lancée hors de Snowkite, avec Claude Code ou Codex, depuis n'importe quel dossier.
- Reviens à un message ou copie une session avec n'importe quel agent. Si ce n'est pas possible, Snowkite dit pourquoi au lieu de charger sans fin.
- La flèche haut reprend tes derniers messages, un long fil remonte jusqu'à son début, et douze raccourcis de plus se règlent.
- Plusieurs comptes pour Codex, Kimi, Grok, Gemini et Copilot. Les limites de Gemini et de Grok s'affichent.
- Serveurs MCP: ajoute-en un par sa commande ou avec sa clé, et partage avec tous tes agents ceux que l'un d'eux a déjà.
- Un projet a son agent, son modèle et ses permissions, partagés dans `snowkite.json`.
- Automates: chaque run travaille dans une nouvelle session, dans un worktree, ou reprend la même.
- Pipelines: un clic droit dans la liste donne tout le menu, le lanceur se ferme au départ, et « @ » montre chaque agent avec son logo.
- Téléphone: un message écrit sans réseau part dès que la connexion revient.
- Linux: une AppImage qui se met à jour seule, et un `.deb`.
- Sécurité: avant de rejoindre un serveur déjà lancé, l'app vérifie que c'est bien le tien. Mets à jour, surtout si tu partages ton ordinateur.
- Correction: sur téléphone, modifier un long message en attente pouvait le supprimer.

## 3.1.0

- Navigateur: montre un élément de la page à l'agent. Sa capture et sa description arrivent dans ton message, sur une seule carte. ⌘ + et ⌘ - changent la taille de la page.
- Le travail coupé par un arrêt ou un plantage reprend au lancement suivant, pipelines compris. Ça se coupe dans Réglages > Sessions. Les fichiers et images d'un message en attente sont gardés.
- Mods GitHub et GitLab: ce qui t'attend dans tous tes dépôts, pull requests et issues, avec les sessions déjà liées. Une nouvelle session s'ouvre dans le bon dossier.
- GitLab marche dans le panneau Git, avec `glab`, à côté de GitHub et de Gitea. Une session garde son ticket, et sa branche et sa pull request en prennent le nom.
- Serveurs: chaque serveur lancé par une session montre son port, s'ouvre et se coupe d'un clic. Les commandes du projet se lancent depuis Outils, dans leur propre onglet de terminal.
- Fichiers: ouvre-en un par son nom, cherche un texte dans tout le projet, ou ouvre-le dans ton éditeur à la bonne ligne. Le diff s'affiche aussi en deux colonnes, et sans les changements d'espaces.
- Recherche dans le terminal intégré.
- Bots Discord et Slack, à côté de Telegram.
- Le cache dit combien de temps il reste et ce que coûtera le prochain message.
- Un mod demandé dans une session est fabriqué comme un mod de Snowkite.
- Sur téléphone, réponds à une session depuis la liste. Sur ordinateur, sa fiche ne s'ouvre au survol que si elle te demande quelque chose.
- Prompts enregistrés: retirés. Un skill fait la même chose, en mieux.
- Sécurité: le secret de Snowkite est protégé par le système, et la valeur d'une clé n'est plus jamais donnée à une session.
- Une session sur une clé API s'arrête au budget du mois. Un webhook reçu deux fois ne lance qu'un run.
- Un worktree qui contient des fichiers uniques est toujours gardé, et Snowkite te demande avant de quitter avec un fichier non enregistré.
- Corrections: un changement de compte vaut dès le message suivant, un message envoyé pendant une coupure repart ou t'est rendu, et la bannière du haut ne touche plus les boutons de la fenêtre.

Merci à JbPons pour ses corrections et pour le code, plus léger.

## 3.0.3

- Correction: le bouton qui ajoute un fichier à un message ouvre de nouveau la fenêtre du système. Choisir un dossier et « enregistrer sous » aussi.
- Dictée: plus besoin d'installer Node.js. Un modèle déjà installé est gardé.
- Node.js est trouvé même hors du PATH (Homebrew, nvm, fnm, Volta, asdf, mise). S'il manque, Codex et l'onglet Navigateur le disent au lieu de disparaître.
- Un tableau dans un message prend la largeur de la fenêtre et passe à la ligne, au lieu de défiler sur le côté.
- Correction: le compte par défaut choisi pour un pipeline est gardé, et peut être choisi pour un seul lancement.
- Correction: dans une fenêtre étroite, les tags d'un pipeline ne couvrent plus ses boutons.

Merci à JbPons pour toute cette version.

## 3.0.2

- Bannière animée au choix: l'aquarium, un train japonais qui traverse le pays, ou un petit jeu de snowkite. Le train suit l'heure et la saison. Clique dans le jeu pour jouer: ton record est gardé.
- La bannière se met en bas ou en haut de l'app, dans Réglages > Apparence.
- Ménage automatique: les caches des sessions fermées (node_modules, fichiers de compilation) sont vidés après un jour, et les worktrees finis, déjà fusionnés, sont retirés après 7 jours. Les deux se règlent dans Réglages > Worktrees.
- Un agent voit les autres sessions sous le nom que tu vois. Si tu le lui demandes, il peut leur mettre un tag, les relire et mettre au repos celles qui ont fini.
- Quand tu renommes un tag ou une section, tes règles suivent.

## 3.0.1

- Correction: les mentions « @ » sont de nouveau proposées dans le champ de message. Elles disparaissaient après une réponse écrite dans la fiche d'une session.
- Correction: une vidéo ou une image ouverte depuis la fiche d'une session passe devant elle, et se ferme normalement.
- La fiche d'une session, au survol de la liste, est moins haute: son texte défile dedans. Elle s'ouvre aussi quand la souris est sur le titre.
- Plus de fondu quand tu changes de page, qu'une fenêtre change de taille ou qu'un menu s'ouvre.
- Mods sur Mac: leur page reprend la couleur de sa fenêtre, sans fond gris ni coins en double.
- Le curseur est une main sur tout ce qui se clique.
- Nouvelle ouverture: des points se rassemblent pour former le logo, en une seconde de moins.

## 3.0.0

- Atrium s'appelle maintenant Snowkite, avec un nouveau logo. Tes sessions, tes réglages, tes automates et tes clés enregistrées te suivent.
- L'app et son serveur sont réécrits en Rust, sans Electron: deux à trois fois moins de mémoire, et des pauses à l'écran bien plus courtes. Un grand merci à JbPons, qui a tout réécrit.
- Node.js n'est plus livré avec l'app. La dictée, le navigateur d'une session, le simulateur iOS et Codex utilisent celui de ton ordinateur: installe Node.js 20 ou plus récent s'il manque.
- Dictée: un modèle local, installé à ta demande, écrit pendant que tu parles, dans un message, une nouvelle session ou une réponse. ⌘D (Ctrl+D) la lance, et ta voix reste sur ton ordinateur.
- Liste des sessions: chaque ligne dit où en est la session. Survole-la pour lire sa dernière réponse et lui répondre sans l'ouvrir. La ligne elle-même ne défile plus.
- Prompts enregistrés: tape / puis leur nom dans un message, avec n'importe quel agent.
- Réglages refaits page par page. À propos met à jour tous tes agents, et chaque compte choisit s'il prend le relais.
- Worktrees: des scripts par projet, lancés à la création.
- L'ordinateur peut rester éveillé pendant qu'une session travaille, écran fermé compris.
- Outils: 203 logos de plus.

## 2.14.3

- Correction: le compteur de sessions du rail compte un pipeline pour 1, comme la liste, et plus chacun de ses agents.

## 2.14.2

- En-tête d'une session plus simple: ce que la session a changé, ses agents, et une liste Outils pour tout le reste (fichiers, navigateur, simulateur, pages). Un outil s'ouvre à côté de la conversation.
- Le panneau Git ne s'ouvre plus tout seul: c'est toi qui l'ouvres. Il dit aussi de quel dépôt est la branche. Merci à JbPons pour le retour.
- Les agents, les sous-agents et les automates ont leur dessin en points de lumière: la forme dit le rôle, la couleur va avec le nom.

## 2.14.1

- Automates: dans les Clés d'un automate, « Choisir une clé enregistrée » lui donne une clé de Réglages > Clés, celles de partout ou de son projet. C'est un lien, pas une copie: remplace la clé une fois, elle change pour tous ses automates.
- Une clé liée qui n'est plus disponible s'affiche sur l'automate, et le run dit laquelle manque. Toi seul peux lier une clé, jamais une session.
- Mac: un bouton dans la barre de titre masque et affiche la liste des sessions.
- Mods: ceux du catalogue se mettent à jour seuls quand tu ne les as pas modifiés, et leur liste est plus légère.
- Correction: une session en pause repart dès que le premier de tes comptes retrouve de l'usage.

## 2.14.0

- Tes sessions ouvertes en onglets: dans Réglages > Apparence, choisis « Onglets » à la place de « Fenêtres ». Une seule barre, rangée par section, et ce qui ne tient pas passe derrière « +N ». Fenêtres reste le choix par défaut. Merci à gcazin.
- Un clic dans la liste ouvre un onglet provisoire, que le suivant remplace. Il reste dès que tu écris ou que tu double-cliques. Fermer un onglet n'arrête pas la session, et tu peux le rouvrir.
- ⌘J (Ctrl+J) va à la prochaine session qui t'attend. Avec « Enchaîner les réponses », elle s'ouvre dès que tu as répondu.
- Rail: glisse tes mods épinglés pour les ranger, et masque d'un clic droit les pages dont tu ne te sers pas. Un clic droit dans le vide du rail, ou la recherche, les fait revenir.
- Simulateur: un lancement dit combien de temps il reste, et l'agent n'est plus coupé pendant une longue compilation. Un appareil Android sans son image système dit laquelle installer.
- Mods: 84 icônes de plus, avec une recherche.
- App mobile: une session peut publier ses mises à jour. Snowkite ne sert un fichier que s'il fait bien partie d'une mise à jour.
- Corrections: un fichier joint encore en cours d'envoi ne se perd plus quand tu changes de session, et « Nouvelle session » depuis les dashboards ne ferme plus tes fenêtres.

## 2.13.0

- Panneau Git refait: une seule page en cinq étapes, changements, relecture, pull request, retours de l'équipe et fusion. Il dit où tu en es et ce qu'il reste à faire.
- Avant d'ouvrir la pull request, un agent peut relire tes changements. Tu fais corriger ce qu'il trouve, ou tu le laisses.
- L'autopilote mène le travail du premier commit à la pull request, puis répare les checks, répond aux commentaires et résout les conflits. Il s'arrête après 3 essais ou 2 $, et ne fusionne que si tu l'as choisi.
- Réglages > Commits et PR: le style des messages, tes consignes pour les commits et les pull requests, la relecture et la façon de fusionner.
- Apps du Mac: l'agent travaille en arrière-plan. La fenêtre de l'app quitte ton écran le temps qu'il s'en serve, puis revient à sa place. Ta souris et ton clavier restent à toi. Si tu vas dans cette app, il attend et reprend seul.
- Les apps du Mac passent par Cua Driver à la place de Peekaboo: si tu t'en servais, clique une fois sur « Installer » dans l'onglet (14 Mo). Une app qui démarre peut encore passer devant un court instant.
- Les agents peuvent faire plus d'eux-mêmes: écrire à une autre session, repartir d'un message, lancer une session sur un ordinateur lié, installer un mod du catalogue. Un message d'une session dit toujours qu'il ne vient pas de toi.
- Quand un outil ou les apps du Mac lui manquent, l'agent te propose de les activer. Tu acceptes, et la session reprend seule avec.
- Mods: choisis un logo (GitHub, Slack et d'autres) ou importe ton image, et le chargement prend la forme de la page.

## 2.12.0

- Reviens avant un message, d'un clic droit ou par ses « … »: la conversation repart de là, avec les fichiers comme ils étaient si tu veux, et ton message revient dans le champ. « Annuler » remet tout. Échap deux fois dans le champ vide fait pareil.
- Repars de n'importe quel message dans une nouvelle session: l'originale et les fichiers ne bougent pas.
- Réessaie la dernière réponse, avec un autre modèle si tu veux. Tu passes d'une version à l'autre, et les fichiers suivent.
- Sélectionne un passage pour le citer, ou envoie un message à une autre session. Rien ne part avant que tu l'envoies.
- Revenir, repartir d'un message et réessayer marchent dans les sessions sur Claude, hors pipelines. Les fichiers reviennent dans un dépôt git, sauf si une autre session y a travaillé depuis.
- Un deuxième ordinateur: lance des sessions sur un VPS ou un Mac mini et suis-les depuis ton Snowkite. Elles continuent quand ton ordinateur dort. Tout se lie dans Réglages > Appareils, par Tailscale. Merci à JbPons.
- Conversation d'un pipeline: tes pièces jointes s'affichent et arrivent aussi aux agents qui démarrent plus tard, les longs rapports ne sont plus coupés à 6 000 caractères, ton brouillon reste, et tu peux dicter.
- Pipelines: copier un bloc de code marche, un bouton ramène en bas, les pages publiées par un agent s'affichent, et la raison d'un arrêt est écrite. Sur téléphone, Git, Fichiers, Navigateur et Pages sont là aussi.
- Clic droit sur une session pour la marquer non lue.
- Corrections: un agent de pipeline bloqué repart quand plus rien n'est en attente, et un blocage déjà vu se replie.

## 2.11.0

- Simulateur iOS et émulateur Android dans un onglet, à côté du navigateur: l'appareil s'affiche en direct, tu le touches et l'agent aussi. L'onglet apparaît quand le dossier contient une app iOS, Android ou Expo. Merci à gcazin.
- « Lancer l'app » compile, installe et ouvre l'app du dossier. En cas d'échec, tu vois les erreurs avec leur ligne, et un bouton prépare le message pour que la session corrige.
- Jusqu'à trois appareils côte à côte, le journal de l'app, la vidéo de l'écran, les éléments lus par VoiceOver, et de quoi régler thème, taille du texte, position ou autorisations.
- Le simulateur iOS demande un Mac avec une puce Apple et Xcode. Android demande Android Studio, sur Mac, Windows ou Linux.
- Mod Jira: les colonnes sont les vrais états de ton Jira, le détail d'un ticket s'ouvre, et tu lâches un ticket n'importe où dans une colonne. Le « - » d'une colonne la masque. Linear a le même tableau.
- Jira, Linear et Sentry portent leur logo partout, à la place d'une icône.
- Le réglage du bouton ↻ n'apparaît plus que pour les mods remplis par un automate.
- Un compte Claude déconnecté est signalé, avec un bouton pour le reconnecter.
- Corrections: une session nommée avec « @ » est appelée par le titre que tu vois, un compte ajouté garde sa connexion, et les chargements (cercles, trois points, blocs gris) continuent de bouger quand Snowkite n'est plus la fenêtre active.

## 2.10.0

- Apps du Mac: un agent peut se servir des vraies apps de ton Mac. Il ouvre Notes, Slack ou Figma, regarde la fenêtre, clique et tape. C'est éteint au départ, et s'active session par session (macOS 15 ou plus récent, sessions sur Claude). Merci à JbPons.
- Il demande avant chaque app: pour cette session, toujours, ou refuser. Les apps en « Toujours » se retirent dans Réglages > Nouvelles sessions.
- Terminal, éditeurs de code, gestionnaires de mots de passe et Réglages Système redemandent à chaque action. La carte montre la commande entière, la touche, ou l'endroit du clic sur l'image.
- Bouge la souris et l'agent se met en pause. Stop coupe tout. Rien n'est tapé ni montré quand un champ de mot de passe est actif.
- À savoir: macOS donne ses deux autorisations à tout Snowkite. Une session qui lance des commandes pourrait s'en servir aussi. Tu peux les reprendre dans les réglages de macOS.
- Les mods Jira et Linear passent par un compte de la page Outils, et GitHub par `gh`. Tu choisis le compte à l'ouverture du mod, ou tu en gardes deux côte à côte.
- Un mod en fabrication montre ses étapes, son temps et le temps habituel. Tu peux en fabriquer plusieurs à la fois et trier tes mods.
- 56 logos d'outils de plus, et ton image pour les autres.
- Les vues vides ou en attente ont un halo de points autour de leur icône: Navigateur, Pages, Git, Automates, Récap.
- Les dashboards passent en bas du rail, et n'y sont que si tu as un mod ou un dashboard.
- Corrections: les mods du catalogue s'installent à nouveau depuis l'app Mac, et les réglages perdent les cadres apparus en 2.9.0.

## 2.9.0

- Panneau Git, à côté de chaque session: ce qui a changé, fichier par fichier, avec le diff. Tu choisis les fichiers, l'IA peut écrire le message, et tu commites, pousses ou prépares la PR d'ici.
- La PR se suit au même endroit: la CI, les relectures, les commentaires, et ce qui bloque la fusion. Un clic demande à la session de réparer la CI ou de traiter un commentaire.
- Le pilote de PR peut s'en charger seul: il propose chaque correctif, ou les envoie, selon ce que tu choisis.
- Page Outils: connecte Linear, Jira, Notion, Sentry, Vercel, Supabase et d'autres une seule fois. L'outil marche ensuite avec tous tes agents: Claude, Codex, Gemini, Kimi et ceux que tu ajoutes.
- Un outil peut avoir plusieurs connexions, une par boîte. Tu choisis quel compte ou quel agent ouvre laquelle, et les jetons restent sur ton ordinateur.
- Page Mods: Kanban, coûts, Jira, Linear et Sentry s'installent en un clic. Ou décris l'écran que tu veux, un agent le construit.
- Le mod Sentry se sert d'un compte de la page Outils, sans clé à coller. Installe-le deux fois pour suivre deux boîtes.
- « @ » propose aussi tes outils branchés, avec leur logo.
- Pipelines: dans la conversation du groupe, ce qu'un agent dit à chacun est séparé, au lieu d'être replié derrière « Voir plus ».
- Pipelines: un agent qui a fini est rappelé quand un coéquipier le tague dans sa réponse.

## 2.8.0

- Quand un agent finit un changement, il te montre le résultat dans une carte: les captures d'avant et d'après côte à côte, ou une par option quand tu dois choisir.
- Sans écran (un bug, une API, une base), la carte montre ce qui a été vérifié. Les tests réussis sont comptés, et un clic ouvre ce que la commande a vraiment écrit.
- Ces résultats sont lus par Snowkite dans les commandes de la session, pas écrits par l'agent. La carte dit aussi quand un test échouait avant, quand il a raté, ou quand des fichiers ont changé depuis.
- Clique sur une image pour la voir en grand et passer à la suivante avec les flèches. Deux images de même forme se superposent, pratique pour comparer une maquette et son rendu.
- Une carte refaite devient une v2, et l'ancienne se replie. Une question ou un simple renommage n'en a pas.
- Dans un pipeline, la carte de chaque agent s'affiche aussi dans la conversation du groupe, sous son nom.
- Plusieurs images envoyées ensemble par un agent s'affichent dans une seule liste qui défile.

## 2.7.1

- Codex, Gemini, Kimi ou un autre agent ACP: le menu du modèle montre ses propres réglages. Effort, mode rapide et le reste, selon ce que l'agent propose pour ton compte et ton modèle.
- Ils se changent en pleine session, sans la relancer. Snowkite retient tes choix pour chaque agent quand tu passes de l'un à l'autre.
- Aussi dans le lanceur, les automates et les pipelines. Un agent jamais utilisé montre ses réglages après son premier message.
- L'ultracode reste réservé à Claude Code, et les permissions restent celles de Snowkite.
- Avec beaucoup de sessions lancées par des automates, le serveur ne se fige plus toutes les deux secondes.
- Merci à JbPons.

## 2.7.0

- Choisis combien de sessions peuvent être en vie à la fois: de 3 à 40, dans Réglages > Nouvelles sessions. Ça s'applique tout de suite, et baisser le nombre n'arrête aucune session.
- Le réglage montre les places prises, ce qui attend une place, et prévient si le nombre est lourd pour la mémoire de ton ordinateur.
- 2 places restent gardées pour les sessions que tu ouvres: les automates et les agents de pipeline attendent au lieu de les prendre.
- Un automate lancé par webhook a son propre nombre de runs à la fois, de 1 à 20. Les appels suivants attendent dans l'ordre.
- Un agent de pipeline ou un automate en veille qui reçoit un message attend une place pour se réveiller, puis le lit.
- Ces deux nombres se lisent et se changent aussi par MCP. Un run ou un agent de pipeline peut seulement les lire.
- Maj clic sur une session l'ouvre toujours seule.
- Questions d'un agent: le fond d'une ligne va jusque sous ses réponses.
- Merci à JbPons.

## 2.6.2

- Telegram: un long message n'est plus coupé. Il arrive en plusieurs, numérotés (1/3, 2/3, 3/3), ou en fichier au-delà de 8.
- Une permission s'y affiche en entier, telle quelle: toute la commande, ou toutes les lignes qu'un fichier change. Avant, tu pouvais autoriser une commande sans en voir la fin.
- Ses boutons sont sous le dernier message seulement. S'il en manque un, pas d'« Autoriser »: le bot te dit de répondre dans Snowkite.
- Les questions, les notifications, les dernières réponses et les légendes arrivent entières aussi.
- Outils MCP: une session qui liste les automates, les pipelines ou les sessions reçoit une ligne courte pour chacun, et demande le détail de celui qu'il lui faut. Ça consomme bien moins de tokens. Le programme externe reçoit les mêmes réponses qu'avant.
- Merci à JbPons.

## 2.6.1

- Pipelines: le point rouge d'une étape (KO) ne fuit plus la souris. Il se voit même au repos et s'attrape plus facilement.
- Un lien se lâche n'importe où sur un bloc, plus seulement sur son petit point.
- « Si son verdict est KO » a un quatrième choix, « Renvoyer »: choisis dans une liste qui reçoit le KO. Un clic sur le point rouge t'y mène.
- Un lien impossible dit pourquoi en quelques mots.
- Relier un KO à un agent remplace le choix fait avant: avec « Continuer », la suite démarrait quand même.
- Merci à JbPons.

## 2.6.0

- Un mod épinglé à gauche s'ouvre en pleine page. Un deuxième clic, sa croix ou Échap ramène tes sessions telles que tu les as laissées.
- Clic droit sur un mod: ouvre-le en page, à côté des sessions, en flottant ou hors de Snowkite. Snowkite retient ton choix pour chaque mod.
- Raccourcis dans la barre de gauche: clic droit dans le vide pour ajouter un pipeline, un automate, une commande ou une session, 6 au plus.
- Clic droit sur le haut d'une session ou d'un mod, un automate, un pipeline, un agent ou un lien du canevas, une tuile de dashboard, un fichier.
- « Nouvelle session » ne prend plus la moitié de l'écran à côté d'un mod quand tu fermes tes sessions, et n'empêche plus de déplacer les autres fenêtres.
- Les largeurs réglées à la main restent quand tu ouvres ou fermes une fenêtre.
- Une fenêtre lâchée au bord de l'écran se range à côté des autres au lieu de les recouvrir.
- ⌘⌥ + flèches déplace la fenêtre active ou l'agrandit (Ctrl + Alt sur Windows). Ça se change dans Réglages > Raccourcis.
- Dans un pipeline, « @ » propose les agents par leur nom (Lead, Dev) au lieu du titre de leur session.
- App iPhone: l'activité en direct et le widget se mettent à jour même quand l'app est fermée.
- Merci à gcazin.

## 2.5.1

- « Qui prend le relais » liste chaque compte Claude, chaque agent et tes clés API, dans l'ordre que tu veux: par exemple Claude, puis Codex, puis ton deuxième Claude. Entre plusieurs comptes, Snowkite suit cet ordre au lieu de prendre le moins utilisé.
- Une clé API ne prend le relais que si tu l'allumes dans cette liste, et jamais toute seule pour un automate ou un pipeline.
- À la limite, la question de Snowkite propose aussi tes autres abonnements Claude.
- Le coût est compté pour plus de 300 modèles de plus (Mistral, GPT, Gemini, Kimi, GLM, Grok, Qwen...), sur OpenRouter, DeepSeek et une adresse personnalisée, sous-agents compris. Un modèle sans prix connu est signalé sur le compte.
- Une session sur Codex ou Gemini montre un coût estimé au prix public, et le plafond en dollars d'un automate s'applique aussi à elle.
- Prix de Fable 5.2, Mythos 5.2, Sonnet 5.5 et Sonnet 5.6 corrigés: ils étaient comptés trop cher.
- L'app reste fluide avec beaucoup de sessions et de pipelines: la frappe suit, les Réglages s'ouvrent et se ferment tout de suite, et chaque conversation garde sa position.
- Une session peut en lancer une autre sur l'agent, le compte et le modèle de son choix, sans jamais dépasser ses propres droits.
- Les sessions sur un autre agent reçoivent un titre et se rangent par dépôt, comme celles de Claude.
- Dans les messages: schémas Mermaid, encadrés, sections repliables et pastilles de couleur.
- Merci à JbPons.

## 2.5.0

- Une quarantaine d'agents de plus à ajouter depuis Réglages > Comptes: Cursor, GitHub Copilot, Goose, Grok Build, Qwen Code, Cline, Droid, Kiro, Mistral Vibe, et tout le catalogue ACP. Un agent déjà installé s'ajoute en un clic, sinon Snowkite donne sa commande d'installation ou son site.
- Tu peux ajouter autant d'agents que tu veux, y compris avec ta propre commande ACP. Avant, il n'y avait qu'une seule place. Ton agent perso est gardé tel quel.
- La fenêtre « Ajouter » est refaite: tes comptes Claude, tes clés API et les agents au même endroit, avec une recherche.
- La liste des comptes ne montre plus que les agents installés ou ajoutés, les prêts en premier.
- L'onboarding propose aussi les autres agents trouvés sur l'ordinateur.
- Le menu « @ » reste ouvert après un espace: « @pull req » trouve la session « Pull requests en attente ».
- Les fenêtres sont moins hautes, leur titre et leur croix restent visibles quand on défile.
- Un agent écrit pour Node tourne sur un Node récent, même quand celui du terminal est trop vieux.

## 2.4.0

- Scripts dans les pipelines et les automates: une étape peut être une commande que Snowkite lance lui-même, sans agent ni tokens (tes tests, un push). Si elle échoue, sa sortie part à l'agent relié, et elle repasse quand il a corrigé.
- Un automate peut lancer un script d'abord et ne démarrer que s'il a quelque chose à faire, ou ne lancer que le script. Si le script plante, tu es prévenu une fois. Toi seul écris ces commandes, jamais une session ni un bot.
- Récap « Pendant ton absence »: après 2 h sans toi, Snowkite s'ouvre sur ce qui t'attend, ce qui a raté et ce qui est fini. Se coupe dans les Réglages.
- Commentaires de ligne sur le diff: clique sur une ligne modifiée, écris ta remarque, et envoie-les toutes à la session en un seul message.
- Images: Claude peut faire dessiner Codex, Gemini ou OpenCode, et l'image s'affiche dans la conversation. Éteint par défaut, à allumer dans Réglages > Comptes.
- Cartes des pipelines refaites: plus d'espace vide, un nom trop long glisse au survol, et chaque carte montre l'agent qui reprend si l'étape échoue.
- Dans un nouveau pipeline, « Ajouter un agent » ouvre de nouveau la liste des agents.
- Les longs textes d'aide des réglages tiennent maintenant en une ou deux phrases.
- 63 correctifs après une revue complète: messages en attente gardés au redémarrage, un seul run à la fois pour les automates qui lancent un pipeline, changements d'heure, notifications des téléphones, réglages qui ne s'annulent plus entre eux.
- Sécurité: une session ne peut plus lancer, sans ton accord, un automate ou un pipeline qui a plus de droits qu'elle, et les fichiers de clés de Snowkite sont fermés aux sessions.
- Une session sur OpenCode démarre avec une liste d'outils plus courte: environ 12 000 tokens de moins à chaque requête (estimation).
- L'app est bien plus légère pendant que Claude écrit: elle ne recalcule plus toute la page à chaque mot.
- Le prix d'Opus 5.6 est compté dans le suivi des coûts.
- Merci à gcazin, JbPons et mouhradBendjillali.

## 2.3.1

- Snowkite ne suppose plus que tu as Claude. L'onboarding montre les agents trouvés sur l'ordinateur, donne la commande pour installer ou connecter ceux qui manquent, et demande lequel utiliser par défaut.
- Quand un agent atteint sa limite, Claude ou un autre, une carte liste les sessions arrêtées: tu coches celles qui continuent et tu choisis l'agent qui prend le relais. À la remise à zéro, elles peuvent revenir sur l'agent d'où elles viennent.
- L'ordre des agents qui prennent le relais se règle dans Réglages > Comptes, « Qui prend le relais ».
- Le menu des comptes en bas à gauche tient sur une ligne par compte, défile quand la liste est longue, et donne le détail au survol.
- Chaque compte Claude a sa couleur, à changer dans Gérer les comptes.
- Codex ne plante plus au démarrage quand le Node du terminal est trop vieux: Snowkite cherche un Node 18 ou plus récent sur l'ordinateur.
- Une session garde son nom après un redémarrage de Snowkite, au lieu de prendre celui de ton message suivant.
- Le menu de réglage d'une session prend la taille de son contenu, sans vide en bas quand un agent cache l'effort.
- Au survol, un nom trop long défile jusqu'à sa dernière lettre. La liste des pull requests fait pareil, et sa croix reste toujours à droite.
- Une session peut renommer une autre session ou un pipeline avec l'outil `rename_session`.

## 2.3.0

- Une session peut tourner sur un autre agent que Claude Code: Codex, Gemini, Kimi, OpenCode, ou n'importe quel agent qui parle ACP. Son fil, ses diffs, ses demandes d'autorisation et son navigateur s'affichent comme sous Claude.
- Changer d'agent en cours de route garde la conversation: l'agent qui reprend reçoit ce qui s'est dit avant lui, et Claude retrouve sa propre conversation à son retour.
- Quand Claude atteint sa limite, les sessions arrêtées peuvent continuer sur un autre agent, puis revenir sur Claude. Snowkite demande d'abord, ou le fait tout seul si tu le choisis dans Réglages > Comptes.
- Les agents sont dans la même liste que tes comptes: dans le menu d'une session, dans le menu des comptes en bas à gauche avec leur usage, et dans Réglages > Comptes.
- Les automates et les agents d'un pipeline peuvent aussi tourner sur un autre agent.
- Claude Code peut tourner sur un modèle de ton ordinateur, avec Ollama ou LM Studio.
- Sur un autre agent, ce qui n'existe que dans Claude Code (effort, mode rapide, ultracode, `/btw`…) est caché, ou grisé avec la raison.
- Une session renommée, ou qui reçoit son titre, prend tout de suite son nouveau nom auprès des autres sessions. Avant, ses messages restaient signés « Session 6 » jusqu'à son redémarrage.
- Merci à gcazin et JbPons pour les agents et les modèles locaux.

## 2.2.7

- Trier la liste par tag suit maintenant l'ordre de « Tes tags » dans les réglages, au lieu de l'ordre alphabétique. Les autres tags viennent après, puis les sessions sans tag.
- Tags et sections: une session ou un pipeline qui ne passe que par des commandes (`cd`, `git -C`) est maintenant rattaché à son dépôt, donc ses règles de statut s'appliquent.

## 2.2.6

- Questions: le texte des choix passe à la ligne au lieu de déborder sur le côté, les numéros sont centrés, et dans un pipeline le bouton Répondre reste visible.
- Pipelines: un agent qui se met en attente (CI, relecture) ne poste plus deux fois la même nouvelle.

## 2.2.5

- Pipelines: les règles de tags et sections rangent aussi les pipelines, en bloc, selon leur dépôt, leurs PR et leur état. Un pipeline que tu as déplacé ou tagué à la main garde ton choix.
- Pipelines: le chef renomme le lancement au départ, avec la clé du ticket ou le projet (nouvel outil `pipeline_rename`).
- « @ » propose les pipelines en cours: le message va à leur chef, qui transmet à ses agents.
- Pipelines: un agent qui a déjà fini et à qui on pose une question répond maintenant à celui qui a demandé, et sa réponse s'affiche dans la conversation.
- Pipelines: un agent peut être appelé par son rôle (« @Code », « @Relecture ») quand un seul agent l'a. Un KO qui tague l'agent qui reprend ne lui arrive plus qu'une fois, avec tout le message.
- Sans prénom réglé, « le go de » dit « le go de l'utilisateur ».

## 2.2.4

- Mods: un kit bien plus complet. Un board en colonnes, une liste avec son détail à côté, des cartes, les étapes d'un run, une frise par jour, des icônes, des images d'app et des tags colorés. Tout s'adapte de la petite fenêtre au dashboard en pleine largeur.
- Mods: dans une liste avec son détail, chaque côté défile seul. Un texte long est coupé après quelques lignes, avec « Voir plus ».
- Un mod peut lancer un pipeline sur une tâche (un ticket par exemple) et suivre ses étapes en direct. Snowkite te montre la tâche et te demande de confirmer.
- La fenêtre d'un mod peut aller jusqu'à 1280 px de large.

## 2.2.3

- Tags: un tag que tu enlèves à la main ne revient plus sur cette session, et les règles continuent de poser les autres. Avant, changer un seul tag arrêtait toutes les règles de tags sur la session. Un tag que tu ajoutes toi-même n'est plus retiré par les règles.
- « Gérer les tags » ouvre de nouveau la bonne page des réglages, Tags et sections.

## 2.2.2

- Les petites cartes (nouvelle version prête, relier ton téléphone, soutenir Snowkite) sont en bas à droite de l'écran. Sur téléphone, la nouvelle version reste dans Réglages.
- Liste des pipelines: l'heure du dernier lancement est en haut à droite et n'est plus coupée. Un nom trop long défile au survol, comme celui d'une session.

## 2.2.1

- Tag automatique: il passe aussi quand une règle a déjà tagué la session, et reste toujours en dernier. Il ne passe pas si tu as tagué la session à la main.

## 2.2.0

- Tags et sections: une page de Réglages à part, avec des règles qui posent des tags et rangent les sessions toutes seules, selon le dépôt touché, le titre, la branche, le 1er message, la PR liée et son état. Le modèle Statut de PR tient un seul statut à la fois (In progress, To staging, To MEP, Done). Un tag ou une section changés à la main gagnent toujours. « Créer une règle » dans le menu d'une session, et les règles se règlent aussi par MCP. Tes tags habituels y vivent maintenant, au lieu de Nouvelles sessions.
- MCP: une session peut lister les autres, et les agents rangent et règlent leur liste: `create_session` (section, tags, effort, branche à part, reprise), `manage_section`, `pin_session`, `rename_tag`, `tune_session`, `duplicate_session`, `pipeline_run`, `configure_mod`, `tag_session` sur une autre session, réglages `railMods` et `automataPaused`.
- Maj clic sur une session ferme les autres fenêtres et l'ouvre seule en grand.
- Renommer un tag dans les réglages le renomme sur toutes les sessions.
- Un tag ajouté à une session n'entre plus tout seul dans tes tags: une étoile dans le menu des tags le garde.
- Le bouton « Nouvelle section » en bas de la liste est retiré: clic droit pour en créer.
- Petites cartes en bas d'écran: nouvelle version prête, relier ton téléphone, soutenir Snowkite sur GitHub (aussi dans À propos).
- La vue d'un agent montre sa vraie tâche.
- Une page HTML ouverte en grand reprend toute la largeur.
- Fenêtre sortie: même en-tête et même style qu'une session dans Snowkite. Le panneau À côté a la même carte que le champ, et sa réponse défile sans passer dessous.
- En-tête de session: jamais plus de deux lignes, les tags rétrécissent avant les boutons.

## 2.1.0

- Sessions: une seule liste, sans groupes par état ni par projet. Tu crées tes sections et tu y ranges ce que tu veux, le reste est en haut, sans titre. Dans chaque section, ce qui t'attend passe d'abord.
- Sessions: épingle une session en haut de sa section, trie par état, tag, nom ou date de création, monte ou descends une section. Le + d'une section y crée directement une session.
- Clic droit (appui long au téléphone) sur une session, une section ou un mod: toutes ses actions au même endroit.
- Veille: les sessions en veille sont rangées à part, en bas de la liste, et « Réveiller » les remet dans leur section. Une pastille colorée dit ce qui t'attend plus bas dans la liste.
- Tags: tes tags habituels se règlent dans Réglages > Nouvelles sessions, avec quand les utiliser. La touche T ouvre le menu des tags. Le tag automatique choisit d'abord dans ta liste, et propose les autres en pointillé, à garder ou à oublier.
- Pipelines: un seul état pour tout le pipeline, il n'est plus « fini » pendant que des agents travaillent encore. Un KO déjà repris par un agent tient sur une ligne, la carte rouge ne sort que quand c'est à toi de décider.
- Pipelines: l'en-tête de la conversation montre les agents qui comptent, cliquables, et les autres dans un menu. Les @ prennent le nom exact des agents, et les agents doivent donner des points d'étape plus souvent. Les cartes du Suivi sont refaites.
- Mods: épingle jusqu'à six mods dans la barre de gauche pour les ouvrir d'un clic.
- Téléphone: le champ est prêt à écrire dès que tu ouvres « Nouvelle session », et une flèche ramène de la conversation à la liste.
- Nouvelle session: dans une petite fenêtre, un long message ne cache plus les boutons du champ.

## 2.0.5

- Automates: une session d'automate n'est plus fermée au bout d'une heure pendant qu'une commande ou un sous-agent travaille encore en arrière-plan. Ses plafonds de durée et de coût s'appliquent toujours.

## 2.0.4

- Autorisations: chaque demande dit pourquoi Claude Code la fait, sur la carte et sur Telegram, même quand l'agent n'a rien expliqué. Quand une règle « deny » de tes réglages refuse une action, le fil le dit.
- Pipelines et mods: Claude les crée ou les modifie en arrière-plan, sans quitter la page, et un message prévient à la fin.
- Clés et branches: les messages disent « La session » au lieu de répéter son titre.
- Navigateur: l'onglet de la session s'appelle « Session », et une page vide n'affiche plus about:blank.

## 2.0.3

- Boutons « Nouvelle session », « Nouvel automate » et les autres boutons de création: le + est à la même distance du haut, du bas et du bord gauche.
- Accueil: les tags des conversations à reprendre montrent un point de couleur, plus une icône de tag.

## 2.0.2

- Sessions: le titre donné par Claude est maintenant le nom de la session partout, à la reprise, dans la recherche ⌘K, sur Telegram, dans les mods et pour les autres sessions, à la place de « Session 2 ».
- États: bleu au travail, ambre quand une session t'attend, gris en pause.
- Sous-agents: plus de prénoms, chacun porte le nom de sa tâche. En haut d'une session, leur bouton devient un robot avec le nombre au travail, et dans la liste un seul cadre entoure la session et ses sous-agents.
- Liste des sessions: espacements revus, et les réponses à une question tiennent sur une ligne qui défile, avec toutes les options.
- Nouvelle session: « Auto » devient « Par défaut » (Claude, sans agent). Le champ de message est recalé et son texte raccourci pendant que la session travaille.
- Pipelines: un agent qui te nomme dans son message te prévient sur Telegram, passer d'un agent au groupe garde la fenêtre, et un pipeline terminé quitte la section au repos. Revenir des mods ou des pipelines ne fige plus la page (merci @JbPons).
- Clés: quand un agent demande la clé d'un fournisseur déjà ajouté dans tes comptes, Snowkite propose de donner celle du compte (merci @JbPons).
- App mobile: le serveur est prêt pour une app iPhone native, avec ses notifications, ses mises à jour et l'état lu partagé entre l'ordinateur et le téléphone (merci @gcazin).
- Mods: le kit suit la police, le thème et les composants de Snowkite.

## 2.0.1

- Intro: elle a maintenant son propre son, et un bouton « Revoir l'intro » dans Réglages > À propos la rejoue.
- Aquarium: un clic dedans lâche une gerbe de bulles et fait fuir les poissons, chacun du côté opposé.
- Sessions: une nouvelle session prend tout de suite les premiers mots de son premier message comme titre, au lieu de « Session 1 », en attendant le titre de Claude.
- Tags: toujours en couleur, le réglage « Couleur sur les tags » disparaît.
- Polish sur ordinateur et téléphone: le + flottant est centré, les + ont un trait plus fin, marges alignées, Automates, Pipelines, Dashboards, palette ⌘K et Réglages repassés. Le titre d'une session ne rejoue plus son apparition à chaque retour à la liste.
- Carte d'une action: marges revues, une commande sur plusieurs lignes garde ses retours à la ligne, et l'image lue par un Read s'affiche. Les anneaux du quota et du contexte montrent leur pourcentage, la croix du visualiseur se pose près de l'image, et l'éditeur de pipeline comme l'onboarding sont recalés (merci @gcazin).
- README refait, avec de nouvelles captures.

## 2.0.0

- Open Space change de nom et devient un ADE pour piloter des sessions Claude Code, avec un nouveau logo, de nouvelles icônes d'app et une interface refaite de bout en bout (rail à gauche, liste des sessions, lanceur, en-tête de session sur deux lignes). Le bureau en pixel art disparaît, seul l'aquarium reste en bas de l'écran, avec la lumière du jour et de la nuit.
- Nouvel onboarding: vérification de l'ordinateur, dossiers de travail, façon de travailler des agents, puis l'accueil. Il s'affiche une fois pour tout le monde et repart des réglages déjà en place, qu'il garde.
- Thèmes refaits, avec un vrai thème clair. Réglages refaits: en-tête, sommaire de la page, choix segmentés, et sur téléphone des pages Appareils, Clés et À propos plus lisibles.
- Automates: un éditeur par étapes avec un aperçu, les alertes se ferment, et une flèche ramène à la liste. Pipelines et Automates partagent les mêmes contrôles segmentés.
- Sections: dans chacune, ce qui t'attend puis ce qui travaille passent en tête, le reste suit du plus récent au plus ancien.
- Les fenêtres flottantes (navigateur, mods) ne passent plus sous l'aquarium et se déplacent à nouveau. Les pièces jointes d'un message restent quand on change de page. Textes de l'app plus sobres, infobulles réduites au nom.

## 1.54.5

- Style clair: GitHub Light rejoint les styles des fenêtres, sur toutes les pages, en Focus comme en Pixel art.
- Styles des fenêtres: chaque thème a maintenant ses propres fonds (cartes, liste, sol, champs) au lieu du gris d'Open Space, et le texte de Gruvbox, Tokyo Night, Rosé Pine, Catppuccin, Night Owl et One Dark Pro est plus net. Gruvbox passe à un accent orange.
- Usage: Opus et Sonnet n'ont plus le même bleu dans le graphique avec les styles GitHub.
- Notifications: elles flottent toujours en haut de l'écran, même sur téléphone, et un même message ne s'empile plus plusieurs fois.

## 1.54.4

- Sections: un réglage « Ranger par tag » range chaque session dans la section qui porte le nom de son tag.
- Automates: une session peut modifier ou supprimer un déclencheur. Chaque changement va dans un historique, et un automate supprimé se restaure.
- Téléphone: « Ranger dans… » dans le menu ⋯ d’une session, des boutons plus faciles à toucher, le geste retour referme la session, plus de rebond sur iOS et un onboarding qui guide mieux. Le groupe « Terminées » s’appelle maintenant « Prêtes ».
- Comptes: une session remise à la main sur un compte y reste, le repli automatique ne la renvoie plus ailleurs.

## 1.54.3

- Téléphone: toucher un agent dans le Déroulé d'un pipeline ouvre enfin son réglage, dans une feuille en bas de l'écran.
- Téléphone: l'en-tête d'un pipeline est aligné, les filtres des Automates défilent sur une ligne, les menus ont des lignes à la taille du pouce, le + flottant se cache quand « au repos » est déplié, et Nouvelle session a des marges plus fines.

## 1.54.2

- Téléphone: plus de version à part. C'est le design de l'ordinateur en une colonne, avec la navigation dans un en-tête en haut, qui disparaît dans une conversation (← pour revenir). Les champs ne font plus zoomer Safari.
- Téléphone: un + flottant en bas à droite ouvre « Nouvelle session » avec le clavier déjà ouvert, et le bouton Lancer reste au-dessus du clavier.
- Téléphone: Pipelines s'ouvre en deux temps (la liste, puis le pipeline avec Déroulé, Lancements et Réglages), les filtres des Automates passent à la ligne, les onglets des Dashboards sont un segmenté, et les réglages d'une session s'ouvrent dans une carte en bas de l'écran.
- Fenêtre étroite: le bouton d'envoi ne déborde plus du champ, et le champ suit la liste sans grand vide.

## 1.54.1

- En-tête de session: une seule taille pour les onglets et les pastilles, moins d'espace entre les deux lignes, un filet qui le sépare du fil. Les pastilles (PR, diff, branche, clés, tâches en fond) ont un ordre fixe et le « +0 −0 » disparaît quand il n'y a rien. À plusieurs sessions, le surplus part dans « +N », une liste avec les libellés. En pleine largeur avec le panneau ouvert, les pastilles montent sur la ligne du nom.
- Demande d'autorisation: la ligne au-dessus de la commande est la description que l'agent lui donne, et non plus son dernier message, qui pouvait n'avoir aucun rapport.

## 1.54.0

- Mode Focus redessiné: des cartes sombres qui flottent sur un sol presque noir, toutes séparées du même espace, et un seul jeu de boutons, menus, champs et badges sur toutes les pages, dans les fenêtres et dans les mods.
- Dictée vocale dans le champ de message: un clic pour dicter, un autre pour transcrire, ou maintenir pour parler. Le texte s'ajoute au champ et ne part jamais seul.
- Automates refaits: une vue d'ensemble avec les chiffres de la semaine (une barre par jour) et une frise de 24 h avant à 24 h après, les filtres dans l'en-tête de la liste, un détail avec le prochain départ et les 5 derniers runs, et « Tout est en pause » dans l'en-tête au lieu d'un bandeau.
- Dashboards: la liste se masque pour laisser toute la largeur aux mods, les dashboards passent alors en onglets. Réglages: chaque rubrique a un en-tête simple, sa description vient en tête du contenu.
- Liste des sessions: l'aperçu montre le début du dernier message, les tags passent avant le prénom quand la place manque, et les durées sont au format court (« < 1m », « 42m », « 3j »). « À finir » au-dessus du champ a une ligne par tâche avec son icône.
- Téléphone et fenêtre étroite: le même design que l'ordinateur, en une colonne. Thèmes: 16 couleurs avancées en plus des 6 de base (surfaces, texte, états).

## 1.53.2

- Automates et pipelines: quand les 12 places de sessions sont prises, un run ou un agent de pipeline attend son tour au lieu d'échouer (jusqu'à 2 h, réglable avec `OFFICE_SEAT_WAIT_MINUTES`). Le panneau Automates et la conversation du pipeline disent qui attend une place. Merci à Guillaume (#105).
- Sessions lancées par un automate ou un pipeline (`create_session`): nouvelle option « Sessions lancées », Fermer à la fin, Masquer ou Garder. Fermer met la session au repos une fois son travail fini et libère sa place. C'est le choix par défaut des nouveaux automates et pipelines, ceux d'avant gardent leurs sessions. Merci à Guillaume (#106).
- Quota: sur un plan sans fenêtre de 5 heures (Max Ultra), l'en-tête et les comptes montrent la semaine au lieu de rester sur les 5 heures du plan d'avant. Merci à Guillaume (#100).

## 1.53.1

- Canvas des pipelines: un retour sur KO vers un agent en amont n'est plus un fil qui traverse le canvas. Une pastille « si KO, Dev » en haut de la carte, comme « si KO, chef », le remplace.
- La sortie KO d'un agent n'apparaît qu'au survol ou quand la carte est sélectionnée, sauf si elle a un lien vers l'avant.
- Une attente (PR, délai, chef, ton go) se place sur le fil, plus loin de la carte, et le + du fil passe au premier tiers. Les colonnes sont un peu plus espacées.

## 1.53.0

- Pipelines: un lien du canvas peut attendre autre chose que ton go. Une PR ouverte par un agent en amont (ouverte, CI verte, approuvée ou mergée, la première ou toutes, sur un dépôt précis si besoin), un délai en minutes, ou le signal du chef. L'agent suivant démarre seul quand c'est rempli, et la conversation dit ce qu'il attend.
- Sortie KO: chaque agent a une sortie KO à relier à celui qui doit reprendre. Une relecture KO renvoie Dev au travail directement, et un agent peut aussi démarrer sur le KO d'un autre.
- « Fini quand »: un agent peut finir à la fin de son tour ou seulement quand il rend son verdict (par défaut pour les nouveaux). Un agent qui attend un merge ou une CI reste en cours, et le chef est prévenu une fois s'il s'arrête sans verdict.
- Délai max par agent: au-delà, tu es prévenu ou le pipeline s'arrête.
- Canvas: les agents qui démarrent au lancement se placent juste avant celui qu'ils nourrissent et les liens ne passent plus sous les nœuds. Pendant un lancement, ce qui n'est pas encore atteint est estompé.
- L'icône du terminal de la barre de saisie a la même taille que les autres.

## 1.52.3

- Pipelines: quand une étape est renvoyée en reprise, ceux qui viennent après repassent en attente. Une fois la reprise finie, l'étape juste après (une relecture par exemple) repart toute seule sur la nouvelle version, et une pause ne demande ton go qu'après elle.
- Un agent qui tague quelqu'un avec @ dans son compte rendu de fin lui transmet vraiment le message, et la réponse arrive dans la conversation.
- Un agent bloqué repasse « au travail » dès qu'on lui répond: la bannière « bloqué » ne reste plus affichée pendant qu'il reprend.
- Le chef ne retransmet plus aux agents une consigne ou un retour déjà écrits dans la conversation, et les agents ne redisent plus la tâche en démarrant.
- Telegram: le message qui demande ton go donne le tag du lancement et le dernier compte rendu, au lieu de recopier la tâche.
- Onglet Suivi sur téléphone: cartes compactes, liens qui touchent les cartes, rond de pause plein sans trait au travers.

## 1.52.2

- Pipelines: les agents parlent dans la conversation du groupe comme des collègues, avec des phrases courtes, en se taguant avec @, sans étiquette du genre « Validé: ». Réglage « Pipelines bavards » pour couper leurs nouvelles en cours de route.
- Le compte rendu de fin de chaque agent, ses captures et ses fichiers arrivent dans la conversation du groupe. Un renvoi de travail s'y lit comme un message de l'agent qui renvoie.
- Pause dans le canvas: un point d'arrêt nommé (« Review des captures ») devant un agent. La conversation affiche la pause avec « C'est bon, on continue ». Celui qui passe juste avant t'adresse son compte rendu.
- Canvas: un + au survol d'un lien insère un agent ou une pause, un + au bout du dernier nœud ajoute la suite, et le clic droit ouvre le même menu, avec une recherche. Un lien sélectionné s'efface avec la touche Effacer.
- Tags sur un lancement de pipeline (le chef pose la clé du ticket ou le projet avec `pipeline_tag`), et les PR de ses agents affichées sur le lancement.
- Liste des pipelines: la colonne « En cours » compte les lancements actifs au lieu d'un seul état.
- Demandes d'autorisation: une courte description de la commande au-dessus de chaque demande.
- Téléphone: en-tête de la conversation d'un pipeline compacté. Réglage « Faire confiance à mon compte Tailscale » (éteint par défaut): un appareil connecté à ton compte Tailscale se lie sans code.
- Comptes: Open Space retient l'email de chaque compte Claude et bloque un compte dont l'email change jusqu'à ce que tu confirmes. Les connexions de l'onglet Pages sont rangées par email, et une page connectée au mauvais compte est cachée avec un bouton pour se déconnecter.

## 1.52.1

- Sections de la liste: un pipeline se range en entier. Qu'un agent appelle `move_to_section` ou que tu glisses le lancement, tout le groupe change de section, et il y reste quel que soit l'agent affiché en tête. Un lancement terminé rangé dans une de tes sections y reste visible jusqu'à ce que tu le sortes.
- Nouvel outil `list_section` d'open-space, en lecture seule: ce qu'il y a dans une section (sessions et lancements, avec leur état et leur tâche), pour qu'une session ou un pipeline puisse ranger ou vider une section.

## 1.52.0

- Pipelines: chaque agent rend un verdict OK ou KO sur sa part (outil `pipeline_verdict` d'open-space, avec une raison). Un agent qui en attend d'autres ne démarre qu'après leur OK.
- Pour chaque agent, le canvas règle ce que fait un KO: arrêter le pipeline (tu es prévenu), laisser le chef décider (renvoyer le travail, lancer la suite quand même ou te demander), ou continuer quand même.
- Onglet « Suivi » d'un lancement, à côté de sa conversation, comme Pages et Navigateur: une colonne en lecture seule qui montre où en est chaque agent, ses OK et ses KO, et qui est bloqué par un KO.
- Telegram: l'agent de messagerie liste tes pipelines (`list_pipelines`) et en lance un avec sa tâche (`launch_pipeline`).
- Fil: les boutons Copier et Lancer sont dans le bloc de code, centrés, et n'apparaissent qu'au survol sans couvrir le texte. Le gras se lit mieux.
- Aperçu du navigateur: le curseur est celui de Lucide (MousePointer2).

## 1.51.0

- Pipelines: un lancement parti d’un automate (déclencheur qui lance un pipeline, ou `launch_pipeline` depuis un automate) se ferme seul une minute après que son dernier agent a fini, comme « Fermer »: ses sessions se reposent et il passe dans les lancements, où il se rouvre. Il reste ouvert si un agent a échoué ou est bloqué, si quelqu’un travaille ou attend une réponse, s’il reste un point en attente, si tu as écrit dans son salon, si tu l’as rouvert ou arrêté. Merci à JB (#101).

## 1.50.0

- Telegram: un réglage par bot, « Marquer ce qu’il reformule », dans Réglages > Connexions (coupé par défaut). Activé, ce que l'agent de messagerie transmet à une session (`send_message`, `create_session`) sans recopier les mots exacts de ton dernier message arrive suivi de « [Relayé par l'agent de messagerie : …] ».

## 1.49.1

- Vrais logos des fournisseurs (Anthropic, DeepSeek, OpenRouter, Claude, Gemini) dans l'ajout de compte et sur les comptes à clé API.
- Le compte par défaut est en premier dans Comptes et dans chaque menu de compte.
- Agents externes: l'usage de Codex (pourcentage, durée, remise à zéro, plan) avec sa jauge, et le modèle de Codex se choisit dans la liste de ses modèles au lieu d'un champ libre. Un modèle inconnu donne une erreur claire.

## 1.49.0

- Comptes sur clé API: Anthropic, DeepSeek, OpenRouter, Bedrock ou une adresse compatible, avec la clé dans le coffre et un budget du mois. Les sessions d'un compte s'arrêtent quand son budget est atteint, et la dépense du mois s'affiche dans Comptes. Ajouter un compte ouvre une fenêtre: abonnement Claude ou clé API, puis le fournisseur.
- Un seul menu de compte partout, avec l'initiale de chaque compte: session, agent de pipeline, pipeline, automate. Un agent de pipeline peut tourner sur son propre compte (« Tourne sur »). Une conversation commencée ne passe pas d'un modèle Claude à un autre fournisseur.
- Le coût des autres modèles: DeepSeek, et les noms de modèles d'OpenRouter ou de Bedrock, sont comptés à leur prix, heures pleines de DeepSeek comprises.
- Agents de pipeline réglés comme des automates: rôle, dossier, règles et outils sans accord par agent. `pipeline_send_back` renvoie son travail à un agent avec une note (10 fois au plus), et le modèle de chaque agent se change pour un seul lancement.
- Le go d'un agent arrive aussi sur Telegram, avec Go et Non; les mots répondus au message vont avec.
- Agents externes: Codex et Gemini en session, par ACP, réglés dans leur propre section des réglages. Gemini n'est pas encore testé en vrai.
- Automates: chaque lancement garde le même début de prompt système, donc le cache de l'API sert d'un lancement à l'autre.

## 1.48.0

- Pipelines: un agent qui finit son tour avec une question en attente (`set_pending`), ou dont le tour est coupé ou échoue, est « bloqué » et plus « fini ». Seuls ceux qui l'attendent restent en attente; le chef et le salon disent pourquoi, avec un bouton pour lui répondre. Il repart dès qu'un tour se termine sans blocage.
- Arrêter et Reprendre: un bouton dans la barre, le salon et la page Pipelines coupe les tours en cours et fige le lancement jusqu'à « Reprendre ». Échap dans le salon fait pareil; Échap dans la session d'un agent ne coupe que lui.
- Un compte Claude par pipeline (réglage, et `account` dans `create_pipeline`, `update_pipeline` et `launch_pipeline`), changeable au lancement: toutes les sessions du lancement tournent dessus.
- Plus de salle à part par pipeline: le chef s'assoit dans l'Open Space, la tête de ses agents sur son étiquette, et son icône dit si le pipeline travaille ou t'attend.
- Lancer un pipeline revient au bureau (ou à la liste des sessions) et ouvre sa conversation, seule. Un seul salon ouvert par lancement.
- Le canvas d'un pipeline n'est plus qu'un éditeur; les lancements se lisent dans leur liste, avec leur état au-dessus de la tâche.

## 1.47.1

- Pipelines: les outils d'open-space pour les agents parlent de pipelines et plus d'équipes (`list_pipelines`, `create_pipeline`, `update_pipeline`, `launch_pipeline`, `pipeline_status`, `pipeline_say`, `start_pipeline_agent`), comme les textes qu'ils lisent.
- L'onglet Pipelines prend l'icône Workflow.

## 1.47.0

- Pipelines: un chef d'orchestre et des agents lancés ensemble sur une tâche. Sur un canvas, tu dessines qui attend qui: chaque agent démarre quand ceux qu'il attend ont fini, ou après ton go (cadenas). Annuler et rétablir (⌘Z, ⇧⌘Z), Échap, ⌘D pour dupliquer un agent, positions gardées.
- Agents: une bibliothèque d'agents réutilisables (métier, façon de travailler, modèle, skills, tête), à côté des pipelines. Dans un pipeline, une carte est un agent de la bibliothèque ou un agent ponctuel.
- Salon du groupe: une conversation de groupe où les agents se passent le relais et se taguent. Les demandes (questions, accords, clés, go) arrivent une à la fois avec des flèches pour passer de l'une à l'autre, et « Débloqué » montre qui démarre.
- La saisie du salon est celle d'une conversation: commandes, pièces jointes, @ des agents et des fichiers, et choix du compte de tout le groupe.
- Le menu ⋯ du groupe fait comme celui d'une conversation: renommer, agrandir, sortir dans une fenêtre, chercher (⌘F), clés pour tous les agents, repos (rouvrable) et éteindre (supprimé pour de bon).
- Un pipeline peut tourner plusieurs fois en même temps, chaque lancement avec son salon.
- Automates: un automate peut lancer un pipeline au lieu d'une session, à heure fixe ou par webhook. Supprimer un pipeline met en pause les automates qui le lancent.
- Les agents d'un groupe ne sonnent plus à chaque fin de tour: seul le chef te prévient.
- `os-secret ask` et `os-secret list` ne demandent plus d'accord.
- Pipelines, Agents et Automates partagent la même mise en page centrée; les dashboards ont des marges plus fines, alignées sur l'écart entre les tuiles.

## 1.46.3

- Mes sections: une session éteinte ou supprimée quitte sa section, et celles déjà éteintes en sont retirées au lancement. Un agent qui lit les sections n'y compte plus que les sessions ouvertes.
- Liste des sessions: un tag coupé par « … » montre son nom en entier au survol, même quand il rétrécit après coup (un badge de PR qui arrive).

## 1.46.2

- Liste des sessions: un clic sur les sous-agents d'une carte ouvre aussi la session, comme le reste de la carte. « + 1 autre » déplie toujours la liste.

## 1.46.1

- Tags: une session peut poser ou enlever un tag sur elle-même (outil `tag_session` d'open-space), sans demande de permission.
- `/session-tag`: la session choisit elle-même un tag d'un mot qui dit de quoi parle la conversation, et enlève ceux qui ne collent plus.

## 1.46.0

- Onglet Pages: les artifacts claude.ai s'ouvrent en direct à côté de la conversation, sur la moitié de l'écran comme le navigateur. Un menu passe d'une page à l'autre, et tu colles un lien pour en ajouter une.
- Les pages qu'une session publie (outil claude-artifacts compris) s'ouvrent seules à droite en mode focus, et un lien claude.ai dans la conversation s'ouvre au même endroit.
- Comptes: chaque compte Claude garde sa connexion. Si la page est refusée sur un compte, Open Space essaie les autres et passe sur celui qui y a accès; le choix se fait aussi dans la barre de la page.
- Connexion à claude.ai avec Google ou Apple directement dans l'app.
- Le nombre de pages s'affiche sur l'onglet, même quand il est fermé.

## 1.45.3

- Navigateur: en mode focus, quand la conversation et le navigateur sont côte à côte, l'aperçu de la page s'affiche de nouveau (il restait vide).

## 1.45.2

- Demandes d'accord: avant une modif de fichier, la carte montre ce qui change (l'ancien texte en rouge, le nouveau en vert) au lieu du seul nom du fichier.
- Les agents écrivent une phrase courte juste avant une action qui peut te demander ton accord, et la carte l'affiche au-dessus: tu sais ce qu'ils font et pourquoi.

## 1.45.1

- Fluidité: avec beaucoup de sessions au travail en même temps, la fenêtre ne rame plus. Les messages du serveur sont appliqués par paquets, les roues « au travail » tournent sur la carte graphique et l'heure des messages se formate plus vite. Merci JB.

## 1.45.0

- Styles des fenêtres: une galerie avec un aperçu de chaque style. Tu crées tes propres styles à partir de n'importe lequel (6 couleurs: fond, panneaux, bordures, texte, texte discret, accent), tu les renommes, les dupliques et les supprimes.
- Un style d'origine se retouche directement: il prend un point « modifié » et se réinitialise en un clic.
- Liste des sessions: « Nouvelle section » est un bouton sous tes sections, plus dans le menu de tri, et le menu de chaque section est aligné sur son titre.
- La ligne qui apparaît entre deux fenêtres pour les redimensionner va d'un bout à l'autre.
- Le réglage « Opacité des fenêtres » est retiré: les fenêtres sont opaques depuis la 1.43.

## 1.44.6

- Saisie: taper dans une longue conversation ne recalcule plus le style de toute l'app à chaque touche, la saisie ne rame plus. Merci GC.

## 1.44.5

- Clés: `os-secret list` montre aussi les clés enregistrées que la session peut demander, et les agents la regardent avant de te demander une clé. Ils ne redemandent plus une clé que tu as déjà gardée.

## 1.44.4

- Tags automatiques: une session qui démarre par une commande avec un sujet (« /ticket PROJ-1351 ») est taguée à partir de ce qui suit la commande. Une commande seule (/clear) attend toujours le message suivant.
- Mouvement réduit: plus aucune transition lancée sur chaque élément de la page, l'app ne gonfle plus en mémoire quand le réglage est activé. Merci GC.

## 1.44.3

- Le navigateur partagé et ceux des sessions ne se font plus prendre pour des robots: la plupart des sites protégés par Cloudflare s'ouvrent, et la case « Vérifiez que vous êtes humain » est acceptée quand on la coche.
- « Garde ça connecté »: un agent peut ajouter un site aux sites gardés connectés du navigateur partagé, après ta confirmation (dans Open Space, Telegram ou l'app Claude).

## 1.44.2

- Fichiers dans le fil: une carte de largeur fixe avec une icône colorée par type (document, tableur, archive), le nom sur deux lignes au plus et le type avec la taille dessous, au lieu d'un nom étiré sur toute la largeur.
- Images, vidéos, sons et pages envoyés ont tous la même largeur maximale et ne débordent plus d'une conversation étroite. Plusieurs images s'affichent en vignettes.
- Une vidéo verticale garde sa forme, sans bandes noires. La barre d'un son se remplit pendant la lecture.
- L'aperçu d'une page tient en entier dans sa carte, même dans une fenêtre étroite.

## 1.44.1

- Liste des sessions: un groupement « Mes sections » avec tes propres sections. Tu les crées, les renommes d'un double-clic et glisses les sessions et les sections où tu veux. L'état d'une session ne change pas.
- Dans une conversation, « range-la dans À MEP » la déplace dans cette section. Une section n'est créée que si tu demandes une nouvelle.
- Citer quelqu'un avec @ ne décale plus le curseur dans la saisie.
- La fenêtre « Quoi de neuf » présente la 1.44, et les tests passent sous Windows.

## 1.44.0

- Automates: chaque déclencheur peut choisir l'effort de ses runs (low à max), à côté du modèle. Merci JB.
- Automates: un automate coordinateur peut lancer un de ses automates sur le modèle et l'effort qu'il choisit, pour ce run seulement, sans changer le déclencheur. Merci JB.

## 1.43.1

- Fenêtres côte à côte: elles ne tremblent plus sur un grand écran avec une souris branchée (une barre de défilement apparaissait puis disparaissait en boucle). Merci GC.
- Automates: le démarrage allégé peut aussi couper des skills par nom, pour des runs plus légers. Merci JB.
- Mode focus: le lanceur Nouvelle conversation rangé parmi les fenêtres n'a plus de coins arrondis.
- La pastille du compte est centrée dans son bouton rond.
- Fil façon Claude Code: un espace entre les images ou fichiers joints et le texte du message, alignés à gauche.
- Réglages > Clés: les noms tiennent sur une ligne (le nom complet au survol s'il est coupé), Remplacer et Supprimer deviennent un crayon et une croix.

## 1.43.0

- Nouveau look: header plus sobre, une seule échelle de tailles de texte, survols cohérents, tags et badges bien centrés.
- Thèmes de terminal connus pour les fenêtres et le fil: Dracula, Tokyo Night, Catppuccin, Nord, Gruvbox, Rosé Pine, Night Owl, One Dark Pro, GitHub Dark, Monokai, Pumpkin et 1337. Un thème ne change plus la police, qui se choisit à part (Inter, Geist, système, mono…), tout comme le fil façon Claude Code.
- Redimensionnement: le bord de la liste des sessions et la séparation entre la conversation et le navigateur se glissent, la taille est gardée, et la liste se replie sous un seuil. Double-clic pour revenir à la taille par défaut.
- Sous-agents: rangés sous leur session avec ce que chacun fait, « +N » au-delà de trois, et une option du menu de la liste pour les cacher.
- Listes: le plus récent en haut de chaque catégorie. Les tags passent avant les noms, avec « +N » et une infobulle quand ils ne tiennent pas.
- Filtre de projet: sorti du header, dans le panneau État.
- Fenêtres étroites: la saisie montre l'initiale du compte Claude utilisé quand il y en a plusieurs.
- Téléphone: toutes les fenêtres en plein écran avec la croix en haut à droite, la recherche comprise (« Nouvelle session » fixé en bas), plus de clavier ouvert tout seul, haut et bas de l'écran à la couleur du thème, automates et comptes refaits.
- Notifications: la connexion au serveur et les messages s'empilent en haut, flottants, et disparaissent d'un toucher.
- Automates: un vrai état vide, et les lignes s'ouvrent au clavier.
- La radio (Musique, Spotify) est retirée.

## 1.42.5

- Moins de CPU au repos: la neige du ciel suit le même rythme que la salle, le givre des panneaux n'est refait que quand ce qu'il y a derrière a vraiment changé (merci JB), et la salle passe à 5 images/s quand la fenêtre n'a pas le focus.
- Moins de mémoire dans l'interface: la conversation d'une session fermée est libérée (les 3 dernières restent prêtes), et les caches des personnages ont une limite.
- Moins de mémoire dans le serveur: les sessions terminées ne gardent plus leur fil en mémoire, une recherche dans « Reprendre » s'arrête dès qu'on tape la suite, et oublier plusieurs sessions d'affilée ne relit plus tous les journaux en même temps.
- Serveur: les fichiers joints sont copiés sans bloquer, les gros fichiers non suivis ne sont plus lus en entier, et le fichier des coûts n'est réécrit que s'il a changé.

## 1.42.4

- Navigateur partagé: une liste « Sites gardés connectés » dans Réglages › Sessions › Navigateur. Un site qu'on y ajoute (un hôte par ligne, sous-domaines compris) garde sa connexion comme Google, au lieu d'être déconnecté à la fin de la session qui l'a ouvert et à chaque lancement. Les agents ne peuvent changer ni la liste ni les cookies de ces sites. Merci JB.
- La fenêtre « Quoi de neuf » montre les nouveautés de la 1.42.

## 1.42.3

- Navigateur: on peut zoomer dans la page. Sur Mac, pincer le trackpad zoome autour du curseur (jusqu'à 500 %). Sur téléphone, deux doigts zooment et déplacent la vue, un doigt fait défiler la page. Les clics tombent au bon endroit même zoomé, et un bouton en haut à droite remet la taille normale.
- Usage: la jauge ne dépasse plus 100 %, même quand Claude renvoie un peu plus.

## 1.42.2

- Le serveur ne s'arrête plus quand plusieurs agents tournent en même temps: le compteur de fichiers modifiés d'une session relisait toute sa conversation et celles de ses sous-agents à chaque fin de tour (jusqu'à 3 Go de mémoire). Il ne lit plus que ce qui a été ajouté.
- Chercher un mot courant dans « Reprendre » ne fait plus grimper la mémoire du serveur (1,2 Go avant, une centaine de Mo maintenant).
- Envoi des pièces jointes, copie des fichiers partagés, chargement des fils au démarrage et fichiers Telegram: lus par morceaux au lieu d'être chargés en entier.

## 1.42.1

- Téléphone: toucher un champ dans un navigateur (le partagé compris) ouvre le clavier, et ce qu'on tape arrive dans la page. Le clavier se referme quand on touche autre chose qu'un champ.
- Téléphone (iPhone, iOS 26): le haut de l'app installée n'est plus flouté par la barre d'état. Supprimer l'icône de l'écran d'accueil et la rajouter pour en profiter.

## 1.42.0

- Téléphone: une option « Accès complet » dans Réglages › Appareils, coupée par défaut. Allumée depuis l'ordinateur, le téléphone a tout ce que l'ordinateur a: tous les réglages, les comptes, les clés, le terminal, et le bouton Redémarrer pour installer une mise à jour. Seuls cet interrupteur et l'onboarding restent à l'ordinateur.

## 1.41.3

- Téléphone (iPhone): le clavier ne fait plus remonter l'app hors de l'écran, la zone de saisie reste juste au-dessus.
- Usage: la jauge repasse à 0 dès que sa fenêtre est remise à zéro, au lieu de garder le dernier chiffre (101 %) jusqu'au prochain message.

## 1.41.2

- Téléphone: l'app ajoutée à l'écran d'accueil d'un iPhone se lie aussi. Elle ne voit pas la clé de Safari: on colle le lien du QR code (copié depuis Réglages › Appareils sur le Mac) dans la page « Lier ce navigateur ». Le titre de cette page ne passe plus sous le flou de la barre d'état.
- L'app ne contient plus que son code compilé: depuis la 1.41.0, elle embarquait aussi les sources du repo.

## 1.41.1

- Téléphone: le menu des comptes en haut passe sous la barre, sur toute la largeur et opaque, au lieu de sortir de l'écran.

## 1.41.0

- Téléphone: chaque téléphone se lie par un QR code dans Réglages › Appareils (code à 6 chiffres à valider sur le Mac), avec sa propre clé, révocable. Notifications push même écran verrouillé (Open Space ajouté à l'écran d'accueil), refus d'une demande depuis la notification, app installable. Les téléphones déjà utilisés doivent être liés une fois. Merci Quentin.
- Terminal intégré: des onglets de terminal en bas de chaque session (réglage Terminal, « Dans Open Space »), et un bouton Lancer sur les blocs de commandes (un clic colle, Maj+clic lance). Merci Quentin.
- Pull requests: une session lie et suit sa PR (gh pour GitHub, gt pour Gitea / Forgejo, forge à activer dans Réglages › Connexions). Open Space la relit chaque minute sans token et ne réveille la session que si la CI échoue ou qu'on demande des changements. Merci Quentin.
- Ouvrir dans…: le menu d'une session ouvre son dossier dans le Finder, un terminal, VS Code, Cursor ou Zed.
- Raccourcis: chaque raccourci se change dans Réglages › Raccourcis (un raccourci déjà pris est refusé). Merci Quentin.
- Réglages › Journaux: les erreurs du serveur et les notifications passées, clés et dossier personnel masqués. Merci Quentin.
- Usage: les dernières 24 h, les totaux, le coût par type et la part de chaque modèle ; minuteur du cache en option dans Réglages › Sessions. Merci Quentin.
- Les sons (mp3, m4a, wav…) se lisent dans un petit lecteur dans la conversation.
- Téléphone: plus de flou derrière les panneaux. Réglages: la croix en haut à droite sur écran étroit. Dashboards: « Nouveau dashboard » passe dans le menu ⚙.
- Sélecteur de dossiers: les dossiers récents d'abord, les dossiers de build cachés. Tests Windows plus stables. Merci Quentin.

## 1.40.0

- Automates : un automate peut lancer les automates que tu lui listes (« Peut lancer », dans ses permissions), pour les chaînes coordinateur et workers. Le reste reste bloqué depuis un run, merci JB.
- Comptes : chaque compte se renomme (crayon au survol), le compte principal compris. Un nom vidé redonne « Compte principal ».
- Comptes : se connecter, changer de compte et se déconnecter du compte principal se fait dans Réglages › Comptes ; la ligne en double d'À propos est retirée.

## 1.39.0

- Comptes Claude : plusieurs comptes connectés en même temps. Ajoute-les dans Réglages › Comptes (connexion dans le navigateur) ; chaque compte a son propre dossier de config Claude Code, et plugins, MCP, hooks, mémoire et conversations restent les mêmes pour tous.
- En haut, le compte des nouvelles sessions se change en un clic, avec l’usage 5 h de chaque compte ; l’anneau d’usage montre celui du compte par défaut.
- Une session peut changer de compte (réglage de la session) : elle repart dessus avec la même conversation. Le lanceur choisit aussi le compte de la nouvelle session.
- Bascule à la limite : quand un compte arrive à sa limite d’usage, les nouvelles sessions et celles qu’elle a arrêtées continuent sur un autre compte connecté (réglage, actif par défaut).
- Automates : un compte pour tous les automates (Réglages › Comptes) ou pour un automate en particulier.
- MCP : `list_accounts`, `switch_account` et le champ `account` de `create_session` et des automates ; un compte inconnu ou pas connecté est refusé, jamais remplacé par un autre.

## 1.38.0

- Telegram : la réponse d'une session revient dans le chat après un message envoyé, même en Remote Control. Les longs messages sont découpés (fichier joint au-delà de 4 messages), « en train d'écrire » reste affiché sans geler le bot, et une limite de Telegram est attendue au lieu de perdre le message.
- Telegram : les boutons d'une vieille demande répondent « Demande expirée. » au lieu d'agir sur la mauvaise.
- Telegram : l'assistant connaît l'heure, tes sessions, tes dossiers et le message que tu cites. Il suit ou met en sourdine une session (`/mute`, `/unfollow`, qui l'emporte sur le suivi automatique) et repart de zéro après 2 h sans message.
- Telegram : les vocaux sont transcrits sur le Mac (ffmpeg puis yap, rien ne part ailleurs). Sans yap, le bot le dit.
- Telegram : une réponse citée à une notification est renvoyée à la session qui l'a envoyée.
- Automates : le vrai statut de chaque run (fini, échoué, coupé), avec une alerte macOS et Telegram en cas d'échec. Un run manqué (Mac éteint) est signalé, avec « Rattraper ».
- Automates : un automate désactivé ne part jamais. Pause globale dans Réglages › Connexions.
- Automates : une session lancée par un automate ne peut plus créer, modifier, lancer ni supprimer d'automate ; une session normale ne peut ni en supprimer ni changer son prompt, son dossier ou son mode.
- Automates : une demande d'accord sans réponse est refusée au bout de 10 min au lieu de bloquer le run.

## 1.37.8

- Telegram : demande à l'assistant de changer de modèle (« passe sur opus ») : il passe sur haiku, sonnet ou opus dès ton message suivant, et garde la conversation (outil `set_model`).

## 1.37.7

- Telegram : un lien qu'une session écrit `[libellé](https://…)` arrive comme son libellé, qu'on touche pour l'ouvrir, au lieu des crochets et de l'adresse entière. Les adresses nues restent cliquables. (PR #84 de JbPons)

## 1.37.6

- Automates : ton propre lancement (« Lancer maintenant », /run sur Telegram, bouton ↻ d’un mod) part toujours, même si le run d’avant travaille encore ; l’horloge attend que les deux aient fini.
- Telegram : un run auquel tu as répondu ou dont tu as répondu à la question depuis le chat te prévient quand il a fini, même si son automate ne prévient pas d’habitude.
- `finish_run` prend `quiet` : un run sans rien pour toi ne t’envoie pas « terminé » (ses fichiers et ses erreurs arrivent toujours). (PR #65 de JbPons)

## 1.37.5

- Automates : un run qui attend seulement ta réponse à sa question (AskUserQuestion) ne bloque plus son automate, le suivant part, et ta réponse arrive quand même au run qui l’a posée. Un seul run de ce genre à la fois par automate ; une demande d’accord, de clé ou d’un serveur MCP bloque toujours. (PR #63 de JbPons)

## 1.37.4

- Réglages, Clés : la question « Supprimer … ? » prend toute la ligne de la clé, au lieu d’élargir la colonne des boutons et d’écraser les noms des clés lettre par lettre.

## 1.37.3

- Reprendre : la recherche trouve aussi une conversation par ses tags (une clé de ticket mise seulement en tag), en tête de liste. Une session qui quitte Open Space garde ses tags : ils s'affichent dans la liste et reviennent quand on la reprend.

## 1.37.2

- Clés : la consigne des agents leur dit de ne pas lister les processus avec leurs arguments (`ps aux`, `pgrep -fl`) pendant un `os-secret run` : sur macOS, ils montrent aussi l'environnement, donc la clé.

## 1.37.1

- Téléphone : l'interface prend tout l'écran, plus de bande du ciel sous la barre d'état ni sous la barre du bas.
- Téléphone : le fond est le bleu de nuit d'Open Space au lieu du ciel du thème (plus de lave du donjon).
- Réglages, Clés : plus de filtre Toutes / Partout / Ce projet, la portée de chaque clé est déjà dans sa ligne.

## 1.37.0

- Coffre de clés : une clé collée dans la carte d'un agent (`os-secret ask`) peut rester pour cette session (par défaut), ce projet ou partout, choisi clé par clé dans la même carte. Elle va dans le coffre de l'app, chiffrée par ton système (le Trousseau sur macOS), et les agents la reçoivent par son nom sans jamais voir la valeur. Une clé déjà enregistrée repasse par la carte tant que tu n'as pas coché « Toujours pour ce projet » ; une session lancée par un agent ou par `/new` sur Telegram te redemande toujours, et un run d'automate ne reçoit que les clés de son automate.
- Réglages, Clés : toutes les clés au même endroit (sessions, projets, automates, mods), avec leur portée, qui les a utilisées et quand, Remplacer et Retirer. Les anciens `trigger-keys.json` et `mods-env.json` sont migrés dans le coffre au premier lancement.
- `os-secret` : `ask` prend la clé enregistrée ou la demande, `ask --again --why` quand une clé ne marche plus, `file NOM -- commande` pour un outil qui veut un fichier (une clé `.p8`), effacé à la fin. `run` masque aussi les valeurs sur plusieurs lignes, et `env` refuse d'écrire un `.env` que git n'ignore pas.
- Sans l'app (`npm start`), le serveur dit que les clés du coffre sont hors d'atteinte au lieu de lancer un run sans elles. Sur Windows et Linux, les réglages disent que les clés sont chiffrées sur le disque mais lisibles par un programme lancé sous ton compte.
- App macOS durcie : elle ne se lance plus comme Node ni avec un débogueur, ne charge que son propre code signé, et n'accepte plus de bibliothèque signée par un autre.
- Automates, Départ allégé : un automate peut partir sans des plugins, des serveurs MCP, des `CLAUDE.md` ou la mémoire auto dont ses runs n'ont pas besoin (le premier contexte d'un run passe de 127k à 48k jetons). Une session qui règle un automate par le MCP n'écarte que des `CLAUDE.md` de projet, jamais ceux de `~/.claude`. (PR #62 de JbPons)

## 1.36.6

- Téléphone : la page d'un dashboard défile enfin ; chaque mod prend toute sa hauteur au lieu d'attraper le glissé.
- Téléphone : plus de zoom quand on touche un champ, et le texte ne grossit plus tout seul dans la file d'attente.
- Téléphone : la touche retour va à la ligne, le bouton envoie.
- Téléphone : ouvert depuis l'écran d'accueil, l'interface laisse la place de l'encoche et de la barre du bas.
- À toi : la session qui attend depuis le moins longtemps est en haut (une session bloquée reste en tête).

## 1.36.5

- Telegram : quand un agent attend une clé (`os-secret ask`), le bot nomme les clés et à quoi elles servent ; tu peux répondre à son message avec leurs valeurs (une par ligne). Ton message est effacé aussitôt et la clé va seulement dans le coffre de la session, jamais dans la conversation de l'agent. Une réponse qui arrive trop tard, même après un redémarrage d'Open Space, est effacée elle aussi et n'est passée à personne. (PR #61 de JbPons)

## 1.36.4

- Téléphone : sur un écran tactile de téléphone, Open Space s'ouvre sur la liste des sessions (le mode focus) au lieu de la salle ; une session ouverte prend tout l'écran et la croix ramène à la liste. Le header ne garde que Dashboards, Sessions, Mods, Recherche et Réglages, sans radio. L'interface va d'un bord à l'autre, sans espace ni arrondi autour des blocs, et l'état de la session est à côté de son nom. Une fenêtre de Mac rétrécie garde l'interface habituelle.

## 1.36.3

- Dashboards : en fenêtre étroite (moins de 960 px), ils restaient vides quand une session était sélectionnée.
- Téléphone : les mods et les dashboards s'affichent, servis par `tailscale serve` sur `https://<ton-mac>.<tailnet>.ts.net:8443` (sur le téléphone, les mods partagent cette origine entre eux, toujours séparée d'Open Space).

## 1.36.2

- Téléphone : l'app lancée depuis le Dock voit enfin Tailscale (son outil en ligne de commande ne répondait pas sans terminal, d'où « Tailscale est arrêté ou déconnecté »).

## 1.36.1

- Téléphone : Open Space s'ouvre dans le Safari de ton téléphone, où que tu sois, par Tailscale (installé sur le Mac et sur le téléphone, même compte, HTTPS activé dans la page DNS de la console Tailscale). Le réglage Téléphone (Automates et connexions) lance `tailscale serve` en https sur `https://<ton-mac>.<tailnet>.ts.net` : le serveur reste sur 127.0.0.1, seuls tes appareils Tailscale y arrivent, et chacun doit d'abord être autorisé par le lien que le réglage donne à copier. Couper le réglage ferme l'adresse. Les mods ne s'affichent pas encore sur le téléphone.
- Panneau État : une carte À finir repliée tient sur deux lignes, + N autres pour déplier ; le tag n'est plus coupé quand il a la place.
- CI Windows réparée : la suppression d'un worktree encore occupé est réessayée.

## 1.36.0

- À finir : le panneau État et le mode focus rangent à part les sessions lues qui laissent quelque chose à faire : ce que l'agent dit rester à faire et que toi seul peux régler (outil MCP `set_pending` : une clé à fournir, une version à publier), puis ce que git dit de leur dossier (« Commiter 2 fichiers », « Pousser 3 commits »). « Prêtes » devient « Terminées » et ne garde que les sessions où il ne reste rien. Dans la session, un bandeau « À finir » au-dessus du champ rappelle ces lignes : « Plus tard » la range dans Terminées jusqu'à ce que ça change, la croix retire une ligne pour de bon (l'agent ne peut plus la remettre). Au travail passe en tête du panneau, et les tags d'une ligne ne sont plus coupés.
- Limite d'usage : une session arrêtée par la limite de 5 h (ou de la semaine) se met en pause au lieu d'échouer, et reprend seule une minute après l'heure de remise à zéro, en disant à Claude de continuer où il en était (et de recréer ses réveils `/loop` ou cron, perdus pendant la pause). Le panneau État la garde dans « Au travail » avec « en pause jusqu'à 19:00 », sa bulle le dit, et un bandeau au-dessus du champ propose « Reprendre maintenant ». Ce qui est envoyé entre-temps attend dans la file et part à la reprise. La pause survit à un redémarrage d'Open Space. Le réglage Claude Code « Reprendre à la fin de la limite » (`autoContinueAtUsageLimit`) n'a rien changé à ces tours en `-p`, d'où cette reprise côté Open Space.
- Champ de message : « @ » propose aussi, après les autres sessions, les fichiers et dossiers du dossier de la session (ou de celui choisi dans le lanceur), écrits comme Claude Code les lit (`@src/app.ts`, `@"docs/mes notes.txt"`). Un chemin tapé à la main n'est plus pris pour une session : `@src/app.ts` ne réveille plus une session nommée `src`.
- Copier : une sélection qui contient des liens d'un message les garde en Markdown, `[texte](adresse)`, au lieu des seuls mots visibles ; un collage riche (Slack, Notion) garde les liens.
- Menu du modèle : ses interrupteurs ne prennent plus le style de ceux des réglages.

## 1.35.7

- Navigateur d'une session : une session peut passer sur « Mon Chrome » avec l'outil MCP `switch_browser`, seulement quand tu le lui demandes. Claude Code te demande toujours ton accord, même en mode auto : la demande « Changer de navigateur » arrive dans Open Space, sur Telegram et dans l'app Claude avec Remote Control. Une fois validée, la session est relancée sur Chrome à la fin de son tour et reprend seule.
- Automates : réglage « Navigateur pour tes comptes » (comme les réglages, navigateur partagé ou Mon Chrome), pour un `/tz-arcade` du matin dans ton Chrome par exemple. Il se règle dans Open Space seulement, jamais depuis une session.
- Mon Chrome : Open Space ouvre Chrome en arrière-plan s'il est fermé quand une session démarre avec (macOS).

## 1.35.6

- Navigateur intégré, comme Claude in Chrome : quand un agent travaille dans un navigateur, un liseré à sa couleur entoure la page et son curseur glisse vers chaque clic, avec ce qu'il fait à côté (Clique, Tape, Attend, Ouvre la page…) et un cercle au clic. La couleur vient de son prénom, comme les tags, assez foncée pour du texte blanc. Les clics des sessions et des testeurs passent par Open Space pour être vus. Le réglage « Curseur de l'agent » (Navigateur) cache curseur et liseré.
- MCP : `delete_trigger` supprime un automate.

## 1.35.5

- Fast mode : un interrupteur dans le menu du modèle (lanceur et sessions), pour les modèles qui l'acceptent (Opus, Fable). Une icône s'affiche alors devant le modèle. Si Claude Code ne le sert pas (pas de crédits d'usage, limite atteinte), la raison s'affiche sous l'interrupteur (PR #56 de JB).

## 1.35.4

- Bulles d'aide : survoler une icône (Réglages, Focus, Mods, Interrompre…) affiche son nom après un court instant, aux couleurs d'Open Space et sans sortir de la fenêtre. Elle s'affiche aussi au clavier (Tab) et se ferme avec Échap (PR #54 de Guillaume).
- MCP : `rest_session` met une session au repos, comme le bouton Repos, et libère sa place parmi les sessions actives. Le bot Telegram s'en sert quand tu lui demandes de faire de la place ; `stop_session` interrompt seulement le tour (PR #53 de Guillaume).
- Guide d'utilisation en français et en anglais dans `docs/guide/` : sessions, automates, Telegram, clés, serveur MCP, mods, variables d'environnement (PR #55 de Guillaume).

## 1.35.3

- Message replié d'un sous-agent : le titre « Message de … » reste sur une ligne. Avant, un aperçu long l'écrasait jusqu'à une lettre par ligne.

## 1.35.2

- Message envoyé pendant qu'une session travaille : il attend de nouveau dans la file, au-dessus du champ, et part à la fin du tour. « Envoyer maintenant » interrompt le tour et l'envoie tout de suite. Avant, il se glissait dans le tour en cours et passait souvent inaperçu.
- Image en grand : un clic zoome là où on clique, un autre dézoome, glisser déplace l'image zoomée. Plus de défilement parasite, et la barre « Ouvrir l'original » et la croix restent lisibles par-dessus l'image.

## 1.35.1

- Mods : les réglages d'un mod choisissent ce que fait son bouton ↻ : recharger la page, ou relancer un automate. Dans ce cas le bouton tourne pendant que l'automate travaille, puis la page se recharge à la fin du run. Le rafraîchissement tout seul (toutes les 5 min…) ne fait toujours que recharger, pour ne pas lancer une session à chaque fois.

## 1.35.0

- Dashboards : un point orange suit ce qui a du nouveau, sur le bouton Dashboards, sur l'onglet du dashboard qui contient le mod, puis à côté du titre de sa tuile jusqu'au survol. Les onglets et boutons des dashboards montent dans la barre du haut, à la place de la radio et des projets (la musique continue) : la grille gagne une ligne.
- Automates : la liste est rangée en « Programmés » et « Par webhook », les actifs en haut et ceux en pause en bas ; chaque groupe se replie, et le navigateur s'en souvient.
- La jauge d'usage n'affiche plus la fenêtre « 7 jours, inclus » (overage included), qui doublait celle de Fable.
- os-secret dans le navigateur : `os-secret auth` connecte le navigateur de la session à un site en basic auth, `os-secret type` tape une clé dans le champ mot de passe cliqué, `os-secret cookie --shared` pose un cookie dans le navigateur partagé. Les serveurs Playwright passent par un filtre qui remplace les clés par `<secret>NOM</secret>` (PR #39 de Jean-Baptiste).

## 1.34.1

- Dashboards par un agent : le serveur MCP open-space sait lister, créer, ranger et supprimer les dashboards (`list_dashboards`, `save_dashboard`, `delete_dashboard`). « Prépare-moi un dashboard avec mes chiffres et mes avis » suffit : l'agent choisit les mods, leur place et leur taille sur la grille.

## 1.34.0

- Dashboards : un bouton à droite des pièces ouvre tes mods rangés sur une grille de 12 colonnes, en pleine page, qui défile vers le bas. On glisse un mod par son titre, on le redimensionne par son coin, les autres se poussent et remontent, comme dans Grafana. Plusieurs dashboards en onglets (double-clic pour renommer), gardés dans les réglages. Un mod sur un dashboard reste ouvrable en fenêtre, et inversement.
- Focus : un « + » par projet et Alt+1…9 pour y lancer une session, sans voler les caractères quand on écrit (PR #51 de Quentin).
- Reprendre : la liste des conversations défile jusqu'en haut, et un badge « archivée » marque celles archivées dans Claude Desktop (PR #49 et #50 de Quentin).
- Sélecteur de dossier : la liste tient dans le lanceur (PR #48 de Quentin).
- Visionneuse : zoom à la molette et au pinch sur les images ; libellé de la fenêtre de quota seven_day_overage_included.

## 1.33.1

- La fenêtre se rouvre où on l'a laissée, à sa taille, maximisée ou non, même après une mise à jour ou un arrêt de Windows. Si son écran a été débranché, elle revient sur un écran visible (PR #46 de Quentin).
- Windows : les mises à jour s'installent sans aucun écran et l'app se rouvre seule, comme sur Mac. Une ancienne install pour tous les utilisateurs est retirée une fois, les données restent (PR #47 de Quentin).

## 1.33.0

- La fenêtre « Quoi de neuf » présente les nouveautés des 1.32.2 à 1.32.4 : chaque mode garde sa disposition, vidéos et PDF à ouvrir, réponse dans la question à côté, 12 sessions avec mise en veille, mods qui lancent un automate, navigateurs muets.

## 1.32.4

- Un clic sur le fond ferme tout ce qui est rangé dans la grille, conversations et mods ; les fenêtres libres restent où elles sont.
- Mods : un mod peut lancer un automate. Son `mod.json` nomme le déclencheur (`trigger`), la page l'appelle avec `OpenSpace.runTrigger()`, et Open Space demande de confirmer avant de lancer. Le mod Sécurité s'en sert pour son bouton « Fixer les erreurs ».
- Corrigé : avec seulement des mods rangés, ils gardent leur place dans la grille au lieu de passer en fenêtre libre ; les fichiers envoyés (PDF, zip) ne s'étirent plus à la hauteur des vidéos.

## 1.32.3

- Question à côté (/btw) : un champ « Répondre… » en bas de la carte pour continuer l'échange, qui garde ce qui s'est dit jusqu'à ce qu'on la ferme.
- Jusqu'à 12 sessions en même temps (8 avant). À la limite, la session qui attend depuis le plus longtemps est mise en veille pour faire de la place : un automate ou une nouvelle session ne sont plus refusés tant qu'une session ne fait rien. Elle reprend sa conversation au message suivant.
- Automates : chaque run dit où il en est, en cours, attend ta réponse ou fini, au lieu de rester sur « lancé ».

## 1.32.2

- Fenêtres : chaque mode garde sa grille. Passer du mode focus à la salle (bureau, repos, automates) et revenir retrouve les fenêtres où on les avait laissées, et bouger une fenêtre ou un mod d'un côté ne change plus la disposition de l'autre.
- Pièces jointes : elles tiennent sur une ligne qui défile au lieu de pousser la conversation, une vidéo montre sa première image, et un clic sur une vidéo ou un PDF l'ouvre en grand avant l'envoi.
- Les fichiers qu'on envoie s'affichent dans la conversation : vidéos en vignettes à lire en grand, PDF dans la visionneuse, sons, textes et images à ouvrir, le reste à télécharger.
- Les navigateurs intégrés n'ont plus de son : une vidéo ou une musique qu'un agent teste ne sort plus à fond dans les haut-parleurs.
- Vient de la PR de GC : Open Space répond aux demandes des serveurs MCP qui posent une question en cours de route (élicitation).

## 1.32.1

- Mods : chaque mod est servi à une adresse à lui (`<mod>.localhost`, sur le port d'Open Space + 2), qui n'est ni celle d'Open Space ni celle d'un autre mod. Il peut donc intégrer un lecteur YouTube, Spotify, une carte ou tout site qui accepte d'être intégré. Un site qui le refuse reste vide : le guide du kit dit à l'agent de proposer un lien à la place.

## 1.32.0

- Un seul modèle de fenêtre : une conversation ou un mod glissé vers les autres se range dans la grille, tiré dehors il flotte. La bascule Grille / Libre disparaît. Un mod rangé ne recharge pas sa page. « Ranger les fenêtres » dans ⌘K.
- Mode focus : la liste se groupe par état ou par projet (icône filtre), sur deux lignes avec les tags en entier. La session qu'on vient d'ouvrir reste à sa place dans « À toi ». En vue Tout, chaque fenêtre dit son projet.
- En-tête : la jauge montre deux anneaux, les 5 heures et la plus remplie des limites longues. Le bouton Équipe part dans les Réglages, la radio se coupe dans Réglages > Apparence.
- Haut des fenêtres allégé : Agrandir, Sortir et Renommer dans ⋯, renommer aussi au double-clic sur le nom. Interrompre passe dans le champ, à la place d'Envoyer quand le champ est vide. Les tags s'ajoutent dans un petit champ à part. L'en-tête des mods a la même hauteur et les mêmes boutons que celui des conversations, avec ⋯.
- Réglages réorganisés : Général, Apparence (thème, ambiance, « Cacher les prénoms » dans la salle, radio), Sessions, Claude, Dossiers et notes, Automates et connexions (Telegram et accès externe y passent), Usage, Raccourcis, À propos.
- Salle : le panneau État se redimensionne (poignée en haut à droite, double-clic pour revenir), la carte des automates dit combien sont actifs et quand part le prochain. « Lire X » dans la liste des choses à faire.
- Telegram : une session lancée depuis le bot n'est plus suivie quand Remote Control est allumé, `/follow` et `/unfollow` choisissent.
- Corrigé : Échap sur la jauge n'interrompt plus la session ouverte, l'en-tête reste au-dessus des fenêtres flottantes, qui ne passent plus dessous, et le bouton rafraîchir d'un mod tourne pendant le chargement.
- Vient des PR de Quentin et GC : Reprendre liste les conversations de Claude Desktop et les reprend dans leur worktree, sur leur branche, avec une fusion vers la branche d'où elles sont parties ; un `/clear` retire les tags de la session et en propose de nouveaux au premier message.

## 1.31.0

- Quoi de neuf : à la première ouverture d'une nouvelle version, une fenêtre montre ses nouveautés, avec un dessin, ses points forts et un bouton vers chaque fonction quand il y en a un. Elle ne revient pas sur un patch de la même version, et se rouvre depuis Réglages > À propos.
- L'onboarding refait : la salle dessinée dès l'accueil (au travail, t'attend, fini), puis une étape Découvrir après les réglages : sessions en parallèle, automates et Telegram, mods, navigateur en mini-fenêtre, Tab, mode focus et fenêtres sorties. On peut la passer, et on peut la refaire depuis Réglages > À propos (« Revoir la visite »).
- Sortir une version : une version mineure doit avoir ses nouveautés dans la fenêtre, et les tests échouent tant qu'elles manquent.

## 1.30.1

- Le message écrit dans « Nouvelle conversation » reste quand on va voir une session et qu'on revient (N).
- Suggestions de message : elles arrivent aussi sur les comptes où Anthropic ne les a pas encore ouvertes (le réglage force `CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION`).
- Vient de la PR de GC : l'icône du Dock à la taille et à l'arrondi des autres icônes macOS.

## 1.30.0

- Sortir une fenêtre : une conv, un mod ou le navigateur sort d'Open Space dans sa propre fenêtre, gardée au-dessus des autres apps (même en plein écran) ou non, et revient d'un clic.
- Tab masque tout sauf la salle : l'en-tête, les états, les convs, le lanceur et les mods. Un rappel en haut à droite dit comment tout réafficher, puis s'efface quand la souris ne bouge plus.
- Tag auto : une consigne libre dans les Réglages (« si on parle d'un ticket, mets sa clé »), visible quand le tag auto est allumé.
- Mods : `OpenSpace.store` garde leurs données (une check-list, un post-it) d'une ouverture à l'autre, et la fenêtre d'un mod n'est plus plus haute que son contenu.
- `create_mod` appelé depuis une session : la session construit le mod elle-même au lieu d'en lancer une autre.
- Vient des PR de JB et GC : suggestions de message prises avec Tab, comme dans Claude Code ; `/clear` vide le fil ; limite hebdo Fable dans l'en-tête ; agents des workflows parmi les sous-agents ; CI Windows réparée.

## 1.29.1

- Une session peut t'envoyer un fichier sur Telegram tout de suite (`send_file` du MCP), au seul bot que tu as ou à celui que tu nommes ; avec plusieurs bots, elle te demande lequel. Elle ne crée plus d'automate pour un envoi ponctuel : `create_trigger` est réservé aux tâches qui reviennent ou qu'un webhook lance.

## 1.29.0

Vient de Mouhrad, repris pour servir à tout le monde :

- Déclencheurs : une session qui part toute seule, à heure fixe (cron à 5 champs, heure locale) ou quand un autre programme appelle son webhook (un ticket Jira assigné, par exemple). Un déclencheur a un nom, un dossier de projet, un message de départ, et au choix un agent de l'équipe, un rôle Claude Code (`.claude/agents/<rôle>.md`, lancé avec `--agent`), un modèle, un mode de permission et Remote Control (allumé par défaut : on suit et on valide depuis l'app Claude du téléphone). Ses runs sont des sessions Open Space normales, créées comme depuis la page (mêmes règles de confiance des dossiers) : on y répond, on valide, on reprend. Ce qu'il fait sans demander : des règles de permission de Claude Code (`Edit`, `Bash(git push *)`), avec des raccourcis (lire le code, modifier les fichiers, scripts npm, commit, push, ouvrir une PR) et la liste modifiable ligne à ligne ; données à ses sessions avec `--allowedTools`, en plus de leur mode. Une session ne peut pas les régler par le MCP, et un test n'en utilise aucune. Un webhook lance une session par appel, jusqu'à 3 en même temps ; les appels suivants attendent leur tour dans l'ordre, affichés « en attente » et annulables. Un déclencheur à heure fixe fait un run à la fois : tant que le précédent travaille ou attend un accord, le départ suivant est sauté et noté. Ses clés : données à chaque run, qui s'en sert avec `os-secret` sans voir leur valeur ; gardées dans `trigger-keys.json` du dossier d'Open Space (lisible par ton compte seul), jamais relues par la page une fois enregistrées, seulement remplacées ou retirées.
- Connexions : un bot Telegram (le token de @BotFather, puis `/start <code>` pour relier ta conversation) te prévient de ce que les sessions attendent, avec des boutons pour répondre, des fins de run et des fichiers qu'elles envoient. Tu réponds à un message pour écrire à sa session, tu lances avec `/run`, `/new`, `/stop`, `/remote`, ou tu parles normalement : un petit agent (Haiku) pilote Open Space pour toi (« où en est JD ? », « dis-lui d'ajouter les tests »), sans jamais valider une permission. Une réponse donnée dans Open Space retire les boutons sur Telegram. Chaque déclencheur choisit ses bots ; un bot peut aussi suivre toutes les sessions. Plusieurs bots, suppression confirmée. Slack et Discord à venir. Seul appel sortant d'Open Space, vers Telegram, et seulement quand un bot existe.
- Les sessions ne peuvent plus lire ni modifier les clés d'Open Space (clés des déclencheurs, clé MCP, secret de jumelage) avec leurs outils de fichiers.
- Le webhook : `POST http://127.0.0.1:<port>/hooks/<id>/<jeton>`, un jeton long et aléatoire par déclencheur, corps de 64 Ko au plus, donné à la session comme donnée encadrée et jamais comme consigne. Le serveur reste sur 127.0.0.1 : pour Jira ou un autre service en ligne, il faut un tunnel (cloudflared, ngrok) vers cette adresse.
- Le panneau Automates (bouton à robot de l'en-tête, toujours là), rangé comme les Réglages et l'Équipe, gère les déclencheurs : liste, création, modification (enregistrée toute seule), suppression, l'adresse du webhook à copier, et les derniers runs avec un lien vers leur session. Une barre sous l'en-tête dit où en est le déclencheur (prêt, en pause, au travail, attend ton accord) et le pilote : Lancer maintenant, Mettre en pause ou Reprendre, et Arrêter tant que la session de son dernier run travaille. Un déclencheur webhook peut aussi simuler un appel avec un faux corps, en mode plan : la session dit ce qu'elle ferait sans rien modifier.
- La salle des serveurs accueille les sessions lancées par un déclencheur, en robots (une couleur par rôle ou par déclencheur) : un clic ouvre leur panneau de session comme pour les autres. Elle, son portail et le droïde existent dès qu'il y a un déclencheur ou un dossier de runs externes.
- Le serveur MCP `open-space` est donné à chaque session (sauf celles d'un dossier pas approuvé) : lister, créer, modifier et lancer des déclencheurs, créer une session, ajouter un agent à l'équipe, lire et changer quelques réglages d'affichage. Jamais les clés, les dossiers autorisés, la sécurité ni la confiance des dossiers ; chaque appel passe par les permissions de la session. Par exemple, une session à qui on parle domotique depuis longtemps peut proposer de créer un agent dédié, puis le faire.
- Accès externe au MCP : un autre programme de l'ordinateur (un bot Telegram, un script) peut piloter Open Space avec les mêmes outils, par une adresse à clé générée à la demande dans le panneau Automates (désactivé par défaut, « Régénérer » révoque l'ancienne clé, toujours sur 127.0.0.1). Le panneau donne l'adresse, la configuration MCP et la commande `claude mcp add` à copier. Ce programme peut aussi suivre les sessions et leur répondre (`list_sessions`, `send_message`, `answer_permission`, `stop_session`) : un bot Telegram relaie ainsi les demandes de permission et les réponses. Une session n'a jamais ces outils, et une demande de clés ne se répond que dans Open Space.
- Runs externes, en option : le réglage « Dossier des runs externes » (Réglages > Notes, vide par défaut) montre en lecture seule, dans la salle des serveurs, les `claude -p` qu'un autre programme lance hors d'Open Space. Contrat réduit au générique : un fichier `runs/<id>.json` (ou `state/runs/<id>.json`) par run avec `id`, `sessionId` (passé en `--session-id`), `cwd`, `status` (`running`, `done`, `failed`), `pid`, `startedAt`, `endedAt`, et `role` et `task` facultatifs ; les rôles sont lus dans `.claude/agents/*.md` du dossier. Le fil d'un run et de ses sous-agents se lit dans son transcript Claude Code.
- Un portail relie l'open space et la salle des serveurs : un anneau dressé à l'avant de la salle, un vortex dedans ; un clic, une colonne de lumière, et on arrive dans l'anneau jumeau de l'autre salle.
- Le droïde des automates roule de salle en salle (par la porte ou le portail), fait bip de temps en temps, et ouvre le panneau des automates au clic. Il se règle dans l'équipe, à côté de l'animal : dôme rond, tête carrée ou sphère, sa couleur, ou aucun.
- Mods par le MCP : `list_mods`, `create_mod` (comme « Nouveau mod »), `update_mod` (la session du mod fait le changement) et `delete_mod` (à la Corbeille). Le bouton Mods de l'en-tête n'a plus que son icône, comme les autres.
- Plafonds d'un automate, chacun facultatif : un coût (en dollars, estimé au prix public d'après les tokens de chaque réponse) et un temps (en minutes). Passé l'un d'eux, le run s'arrête et se ferme, et son fil dit pourquoi. Réglables sur sa page ou par le MCP (`maxCost`, `maxMinutes`).
- Le fichier des chiffres (Réglages, rubrique renommée « Notes ») et son panneau disparaissent : l'objet de la salle ouvre les mods, et des chiffres se font maintenant en mod.
- Réglages d'un mod : nom, description, icône, rafraîchissement automatique et variables d'environnement que sa page demande.
- Le contour au survol suit la forme dessinée par le thème : l'objet des mods, le portail, le tableau, le poste de l'utilisateur (laptop, grimoire, journal de bord…) et la porte.

## 1.28.0

- Mods : des petites fenêtres que tes agents fabriquent pour toi. Le bouton Mods, à côté d'Équipe, ouvre la liste de tes mods et un champ « Nouveau mod » : tu décris ce que tu veux (« mes coûts Claude de la semaine », « un minuteur pomodoro »), une session le fabrique dans son propre dossier et la fenêtre s'ouvre dès qu'il est prêt.
- Une fenêtre de mod se déplace, se redimensionne, se replie, se recharge et se ferme ; elle prend le style, l'opacité et le contour de tes fenêtres, et la hauteur de son contenu. Le crayon rouvre la session qui l'écrit pour le modifier.
- Les mods sont aussi dans ⌘K, et un point sur le bouton Mods (comme le « ! » de l'objet de la salle) dit quand les données d'un mod fermé ont changé.
- Un kit pour les agents : des composants testés de 240 à 960 px (chiffres clés, courbes, barres, jauges, listes, tableaux, états vide, chargement et erreur), leur galerie, et un guide que chaque session de mod suit. Un mod peut lire tes sessions, ton quota et tes coûts.
- Chaque page de mod tourne isolée, sans accès à Open Space ni à ses cookies.
- Dans la salle, l'objet des chiffres devient celui des mods et ouvre leur fenêtre : la télé du bureau descend un peu, et chaque thème a le sien (hologramme, borne d'arcade, grimoire, planches de surf, carte au trésor, cabane à oiseaux, terminal). Les décorations de fête du mur gauche s'en écartent. Le fichier de chiffres des Réglages reste une carte de la fenêtre des mods.

## 1.27.4

- Récap de la semaine : la flèche « Semaine précédente » ne fait plus planter l'affichage.

## 1.27.3

Vient de Mouhrad :

- Les worktrees faits à la main (`git worktree add`) ne sont plus proposés comme des projets à part dans le choix du dossier, et une session lancée dans l'un d'eux est rangée dans son projet principal (filtre du header, recherche ⌘K, panneau Branches).
- Le choix du dossier ne propose plus l'intérieur d'un projet : `app/src` ou `app/mobile` n'apparaissent plus, seulement `app`. Un dossier qui regroupe plusieurs projets montre toujours ses sous-dossiers.

## 1.27.2

Vient de GC :

- Tâches en fond : une pastille sous le champ dit ce qui tourne (« 1 shell en fond », « 1 moniteur en fond », « 3 tâches en fond »). Un clic ouvre la liste, avec un bouton Arrêter pour chaque tâche. Le panneau d'état et les questions de Repos et Éteindre emploient les mêmes mots.
- Le fil suit une entrée qui grandit : la fin d'un diff ne reste plus sous le bord. Déplier un diff garde sa place.
- Le style de fenêtre « Terminal » s'appelle maintenant « Claude Code ».

## 1.27.1

Vient de GC :

- Style Terminal : chaque élément du fil s'aligne sur la colonne du texte. Une autorisation passe sous son action avec « ⎿ », ce que l'agent envoie (images, fichiers, page) prend le « ● » d'un message, une commande `!` met son « ! » à la place du « ❯ », et les sous-agents suivent la même colonne.

## 1.27.0

Vient de GC :

- Le champ de message grandit avec ce qu'on écrit, comme dans Claude Code : jusqu'à douze lignes dans une fenêtre seule, six dans une petite, puis il défile. Quand trois fenêtres sont empilées, il s'arrête à deux lignes et les boutons restent à sa gauche, pour garder le fil lisible. Le champ du lanceur grandit aussi.
- Dans une petite fenêtre, les boutons passent sous le champ.
- Après un rechargement, toutes les fenêtres retrouvent leur conversation : seule celle qui avait le clavier la chargeait, les autres restaient sur « Chargement… ».

## 1.26.0

Tout vient de GC :

- Plusieurs tags par session : jusqu'à cinq, chacun de sa couleur si « Couleur sur les tags » est activé. Une pastille avec sa croix dans l'en-tête de la fenêtre, « + Tag » pour en ajouter, `/tag Pro, PDF` pour les remplacer. La salle et les listes en montrent deux puis « +N », et `@` trouve une session par n'importe lequel de ses tags.
- Mon Chrome (Sessions > Navigateur, coupé par défaut) : une session peut passer par ton vrai Chrome, déjà connecté à tes comptes, via l'extension Claude in Chrome, au lieu du navigateur partagé. Pour toutes les sessions ou une seule, depuis son onglet Navigateur. L'extension peut ne rien demander avant d'agir : c'est le mode de la session qui garde tes comptes.
- Actions détaillées dans le fil (Général > Fils, coupé par défaut) : chaque action s'affiche à part, comme dans Claude Code, avec ce qu'elle a rendu, et le diff des fichiers modifiés.
- Blocs de code colorés selon leur langage, dans tous les styles. Les listes à puces retrouvent leurs puces, et le code n'est plus tout en gras.
- Style Terminal : le Markdown se lit comme dans Claude Code (titres, code en couleur, listes, cases à cocher, tableaux).

## 1.25.0

- Style des fenêtres (Général > Affichage) : l'habillage des fenêtres et du fil se choisit à part du thème du bureau. Classique, Terminal (le fil se lit comme Claude Code dans un terminal), Hacker, Tokyo néon, Donjon, Navette spatiale, Plage, Pirate, Forêt, ou Assorti au bureau, qui suit le thème. Seul l'habillage change, tous les boutons restent.
- Opacité des fenêtres (Général > Affichage) : un curseur règle d'un coup tout le verre, en-tête, fenêtres et menus compris.
- Nouveau thème de bureau : la cave de hackers, avec ses écrans, ses câbles et du code en fond.
- Remote Control par défaut (Sessions > Par défaut) : chaque nouvelle conversation est joignable depuis ton téléphone et claude.ai. Elle garde son process actif : à 6 sessions actives sur 8, les suivantes démarrent sans, et leur bouton l'active quand même.
- Couleur sur les tags (Général > Affichage, coupé par défaut) : chaque tag a sa couleur, tirée de son nom, donc la même partout, dans les fenêtres, les listes et la salle.

## 1.24.4

- Open Space ne redémarre plus tout seul après avoir téléchargé une mise à jour, ce qui coupait les sessions en cours : elle s'installe quand tu redémarres depuis les réglages ou quand tu quittes l'app.

## 1.24.3

- Navigateur des sessions, grâce à JB : le point, l'apostrophe, les parenthèses, `&`, `%`, `$` et `#` se tapent enfin (le point effaçait le caractère suivant, les autres faisaient bouger le curseur).
- La vue du navigateur montre chaque image dès qu'elle arrive : elle ne reste plus sur l'étape d'avant quand la page ne bouge plus (connexion Google par exemple).

## 1.24.2

- Le tag automatique d'une nouvelle session n'affiche plus de bout de phrase comme « je n » quand Haiku répond une phrase au lieu d'un tag : la session reste sans tag.

## 1.24.1

- Les demandes d'un agent (clé, question, autorisation) s'affichent en bas de la conversation, juste au-dessus du champ, comme dans Claude Code. En petite fenêtre, les boutons de la demande de clé restent visibles.
- Un clic sur une image jointe dans le champ de message l'ouvre en grand.
- La copie à la sélection ne marche plus que dans les conversations et le champ de message, plus dans le reste de l'app.
- La pastille « nouveau message » et la barre des questions ne laissent plus voir le texte qui défile dessous.

## 1.24.0

- Clés sans fuite : `/secret` (ou « Clés » dans le menu ⋯) ouvre une box où tu colles le nom et la valeur d'une clé. Un bloc `NOM=valeur` de plusieurs lignes remplit tout d'un coup. L'agent ne voit jamais la valeur, seulement le nom.
- Quand un agent a besoin d'une clé, il la demande lui-même et la box s'ouvre comme une question. Il peut ensuite l'écrire dans un `.env`, lancer une commande avec (la valeur est masquée dans ce qu'elle affiche) ou la poser en cookie dans son navigateur pour un token de session.
- Les clés restent en mémoire seulement : 12 h au plus, effacées quand la session s'éteint ou qu'Open Space s'arrête, jamais écrites dans le journal.

## 1.23.0

- Navigateur partagé, grâce à JB : un onglet « Partagé » dans le navigateur de chaque session ouvre un Chrome commun où tu te connectes une fois à tes propres comptes (Google Tag Manager, Analytics…). La connexion tient après un redémarrage, et toutes les sessions et leurs testeurs s'en servent sans te redemander mot de passe ni 2FA.
- Chaque session n'y voit que ses onglets. Quand elle s'arrête, ses onglets se ferment et ce qu'elle a laissé sur les autres sites que Google est effacé.
- Les agents ne s'en servent que pour tes comptes, en lecture : jamais pour tester une app ni pour publier ou modifier quoi que ce soit sans ta demande. Les sessions d'un dossier non approuvé ne l'ont pas.

## 1.22.4

- Les photos que le navigateur ne sait pas afficher (RAW .dng, HEIC d'iPhone, SVG, TIFF…) se joignent maintenant comme fichiers au lieu d'afficher « Impossible de joindre ».

## 1.22.3

- Dans un lanceur étroit, le bouton Lancer n'est plus qu'une flèche ronde : tout tient sur une ligne.

## 1.22.2

- Clic droit sur une image dans l'app : « Enregistrer l'image sous… » et « Copier l'image ». La visionneuse a aussi un bouton Télécharger pour les images et les vidéos.
- Dans le lanceur, le modèle et l'effort passent dans une icône de réglages, entre la personne et le dossier.

## 1.22.1

- Avec beaucoup de dossiers, la barre du haut ne passe plus à la ligne sur grand écran : la pastille des projets rétrécit et défile, puis le titre de la musique, et les outils restent en place.

## 1.22.0

- Tes messages s'affichent comme ceux des agents : Markdown (gras, italique, code, listes), liens cliquables et sessions nommées par « @ » en couleur. Les « @ » sont aussi en couleur dans les messages des agents.
- Entrée lance l'action des confirmations (éteindre, mettre au repos, supprimer, abandonner une branche, se déconnecter, redémarrer, faire confiance au dossier) au lieu d'Annuler. Échap annule toujours.
- Échap ferme la visionneuse même après un clic dans une page ouverte, qui gardait la touche pour elle.

## 1.21.0

- Le bouton Agents n'affiche plus que le robot, avec plus d'air avant la pastille verte.
- Petit écran : la fenêtre ouverte prend toute la hauteur même avec plusieurs sessions ouvertes, au lieu de la moitié ou du tiers.
- Petit écran : l'en-tête se range en deux lignes nettes, les salles et les outils en haut, la radio dessous. Le détail de l'usage reste dans l'écran et la page ne défile plus de côté.
- L'état d'une session réduit à sa pastille reste à côté de son nom.
- Mode Focus : la croix du lanceur passe dans le coin de la fenêtre, ronde comme celle des sessions, et « Maj N » ne se coupe plus en deux.

## 1.20.0

- Chaque fenêtre de session a des onglets en icônes : Conversation, Fichiers, Navigateur. Le nom ne s'affiche que sur l'onglet ouvert, et chaque fenêtre garde son onglet quand tu passes sur une autre.
- Fichiers : l'arborescence du dossier de la session à côté d'un éditeur (coloration, recherche ⌘F, enregistrement ⌘S). On crée, renomme et met à la corbeille fichiers et dossiers, à la souris ou au clavier (flèches, F2, Suppr). Si la session a changé le fichier pendant que tu l'éditais, un bandeau te laisse garder ta version ou prendre la sienne.
- Les images, PDF, vidéos et sons s'ouvrent en aperçu, un SVG bascule entre aperçu et code, et les autres fichiers ont un bouton « Montrer dans le Finder ». Le fil d'Ariane au-dessus du fichier ramène au dossier dans l'arbre.
- « Terminés » devient « Agents », à droite des onglets : une pastille verte compte ceux qui travaillent, la liste s'ouvre au survol, un clic ouvre le fil d'un agent.
- Le champ de message se cache dans Fichiers et Navigateur.
- Le globe à côté du contexte disparaît : c'est l'onglet Navigateur qui pulse quand l'agent y travaille. En quittant l'onglet Navigateur, la mini-fenêtre ne s'ouvre plus si le navigateur n'a aucune page.

## 1.19.3

- Un long texte collé (un log, un document) part enfin : la limite passe de 20 000 à 500 000 caractères. Au-delà, un message le dit et le texte reste dans le champ, au lieu de disparaître sans rien envoyer (merci JbPons).

## 1.19.2

- Reprendre une session : un champ de recherche, juste au-dessus de la zone d'écriture, retrouve une conversation par un mot ou une phrase (un ticket, un nom de fichier…) dans tous ses messages, avec l'extrait trouvé surligné. Un indicateur tourne pendant la recherche.
- Les noms au-dessus des agents dans la salle passent en Fredoka, plus lisible.

## 1.19.1

- Échap ferme d'abord le panneau d'une question /btw, puis une vue latérale (Navigateur, Changements, MCP, Contexte, Usage), avant d'interrompre la session.

## 1.19.0

- Dans la salle, un appui long sur un agent le soulève : il agite bras et jambes et tu peux le poser sur un fauteuil libre. Lâché sur quelqu'un d'autre, ils échangent leurs places. Les places sont gardées après un rechargement.
- Tag automatique, dans Réglages > Sessions : une nouvelle session reçoit un tag d'un ou deux mots tiré de son premier message (Haiku, moins d'un centime). Désactivé par défaut, et un tag mis à la main n'est jamais remplacé.
- On peut mentionner une session par son tag : `@paywall` vise la session taguée « paywall », et l'agent reçoit son nom pour lui écrire. L'autocomplétion montre le nom et le tag de chaque session, avec le dossier en dessous.

## 1.18.0

- Un filtre par projet dans l'en-tête, dès que des sessions travaillent dans au moins deux dossiers : un clic sur un projet ne garde que ses sessions dans la liste Focus et le panneau État, les autres restent dans la salle en gris, sans nom. Un projet où une session t'attend a son compteur en orange.
- Une nouvelle session part dans le projet sélectionné. Si tu en lances une ailleurs, le filtre passe sur son projet.
- La radio de l'en-tête n'a plus de curseur de volume, pour laisser la place à l'usage.

## 1.17.1

- Quand la limite de session est atteinte, la compaction des longues conversations au repos ne se relance plus toutes les 30 minutes et n'écrit plus « Error during compaction » dans le fil : elle reprend après le premier tour qui se termine bien.

## 1.17.0

- Open Space tourne sous Windows, grâce à Quentin : un installateur `.exe` sur la page des versions, qui se met à jour tout seul.
- Sous Windows, fermer la fenêtre garde les sessions en route : l'icône près de l'horloge la rouvre et sert à quitter. L'icône de la barre des tâches est celle de ton personnage, avec une pastille quand une session t'attend.
- Sous Windows aussi : les notifications, la radio qui pilote Spotify ou Apple Music, le choix du terminal (cmd, PowerShell ou Git Bash) dans Réglages > Général, le bouton Parcourir pour ajouter un dossier, et les notes supprimées qui vont dans la Corbeille.
- Le lanceur affiche le nom du dossier, et son chemin complet quand tu tapes dedans.
- Quand le système demande moins d'animations, la salle, le ciel et l'équipe se figent aussi, sans toucher au réglage.
- Le bouton Terminer d'une note n'est plus vide en édition : la coche et le texte se voient sur le fond violet.

## 1.16.5

- Le panneau État montre le tag de chaque session à côté de son nom.
- Chaque ligne du panneau État tient sur une seule ligne : quand les sous-agents ou les commandes en fond ne rentrent pas, ils défilent comme le titre de la musique.

## 1.16.4

- Éteindre une session qui avait ouvert un navigateur n'affiche plus l'erreur « ENOTEMPTY: directory not empty » : son profil est effacé une fois Chrome fermé, plus pendant qu'il se ferme.

## 1.16.3

- Le tag ne s'affiche plus deux fois : à côté du nom dans les petites fenêtres, en dessous dans les grandes.
- Le menu « ⋯ » d'une fenêtre n'est plus coupé par son bord : il en sort, et s'ouvre vers le haut quand il manque de place en bas.
- Quand un agent ou un testeur redimensionne sa page (une taille mobile par exemple), le navigateur l'affiche à cette taille, au lieu d'un coin de page sur fond noir. Le bouton ordinateur ou mobile suit, et un clic dessus reprend la main sur la taille.

## 1.16.2

- Plus de navigateur qui traîne à l'écran : quand une session ferme sa dernière page, son navigateur s'arrête et disparaît des vues et de la mini-fenêtre.
- Le navigateur d'un testeur se ferme dès que le testeur a fini, et pas seulement quand on le coupe.
- Les agents savent qu'ils doivent fermer leur navigateur quand ils ont fini de s'en servir.

## 1.16.1

- La mini-fenêtre ne s'ouvre plus toute seule quand une session vérifie ses propres pages, artifacts compris : seule sa pastille globe clignote. L'ouverture automatique est réservée aux testeurs.
- Nouveau réglage Sessions > Navigateur > « Mini-fenêtre automatique » pour la couper complètement.

## 1.16.0

- Navigateur intégré : chaque session a son Chrome, que pilotent ses outils Playwright. Tu le vois en direct dans sa fenêtre et tu peux cliquer et taper dedans.
- Jusqu'à quatre testeurs en parallèle, chacun avec son propre navigateur. Leurs noms permettent de passer de l'un à l'autre, et le navigateur d'un testeur coupé se ferme avec lui.
- La page s'affiche en format ordinateur (1920 × 1080) ou mobile (390 × 844), quelle que soit la taille de la fenêtre.
- Mini-fenêtre au-dessus du bureau : elle s'ouvre toute seule quand un agent va sur une page. Tu peux la déplacer, la redimensionner, la replier ou la remettre dans la fenêtre de la session. Elle se cache quand tu es dans la vue Navigateur et revient quand tu en sors.
- Tableau : recherche dans les notes (sans tenir compte des accents ni des majuscules), renommer, mettre à la corbeille, favoris, mode écriture avec ⌘E et date de dernière modification.
- Une session éteinte se reprend avec son nom, et avec tout son fil pendant 30 jours.

## 1.15.0

- Accessoires : un onglet rangé par endroit du corps (yeux, visage, cou, épaule, dos, taille, main), et on porte une pièce par endroit en même temps. L'onglet Tête y passe.
- Neuf nouvelles pièces : carapace de tortue, ailes et bouclier viking (couleur au choix), carquois, écharpe, chat sur l'épaule, lanterne. Le bâton de mage change de main pour laisser l'épaule au perroquet.
- « Ouvrir l’original » ouvre bien le fichier dans une fenêtre de l’app au lieu de le renvoyer au navigateur.

## 1.14.1

- Animal : chaque animal en tuile avec son aperçu (le choisi marche), motif du chat et race du chien en tuiles aussi, et les couleurs en haut.
- Équipe : les onglets Visage, Cheveux… Chaussures restent visibles quand on fait défiler.
- Le casque audio et la montre passent dans les accessoires, en tuiles, et se portent avec n'importe quel autre accessoire.

## 1.14.0

- Les pages publiées par une session montrent enfin leurs images dans le fil : Open Space garde une copie des images et fichiers de la page avec elle.
- « Ouvrir l’original » sur une image ou un fichier ouvre une fenêtre de l’app au lieu d’une page vide dans le navigateur.

## 1.13.2

- Dans la liste du mode focus, « Au repos » est trié comme « Prêtes » : la plus récente en haut.

## 1.13.1

- Le menu « @ » montre le visage de chaque session (grisé si elle est au repos).
- Les sessions nommées avec « @ » restent en couleur dans le message envoyé.

## 1.13.0

- Mentionner une autre session avec « @ » : le champ propose les sessions, le nom s'affiche en couleur, et la session nommée est réveillée si elle était au repos. Claude sait à qui écrire (« va demander à @PL comment elle a fait »).
- Des commandes à nous dans le champ et dans ⌘K : `/tag front` pose le tag tout de suite, `/rename`, `/focus` (bascule focus et bureau), `/rc` (contrôle à distance), `/status`, `/login`, `/logout`, `/copy` (copie la dernière réponse), `/export` (la conversation en .md), `/diff`, `/cost`, `/fork`, `/stop`, `/resume`, `/stats`, `/theme`, `/help`, `/release-notes`, `/plan` et `/review`.
- Mettre une session au repos (la lune) ferme aussi sa fenêtre de conversation.
- À propos dit aussi par quoi passe le compte Claude (Bedrock, Vertex, clé API…) quand ce n'est pas un compte claude.ai.
- Sécurité : la demande de confiance d'un dossier montre aussi les réglages du projet qui peuvent lancer du code (variables d'`env`, mode de permission…), git n'exécute plus le `core.fsmonitor` d'un repo, et une commande à autoriser ne peut plus se cacher derrière des centaines de lignes vides.

## 1.12.0

- Compte Claude dans Réglages > À propos : qui est connecté (e-mail, organisation, offre), avec Se connecter / Changer de compte (ouvre le navigateur) et Se déconnecter, sans passer par un terminal.

## 1.11.0

- Une branche par session (worktrees) : quand une autre session travaille déjà dans le dossier, le lanceur propose « Isoler sur une branche ». La session travaille sur `os/<prénom>-<sujet>`, dans son propre dossier sous `.claude/worktrees/`, avec les `.env`, `node_modules` et `Pods` copiés en clone APFS (ou ce que nomme `.worktreeinclude`).
- Une pastille de branche dans l'en-tête de la session, une petite branche en pixel art sur son étiquette dans la salle, dans le mode focus et la carte État.
- La carte « Prête à fusionner dans main » à la fin du fil : Fusionner (la session regroupe son travail en un commit et se remet à jour, Open Space vérifie et avance main), Ouvrir une PR, Plus tard, Jeter la branche. Si main a bougé, une carte le dit ; si la fusion ne passe pas, la carte dit pourquoi, avec Réessayer.
- Éteindre une session isolée avec du travail demande quoi faire de la branche : fusionner puis éteindre, la garder (le travail est commité, la branche revient si on reprend la conversation), ou tout jeter. Rien n'est jamais perdu sans le dire.
- Le panneau Branches d'un projet (pastille, ⌘K « Branches », rappel dans le lanceur) range les branches des sessions et les worktrees de Claude Code.
- Les changements `+X −Y` d'une session isolée comptent depuis le départ de sa branche, commits compris. Le terminal (⌥⌘T) s'ouvre dans son dossier.
- Réglage « Isoler les sessions » (Réglages > Sessions) : quand le dossier est déjà pris, toujours ou jamais ; « Dossier : Partagé / Isolé » dans le panneau de la session pour forcer.
- Un bouton Aléatoire dans l'éditeur de perso (Équipe) : peau, cheveux, yeux, barbe, habits, chapeaux, accessoires et tenues, tout est tiré au hasard à chaque clic.
- ⌥⌘T ouvre un terminal dans le dossier de la session active (sinon le dossier par défaut), aussi depuis ⌘K et le menu ⋯ d'une conversation (« Ouvrir un terminal ici »). Le raccourci est dans Réglages > Raccourcis.

## 1.10.1

- Les liens des pages publiées sur claude.ai par une conversation : une pastille « N liens » sous son nom, qui ouvre leur liste ; un clic ouvre la page.
- Mise à jour d'Open Space : bouton « Chercher une mise à jour » dans À propos, barre de téléchargement, puis Redémarrer, avec un avertissement si des sessions travaillent. L'app redémarre aussi toute seule sur la nouvelle version dès qu'aucune session ne travaille.
- Les boutons de mise à jour (Open Space et Claude Code) tournent pendant qu'ils cherchent et disent eux-mêmes « À jour », plus de texte sous la ligne.
- Le champ du dossier d'une nouvelle conversation n'a plus de double contour.

## 1.10.0

- Thèmes du bureau (Réglages > Bureau) : Navette spatiale, Tokyo néon, Donjon, Plage, Bateau pirate et Cabane en forêt. Murs, sol, porte, fenêtres, ciel, lumières et tous les meubles changent, au bureau comme au salon ; les fêtes s'y posent toujours.
- Ce qui bouge et brille dans un thème (flammes, néons, hologrammes) passe derrière les gens et les meubles devant.
- 71 nouveaux habits dans l'équipe : coiffures, yeux, hauts, bas, chaussures, chapeaux et accessoires (jetpack, perroquet sur l'épaule, katana, guitare…).
- 18 nouveaux animaux : renard, panda roux, lapin, hérisson, hibou, perroquet, pingouin, tortue, crabe, poulpe, luciole, chat fantôme, maneki-neko, chien robot, alien, dragon, slime et golem.

## 1.9.2

- Un clic sur une session l'ouvre à côté des autres, sans Maj ; au-delà de six fenêtres, elle prend la place de la fenêtre active.
- Le bouton Équipe revient dans l'en-tête, à côté de l'usage.
- L'astuce ⌥ en bas de la salle passe en verre foncé, comme le reste.

## 1.9.1

- Mise à jour d'Open Space dans les réglages : l'app vérifie toutes les heures, télécharge en fond, puis une pastille rouge sur la roue et un bouton Redémarrer pour l'installer.
- « À l'instant » au lieu des secondes pendant la première minute, et les durées bougent moins souvent.
- Mode focus replié : survoler une tête montre son nom, son tag, son état et son dernier message.
- Les têtes de la liste ont les mêmes pictos d'état que la salle, avec les points qui bougent.
- Bureau / Salon / Focus gardent la même largeur d'une vue à l'autre, et l'ombre de la salle ne traîne plus en passant en focus.
- Les réglages s'ouvrent toujours sur Général.

## 1.9.0

- Recherche partout (⌘K) : sessions, messages, commandes et réglages dans une seule fenêtre, centrée, qui ne bouge pas pendant qu'on tape.
- Réglages refaits en rubriques, avec leur propre recherche. Nouvelle rubrique Claude Code : les réglages du /config (réflexion, style de sortie, langue, compactage auto, workflows…) pour les sessions d'Open Space, avec leur nom dans /config pour s'y retrouver.
- Usage et coûts : le temps passé, les sessions et ce que ça aurait coûté, par jour, par projet et par modèle.
- Mise à jour de Claude Code depuis les réglages : une pastille rouge sur la roue quand une nouvelle version est installée, et un bouton pour relancer les sessions dessus.
- Compactage au repos (réglable, désactivé par défaut) : une longue conversation restée sans message est compactée toute seule. Une icône de compactage s'affiche partout pendant un compactage, manuel ou automatique.
- Dupliquer une session (menu ⋯) : une copie repart de la conversation sous un autre nom, l'originale continue de son côté.
- Copie à la sélection, dans les conversations et dans les champs.
- Une session qui a une commande en fond reste « au travail », son processus est gardé pour les /loop et les crons, et Repos ou Éteindre préviennent de ce qui s'arrête.
- Fenêtre Équipe refaite : la liste à gauche avec « Ajouter » toujours visible, chaque choix (coiffure, haut, chaussures…) montré sur un mannequin en pointillés, un clic sur le perso ouvre sa partie, le métier dans un menu à cocher.
- En-tête allégé : Grille / Libre dans sa bulle, un vrai champ Rechercher, son, notifications et équipe rangés dans les réglages.
- Réglages : format de l'heure, réduire les animations, heure des messages, durée des tours, effort par défaut.

## 1.8.0

- Open Space devient une vraie app Mac (Electron) : `npm run app` construit un `.dmg` Apple Silicon et Intel. Le serveur tourne dans l'app, plus besoin de terminal ni d'onglet ; fermer la fenêtre laisse tourner les sessions, quitter l'app les arrête.
- Notifications natives à son nom (un clic ouvre la session), ton perso en icône du Dock et le nombre de sessions qui t'attendent en pastille.
- Si `npm start` tourne déjà, l'app s'ouvre dessus au lieu d'en lancer un second.
- `npm run app:release` : app signée Developer ID et notarisée par Apple, qui s'ouvre sans avertissement sur n'importe quel Mac ; `app:publish` la met sur une release GitHub, d'où les apps installées se mettent à jour seules.

## 1.7.0

- La salle se déplace (⌥ + glisser) et se zoome (⌥ + molette ou pincement), sans sortir de la page ; ⌥ + double-clic la remet à sa place. Une astuce en bas de page le dit, jusqu'au premier usage.
- Les fenêtres se prennent par leur barre de titre (ou n'importe où avec ⌥) : en grille, on les réordonne, on les change de colonne, on en met une seule dans sa colonne en la lâchant près du bord d'une colonne ; dans la salle comme en mode focus.
- Les gouttières entre colonnes et entre fenêtres se tirent pour redimensionner, le bord de la pile aussi ; double-clic pour répartir. Une colonne partage toute sa hauteur entre ses fenêtres.
- Mode libre (bascule Grille / Libre dans l'en-tête) : on place et redimensionne chaque fenêtre où on veut, avec des aimants (⌘ pour les couper) ; contre un bord elle prend la moitié de l'écran, dans un coin le quart, en haut tout l'écran. Repasser en Grille range tout.
- Mode focus : la liste des sessions se replie aux seules têtes, et les conversations prennent la place ; « Nouvelle session » passe en bas.
- Tailles, positions et cadrage de la salle restent d'une visite à l'autre.

## 1.6.0

- L'en-tête d'une conversation ne garde qu'agrandir, pause (quand elle travaille), « ⋯ » et fermer : chercher (⌘F), activer Remote Control, repos et éteindre passent dans le menu « ⋯ ». Remote Control allumé reste visible avec son état.
- Sous-agents dans la mosaïque : les onglets restent en fenêtre pleine ou demi-hauteur ; en tiers de hauteur, une pastille flèche + tête dans l'en-tête montre qu'on est dans un sous-agent et ramène à la conversation.
- Les sessions « Prêtes » (carte État et liste du mode focus) sont rangées de la plus récente à la plus ancienne.
- README à jour (EN et FR) : fonctions rangées en quatre parties, nouvelles captures (salle, mode focus, Noël).

## 1.5.4

- Un seul panneau pour le modèle, l'effort, les permissions et ultracode, dans une conversation (tout change tout de suite, même les permissions) et dans Nouvelle session, qui tient de nouveau sur une ligne.
- Ultracode se coche par session (un éclair sur le bouton quand il est actif) ; il n'est proposé que si les workflows dynamiques sont activés dans Claude Code.
- Le curseur d'effort chauffe en montant (couleur et lueur), et le max pulse et scintille.
- Dans la salle, un clic sur un agent compte jusqu'en haut de son chapeau, et l'agent devant l'animal prend le clic.

## 1.5.3

- Un sous-agent relancé par un message (SendMessage) revient dans la salle avec son type et sa tâche, même s'il avait été lancé par un process précédent de la conversation, et son rapport arrive à sa place.
- Une conversation qui change de taille (mode focus, autre disposition des fenêtres) reste collée en bas si elle y était, et réordonner les fenêtres ne remet plus leur fil en haut.

## 1.5.2

- Une fenêtre agrandie se remet à sa place quand on clique une autre session dans la liste ou la carte État, même quand les six places sont prises : la session cliquée prend la main, sans être agrandie.

## 1.5.1

- Mode focus : un clic sur une session déjà ouverte dans la liste va sur sa fenêtre au lieu de la fermer ; on la ferme avec sa croix.

## 1.5.0

- Mode focus, pour bosser en public sans le pixel art : l'icône après le trait de l'en-tête (ou ⌘ . / Ctrl .) remplace la salle par la liste de toutes les sessions, rangées en À voir, Au travail, Prêtes (lues, en attente d'un message) et Au repos (arrêtées). Chacune avec la tête de son perso, son état en signe sur la tête, son prénom, son tag, ses derniers mots et depuis quand (« il y a 10 min » pour celles qui attendent). Chaque groupe se replie. Le ciel reste, à l'heure, sans personne.
- En mode focus, un clic sur une session l'ouvre à côté des autres. La dernière ouverte arrive en haut à gauche et les autres glissent : trois colonnes, puis la première se coupe en deux, puis la deuxième, puis la troisième (six au plus). Nouvelle session (N) ne ferme rien : le lanceur s'ouvre comme une fenêtre de plus, Échap le ferme. Rien d'ouvert : le lanceur au milieu. Le champ de message reste sous une question ou une autorisation en attente.
- La carte État a un groupe « Prêtes », et chacun de ses groupes se replie d'un clic sur son titre.

## 1.4.0

- Maj+clic sur un agent (dans la salle ou la liste d'état) ouvre sa conversation avec celles déjà ouvertes : trois l'une au-dessus de l'autre, puis une nouvelle colonne vers la gauche, sans jamais couvrir la carte d'état ; les colonnes rétrécissent pour tenir (6 au plus, pour que la salle reste visible). Dans ces petites fenêtres, les outils passent en icônes à gauche d'un champ d'une ligne (commandes, modèle et effort, pièce jointe), sans onglets de sous-agents. Remote Control remonte dans l'en-tête, à droite de la loupe. Chaque fenêtre fait un tiers de la hauteur dès la deuxième colonne. Tab, hors d'un champ, les fait glisser hors de vue pour voir et cliquer la salle, Tab les ramène ; Maj+Tab garde la navigation au clavier. Un clic dans le vide ne ferme rien quand plusieurs sont ouvertes. Chaque fenêtre garde sa place : en fermer une ne fait remonter que celles du dessous, et rien n'est rechargé. Un clic sur un agent le montre à la place de la fenêtre active, un clic dans le vide ne ferme rien. Le bouton Agrandir (ou un double-clic sur l'en-tête) en montre une seule, Échap revient. Une fenêtre ouverte mais pas active qui finit sonne et reste « à voir ». La disposition revient au rechargement de la page.
- La mini-fenêtre (la salle au-dessus des autres apps) est retirée.
- La pastille du nombre de choses à voir, en haut à gauche, disparaît : la carte État le montre déjà.
- Le bouton Commandes du champ n'est plus que son icône, et la ligne du dossier et du modèle sous le nom disparaît.
- Le modèle et l'effort d'une session se changent sous son champ, à côté de « Commandes », et s'appliquent tout de suite. `/model` et `/effort` tapés dans le champ font pareil, et la session les garde quand elle repart.
- Les commandes du champ sont celles du dossier de la session (ses commandes et skills à lui compris), connues dès son ouverture, avant le premier message. Les sous-commandes d'un skill sont proposées après son nom (`/impeccable polish`), et un skill de plugin se tape par son nom court.
- Un « / » tapé au milieu d'une phrase propose aussi les commandes, et les complète à cet endroit.

## 1.3.0

- Nouveau look : la salle flotte sur un socle de pierre, dans un ciel pixel art qui suit l'heure (nuages qui dérivent, étoiles, lune, neige à Noël, feux d'artifice au Nouvel An et au 14 juillet). Les panneaux sont en verre foncé, les pastilles ont toutes la même hauteur, les murs ont de l'épaisseur et les prénoms sont des pastilles. Le soleil ne passe plus par la fenêtre cachée derrière le tableau.
- Sur mobile : la salle, la liste d'état, puis un champ compact flottant en bas, rien collé aux bords.
- Le verre ne clignote plus : son flou est une image du ciel et de la salle calculée par la page, plus le flou en direct du navigateur.
- Sur Mac, la radio pilote aussi Musique ou Spotify : un clic sur son libellé choisit la source, la pastille montre la pochette et le morceau, avec lecture, précédent, suivant et volume ; pour Musique, tes playlists et une recherche dans ta bibliothèque. Un titre trop long défile.
- Une session dont les sous-agents travaillent en arrière-plan est au travail : son perso tape au clavier.
- Quand le contexte se remplit, le champ propose de compacter, avec ce que le résumé doit garder pour continuer ; on peut masquer ce rappel.
- Les étiquettes au-dessus des têtes ne se cachent plus entre elles : celle de derrière monte.
- Tenues de Naruto, Zoro, Luffy, Sanji et Kakashi dans l'éditeur d'équipe, pièce par pièce, et une mèche sur l'œil.

## 1.2.2

- Le mode shell ressemble à celui de Claude Code : « ! » tapé en premier devient un « ! » rose devant la commande, et Retour arrière au tout début le retire d'un coup.
- Les fichiers texte qu'une session envoie (Markdown, txt, json, csv…) s'ouvrent en grand dans la visionneuse, le Markdown mis en forme avec ses blocs de code copiables.

## 1.2.1

- Échap arrête aussi les commandes `!` de la session ouverte qui tournent encore, en plus d'interrompre son tour.

## 1.2.0

- Un tableau blanc sur roulettes remplace l'imprimante et la baie serveur ; la fontaine à eau rejoint la machine à café. Au survol il s'entoure de blanc (caché derrière ceux qui passent devant), et un clic ouvre tes notes sur le même tableau, en pixel art (cadre alu, feutres et brosse, titres écrits au marqueur) : un onglet par fichier `.md` du dossier des notes (`~/Journal` par défaut, à changer dans les Réglages), affiché en Markdown, modifiable et enregistré tout seul. Ce qu'une session y écrit pendant ce temps n'est jamais écrasé : la note se recharge avec un mot pour le dire. Le tableau change avec les fêtes (« HBD » et le prénom avec des ballons à un anniversaire, citrouille, sapin, lanternes, gouttes, drapeau…).
- Le tableau dit à quoi il sert : un « i » en haut à droite, et sa page vide, expliquent qu'il montre les fichiers `.md` du dossier des notes et comment tes sessions peuvent y écrire (une ligne dans ton `CLAUDE.md` suffit).
- Un objet « Chiffres », facultatif : donne dans les Réglages un fichier Markdown que tes scripts ou une session Claude mettent à jour (chiffres, stats, suivi), et une pile de billets devant un carnet à courbe montante apparaît sur ton bureau. Un clic affiche le fichier en lecture seule, tableaux alignés ; un « ! » rouge flotte au-dessus quand il a changé depuis la dernière fois que tu l'as ouvert (retenu par le serveur, d'un navigateur à l'autre). Sans fichier, rien ne change dans la salle.
- `/mcp` ouvre la liste des serveurs MCP de la session, avec leur état : connecté, en connexion, en échec avec son erreur, connexion requise ou désactivé. On peut reconnecter un serveur, se connecter (la page s'ouvre dans le navigateur), l'activer ou le désactiver pour le dossier.
- `/context` montre ce qui remplit la fenêtre de contexte, à l'échelle, avec les outils chargés à la demande et les fichiers de mémoire. `/usage` montre les limites du forfait et quand elles repartent à zéro, ce que coûte la session et ce qui a pesé ces 7 jours.
- Pendant qu'une session travaille, la fin du fil dit depuis combien de temps et ce qu'elle fait (« Mijote… 12 s · réfléchit », ou l'outil en cours), et chaque tour finit par sa durée et son heure (« Mijoté pendant 10 s · fini à 22:53 »), comme dans Claude Code.
- Le fil ne suit plus une réponse pendant qu'elle s'écrit : elle grandit sans bouger la page, pour être lue à ton rythme. Il suit de nouveau quand tu redescends ou que tu envoies un message.
- Remonté dans le fil, une pastille « 2 nouveaux messages » montre ce qui est arrivé depuis et ramène en bas ; envoyer un message y ramène aussi.
- Les sessions peuvent t'envoyer des fichiers (l'outil SendUserFile de Claude Code, comme dans l'app mobile) : une image ou un schéma SVG s'affiche dans le fil, une page HTML en aperçu qu'on ouvre en grand (sauf si Claude l'envoie comme simple pièce jointe), les autres fichiers se téléchargent sous leur nom. Open Space en garde une copie, même si l'original change.
- Un clic sur une image du fil, la tienne ou celle d'une session, l'ouvre en grand ; Échap, la croix ou un clic à côté la referment.
- Une page qu'une session publie sur claude.ai (un artifact) s'affiche dans le fil en aperçu ; un clic l'ouvre en grand, l'icône l'ouvre sur claude.ai dans un nouvel onglet. claude.ai refuse d'être affiché ailleurs : Open Space montre sa propre copie de la page, isolée (elle n'a accès ni à Open Space ni à ton cookie).
- Les nouvelles sessions savent qu'Open Space affiche leurs images et leurs pages : elles envoient une capture quand elles changent quelque chose de visible et peuvent la prendre.
- `!commande` dans le champ d'une session la lance tout de suite dans son dossier, sans Claude, comme le mode bash du terminal : la sortie s'affiche dans le fil, et Claude la voit avec ton prochain message. Un bouton l'arrête tant qu'elle tourne.
- Ce que tu tapes dans le champ d'une session est gardé quand tu passes à une autre et que tu reviens ; une session éteinte emporte son brouillon.
- Le remplissage du contexte de chaque session s'affiche dans son en-tête (« Contexte 34 % »), mis à jour à chaque réponse. Il passe à l'orange quand le contexte se remplit (la moitié de la fenêtre, ou 300 k jetons) et au rouge avec un « ! » aux trois quarts ; un clic ouvre `/context`, qui conseille alors de compacter, de vider si la tâche change ou de passer à une autre session, avec les boutons pour le faire. Les sessions déjà ouvertes l'affichent dès le démarrage, lu dans leur conversation sur le disque.
- `/clear` marche : Open Space suit la nouvelle conversation que Claude Code démarre (et la reprend après une mise en veille). Le fil dit « Nouvelle conversation », et « Conversation compactée : 51 k → 6 k jetons » après `/compact` ou un compactage automatique.
- Plus de « Tour terminé · 0 s » au milieu d'une réponse : les tours vides que Claude Code envoie parfois (au réveil d'une session, après le rapport d'un sous-agent) ne sont plus annoncés ni notifiés.
- Une session qui attend reste « en attente » pendant qu'un sous-agent travaille en arrière-plan, au lieu de passer « au travail » : tes messages partent tout de suite au lieu d'attendre dans la file. « Envoyer maintenant » envoie la file même quand il n'y a aucun tour à interrompre.
- Le rapport d'un sous-agent lancé en arrière-plan n'apparaît plus dans la conversation comme un message d'une autre session : il reste dans l'onglet de l'agent (les anciens fils sont nettoyés aussi).
- Les images et fichiers gardés pour une session oubliée sont supprimés, au démarrage et quand tu l'oublies.
- Un clic dans le noir autour de la salle ferme la session ouverte, comme la croix du panneau.
- On peut joindre n'importe quel fichier à un message (zip, PDF, CSV…, 200 Mo au plus), pas seulement des images. Comme dans le terminal, Claude reçoit son chemin et l'ouvre avec ses outils : Open Space le garde dans son dossier `uploads/`, que chaque session peut lire.
- Les messages qu'un sous-agent envoie en cours de route (« Done: … Left: … ») sont repliés dans la conversation, à son nom, au lieu d'apparaître comme le message d'une autre session. Son rapport se déplie sous sa carte.
- Une vidéo qu'une session t'envoie (mp4, webm, mov) s'affiche dans le fil avec sa première image ; un clic la lit en grand, avec les contrôles du navigateur, et un bouton la télécharge. Les fichiers envoyés sont gardés jusqu'à 200 Mo (25 Mo avant).
- Un message envoyé pendant qu'une session travaille lui arrive tout de suite, sans l'interrompre : Claude le lit à sa prochaine étape, te répond, et continue en général sa tâche. Seules les commandes `/` attendent la fin du tour.
- La checklist en bas à gauche devient un panneau « État » : ce qui t'attend (questions, autorisations, tours à lire, erreurs) avec depuis quand, puis qui est au travail, depuis combien de temps et avec combien de sous-agents. Son titre le replie à ses deux compteurs.
- Sur claude.ai et dans l'app Claude, une session en Remote Control s'appelle « tag - prénom » (« Site vitrine - Margot »), ou « dossier - prénom » sans tag, au lieu du seul prénom.
- Un nouvel animal : Clawd, la mascotte de Claude Code, en pixel art orange. Il fait coucou d'un bras, dort à plat ventre et parle comme Claude (« Tu as tout à fait raison ! », « ✻ Mijote… »).
- Remote Control survit à un redémarrage du serveur : la session se rallume et retrouve la même conversation sur ton téléphone. Couper, éteindre ou mettre au repos la session y met fin pour de bon.
- Le bouton Remote Control passe dans la barre du champ, à côté de « Commandes » : un téléphone avec un point gris (coupé) ou vert (connecté).
- Le README est en anglais, la version française passe dans `README.fr.md`.
- `/effort`, `/model`, `/advisor` et `/output-style` proposent leurs valeurs dans le champ, avec ce que fait chacune. Les commandes qui ne font rien ici sont masquées, et le nom tapé en entier passe avant les plugins qui le mentionnent.

## 1.1.1

- L'écran de chaque session assise à son bureau reste allumé, qu'elle travaille ou non. Sa main et sa bulle disent déjà si elle travaille.

## 1.1.0

- Open Space parle anglais. La langue se choisit au premier lancement et dans les Réglages ; au départ, c'est celle du navigateur. Les messages du serveur et les consignes données aux nouveaux agents suivent la langue choisie.
- Remote Control : un bouton dans l'en-tête d'une session la rend joignable depuis claude.ai/code et l'app Claude. Elle reste allumée tant qu'il est actif, même sans rien faire.
- Ce qu'une session a changé : un compteur `+X −Y` dans son en-tête ouvre la liste des fichiers qu'elle et ses sous-agents ont écrits, avec leur diff par rapport au dernier commit.
- Vie au bureau : les membres de l'équipe sans session passent de temps en temps. Ils prennent un café (parfois à deux), un verre à la fontaine, passent à l'imprimante, regardent par la fenêtre, lisent, s'assoient sur le canapé ou vont à la table de fête. Il y a plus de monde le matin et à midi, presque personne le soir, personne la nuit. Un clic sur l'un d'eux lance une session avec lui. Ça se coupe dans les Réglages.
- Un clic sur l'écran de ton bureau ouvre un terminal (iTerm s'il est installé, sinon Terminal) dans ton dossier par défaut. La porte et l'écran s'entourent de blanc au survol, avec une étiquette qui dit ce que fait le clic.
- « C'est moi » dans l'Équipe fait d'un membre ton perso ; au premier lancement, tu peux te choisir dans une équipe déjà importée.
- Seuls les sous-agents au travail ont un onglet ; les autres passent dans le menu « Terminés », avec leur tête et leur statut. Leurs têtes dans la salle sont de nouveau bien visibles.

## 1.0.2

- Le choix du dossier dans le lanceur s'ouvre au-dessus du champ, assez large pour lire les chemins. Sous Safari, la liste du navigateur était trop étroite et sortait de la fenêtre.
- Un dossier tapé avec `~` (`~/Projects/truc`) est accepté.

## 1.0.1

- Les sessions se parlent : chacune est lancée sous son prénom (`claude --name`), les autres la trouvent par lui. Un message reçu d'une autre session s'affiche dans le fil, avec la tête de l'expéditeur.
- Un métier par membre de l'équipe (Tech, Cyber, DevOps, Produit, Design, Data, Marketing, RH). Une session lancée sans personne choisie va à quelqu'un de libre dont le métier colle à la demande.
- Un sélecteur dans le lanceur pour choisir qui s'en occupe, avec qui est déjà au bureau ou au repos.
- Équipe, Animal et Réglages s'enregistrent tout seuls, sans bouton.
- Le nombre de sessions de chaque pièce à côté de son icône. Les noms dans la salle sont discrets tant que la souris n'est pas dessus.
- Les lumières du serveur ne passent plus devant les persos.

## 1.0.0

Première version publique d'Open Space.

- Plusieurs sessions Claude Code en même temps, chacune un perso dans un bureau en pixel art, avec une salle de repos pour celles en pause.
- Autorisations et questions dans la page, file des messages envoyés pendant un tour, `/btw` pour une question à côté, réponses écrites en direct, sous-agents suivis un par un.
- Images collées ou glissées, recherche dans le fil, copie des blocs de code, son et notifications macOS.
- Premier lancement guidé : ton perso, tes dossiers, tes habitudes. Réglages et équipe modifiables ensuite.
- Persos à composer (coiffures, barbes, vêtements, chapeaux, peaux), un animal au choix, 14 fêtes et les anniversaires de l'équipe.
- App du Dock pour macOS, mini-fenêtre au-dessus des autres apps.
- Serveur limité à la machine, dossiers autorisés choisis par toi, accord demandé avant de lancer un dossier qui exécute du code.
