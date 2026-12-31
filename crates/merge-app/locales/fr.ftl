# The windows' text in French. `en.ftl` is the reference: it says how counts and names work.
# French counts 0 as singular (`[one]`).

## About window

about-title = À propos de triad
about-description = Fusion à trois voies et comparaison à deux voies
about-vcs-support = Conçu pour Jujutsu, avec une prise en charge complète de Git
about-version = Version { $version }
about-build-commit = Commit { $commit }
about-build-commit-change = Commit { $commit }, changement { $change }

## Window parts

result-title = Résultat
merge-toolbar = Outils de fusion
diff-toolbar = Outils de comparaison
input-lines = Lignes d’entrée
go-to-line-field = Numéro de ligne
no-matches = Aucun résultat
close = Fermer
copy-message = Copier le message
file-dialog-failed = Impossible d’afficher la boîte de dialogue des fichiers : { $error }
input-search-failed = Recherche impossible : { $error }
origins-failed = Impossible de lire l’origine des lignes : { $error }
watch-failed = Impossible de surveiller les modifications sur le disque : { $error }
settings-errors = Le fichier de configuration contient des erreurs : { $errors }

## Save, cancel and restore questions

prompt-save-unresolved = Enregistrer avec des conflits non résolus ?
prompt-save-with-conflicts = Enregistrer avec conflits
prompt-keep-editing = Continuer l’édition
prompt-discard-detail = Rien n’est écrit. La fusion reste non résolue dans git ou jj.
prompt-discard = Abandonner
prompt-cannot-write = Impossible d’écrire la sortie
prompt-cannot-record = Le dépôt n’a pas enregistré la sauvegarde
prompt-no-output = Aucun fichier de sortie.
prompt-quit = Quitter
prompt-try-again = Réessayer
prompt-restore-session = Restaurer la session précédente ?
prompt-restore-detail = Une session précédente sur ces fichiers s’est terminée sans résolution. Vous pouvez restaurer ses choix et modifications.
prompt-restore = Restaurer
prompt-start-over = Recommencer
prompt-cannot-restore = Impossible de restaurer la session
prompt-save-changes = Enregistrer les modifications ?
prompt-close-choices = Fermer sans écrire les choix ?
prompt-close-choices-detail = Abandonner ferme la fenêtre et n’écrit rien.
prompt-drop-fixes = Abandonner vos corrections des fichiers ?
prompt-drop-fixes-detail = Les fichiers fusionnent à nouveau sur les autres parents.
prompt-converge-conflicts =
    { $count ->
        [one] Converger avec { $count } conflit ?
       *[other] Converger avec { $count } conflits ?
    }
prompt-converge-conflicts-detail = Les commits fusionnés gardent les conflits. Résolvez-les plus tard avec triad-merge stack.
prompt-refresh-choices = Lister de nouveau les modifications ?
prompt-refresh-choices-detail = L’actualisation annule les choix effectués depuis le dernier affichage de la liste.
prompt-cannot-save = Impossible d’enregistrer le fichier
prompt-cannot-open = Impossible d’ouvrir le fichier
prompt-ok = OK
prompt-changed-detail = Rechargez-le et perdez vos modifications, ou gardez-les et écrasez-le plus tard.
prompt-reload = Recharger
prompt-output-changed-detail = Un autre programme l’a modifié après l’ouverture de la fusion. Enregistrer et quitter écrase ces modifications.
prompt-keep-mine = Garder la mienne
prompt-working-copy-stale = Enregistré, mais la copie de travail est périmée
prompt-working-copy-stale-detail = jj n’a pas pu mettre à jour les fichiers sur le disque. Corrigez la cause, par exemple un dossier en lecture seule, puis mettez à jour la copie de travail.
prompt-index-left-alone = Enregistré, mais l’index de git reste tel quel
prompt-index-left-alone-detail = Le conflit a changé hors de triad, par exemple par git add ou git merge --abort. Lancez git add pour indexer le résultat.
prompt-cannot-update-working-copy = Impossible de mettre à jour la copie de travail
prompt-update-working-copy = Actualiser la copie de travail
prompt-not-now = Pas maintenant
prompt-changed-on-disk = { $name } a changé sur le disque.
prompt-descendants-changed =
    { $count ->
        [one] L’enregistrement modifie les conflits de { $count } descendant.
       *[other] L’enregistrement modifie les conflits de { $count } descendants.
    }
prompt-unresolved-detail =
    { $count ->
        [one] { $count } conflit garde ses marqueurs, donc la fusion reste non résolue.
       *[other] { $count } conflits gardent leurs marqueurs, donc la fusion reste non résolue.
    }
prompt-unresolved-detail-git =
    { $count ->
        [one] { $count } conflit garde ses marqueurs, donc la fusion reste non résolue. git mergetool rétablit ensuite le fichier ; relancez-le pour restaurer cette session.
       *[other] { $count } conflits gardent leurs marqueurs, donc la fusion reste non résolue. git mergetool rétablit ensuite le fichier ; relancez-le pour restaurer cette session.
    }

## Counts

count-commits =
    { $count ->
        [one] { $count } commit
       *[other] { $count } commits
    }
count-files =
    { $count ->
        [one] { $count } fichier
       *[other] { $count } fichiers
    }
