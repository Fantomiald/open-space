import type { automationTemplates } from '../../../shared/automation-templates.ts';

export const templates: Parameters<typeof automationTemplates>[0] = {
  errors: {
    name: 'Erreurs de la nuit', about: 'Trie ce qui a cassé, cherche la cause et prépare le correctif.', when: '', needs: 'Sentry',
    prompt: `Trie les nouvelles erreurs de la nuit.

1. Dans Sentry, liste les erreurs non résolues apparues ou revenues depuis le dernier jour ouvré, pour les projets de ce dossier. Laisse le bruit de côté: robots, extensions de navigateur, coupures réseau chez l’utilisateur.
2. Classe le reste par nombre de personnes touchées. Pour les trois premières, lis la trace, retrouve le code en cause et le commit qui l’a introduite.
3. Si la cause est claire, écris le plus petit correctif possible et un test qui échoue sans lui, puis lance les tests du module touché. Si elle ne l’est pas, dis ce qu’il te manque au lieu de deviner.
4. Ne ferme aucune erreur dans Sentry et ne pousse rien sans mon accord.

Termine par un résumé de dix lignes au plus: pour chaque erreur, combien de personnes, la cause, et correctif prêt ou question ouverte. Rien de nouveau? Dis-le en une ligne. Si tu n’as pas accès à Sentry, arrête-toi et dis-le.`,
  },
  checks: {
    name: 'Check cassé', about: 'Lit le journal d’un check en échec et répare la PR.', when: 'À chaque check en échec', needs: 'GitHub',
    prompt: `Un check vient d’échouer sur une pull request. L’appel reçu dit laquelle: dépôt, branche, nom du check. S’il annonce autre chose qu’un échec, ou une branche sans pull request ouverte, arrête-toi là.

1. Récupère la branche de la pull request et lis le journal complet du check, pas seulement sa dernière ligne.
2. Reproduis l’échec ici avec la même commande.
3. Décide d’où il vient: le code de la PR, un test instable, ou l’environnement de la CI.
4. Si c’est le code, corrige la cause. Ne saute, n’affaiblis et ne supprime aucun test pour faire passer le check. Relance la commande, puis les tests voisins.
5. Si c’est un test instable ou la CI, ne touche pas au code de la PR: explique ce qui le prouve.

Montre-moi le correctif avant de pousser. Termine par trois lignes: la cause, ce que tu as changé, la commande qui le prouve.`,
  },
  review: {
    name: 'Relecture des PR', about: 'Relit chaque nouvelle PR et ne remonte que les vrais problèmes.', when: 'À chaque PR ouverte', needs: 'GitHub',
    prompt: `Une pull request vient d’être ouverte ou mise à jour. L’appel reçu dit laquelle. Si c’est un brouillon, ou si elle est déjà fermée, arrête-toi là.

1. Lis sa description, le ticket lié s’il y en a un, puis tout le diff. Ouvre aussi les fichiers qui appellent le code modifié.
2. Cherche ce qui casserait pour de vrai: cas oubliés, erreurs avalées, accès non vérifiés, requêtes dans une boucle, données perdues, migration impossible à annuler.
3. Vérifie chaque soupçon: un test, un appel, ou la ligne exacte qui le prouve. Ce que tu ne peux pas prouver, pose-le comme une question.
4. Regarde si le changement est testé, et si les tests échoueraient sans lui.

Ne parle pas de style: le linter s’en charge. Rends la liste des problèmes, le plus grave d’abord, avec le fichier, la ligne et une correction proposée. Aucun problème? Dis-le en une phrase. Ne poste rien sur la pull request sans mon accord.`,
  },
  packages: {
    name: 'Paquets à jour', about: 'Met à jour, lance les tests, garde ce qui passe.', when: '', needs: '',
    prompt: `Mets à jour les paquets de ce projet.

1. Liste les paquets en retard avec l’outil du projet. Regarde son fichier de verrouillage pour savoir lequel c’est.
2. Passe d’abord toutes les versions correctives et mineures, puis lance le build, les types, le linter et les tests.
3. Prends ensuite les versions majeures une par une. Lis leurs notes de version, adapte le code touché et relance tout. Si une version majeure demande plus qu’un petit changement, reviens en arrière et note-la.
4. Fais un commit par mise à jour majeure, et un seul pour toutes les autres.
5. N’ajoute aucun paquet, et n’affaiblis aucun test pour que ça passe.

Termine par un tableau court: paquet, avant, après, et ce que le changement apporte ou casse. Mets à part celles que tu as laissées, avec la raison. Propose la pull request, sans l’ouvrir sans mon accord.`,
  },
  vulnerabilities: {
    name: 'Failles connues', about: 'Cherche les paquets vulnérables et corrige ceux qui nous touchent.', when: '', needs: '',
    prompt: `Cherche les failles connues dans les paquets de ce projet.

1. Lance l’audit de l’outil du projet (npm audit, pip-audit, cargo audit, composer audit ou son équivalent), paquets de développement à part.
2. Pour chaque faille, regarde si le code vulnérable est vraiment appelé ici, et si des données venues de l’extérieur peuvent l’atteindre.
3. Corrige celles qui nous touchent par la plus petite montée de version possible. Si le paquet est tiré par un autre, mets à jour celui-là, ou force la version et dis pourquoi.
4. Lance le build et les tests après chaque correction.

Termine par trois listes: corrigées, à traiter par quelqu’un avec la raison, sans effet ici avec la preuve. Si rien n’a changé depuis hier, dis-le en une ligne. Ne pousse rien sans mon accord.`,
  },
  tickets: {
    name: 'Tickets à compléter', about: 'Relit chaque nouveau ticket et pose la question qui manque.', when: 'À chaque nouveau ticket', needs: 'Linear',
    prompt: `Un ticket vient d’être créé. L’appel reçu dit lequel. Lis-le en entier, avec ses pièces jointes et les tickets liés.

1. Vérifie qu’on peut le prendre sans demander: le problème, pour qui, comment le reproduire pour un bug, et à quoi on saura que c’est fini.
2. Cherche dans le code où ça se passe. Note les fichiers concernés et ce qui existe déjà.
3. Cherche un doublon parmi les tickets ouverts.
4. Propose une version complétée: un titre clair, le contexte, les critères de fin, les fichiers, et une taille (petit, moyen, gros). N’invente aucun besoin: ce que tu ne sais pas devient une question.

Rends la version complétée et, à part, les questions à poser à son auteur, trois au plus. Attends mon accord avant de modifier le ticket ou d’y commenter. S’il est déjà complet, dis-le en une ligne.`,
  },
  week: {
    name: 'Le point du vendredi', about: 'Raconte ce qui a été livré, en cinq lignes.', when: '', needs: 'Slack',
    prompt: `Écris le point de la semaine de ce projet, pour des gens qui n’ont pas suivi.

1. Lis ce qui a été fusionné sur la branche principale depuis vendredi dernier: commits, pull requests et tickets liés.
2. Regroupe par résultat pour l’utilisateur, pas par fichier ni par personne. Laisse de côté le ménage interne, sauf s’il change quelque chose pour l’équipe.
3. Regarde ce qui est ouvert et bloqué, et depuis combien de temps.

Écris cinq lignes au plus, en langage courant: ce qui a été livré, ce qui arrive la semaine prochaine, ce qui bloque et qui peut débloquer. Pas de numéro de commit ni de jargon. Ne dis que ce que tu as vu.

Montre-moi le message, puis envoie-le sur Slack une fois mon accord donné, dans le canal que je te dirai. Si tu n’as pas accès à Slack, donne-moi seulement le texte.`,
  },
  notes: {
    name: 'Notes de version', about: 'Écrit ce qui change pour les utilisateurs depuis la dernière version.', when: '', needs: '',
    prompt: `Prépare les notes de la prochaine version.

1. Trouve la dernière version publiée: étiquette Git, ou le fichier des changements. Lis tout ce qui a été fusionné depuis.
2. Ne garde que ce qu’un utilisateur voit: nouveautés, améliorations, corrections. En cas de doute sur ce qu’un changement fait vraiment, lis le code, pas seulement le titre du commit.
3. Écris une ligne par point, en commençant par ce qu’on peut faire maintenant. Trois groupes au plus, le plus utile d’abord.
4. Signale à part ce qui demande une action: migration, réglage renommé, fonction retirée.

Suis la langue, le ton et le format des notes précédentes. Ajoute ton texte au fichier des changements s’il y en a un, sans changer le numéro de version et sans commit. Rien de visible depuis la dernière version? Dis-le et n’écris rien.`,
  },
  flaky: {
    name: 'Tests instables', about: 'Relance les tests, repère ceux qui varient et répare la cause.', when: '', needs: '',
    prompt: `Trouve les tests instables de ce projet.

1. Lance la suite de tests trois fois sans rien changer entre les lancements, dans un ordre différent si l’outil le permet. Note chaque test qui n’a pas toujours le même résultat.
2. Prends le plus fréquent. Relance-le seul, puis avec ses voisins, jusqu’à savoir ce qui le fait varier: horloge, ordre, données partagées, réseau, attente trop courte.
3. Corrige la cause. N’ajoute ni pause, ni nouvel essai automatique, et ne le saute pas.
4. Prouve-le: vingt lancements de suite sans échec.
5. Recommence avec le suivant, trois tests au plus par nuit.

Termine par la liste des tests instables, la cause de chacun, et réparé ou non. Si tout est stable, dis-le en une ligne. Ne pousse rien sans mon accord.`,
  },
  docs: {
    name: 'Doc à rattraper', about: 'Compare la doc au code et corrige ce qui n’est plus vrai.', when: '', needs: '',
    prompt: `Vérifie que la documentation de ce projet dit encore vrai.

1. Lis ce qui a changé dans le code depuis une semaine, puis cherche dans la doc, le README et les exemples tout ce qui en parle.
2. Essaie les commandes et les exemples que tu peux lancer sans risque. Compare les autres au code: noms, options, valeurs par défaut, chemins.
3. Corrige ce qui est faux, au même endroit et sur le même ton. Retire ce qui décrit une fonction disparue.
4. Note ce qui manque: une fonction visible par l’utilisateur et décrite nulle part.

Ne réécris pas ce qui est juste. Termine par la liste des corrections, avec ce qui disait faux et la ligne de code qui le montre, puis ce qui manque. Ne pousse rien sans mon accord.`,
  },
  translations: {
    name: 'Textes non traduits', about: 'Complète chaque langue, sans rien laisser en dur.', when: '', needs: '',
    prompt: `Complète les traductions de ce projet.

1. Trouve la langue de référence et les fichiers de textes. Compare les clés: celles qui manquent, celles restées identiques à la référence, celles que plus rien n’utilise.
2. Cherche aussi les textes visibles écrits en dur dans le code ajouté depuis une semaine.
3. Traduis ce qui manque en regardant où le texte s’affiche: un bouton reste court, le ton est celui des textes voisins. Garde les variables, les pluriels et les noms de produit tels quels.
4. Lance la vérification des textes du projet s’il y en a une, puis le build.

Ne retouche pas une traduction déjà faite, sauf si elle est fausse. Termine par le nombre de textes ajoutés par langue, et les trois dont tu es le moins sûr. Tout est à jour? Dis-le en une ligne. Ne pousse rien sans mon accord.`,
  },
  secrets: {
    name: 'Secrets oubliés', about: 'Cherche une clé ou un mot de passe laissé dans le dépôt.', when: '', needs: '',
    prompt: `Cherche des secrets laissés dans ce dépôt: clés d’API, mots de passe, jetons, clés privées, adresses de base de données avec leur mot de passe.

1. Regarde les fichiers suivis par Git et les commits des dernières 24 heures, sur toutes les branches. Si un outil de détection est déjà installé ici, sers-t’en.
2. Écarte les faux: exemples, valeurs de test, clés publiques.
3. Pour chaque vrai secret, donne le fichier, la ligne, le commit et le service concerné. N’affiche jamais sa valeur, même en partie, et ne l’essaie pas.

N’efface rien et ne réécris pas l’historique: un secret publié se remplace d’abord chez son fournisseur. Termine par la liste, le plus dangereux d’abord, avec quoi faire pour chacun. Rien trouvé? Une ligne suffit.`,
  },
  stalled: {
    name: 'PR qui dorment', about: 'Dit ce qui bloque chaque PR ouverte, et qui peut agir.', when: '', needs: 'GitHub',
    prompt: `Fais le tour des pull requests ouvertes de ce dépôt, brouillons à part.

1. Garde celles qui n’ont pas bougé depuis deux jours ouvrés.
2. Pour chacune, trouve ce qui bloque: relecture attendue, retours sans réponse, check en échec, conflit, ou décision à prendre.
3. Dis qui peut débloquer, et la prochaine action en une phrase.
4. Si c’est un conflit simple ou un check facile à réparer, propose de t’en occuper.

Rends une ligne par pull request, la plus ancienne d’abord: titre, âge, ce qui bloque, qui, quoi faire. Ne commente et ne relance personne sans mon accord. Rien ne dort? Dis-le en une ligne.`,
  },
  deploy: {
    name: 'Après un déploiement', about: 'Vérifie que tout va bien une fois la version en ligne.', when: 'À chaque déploiement', needs: '',
    prompt: `Une nouvelle version vient d’être déployée. L’appel reçu dit laquelle et où. S’il annonce un échec ou un déploiement encore en cours, dis-le et arrête-toi.

1. Liste ce que cette version change par rapport à la précédente.
2. Vérifie en lecture seule que le service répond: page d’accueil, adresse de santé, et le parcours le plus touché par les changements.
3. Avec les outils auxquels tu as accès (journaux, erreurs, mesures), compare les quinze minutes après le déploiement à l’heure d’avant: erreurs nouvelles, lenteurs, chute du trafic.
4. Si quelque chose casse, relie-le à un changement précis et donne la commande de retour arrière, sans la lancer.

Ne change rien en production. Commence ta réponse par un seul mot: bon, à surveiller ou à annuler. Puis trois lignes de preuves, et ce que tu n’as pas pu vérifier.`,
  },
};
