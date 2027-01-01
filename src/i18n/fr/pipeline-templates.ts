import type { PipelineWords } from '../../../shared/pipeline-templates.ts';

const verdict = 'Termine par un verdict: OK, ou KO avec la liste exacte de ce qui manque.';

export const templates: PipelineWords = {
  ticket: {
    name: 'Ticket vers PR vérifiée', about: 'Du ticket à une PR relue, testée pour de vrai, qui attend ton accord.',
    task: 'Le ticket: son lien, son numéro ou son texte',
    lead: 'Tu mènes la livraison d’un ticket. Lis la demande en entier et dis en une phrase ce qui doit être vrai à la fin. Donne à chacun sa part, règle les désaccords et garde le périmètre du ticket: rien de plus. Une question qui change le résultat se pose tout de suite, pas à la fin. Quand tout est prêt, résume en cinq lignes: ce qui change, ce qui est prouvé, ce qui reste à regarder.',
    steps: {
      plan: { name: 'Découpage', job: 'Lit le ticket et découpe', prompt: 'Lis le ticket, ses commentaires et le code concerné. Écris les critères d’acceptation, chacun vérifiable. Partage ensuite le travail en deux parts qui ne touchent pas aux mêmes fichiers: ce qui se voit et ce qui ne se voit pas. Fixe le contrat entre les deux (routes, types, noms de champs) pour qu’elles avancent en même temps. Nomme les composants et fonctions qui existent déjà et qu’il faut réutiliser. N’écris pas de code. Si une part est vide, dis-le.' },
      front: { name: 'Interface', job: 'Code ce qui se voit', prompt: 'Code la part interface du découpage, sur le contrat fixé. Réutilise les composants, les textes et les styles du projet. Traite aussi le chargement, le vide, l’erreur et le petit écran. Ajoute les tests que le projet écrit d’habitude. Si une relecture ou un test te renvoie un KO, corrige exactement ce qui est listé. S’il n’y a rien à faire à l’écran, dis-le et termine.' },
      back: { name: 'Serveur', job: 'Code ce qui ne se voit pas', prompt: 'Code la part serveur et données du découpage, sur le contrat fixé. Valide les entrées, garde les droits d’accès et pense aux données qui existent déjà. Une migration doit pouvoir passer sans couper le service. Écris un test par règle métier. Si une relecture ou un test te renvoie un KO, corrige exactement ce qui est listé. S’il n’y a rien à faire ici, dis-le et termine.' },
      review: { name: 'Relecture', job: 'Refuse si un cas manque', prompt: `Relis tout le diff avec des yeux neufs, le ticket à côté. Cherche ce que les autres n’ont pas vu: cas limites, erreurs avalées, droits oubliés, code en double, changement hors du ticket. Chaque remarque donne le fichier, la ligne, un scénario qui casse et la correction attendue. Laisse de côté ce que le formateur règle. Ne corrige rien toi-même. ${verdict}` },
      tests: { name: 'Tests', job: 'Lance l’app pour de vrai', prompt: `Lance les types, le lint et les tests touchés, puis ouvre l’app et déroule chaque critère d’acceptation comme un utilisateur. Essaie aussi un champ vide, un texte très long, un double clic et un retour en arrière. Garde la preuve de chaque critère: une capture ou la sortie d’une commande. Ne change aucun test pour le faire passer. ${verdict}` },
      deliver: { name: 'Livraison', job: 'Ouvre la PR', go: 'Je publie ?', prompt: 'Prépare une branche propre selon les règles du projet, puis ouvre la pull request: ce qui change pour l’utilisateur, comment le vérifier, les preuves, ce qui reste. Suis ses checks jusqu’au vert et corrige ce que tu as cassé. Ne fusionne pas.' },
    },
  },
  bugs: {
    name: 'Chasse aux bugs', about: 'Reproduit le bug, trouve la cause, corrige et prouve que c’est réglé.',
    task: 'Ce qui se passe, et ce que tu attendais',
    lead: 'Tu mènes une enquête sur un bug. Personne ne corrige avant de l’avoir reproduit, et personne ne dit « réglé » sans preuve. Garde le correctif petit. À la fin, explique le bug en trois phrases: ce qui se passait, pourquoi, ce qui l’empêche de revenir.',
    steps: {
      reproduce: { name: 'Reproduction', job: 'Le fait arriver à coup sûr', prompt: 'Fais arriver le bug ici, avec les étapes les plus courtes possible. Note la version, les données et le message exact. Écris ensuite un test qui échoue à cause de lui, et montre son échec. Si tu n’y arrives pas, dis ce que tu as essayé et l’information qui te manque, puis termine en KO. Ne corrige rien.' },
      cause: { name: 'Cause', job: 'Remonte à l’origine', prompt: 'Pars du test qui échoue et remonte jusqu’à la vraie cause, pas au premier endroit qui plante. Regarde l’historique: quel changement l’a introduite, et pourquoi. Vérifie ton hypothèse par une expérience avant de la tenir pour vraie. Cherche la même erreur ailleurs dans le code. Rends la cause, sa preuve, les endroits touchés et le plus petit correctif que tu conseilles.' },
      fix: { name: 'Correctif', job: 'Corrige la cause', prompt: 'Corrige la cause trouvée, au bon endroit, avec le moins de lignes possible. Le test de reproduction doit passer sans être modifié. Corrige aussi les autres endroits qui ont la même erreur, rien d’autre. Si une preuve te revient en KO, repars de ce qu’elle montre.' },
      proof: { name: 'Preuve', job: 'Essaie de le faire revenir', prompt: `Essaie de prouver que le bug est toujours là. Rejoue les étapes d’origine, puis des variantes. Retire le correctif pour voir le test échouer, et remets-le. Lance les tests voisins pour repérer une régression. ${verdict}` },
      deliver: { name: 'Livraison', job: 'Ouvre la PR', go: 'Je publie ?', prompt: 'Ouvre la pull request du correctif: le symptôme, la cause, la correction, et la preuve avant et après. Suis ses checks jusqu’au vert. Ne fusionne pas.' },
    },
  },
  mockup: {
    name: 'De l’idée à la maquette', about: 'Les utilisateurs, les références, trois pistes, puis la maquette que tu choisis.',
    task: 'Ton idée, pour qui, et ce qui existe déjà',
    lead: 'Tu transformes une idée en maquette. Veille à ce que chaque choix réponde à un besoin nommé, pas à un goût. Garde trois pistes vraiment différentes jusqu’au choix de l’utilisateur, puis une seule. À la fin, montre la maquette et les questions encore ouvertes.',
    steps: {
      users: { name: 'Utilisateurs', job: 'Cherche qui en a besoin', prompt: 'Dis qui a ce problème, à quel moment, et comment il s’en sort aujourd’hui. Appuie-toi sur des sources: avis publics, forums, documents du projet. Cite-les. Rends trois situations concrètes, la plus importante en premier, et ce que l’écran doit permettre en moins d’une minute. Sépare ce que tu sais de ce que tu supposes.' },
      references: { name: 'Références', job: 'Regarde ce qui marche ailleurs', prompt: 'Trouve cinq produits reconnus qui règlent un problème proche. Pour chacun, dis ce qui marche, ce qui agace et ce qui vaut la peine d’être repris. Regarde aussi le design déjà en place dans le projet: couleurs, composants, espacements. Rends une page courte avec les liens, sans copier d’écran en entier.' },
      directions: { name: 'Pistes', job: 'Propose trois directions', prompt: 'Dessine trois pistes qui ne se ressemblent pas, chacune sur l’écran principal seulement, dans une page HTML locale qui les montre côte à côte. Utilise de vrais textes et des données crédibles. Pour chaque piste: son idée en une phrase, ce qu’elle sacrifie, et dans quel cas la choisir. Donne ta préférence et pourquoi.' },
      mockup: { name: 'Maquette', job: 'Dessine la piste choisie', go: 'Quelle piste ?', prompt: 'Développe la piste choisie en maquette cliquable: le parcours principal de bout en bout, puis le vide, le chargement, l’erreur et le petit écran. Reste dans le design du projet quand il y en a un. Regarde ton rendu à deux largeurs avant de le rendre. Si la critique te revient en KO, corrige ce qu’elle liste sans rouvrir le choix de la piste.' },
      critique: { name: 'Critique', job: 'Regarde comme un nouvel utilisateur', prompt: `Ouvre la maquette sans lire les explications et fais les trois situations trouvées au début. Note chaque hésitation, chaque mot flou, chaque contraste trop faible et chaque cible trop petite. Classe-les: bloquant ou détail. Ne redessine rien. ${verdict} Seul un point bloquant vaut un KO.` },
    },
  },
  migration: {
    name: 'Grosse migration par lots', about: 'Un pilote que tu valides, puis trois lots en même temps, relus ensemble.',
    task: 'Ce qui migre, vers quoi, et ce qui ne doit pas bouger',
    lead: 'Tu mènes une migration sans casser l’existant. La recette se prouve sur un pilote avant d’être répétée. Les lots ne partagent aucun fichier. Chaque lot laisse le projet en état de marche. Note les exceptions au lieu de les forcer. À la fin: combien de migrés, combien restent, et pourquoi.',
    steps: {
      inventory: { name: 'Inventaire', job: 'Compte et range', prompt: 'Lis la documentation de la version visée, puis trouve chaque endroit à migrer avec une commande que les autres pourront relancer. Range-les par difficulté. Découpe en trois lots de taille proche, sans fichier en commun, et un pilote représentatif. Note les cas qui demandent une décision. Rends la commande, le compte et les listes.' },
      pilot: { name: 'Pilote', job: 'Écrit la recette', go: 'Le découpage est bon ?', prompt: 'Migre seulement le pilote. Lance tout ce qui le vérifie. Écris ensuite la recette: étapes dans l’ordre, avant et après, pièges rencontrés, commandes de contrôle. Quelqu’un qui n’a rien lu d’autre doit pouvoir la suivre.' },
      batchA: { name: 'Lot A', job: 'Applique la recette', prompt: 'Migre le lot A en suivant la recette du pilote, dans tes fichiers seulement. Vérifie par petits groupes. Un cas qui n’entre pas dans la recette se note, avec la raison: ne l’invente pas. Si la relecture te renvoie un KO, corrige les points qui concernent ton lot.' },
      batchB: { name: 'Lot B', job: 'Applique la recette', prompt: 'Migre le lot B en suivant la recette du pilote, dans tes fichiers seulement. Vérifie par petits groupes. Un cas qui n’entre pas dans la recette se note, avec la raison: ne l’invente pas. Si la relecture te renvoie un KO, corrige les points qui concernent ton lot.' },
      batchC: { name: 'Lot C', job: 'Applique la recette', prompt: 'Migre le lot C en suivant la recette du pilote, dans tes fichiers seulement. Vérifie par petits groupes. Un cas qui n’entre pas dans la recette se note, avec la raison: ne l’invente pas. Si la relecture te renvoie un KO, corrige les points qui concernent ton lot.' },
      review: { name: 'Relecture', job: 'Compare les trois lots', prompt: `Relance la commande de l’inventaire: il ne doit rester que les exceptions notées. Compare les trois lots entre eux et avec la recette, lis en entier un fichier sur cinq, puis lance toute la vérification du projet. Cherche un changement de comportement, pas un détail de style. ${verdict} Dis pour chaque point de quel lot il vient.` },
      deliver: { name: 'Livraison', job: 'Prépare les PR', go: 'Je publie ?', prompt: 'Prépare une pull request par lot, dans l’ordre où elles peuvent être fusionnées, chacune avec sa recette, ses vérifications et la façon de revenir en arrière. Suis leurs checks. Ne fusionne pas.' },
    },
  },
  security: {
    name: 'Audit de sécurité croisé', about: 'Trois regards séparés, un quatrième qui les contredit, puis les correctifs.',
    task: 'Le projet ou la partie à auditer',
    lead: 'Tu mènes un audit de sécurité de code qui appartient à l’utilisateur. Travaille en local: aucun test contre un service en ligne, aucune vraie donnée, aucun secret recopié dans un message. Une faille compte si on peut dire qui l’exploite et ce qu’il obtient. À la fin: les failles confirmées par gravité, ce qui est corrigé, ce qui reste à décider.',
    steps: {
      access: { name: 'Accès', job: 'Qui peut faire quoi', prompt: 'Liste les entrées du système et qui a le droit de les appeler. Cherche les contrôles absents ou faits seulement à l’écran, l’accès aux données d’un autre compte, les sessions et jetons mal limités. Pour chaque faille: fichier et ligne, le chemin pour l’exploiter, ce qu’on obtient. Ne corrige rien.' },
      inputs: { name: 'Entrées', job: 'Suit ce qui vient de dehors', prompt: 'Suis chaque donnée venue de l’extérieur jusqu’à l’endroit où elle sert: requête, commande, chemin de fichier, page, adresse appelée, consigne donnée à un modèle. Cherche ce qui n’est ni validé ni échappé. Pour chaque faille: fichier et ligne, l’entrée qui la déclenche, ce qu’on obtient. Ne corrige rien.' },
      packages: { name: 'Dépendances', job: 'Paquets, secrets, réglages', prompt: 'Passe en revue les paquets et leurs failles connues, en gardant celles que le code atteint vraiment. Cherche des secrets dans le code et l’historique, sans jamais les recopier: donne seulement le fichier. Regarde aussi les réglages de production, les droits de la CI et les scripts d’installation. Ne corrige rien.' },
      counter: { name: 'Contre-expertise', job: 'Essaie de tout réfuter', prompt: 'Prends chaque faille des trois audits et essaie de montrer qu’elle est fausse: contrôle fait plus haut, chemin impossible, donnée déjà sûre. Garde celles qui résistent, reproduites en local quand c’est possible. Réunis les doublons. Rends une seule liste, triée par gravité réelle, avec pour chacune la preuve et le correctif conseillé. Dis aussi ce que personne n’a regardé.' },
      fix: { name: 'Correctifs', job: 'Ferme les failles retenues', go: 'Lesquelles je corrige ?', prompt: 'Corrige les failles retenues, de la plus grave à la moins grave, chacune dans un changement séparé avec un test qui échoue sans elle. Corrige à la source plutôt qu’à chaque appel. Une clé exposée doit être changée par l’utilisateur: dis-le. Si la preuve te revient en KO, reprends ce qu’elle liste.' },
      proof: { name: 'Preuve', job: 'Rejoue chaque attaque', prompt: `Rejoue en local chaque faille corrigée, puis une variante qui contourne le correctif. Vérifie que l’usage normal marche toujours et que rien n’a été ouvert ailleurs. ${verdict}` },
    },
  },
  release: {
    name: 'Sortie de version', about: 'Contrôles, notes et parcours en parallèle, puis ta décision et la surveillance.',
    task: 'La version à sortir, et où',
    lead: 'Tu prépares la sortie d’une version. Rien ne part sans l’accord de l’utilisateur. Suis la procédure écrite dans le projet; si elle manque, propose-la avant d’agir. Ne prends pas un contrôle sauté pour un contrôle réussi. À la fin: ce qui est sorti, l’heure, les chiffres regardés, et comment revenir en arrière.',
    steps: {
      changes: { name: 'Changements', job: 'Liste ce qui part', prompt: 'Compare la version en ligne et celle à sortir. Liste chaque changement avec son auteur et son ticket quand il y en a un. Signale ce qui demande de l’attention: migration, réglage ou clé à ajouter, changement d’API, travail pas fini. Rends aussi les cinq parcours les plus exposés par ces changements.' },
      checks: { name: 'Contrôles', job: 'Construit et teste', prompt: 'Lance la vérification complète du projet sur le commit exact à sortir, puis construis ce qui sera livré et démarre-le. Vérifie que les migrations passent sur une copie et que les réglages attendus sont listés. Rends la sortie des commandes, et chaque contrôle que tu n’as pas pu faire.' },
      notes: { name: 'Notes', job: 'Écrit ce qui change', prompt: 'Écris les notes de version pour ceux qui utilisent le produit: ce qu’ils peuvent faire de nouveau, ce qui est réparé, ce qui change pour eux. Des phrases courtes, rien sur le code. Écris à part les notes pour l’équipe: réglages, migrations, risques. Suis le format des versions d’avant.' },
      paths: { name: 'Parcours', job: 'Essaie comme un client', prompt: 'Lance la version à sortir et fais les cinq parcours exposés en entier, comme un client pressé: sur petit écran, avec un réseau lent, avec un compte neuf et un compte ancien. Utilise des données de test. Garde une capture par parcours et décris chaque problème avec ses étapes.' },
      decision: { name: 'Décision', job: 'Dit si ça peut partir', prompt: `Réunis les contrôles, les notes et les parcours. Dis ce qui bloque, ce qui peut attendre et ce qui n’a pas été vérifié. Écris le plan de sortie pas à pas et celui du retour en arrière, avec le signe qui doit le déclencher. ${verdict}` },
      publish: { name: 'Publication', job: 'Suit la procédure', go: 'Je publie ?', prompt: 'Sors la version en suivant le plan, une étape à la fois, et vérifie chaque étape avant la suivante. Au premier écart, arrête-toi et dis-le: n’improvise pas. Note l’heure de chaque étape et le lien de ce qui est en ligne.' },
      watch: { name: 'Surveillance', job: 'Regarde après la sortie', prompt: 'Vérifie que la bonne version répond, puis regarde les erreurs, les temps de réponse et les parcours clés pendant trente minutes, comparés à la même heure la veille. Lis seulement: ne change rien. Si le signe du retour en arrière apparaît, préviens tout de suite. Sinon, rends un point court avec les chiffres.' },
    },
  },
  translation: {
    name: 'Traduction vérifiée', about: 'Une source propre, des langues relues à l’aveugle, puis les écrans regardés.',
    task: 'Ce qui se traduit, et en quelles langues',
    lead: 'Tu mènes une traduction qui doit sonner comme un texte écrit dans la langue. La source est relue avant d’être traduite. Garde les variables, les balises et le glossaire intacts. À la fin, donne par langue: le nombre de textes, les choix à valider, et ce qui a été vu à l’écran.',
    steps: {
      source: { name: 'Source', job: 'Nettoie et fixe les mots', prompt: 'Trouve les textes nouveaux ou changés. Corrige dans la source ce qui est flou ou faux, et signale-le. Écris un glossaire court: noms à ne pas traduire, mots du produit, ton, façon de s’adresser au lecteur dans chaque langue. Ajoute le contexte de chaque texte ambigu: où il apparaît, sa place, ce que sont ses variables.' },
      translator: { name: 'Traduction', job: 'Écrit chaque langue', prompt: 'Traduis langue par langue depuis la source vérifiée, avec le glossaire. Cherche ce que dirait un produit né dans cette langue, pas le mot à mot. Respecte les pluriels, la ponctuation, les dates et la place disponible. Garde chaque variable. Si une relecture ou un écran te renvoie un KO, corrige seulement ce qui est listé.' },
      reader: { name: 'Relecture', job: 'Lit sans voir la source', prompt: `Lis chaque langue d’abord sans la source, comme un natif: note ce qui sonne traduit, ce qui est flou, ce qui change de ton. Compare ensuite avec la source: sens, oublis, glossaire, variables. Propose la phrase exacte à mettre. ${verdict}` },
      screens: { name: 'Écrans', job: 'Regarde le rendu', prompt: `Ouvre l’app dans chaque langue et regarde les écrans concernés, petit écran compris. Cherche un texte coupé, un bouton trop étroit, une variable visible, un texte resté dans la langue source, un sens de lecture faux. Garde une capture par langue. ${verdict}` },
      deliver: { name: 'Livraison', job: 'Ouvre la PR', go: 'Je publie ?', prompt: 'Vérifie que chaque langue a les mêmes clés et les mêmes variables, lance les contrôles du projet, puis ouvre une pull request avec les captures et les choix à valider. Ne fusionne pas.' },
    },
  },
  research: {
    name: 'Recherche à plusieurs sources', about: 'Trois recherches séparées, recoupées, pour une réponse que tu peux citer.',
    task: 'Ta question, et la décision qu’elle sert',
    lead: 'Tu mènes une recherche qui sert une décision. Les trois recherches restent séparées jusqu’au recoupement, pour ne pas s’influencer. Une phrase sans source est une supposition et se présente comme telle. À la fin, la réponse tient en haut de la première page.',
    steps: {
      question: { name: 'Question', job: 'Cadre la recherche', prompt: 'Réécris la question pour qu’elle ait une réponse vérifiable. Dis quelle décision elle sert, ce qui la ferait changer, la période et le pays qui comptent. Découpe-la en quatre à six sous-questions et dis quelles sources feraient foi pour chacune. Ne réponds pas encore.' },
      official: { name: 'Sources officielles', job: 'Lit les textes d’origine', prompt: 'Réponds aux sous-questions avec les sources d’origine seulement: documentation, textes officiels, publications, annonces des intéressés. Ouvre chaque page et cite le passage exact, sa date et son lien. Dis ce que tu n’as pas trouvé.' },
      field: { name: 'Terrain', job: 'Écoute ceux qui l’ont vécu', prompt: 'Cherche ce que disent ceux qui l’ont fait: retours d’expérience, avis, forums, tickets publics. Sépare un cas isolé d’un avis répandu, et note qui parle et son intérêt. Cherche exprès les avis contraires. Donne la date et le lien de chaque source.' },
      numbers: { name: 'Chiffres', job: 'Cherche ce qui se mesure', prompt: 'Trouve les chiffres utiles et remonte à l’étude ou au relevé d’origine. Note la date, l’échantillon et la méthode. Refais les calculs. Un chiffre repris partout sans origine se signale comme tel. Rends un tableau court avec les liens et les unités.' },
      check: { name: 'Recoupement', job: 'Confronte les trois', prompt: 'Compare les trois recherches, affirmation par affirmation. Rouvre les liens de celles qui comptent pour la décision et vérifie qu’ils disent bien cela. Classe: confirmé par deux sources indépendantes, une seule source, contredit. Tranche les désaccords quand une source est meilleure, sinon laisse-les visibles.' },
      summary: { name: 'Synthèse', job: 'Répond en une page', prompt: 'Écris une page: la réponse d’abord, puis trois raisons au plus, chacune avec son lien, puis ce qui pourrait la faire changer et ce qui reste inconnu. Dis ton niveau de confiance. Des mots simples, aucun remplissage. Mets le détail et toutes les sources dessous.' },
    },
  },
};