count-versions =
    { $count ->
        [one] { $count } version
       *[other] { $count } versions
    }
count-hunks =
    { $count ->
        [one] { $count } section
       *[other] { $count } sections
    }
changes-kept =
    { $count ->
        [one] { $kept } modification conservée sur { $count }
       *[other] { $kept } modifications conservées sur { $count }
    }
count-differences =
    { $count ->
        [one] { $count } différence
       *[other] { $count } différences
    }
count-conflicts =
    { $count ->
        [one] { $count } conflit
       *[other] { $count } conflits
    }
count-inherited-conflicts =
    { $count ->
        [one] { $count } conflit hérité
       *[other] { $count } conflits hérités
    }
count-unchanged-lines =
    { $count ->
        [one] { $count } ligne inchangée
       *[other] { $count } lignes inchangées
    }
count-duplicated-blocks =
    { $count ->
        [one] { $count } bloc dupliqué
       *[other] { $count } blocs dupliqués
    }

## Conflicted commits (stack window)

no-paths = aucun
stack-title = Commits en conflit
stack-empty = Aucun commit en conflit
refresh = Actualiser
stack-preview = Aperçu de l’enregistrement
preview-running = Aperçu de l’enregistrement…
working-copy = copie de travail
no-description = (aucune description)
commit-tooltip =
    ID de changement : { $change }
    ID de commit : { $commit }
    Date : { $date }
inherited = (hérité)
inherited-from = (hérité de { $origin })
origin-divergent = (divergent)
origin-hidden = (masqué)
stack-resolved = { $path } résolu dans { $change }
stack-saved-conflicts = { $path } enregistré dans { $change } avec des conflits
stack-error = La fusion de { $path } dans { $change } s’est terminée par une erreur
stack-inherited = { $path } hérite du conflit de { $origin } : résolvez-le d’abord là-bas
stack-inherited-hidden = { $path } hérite du conflit de { $origin }
preview-resolves = L’enregistrement résout le chemin dans { $change }
preview-keeps = L’enregistrement laisse des conflits dans { $change }
preview-no-rebase = Aucun descendant n’est rebasé

## Status icons

status-added = Ajouté
status-modified = Modifié
status-deleted = Supprimé
status-moved = Déplacé
status-copied = Copié
status-conflicted = En conflit

## Changed files (directory window)

dirs-title = Fichiers modifiés
dirs-empty = Aucun fichier ne diffère
dirs-against = { $files } par rapport à { $rev }
file-added = ajouté
file-deleted = supprimé
file-modified = modifié
file-renamed = renommé depuis { $from }
file-copied = copié depuis { $from }
file-from = depuis { $from }
file-undecodable = non décodable
file-binary = binaire
file-image = image
file-special = spécial
file-label = { $path } { $change }
file-label-why = { $path } { $change }, { $why }
at-operation = @ à l’opération { $operation }
no-file = { $name } (aucun fichier)

## History window

history-title = Historique de « { $path } »
history-empty = Aucune version
history-compare-current = Comparer avec le fichier actuel
version-conflict = (conflit)
evolog-title = Versions de { $change }
interdiff-title = { $change } depuis { $short }
dirs-since = { $files } depuis { $short }
interdiff-rebased = { $change } à { $short }, rebasé
interdiff-version = { $change } à { $short }
evolog-no-difference = Aucune différence avec la version actuelle
evolog-select-version = Sélectionnez une version pour voir ce que la modification a changé depuis
version-absent = (absent)
version-current = actuelle
version-no-changes = (aucune modification)
version-conflict-no-changes = (conflit, aucune modification)
version-other = (autre)

## Absorb window

absorb-title = Absorber
absorb-empty = Rien à absorber
absorb-done = Terminé
absorb-whole-path-refused = Un commit ultérieur modifie ce fichier : envoyez-le à un commit plus récent ou nouveau
absorb-undo = Annuler l’absorption
absorb-undone = L’absorption est annulée
absorb-send-to = Envoyer vers { $change }
absorb-dot-commit = Le bloc { $number } va dans { $change }
absorb-dot-stays = Le bloc { $number } reste dans { $source }
absorb-new-commit = Nouveau commit { $commit }
absorb-send-to-new = Envoyer au nouveau commit { $commit }
absorb-dot-new = Le bloc { $number } va dans le nouveau commit { $commit }
absorb-new-description = Description du nouveau commit { $commit }
absorb-blocked-change = Le nouveau commit { $commit } n’a aucun changement
absorb-blocked-description = Le nouveau commit { $commit } n’a pas de description
absorb-new-note = { $changes } déplacés dans { $commits }
count-new-commits =
    { $count ->
        [one] { $count } nouveau commit
       *[other] { $count } nouveaux commits
    }
absorb-note = Absorption de { $hunks } dans { $commits }
absorb-kept =
    { $count ->
        [one] { $count } section reste dans { $source }
       *[other] { $count } sections restent dans { $source }
    }
absorb-conflict = { $change } a maintenant un conflit dans { $paths }
absorb-conflict-gone = { $change } n’a plus de conflit dans { $paths }
absorb-conflict-help = Résolvez avec triad-merge stack, ou annulez l’absorption avec jj undo
absorb-conflict-short = Nouveau conflit dans { $changes } : annulez, ou lancez triad-merge stack
stays-in = Reste dans { $source }
stays-no-commit = Reste dans { $source } : aucun commit seul n’a écrit ses lignes
stays-would-conflict = Reste dans { $source } : il créerait un conflit dans { $change }
stays-whole-path = Reste dans { $source } : un fichier entier va seulement là où vous l’envoyez
working-copy-stale = Copie de travail périmée : jj workspace update-stale
index-left-alone = Le conflit a changé hors de triad : l’index de git reste tel quel
absorb-skipped = { $path } ignoré : { $reason }

## Split window

count-changes =
    { $count ->
        [one] { $count } modification
       *[other] { $count } modifications
    }
split-title = Diviser en commits
split-write = Terminé
split-add = Ajouter un commit
split-save = Enregistrer les commits et continuer
split-send-to = Envoyer vers le commit { $commit }
split-keep-in = Garder dans { $change }
id-menu = Copier l'ID
copy-change-id = Copier l'ID de changement
copy-commit-id = Copier l'ID de commit
copy-operation-id = Copier l'ID d'opération
split-remove = Retirer le commit
split-remove-title = Retirer le commit { $commit } ?
absorb-remove-title = Retirer le nouveau commit { $commit } ?
remove-commit-detail = Modifications qui retournent dans { $source } : { $hunks }
remove-commit-answer = Retirer
split-under = Sous @
split-parallel = En parallèle
split-commit = Commit { $number }
split-description = Description du commit { $number }
split-note = Division de { $changes } en { $commits }
split-undone = La division est annulée
split-dot-commit = La modification { $number } va dans le commit { $commit }
split-dot-stays = La modification { $number } reste dans { $change }
route-dot-divided = Le changement { $number } est divisé par lignes
route-count = { $target } : { $changes }
route-count-rest = { $changes } vont dans { $commits }
count-other-commits =
    { $count ->
        [one] { $count } autre commit
       *[other] { $count } autres commits
    }
split-blocked-change = Le commit { $commit } n’a aucune modification
split-blocked-description = Le commit { $commit } n’a pas de description
route-blocked-parallel = { $source } a des enfants : choisissez « { $under } » au lieu de « { $parallel } »

## Converge window
converge-changes =
    { $count ->
        [one] { $count } modification divergente
       *[other] { $count } modifications divergentes
    }
converge-copies =
    { $count ->
        [one] { $count } copie
       *[other] { $count } copies
    }
converge-rebases =
    { $count ->
        [one] { $count } descendant est rebasé
       *[other] { $count } descendants sont rebasés
    }
converge-gains =
    { $count ->
        [one] { $count } reçoit un conflit
       *[other] { $count } reçoivent un conflit
    }
converge-title = Faire converger les modifications divergentes
converge-write = Terminé
converge-write-tip =
    { $count ->
        [one] Fait converger { $count } modification en une opération
       *[other] Fait converger { $count } modifications en une opération
    }
converge-empty = Aucune modification divergente
converge-parents = Parents
converge-description = Description
converge-author = Auteur
converge-choose-one = Choisissez { $a }
converge-choose-two = Choisissez { $a } et { $b }
converge-choose-three = Choisissez { $a }, { $b } et { $c }
converge-the-parents = les parents
converge-the-description = la description
converge-the-author = l’auteur
converge-descriptions-differ = descriptions différentes
converge-same-both = identique dans les deux copies
converge-same-all = identique dans toutes les copies
converge-copies-heading = Copies
converge-reason = Raison de l’agent : { $reason }
converge-no-result = Pas encore de résultat
converge-files =
    { $count ->
        [one] Commit fusionné : { $count } fichier modifié
       *[other] Commit fusionné : { $count } fichiers modifiés
    }
converge-age-now = à l’instant
converge-age-minutes =
    { $count ->
        [one] il y a { $count } minute
       *[other] il y a { $count } minutes
    }
converge-age-hours =
    { $count ->
        [one] il y a { $count } heure
       *[other] il y a { $count } heures
    }
converge-age-days =
    { $count ->
        [one] il y a { $count } jour
       *[other] il y a { $count } jours
    }
converge-use-parents = Utiliser les parents
converge-use-description = Utiliser la description
converge-use-author = Utiliser l’auteur
converge-take-parents = Place le commit fusionné sur les parents de { $copy }. Cela peut modifier les fichiers.
converge-take-description = Reprend seulement la description de { $copy }. Les fichiers ne changent pas.
converge-take-author = Reprend seulement l’auteur de { $copy }. Les fichiers ne changent pas.
converge-parents-descend = Cette copie descend d’une autre copie ; ses parents ne peuvent pas être ceux du commit fusionné
converge-parents-first = Choisissez les parents pour voir les fichiers
converge-field = Description du commit fusionné
converge-field-prompt = Choisissez ou saisissez une description
converge-previewing = Aperçu de la fusion…
converge-preview = Aperçu : { $effects }
converge-moved = Le dépôt a changé depuis la liste : actualisez-la pour converger
converge-choice-gone = Une copie choisie n’existe plus : vérifiez les parents et l’auteur
converge-fix =
    { $count ->
        [one] Résolvez le conflit : cliquez sur le fichier rouge
       *[other] Résolvez { $count } conflits : cliquez sur chaque fichier rouge
    }
converge-fixes-gone = La fusion a changé : corrigez à nouveau les fichiers
converge-clean = Aucun conflit, aucun descendant à rebaser
converge-immutable = immuable
converge-not-in-revset = hors du revset
converge-no-difference = Le commit fusionné ne modifie aucun fichier
converge-merged = Fusionnés

## Open dialog

open-title-merge = Ouvrir une fusion
open-title-diff = Ouvrir une comparaison
mode-merge = Fusion
mode-diff = Comparaison
start-merge = Fusionner
start-diff = Comparer
slot-base = Base
slot-left = Gauche
slot-right = Droite
slot-output = Sortie
choose-base = Choisir le fichier de base
choose-left = Choisir le fichier de gauche
choose-right = Choisir le fichier de droite
choose-output = Choisir le fichier de sortie
missing-slot = Choisissez un fichier pour « { $slot } »

## Menus

menu-settings = Réglages…
menu-save = Enregistrer
menu-save-and-exit = Enregistrer et quitter
menu-save-copy-as = Enregistrer une copie sous…
menu-cancel = Annuler
menu-edit = Édition
menu-merge = Fusion
menu-go = Aller
menu-view = Présentation
menu-undo = Annuler l’action
menu-redo = Rétablir
menu-find = Rechercher…
menu-go-to-line = Aller à la ligne…
menu-copy-as-patch = Copier comme patch
menu-copy-difference-as-patch = Copier la différence comme patch
menu-toggle-left = Basculer gauche
menu-toggle-base = Basculer base
menu-toggle-right = Basculer droite
menu-clear-choice = Effacer le choix
menu-pick-selected-lines = Choisir les lignes sélectionnées
menu-take-base = Prendre la base
menu-take-left = Prendre gauche
menu-take-right = Prendre droite
menu-take-left-then-right = Prendre gauche puis droite
menu-take-right-then-left = Prendre droite puis gauche
menu-take-sorted-union = Prendre l’union triée
menu-take-left-all-unresolved = Prendre la gauche pour tous les conflits non résolus
menu-take-right-all-unresolved = Prendre la droite pour tous les conflits non résolus
menu-take-whole-left = Prendre tout le fichier de gauche
menu-take-whole-right = Prendre tout le fichier de droite
menu-executable = Garder le changement du bit d’exécution
menu-carry-moved-edit = Reporter la modification au bloc déplacé
menu-drop-duplicate = Supprimer le doublon
menu-next-difference = Différence suivante
menu-previous-difference = Différence précédente
menu-next-conflict = Conflit suivant
menu-previous-conflict = Conflit précédent
menu-go-to-move-end = Aller à l’autre bout du déplacement
menu-go-to-file-list = Aller à la liste des fichiers
menu-base-pane = Panneau de base
menu-blame = Origine des lignes
menu-syntax = Coloration syntaxique
menu-soft-wrap = Retour à la ligne
menu-whitespace = Caractères blancs
menu-collapse-unchanged = Replier les lignes inchangées
menu-unified = Vue unifiée
menu-scroll-sync = Défilement synchronisé du résultat

## Toolbar

tool-label-difference = Différence
tool-label-conflict = Conflit
tool-label-left = Gauche
tool-label-right = Droite
more = Plus
more-menu = Autres choix
more-base = Base
more-left-then-right = Gauche puis droite
more-right-then-left = Droite puis gauche
more-none = Aucun
tool-previous-difference = Différence précédente
tool-next-difference = Différence suivante
tool-previous-conflict = Conflit précédent
tool-next-conflict = Conflit suivant
tool-left = Basculer gauche dans la région courante
tool-base = Basculer base dans la région courante
tool-right = Basculer droite dans la région courante
tool-left-then-right = Prendre gauche puis droite dans la région courante
tool-right-then-left = Prendre droite puis gauche dans la région courante
tool-clear = Effacer le choix de la région courante
tool-undo = Annuler l’action
tool-redo = Rétablir
tool-base-pane = Afficher ou masquer le panneau de base
tool-find = Rechercher
tool-go-to-line = Aller à une ligne du résultat
tool-syntax = Activer ou désactiver les couleurs syntaxiques
tool-soft-wrap = Activer ou désactiver le retour à la ligne
tool-whitespace = Afficher ou masquer les caractères blancs
tool-executable = Garder ou abandonner le changement du bit d’exécution

## Conflict badge and pick targets

pick-label = { $title } dans la région { $region } sur { $regions }
pick-label-part = { $title } dans la région { $region } sur { $regions }, en partie
pick-label-unresolved = { $title } dans la région { $region } sur { $regions }, non résolu
pick-label-inherited = { $title } dans la région { $region } sur { $regions }, non résolu, hérité
inherited-pill = hérité
line-pick-label = Ligne { $line } de { $title }
badge-conflict = Conflit { $number } sur { $count }
badge-sides =
    { $kept ->
        [one] { $kept } côté sur { $sides }
       *[other] { $kept } côtés sur { $sides }
    }
badge-all-resolved = tous résolus
badge-resolved-one = Conflit résolu
badge-resolved-all = Les { $count } résolus
badge-unresolved-of = { $unresolved } sur { $count } non résolus

## Panes

role-left = Gauche
role-right = Droite
role-base = Base
role-side = Côté { $number }
role-base-of = Base { $number }
role-result = Résultat
role-parent = Parent
role-change = Modification
role-selected = Sélection
selection-markers = Ce fichier contient des marqueurs de conflit : gardez ou abandonnez chaque conflit en entier
select-title = Sélectionner les modifications
select-title-stage = Indexer des modifications
select-title-unstage = Désindexer des modifications
select-title-discard = Abandonner des modifications
select-title-move = Déplacer des modifications
select-title-restore = Restaurer des modifications
select-note-stage = Les modifications gardées vont dans l’index, et vos fichiers restent tels quels
select-note-unstage = Les modifications abandonnées sortent de l’index, et vos fichiers restent tels quels
select-note-discard = Les modifications abandonnées sont retirées de vos fichiers, et git n’en garde aucune copie
select-note-move = Les modifications gardées passent de { $source } à { $destination }, et les autres restent dans { $source }
select-note-restore = Les modifications abandonnées sont retirées de { $source }
side-index = Index
side-working-tree = Arbre de travail
left-out-conflict = { $path } est laissé de côté : il contient un conflit, que traite triad-merge resolve
left-out-submodule = { $path } est laissé de côté : c’est un sous-module ou un autre dépôt
left-out-large = { $path } est laissé de côté : il dépasse max-file-size-mib
left-out-link = { $path } est laissé de côté : c’est un lien symbolique et core.symlinks est désactivé
left-out-special = { $path } est laissé de côté : ce n’est pas un fichier ordinaire
files-list = Fichiers modifiés
keep-all-files = Garder tous les fichiers
keep-file = Garder { $path }
file-kept = gardé
file-kept-part = gardé en partie
file-dropped = abandonné
executable = exécutable
not-executable = non exécutable
whole-absent = Aucun fichier
whole-text = Texte, { $encoding }
whole-empty = Fichier vide
whole-binary = Fichier binaire
whole-large = Fichier au-delà de la limite de taille
whole-link = Lien vers { $target }
image-unknown = Pas une image que cette fenêtre peut afficher
image-unreadable = Impossible de lire cette image : { $reason }
image-too-large = { $width } × { $height } pixels : au-delà de la limite de { $max } pixels par côté
whole-bytes =
    { $count ->
        [one] { $count } octet
       *[other] { $count } octets
    }
cell-line = { $title }, ligne { $line } : { $text }
cell-no-line = { $title }, aucune ligne
cell-no-line-deleted = { $title }, aucune ligne : { $deleted }
placeholder-nothing =
    { $count ->
        [one] Rien de choisi ({ $count } ligne abandonnée)
       *[other] Rien de choisi ({ $count } lignes abandonnées)
    }
placeholder-deleted =
    { $count ->
        [one] { $count } ligne supprimée ({ $roles })
       *[other] { $count } lignes supprimées ({ $roles })
    }
lines-deleted =
    { $count ->
        [one] { $count } ligne supprimée
       *[other] { $count } lignes supprimées
    }
collapse-side = Replier { $title }
expand-side = Déplier { $title }
previous-match = Résultat précédent dans { $title }
next-match = Résultat suivant dans { $title }
match-count = { $number } sur { $count }
go-to-line-prompt = Aller à la ligne (1–{ $last }) :
go-to-line-current = Ligne actuelle { $line } sur { $last }
go-to-line-target = Aller à la ligne { $line }
temporary-copy-banner = Copies temporaires de { $tool } en lecture seule : pour modifier la copie de travail, lancez triad-merge diff PATH
snapshot-failed-banner = Enregistré, mais jj n’a pas consigné l’enregistrement : { $error }
conflict-markers-file = Ce fichier contient des marqueurs de conflit : Résoudre ouvre ses côtés dans la fenêtre de fusion
conflict-markers-side = { $title } contient un conflit, affiché ici avec ses marqueurs
resolve-conflict = Résoudre
show-merge = Afficher en fusion
show-diff = Afficher en diff
resolve-here = { $path } contient un conflit ; il s’ouvre donc ici pour être résolu
stored-merge = Lecture seule : le conflit de { $title }
resolved-merge = Lecture seule : le conflit de { $conflicted }, tel que { $resolved } l’a résolu
resolved-merge-unmatched = Lecture seule : le conflit de { $conflicted }, tel que { $resolved } l’a résolu, sauf les conflits aux lignes voisines modifiées
read-failed-banner = Impossible de recharger { $name }, son panneau garde son texte : { $error }
output-changed-banner = { $name } a changé sur le disque : Enregistrer et quitter l’écrase
copy-to-right = Copier cette différence à droite
copy-to-left = Copier cette différence à gauche
initial-base = B
initial-left = G
initial-right = D
moved-to-base = Bloc déplacé : aller à son autre bout, ligne { $line } de la base
moved-to-left = Bloc déplacé : aller à son autre bout, ligne { $line } de gauche
moved-to-right = Bloc déplacé : aller à son autre bout, ligne { $line } de droite
diff-pane-left = Gauche : { $name }
diff-pane-right = Droite : { $name }
diff-pane-unified = Vue unifiée : { $left } contre { $right }

## Status bar

repo-vcs = dépôt { $vcs }
repo-none = aucun dépôt
mode = fusion { $vcs }
mode-word = fusion { $vcs } par mot
encoding-utf8-bom = UTF-8 avec BOM
encoding-utf16le-bom = UTF-16 LE avec BOM
encoding-utf16be-bom = UTF-16 BE avec BOM
encoding-utf8-as-windows-1252 = UTF-8 lu comme Windows-1252
inputs-differ = { $encoding } (les entrées diffèrent)
word-merged =
    { $count ->
        [one] { $count } fusionné par mot
       *[other] { $count } fusionnés par mot
    }
unresolved =
    { $count ->
        [one] { $count } non résolu
       *[other] { $count } non résolus
    }
mixed-endings = fins de ligne mixtes
lookalike-character = { $code } { $name }, pas l’ASCII { $ascii }
journal-off-shared = pas de journal : cette fusion est ouverte dans une autre fenêtre
journal-off-unlocked = pas de journal : il ne peut pas être verrouillé
journal-off-kept = pas de journal : le journal d’une session précédente est conservé pour une restauration
journal-off-full = pas de journal : il a dépassé { $mib } Mio
compare-whitespace = caractères blancs significatifs
compare-line-endings = fins de ligne ignorées
compare-trailing = caractères blancs finaux ignorés
compare-amount = quantité de caractères blancs ignorée
compare-all = tous les caractères blancs ignorés
case-ignored = casse ignorée
patterns-ignored = motifs ignorés
blank-lines-ignored = lignes vides ignorées
diverge-whitespace-jj = comparaison des caractères blancs différente de jj
diverge-case = casse ignorée, contrairement à { $vcs }
diverge-patterns = motifs ignorés, contrairement à { $vcs }
diverge-same-change-git = changements identiques gardés, contrairement à git
diverge-word-git = mots fusionnés, contrairement à git
diverge-deep = conflits divisés à l’intérieur, contrairement à { $vcs }
diverge-syntax = limites syntaxiques respectées, contrairement à { $vcs }
copy-saved =
    { $count ->
        [0] Copie enregistrée, résolue
        [one] Copie enregistrée avec { $count } conflit
       *[other] Copie enregistrée avec { $count } conflits
    }
saved-selection = Enregistré
copy-saved-selection = Copie enregistrée
saved =
    { $count ->
        [0] Enregistré, résolu
        [one] Enregistré avec { $count } conflit
       *[other] Enregistré avec { $count } conflits
    }

## Result pane's right-click menu

choice-none = Aucun
choice-base = Base
choice-left = Gauche
choice-right = Droite
choice-left-then-right = Gauche + droite
choice-right-then-left = Droite + gauche
action-sorted-union = Union triée
suggested = Suggestion : { $action }
suggested-carry = Suggestion : reporter la modification de { $from } à la ligne { $line }
suggested-drop = Suggestion : supprimer le doublon de la ligne { $line }
edit-cut = Couper
edit-copy = Copier
edit-paste = Coller
edit-select-all = Tout sélectionner

## Error details

err-cannot-read = impossible de lire { $path } : { $detail }
err-cannot-read-plain = impossible de lire { $path }
err-cannot-write = impossible d’écrire { $path } : { $detail }
err-cannot-save = impossible d’enregistrer { $path } : { $detail }
err-cannot-find = impossible de trouver { $path } : { $detail }
err-in = { $path } : { $detail }
err-at-rev = { $path } à { $rev } : { $detail }
err-not-recorded = { $path } est écrit, mais le dépôt n’a pas enregistré la sauvegarde : { $detail }
err-save-writing = une sauvegarde écrit la fusion
err-no-output = la fusion n’a pas de sortie à écrire
err-save-running = une sauvegarde est en cours
err-session-ended = la fusion est terminée
err-read-only = la fusion est en lecture seule
err-encode = { $encoding } ne peut pas contenir { $character } (U+{ $code }) à la ligne { $line }
err-binary = fichier binaire : un octet NUL dans les { $bytes } premiers octets
err-invalid-utf8 = UTF-8 non valide à l’octet { $offset }
err-invalid-utf16 = substitut UTF-16 non apparié à l’octet { $offset }
err-odd-utf16 = fichier UTF-16 avec un nombre impair d’octets
err-too-many-lines = le texte contient { $lines } lignes, au-delà de la limite de { $limit } lignes (max-file-size-mib)
err-not-a-repository = { $path } n’est dans aucun dépôt git ou jj
err-not-utf8-path = { $path } n’est pas un chemin UTF-8
err-no-working-copy = { $path } n’a pas de copie de travail
err-outside-repository = { $path } est hors du dépôt
-run-update-stale = lancez jj workspace update-stale et réessayez
err-stale-file = { $path } sur le disque ne correspond pas à @ ; { -run-update-stale }
err-stale-workspace = la copie de travail dans { $path } est périmée ; { -run-update-stale }
err-unknown-revision = révision inconnue { $rev }
err-ambiguous-revision = la révision { $rev } est ambiguë
err-shallow-history = le clone superficiel n’a pas d’historique avant le commit { $commit } pour trouver la dernière modification de { $path } ; lancez git fetch --unshallow et réessayez
err-conflicted-at = { $path } est en conflit à { $rev }
err-no-index = { $name } n’a pas d’index
err-immutable = le commit { $rev } est immuable
err-not-conflicted-at = { $path } n’est pas en conflit à { $rev }
err-bad-config = { $key } a la valeur inconnue { $value }
err-backend = { $context } : { $detail }
err-not-a-file-conflict = { $path } n’est pas un conflit de fichiers
err-not-in-solution = { $path } n’est pas un fichier du commit fusionné
err-crossed-changes = une copie de { $change } descend d’un autre changement divergent, et inversement ; faites converger un seul changement avec -r 'change_id(CHANGE)'
err-unknown-operation = aucune opération { $op } : { $reason }
err-no-working-copy-at = l’espace de travail n’a pas de @ à l’opération { $op }
err-not-a-destination = { $rev } n’est pas un ancêtre modifiable de @ dans --into
err-whole-path-changed = le changement { $change } serait en conflit dans { $commit }, qui modifie son chemin plus tard
err-lines-into-existing = changement { $change } : un bloc avec des lignes choisies peut seulement rester ou aller dans un nouveau commit
err-not-a-hunk = le changement { $change } n’est pas un bloc ; seul un bloc a des lignes
err-no-line = le changement { $change } n’a pas de ligne { $side ->
        [removed] supprimée
       *[added] ajoutée
    } { $line }
err-no-lines = changement { $change } : la plage de lignes { $side ->
        [removed] supprimées
       *[added] ajoutées
    } est vide
err-no-change = aucune modification { $change } ; il y en a { $count }
err-no-commit = aucun commit { $commit } ; il y en a { $count }
err-empty-commit = le commit { $commit } ne reçoit aucune modification
err-parallel-with-children = { $commit } a des enfants ; --parallel ne divise qu’un commit sans enfants
err-hidden-source = { $rev } désigne un commit masqué : une opération ultérieure l’a réécrit ou abandonné
err-several-divergent = { $count } changements sont divergents ; indiquez-en un avec -r 'change_id(CHANGE)' : { $changes }
err-not-a-copy = { $copy } ne désigne pas une seule copie de { $change }
err-copy-descends = { $copy } descend d’une autre copie ; ses parents ne peuvent pas être ceux de la solution
err-dragged-path = { $path } changerait aussi : déplacez ensemble un fichier et le répertoire qui le remplace
err-repository-moved = le dépôt a changé depuis l’opération { $op } ; listez de nouveau les blocs
err-divergences-moved = le dépôt a changé depuis l’opération { $op } ; listez de nouveau les modifications divergentes
err-not-listing-token = { $token } n’est pas le jeton d’une liste ; listez de nouveau les modifications
err-listing-changed = les modifications diffèrent de la liste { $token } ; listez de nouveau les modifications
err-git-in-progress = git { $command } n’est pas terminé ; terminez-le ou annulez-le d’abord
err-index-conflicted = l’index contient des conflits ; résolvez-les d’abord
err-working-copy-moved = la copie de travail a changé depuis la liste { $id } ; listez de nouveau les modifications
err-cannot-sign = commit.gpgsign est actif, et triad ne peut pas signer les commits
err-git-no-identity = user.name et user.email ne sont pas définis ; git en a besoin pour les commits
err-git-staged-only = { $path } a une modification indexée absente du disque ; indexez-le ou désindexez-le d’abord
err-git-head-not-restored = HEAD est passé au commit { $commit }, mais l’index n’a pas été écrit : { $index } ; HEAD n’a pas pu revenir en arrière : { $restore }
err-sparse-index = triad ne peut pas lire un index clairsemé ; exécutez git sparse-checkout reapply --no-sparse-index
-see-op-log = voir jj op log
err-changed-since-absorb = le dépôt a changé depuis l’absorption, qui n’est pas annulée ; { -see-op-log }
err-changed-since-split = le dépôt a changé depuis la division, qui n’est pas annulée ; { -see-op-log }
err-changed-since-preview = le dépôt a changé depuis l’aperçu à l’opération { $op } ; { -nothing-written }
err-changed-during-write = le dépôt a changé pendant l’écriture ; { -nothing-written } ; réessayez
err-same-file = impossible d’enregistrer { $path } : les deux côtés sont ce fichier, avec des modifications différentes
err-edited-while-stale = la copie de travail contient des modifications faites pendant qu’elle était périmée ; lancez jj workspace update-stale pour les enregistrer
-nothing-written = rien n’est écrit
err-conflict-changed = { $path } dans { $change } a changé depuis que triad l’a lu ; { -nothing-written }
err-sides-changed = { $path } : jj a relu un conflit de { $after } côtés au lieu d’un de { $before }
err-jj-config-load = impossible de lire la configuration jj { $path } : { $detail }
err-jj-config-id = { $path } : pas un identifiant de configuration jj
err-jj-config-value = { $key } dans la configuration jj : { $detail }
err-jj-config-value-in = { $path } : { $key } dans la configuration jj : { $detail }
err-jj-config-get = lecture d’une valeur de configuration jj
err-jj-config-set = écriture d’une valeur de configuration jj
err-jj-config-find = recherche de la configuration jj du dépôt ou de l’espace de travail
err-auto-track = `snapshot.auto-track = { $text }` n’est pas un fileset
err-git-ignores = lecture des fichiers d’exclusion de git
err-jj-workspace = chargement de l’espace de travail jj
err-needs-jj = { $command } nécessite un dépôt jj
err-commit-changes-moved = les modifications du commit sont différentes maintenant ; rien n’est écrit
err-same-commit = la source et la destination sont le même commit
err-never-changed = aucun commit avant la copie de travail n’a modifié { $path }
err-parallel-changes = plusieurs commits parallèles sont les derniers à avoir modifié { $path } : { $changes }. Indiquez le parent de l’un d’eux avec --rev : { $example }
err-not-conflicted = { $path } n’est pas en conflit
err-still-conflicted = { $path } est encore en conflit dans la version suivante
err-no-resolved-file = { $path } n’est pas un fichier dans la version suivante
err-term-binary = { $path } est un fichier binaire, triad ne peut donc pas le fusionner
err-term-not-text = { $path } : { $term } n’est pas du texte : { $detail }
err-term-not-a-file = { $path } : { $term } est un { $kind } ; seuls les conflits de texte peuvent être résolus
err-kind-symlink = lien symbolique
err-kind-submodule = sous-module
err-kind-directory = répertoire
err-deleted-everywhere = { $path } est supprimé de tous les côtés ; rien à fusionner
err-empty-or-deleted = { $path } est vide d’un côté et supprimé d’un autre ; conservez-le ou supprimez-le à la main
err-conflict-moved = le conflit a changé hors de triad ; le fichier reste tel quel
err-unstored-file = le fichier contient des modifications que le dépôt n’a pas enregistrées ; supprimez le fichier à la main pour les abandonner
err-resolved-in-tree = { $path } n’a plus de marqueurs de conflit dans l’arbre de travail ; marquez-le comme résolu, ou remettez ses marqueurs pour le fusionner de nouveau
err-tree-not-text = { $path } : le fichier de l’arbre de travail n’est pas du texte ({ $detail }) ; remettez ses marqueurs de conflit, ou résolvez-le à la main
err-not-a-directory = { $path } n’est pas un répertoire
err-mixed = diff prend deux fichiers ou deux répertoires : { $dir } est un répertoire, { $other } non
err-overlap = impossible de garder à la fois { $file } et { $below } : { $file } serait un fichier et un répertoire
err-index-changed = { $path } a changé dans l’index de git depuis sa lecture par triad ; { -nothing-written }
err-head-changed = { $path } a changé dans le HEAD de git depuis sa lecture par triad ; { -nothing-written }
err-file-changed = { $path } a changé sur le disque depuis sa lecture par triad ; { -nothing-written }
err-changed-in-save = { $path } a changé sur le disque pendant l’enregistrement et n’est pas écrit ; des fichiers avant lui le sont
err-behind-link = { $path } se trouve derrière le lien symbolique { $link }
err-needs-git = { $command } nécessite un dépôt git ; dans un dépôt jj, utilisez { $instead }
-resolve-with-jj = résolvez avec `jj resolve`
err-git-in-jj = { $path } est un dépôt jj, où triad fusionne uniquement avec la sémantique de jj ; { -resolve-with-jj }
err-git-in-jj-resolve = { $path } est le répertoire de résolution de jj, où triad fusionne uniquement avec la sémantique de jj ; { -resolve-with-jj }
err-no-markers = aucun marqueur de conflit
err-unclosed = ligne { $line } : le conflit n’est pas fermé
err-nested = ligne { $line } : un conflit commence dans un autre
err-out-of-order = ligne { $line } : le marqueur n’est pas à sa place
err-no-separator = ligne { $line } : le conflit se termine avant son =======
err-bad-diff-line = ligne { $line } : une ligne de diff ne commence ni par ' ', ni par '-', ni par '+'
err-marker-shape = ligne { $line } : un conflit exige au moins deux côtés et une base de moins, trouvé { $sides } côtés et { $bases } bases
err-mixed-arity = ligne { $line } : un conflit de { $found } côtés après des conflits de { $expected }
err-too-many-sides = ligne { $line } : un conflit de { $sides } côtés ; au plus { $max } sont lus
err-shape = une fusion exige au moins deux côtés et une base de moins que de côtés, trouvé { $sides } côtés et { $bases } bases
err-journal-header = le journal n’a pas de ligne d’en-tête complète
err-journal-line = la ligne { $index } du journal ne s’analyse pas : { $detail }
err-journal-version = le journal a le format { $found }, pas { $expected }
err-journal-inputs = le journal a été écrit pour d’autres entrées
err-journal-alignment = le journal a été écrit pour un autre alignement de ces entrées, par exemple celui d’une autre version de triad
err-journal-command = la commande { $index } du journal ne s’applique pas : { $detail }
err-cannot-open-window = impossible d’ouvrir la fenêtre : { $detail }
err-io-not-found = fichier ou répertoire introuvable
err-io-permission = permission refusée
err-io-exists = le fichier existe déjà
err-io-is-directory = c’est un répertoire
err-io-not-directory = ce n’est pas un répertoire
err-io-full = plus d’espace sur le périphérique
err-io-read-only = le système de fichiers est en lecture seule

## gpui-component's text

component-replace = Remplacer
component-replace-all = Tout remplacer
component-clear = Effacer

err-content-limit = le fichier contient { $actual } octets ou plus, au-delà de la limite de { $mib } Mio (max-file-size-mib)
err-marker-limit = des marqueurs de conflit larges de { $width } caractères prendraient { $actual } octets, au-delà de la limite de { $mib } Mio (max-file-size-mib)
