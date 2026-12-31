# The windows' text in Dutch. `en.ftl` is the reference: it says how counts and names work.

## About window

about-title = Over triad
about-description = Drieweg-samenvoeging en tweewegvergelijking
about-vcs-support = Gemaakt voor Jujutsu, met volledige ondersteuning voor Git
about-version = Versie { $version }
about-build-commit = Commit { $commit }
about-build-commit-change = Commit { $commit }, change { $change }

## Window parts

result-title = Resultaat
merge-toolbar = Samenvoeggereedschap
diff-toolbar = Vergelijkingsgereedschap
input-lines = Invoerregels
go-to-line-field = Regelnummer
no-matches = Geen overeenkomsten
close = Sluiten
copy-message = Melding kopiëren
file-dialog-failed = Kan het bestandsvenster niet tonen: { $error }
input-search-failed = Kan niet zoeken: { $error }
origins-failed = Kan de herkomst van de regels niet lezen: { $error }
watch-failed = Kan wijzigingen op schijf niet volgen: { $error }
settings-errors = Het configuratiebestand bevat fouten: { $errors }

## Save, cancel and restore questions

prompt-save-unresolved = Opslaan met onopgeloste conflicten?
prompt-save-with-conflicts = Opslaan met conflicten
prompt-keep-editing = Verder bewerken
prompt-discard-detail = Verwerpen schrijft niets, en de samenvoeging blijft onopgelost in git of jj.
prompt-discard = Verwerpen
prompt-cannot-write = Kan de uitvoer niet schrijven
prompt-cannot-record = De repository heeft het opslaan niet vastgelegd
prompt-no-output = Dit venster heeft geen uitvoerbestand.
prompt-quit = Stoppen
prompt-try-again = Opnieuw proberen
prompt-restore-session = Vorige sessie herstellen?
prompt-restore-detail = Een eerdere sessie voor deze bestanden is onopgelost beëindigd. Je kunt de keuzes en bewerkingen herstellen.
prompt-restore = Herstellen
prompt-start-over = Opnieuw beginnen
prompt-cannot-restore = Kan de sessie niet herstellen
prompt-save-changes = Wijzigingen opslaan?
prompt-close-choices = Sluiten zonder de keuzes te schrijven?
prompt-close-choices-detail = Verwerpen sluit het venster en schrijft niets.
prompt-drop-fixes = Je correcties in de bestanden weggooien?
prompt-drop-fixes-detail = De bestanden worden opnieuw samengevoegd op de andere ouders.
prompt-converge-conflicts =
    { $count ->
        [one] Samenvoegen met { $count } conflict?
       *[other] Samenvoegen met { $count } conflicten?
    }
prompt-converge-conflicts-detail = De samengevoegde commits houden de conflicten. Los ze later op met triad-merge stack.
prompt-refresh-choices = De wijzigingen opnieuw tonen?
prompt-refresh-choices-detail = Vernieuwen verwerpt de keuzes sinds de laatste lijst.
prompt-cannot-save = Kan het bestand niet opslaan
prompt-cannot-open = Kan het bestand niet openen
prompt-ok = OK
prompt-changed-detail = Laad het opnieuw en verlies je bewerkingen, of houd ze en sla later eroverheen op.
prompt-reload = Opnieuw laden
prompt-output-changed-detail = Een ander programma heeft het gewijzigd nadat de samenvoeging openging. Opslaan en stoppen overschrijft die wijzigingen.
prompt-keep-mine = Mijn versie houden
prompt-working-copy-stale = Opgeslagen, maar de werkkopie is verouderd
prompt-working-copy-stale-detail = jj kon de bestanden op schijf niet bijwerken. Herstel de oorzaak, zoals een alleen-lezen map, en werk dan de werkkopie bij.
prompt-index-left-alone = Opgeslagen, maar de git-index blijft zoals hij is
prompt-index-left-alone-detail = Het conflict is buiten triad gewijzigd, bijvoorbeeld door git add of git merge --abort. Voer git add uit om het resultaat aan de index toe te voegen.
prompt-cannot-update-working-copy = Kan de werkkopie niet bijwerken
prompt-update-working-copy = Werkkopie bijwerken
prompt-not-now = Niet nu
prompt-changed-on-disk = { $name } is op schijf gewijzigd.
prompt-descendants-changed =
    { $count ->
        [one] Opslaan wijzigt de conflicten van { $count } afstammeling.
       *[other] Opslaan wijzigt de conflicten van { $count } afstammelingen.
    }
prompt-unresolved-detail =
    { $count ->
        [one] { $count } conflict houdt zijn markeringen, dus de samenvoeging blijft onopgelost.
       *[other] { $count } conflicten houden hun markeringen, dus de samenvoeging blijft onopgelost.
    }
prompt-unresolved-detail-git =
    { $count ->
        [one] { $count } conflict houdt zijn markeringen, dus de samenvoeging blijft onopgelost. git mergetool zet het bestand daarna terug; voer het opnieuw uit om deze sessie te herstellen.
       *[other] { $count } conflicten houden hun markeringen, dus de samenvoeging blijft onopgelost. git mergetool zet het bestand daarna terug; voer het opnieuw uit om deze sessie te herstellen.
    }

## Counts

count-commits =
    { $count ->
        [one] { $count } commit
       *[other] { $count } commits
    }
count-files =
    { $count ->
        [one] { $count } bestand
       *[other] { $count } bestanden
    }
count-versions =
    { $count ->
        [one] { $count } versie
       *[other] { $count } versies
    }
count-hunks =
    { $count ->
        [one] { $count } hunk
       *[other] { $count } hunks
    }
changes-kept =
    { $count ->
        [one] { $kept } van { $count } wijziging behouden
       *[other] { $kept } van { $count } wijzigingen behouden
    }
count-differences =
    { $count ->
        [one] { $count } verschil
       *[other] { $count } verschillen
    }
count-conflicts =
    { $count ->
        [one] { $count } conflict
       *[other] { $count } conflicten
    }
count-inherited-conflicts =
    { $count ->
        [one] { $count } geërfd conflict
       *[other] { $count } geërfde conflicten
    }
count-unchanged-lines =
    { $count ->
        [one] { $count } ongewijzigde regel
       *[other] { $count } ongewijzigde regels
    }
count-duplicated-blocks =
    { $count ->
        [one] { $count } dubbel blok
       *[other] { $count } dubbele blokken
    }

## Conflicted commits (stack window)

no-paths = geen
stack-title = Commits met conflicten
stack-empty = Geen commits met conflicten
refresh = Vernieuwen
stack-preview = Opslaan bekijken
preview-running = Opslaan voorvertonen…
working-copy = werkkopie
no-description = (geen beschrijving)
commit-tooltip =
    Change-ID: { $change }
    Commit-ID: { $commit }
    Datum: { $date }
inherited = (geërfd)
inherited-from = (geërfd van { $origin })
origin-divergent = (uiteenlopend)
origin-hidden = (verborgen)
stack-resolved = { $path } opgelost in { $change }
stack-saved-conflicts = { $path } opgeslagen in { $change } met conflicten
stack-error = De samenvoeging van { $path } in { $change } eindigde met een fout
stack-inherited = { $path } erft zijn conflict van { $origin }: los het eerst daar op
stack-inherited-hidden = { $path } erft zijn conflict van { $origin }
preview-resolves = Opslaan lost het pad op in { $change }
preview-keeps = Opslaan laat conflicten in { $change }
preview-no-rebase = Geen afstammeling wordt gerebased

## Status icons

status-added = Toegevoegd
status-modified = Gewijzigd
status-deleted = Verwijderd
status-moved = Verplaatst
status-copied = Gekopieerd
status-conflicted = Conflict

## Changed files (directory window)

dirs-title = Gewijzigde bestanden
dirs-empty = Geen bestanden verschillen
dirs-against = { $files } ten opzichte van { $rev }
file-added = toegevoegd
file-deleted = verwijderd
file-modified = gewijzigd
file-renamed = hernoemd van { $from }
file-copied = gekopieerd van { $from }
file-from = van { $from }
file-undecodable = niet te decoderen
file-binary = binair
file-image = afbeelding
file-special = speciaal
file-label = { $path } { $change }
file-label-why = { $path } { $change }, { $why }
at-operation = @ bij operatie { $operation }
no-file = { $name } (geen bestand)

## History window

history-title = Geschiedenis van ‘{ $path }’
history-empty = Geen versies
history-compare-current = Vergelijken met het huidige bestand
version-conflict = (conflict)
evolog-title = Versies van { $change }
interdiff-title = { $change } sinds { $short }
dirs-since = { $files } sinds { $short }
interdiff-rebased = { $change } op { $short }, gerebased
interdiff-version = { $change } op { $short }
evolog-no-difference = Geen verschil met de huidige versie
evolog-select-version = Selecteer een versie om te zien wat de wijziging sindsdien bewerkte
version-absent = (afwezig)
version-current = huidig
version-no-changes = (geen wijzigingen)
version-conflict-no-changes = (conflict, geen wijzigingen)
version-other = (anders)

## Absorb window

absorb-title = Absorberen
absorb-empty = Niets te absorberen
absorb-done = Klaar
absorb-whole-path-refused = Een latere commit wijzigt dit bestand: stuur het naar een nieuwere of nieuwe commit
absorb-undo = Herstel
absorb-undone = Het absorberen is ongedaan gemaakt
absorb-send-to = Naar { $change } sturen
absorb-dot-commit = Hunk { $number } gaat naar { $change }
absorb-dot-stays = Hunk { $number } blijft in { $source }
absorb-new-commit = Nieuwe commit { $commit }
absorb-send-to-new = Naar nieuwe commit { $commit } sturen
absorb-dot-new = Hunk { $number } gaat naar nieuwe commit { $commit }
absorb-new-description = Beschrijving van nieuwe commit { $commit }
absorb-blocked-change = Nieuwe commit { $commit } heeft geen wijziging
absorb-blocked-description = Nieuwe commit { $commit } heeft geen beschrijving
absorb-new-note = { $changes } verplaatst naar { $commits }
count-new-commits =
    { $count ->
        [one] { $count } nieuwe commit
       *[other] { $count } nieuwe commits
    }
absorb-note = { $hunks } geabsorbeerd in { $commits }
absorb-kept =
    { $count ->
        [one] { $count } hunk blijft in { $source }
       *[other] { $count } hunks blijven in { $source }
    }
absorb-conflict = { $change } heeft nu een conflict in { $paths }
absorb-conflict-gone = { $change } heeft geen conflict meer in { $paths }
absorb-conflict-help = Los op met triad-merge stack, of maak het absorberen ongedaan met jj undo
absorb-conflict-short = Nieuw conflict in { $changes }: herstel, of voer triad-merge stack uit
stays-in = Blijft in { $source }
stays-no-commit = Blijft in { $source }: geen enkele commit schreef al zijn regels
stays-would-conflict = Blijft in { $source }: het zou een conflict geven in { $change }
stays-whole-path = Blijft in { $source }: een heel bestand gaat alleen waar je het heen stuurt
working-copy-stale = Werkkopie is verouderd: voer jj workspace update-stale uit
index-left-alone = Het conflict is buiten triad veranderd: de git-index blijft zoals hij is
absorb-skipped = { $path } overgeslagen: { $reason }

## Split window

count-changes =
    { $count ->
        [one] { $count } wijziging
       *[other] { $count } wijzigingen
    }
split-title = Splitsen in commits
split-write = Klaar
split-add = Commit toevoegen
split-save = De commits opslaan en doorgaan
split-send-to = Naar commit { $commit } sturen
split-keep-in = In { $change } houden
id-menu = ID kopiëren
copy-change-id = Change-ID kopiëren
copy-commit-id = Commit-ID kopiëren
copy-operation-id = Operatie-ID kopiëren
split-remove = Commit verwijderen
split-remove-title = Commit { $commit } verwijderen?
absorb-remove-title = Nieuwe commit { $commit } verwijderen?
remove-commit-detail = Wijzigingen die teruggaan naar { $source }: { $hunks }
remove-commit-answer = Verwijderen
split-under = Onder @
split-parallel = Parallel
split-commit = Commit { $number }
split-description = Beschrijving van commit { $number }
split-note = { $changes } gesplitst in { $commits }
split-undone = Het splitsen is ongedaan gemaakt
split-dot-commit = Wijziging { $number } gaat naar commit { $commit }
split-dot-stays = Wijziging { $number } blijft in { $change }
route-dot-divided = Wijziging { $number } is per regel verdeeld
route-count = { $target }: { $changes }
route-count-rest = { $changes } gaan naar { $commits }
count-other-commits =
    { $count ->
        [one] { $count } andere commit
       *[other] { $count } andere commits
    }
split-blocked-change = Commit { $commit } heeft geen wijziging
split-blocked-description = Commit { $commit } heeft geen beschrijving
route-blocked-parallel = { $source } heeft kinderen: kies ‘{ $under }’ in plaats van ‘{ $parallel }’

## Converge window
converge-changes =
    { $count ->
        [one] { $count } uiteenlopende wijziging
       *[other] { $count } uiteenlopende wijzigingen
    }
converge-copies =
    { $count ->
        [one] { $count } kopie
       *[other] { $count } kopieën
    }
converge-rebases =
    { $count ->
        [one] { $count } afstammeling wordt gerebased
       *[other] { $count } afstammelingen worden gerebased
    }
converge-gains =
    { $count ->
        [one] { $count } krijgt een conflict
       *[other] { $count } krijgen een conflict
    }
converge-title = Uiteenlopende wijzigingen samenvoegen
converge-write = Klaar
converge-write-tip =
    { $count ->
        [one] Voegt { $count } wijziging samen in één operatie
       *[other] Voegt { $count } wijzigingen samen in één operatie
    }
converge-empty = Geen uiteenlopende wijzigingen
converge-parents = Ouders
converge-description = Beschrijving
converge-author = Auteur
converge-choose-one = Kies { $a }
converge-choose-two = Kies { $a } en { $b }
converge-choose-three = Kies { $a }, { $b } en { $c }
converge-the-parents = de ouders
converge-the-description = de beschrijving
converge-the-author = de auteur
converge-descriptions-differ = beschrijvingen verschillen
converge-same-both = gelijk in beide kopieën
converge-same-all = gelijk in alle kopieën
converge-copies-heading = Kopieën
converge-reason = Reden van de agent: { $reason }
converge-no-result = Nog geen resultaat
converge-files =
    { $count ->
        [one] Samengevoegde commit: { $count } bestand gewijzigd
       *[other] Samengevoegde commit: { $count } bestanden gewijzigd
    }
converge-age-now = zojuist
converge-age-minutes =
    { $count ->
        [one] { $count } minuut geleden
       *[other] { $count } minuten geleden
    }
converge-age-hours =
    { $count ->
        [one] { $count } uur geleden
       *[other] { $count } uur geleden
    }
converge-age-days =
    { $count ->
        [one] { $count } dag geleden
       *[other] { $count } dagen geleden
    }
converge-use-parents = Ouders gebruiken
converge-use-description = Beschrijving gebruiken
converge-use-author = Auteur gebruiken
converge-take-parents = Plaatst de samengevoegde commit op de ouders van { $copy }. Dit kan de bestanden wijzigen.
converge-take-description = Neemt alleen de beschrijving van { $copy } over. De bestanden blijven gelijk.
converge-take-author = Neemt alleen de auteur van { $copy } over. De bestanden blijven gelijk.
converge-parents-descend = Deze kopie stamt af van een andere kopie; de ouders ervan kunnen niet de ouders van de samengevoegde commit zijn
converge-parents-first = Kies de ouders om de bestanden te zien
converge-field = Beschrijving van de samengevoegde commit
converge-field-prompt = Kies of typ een beschrijving
converge-previewing = Voorbeeld van de samenvoeging maken…
converge-preview = Voorbeeld: { $effects }
converge-moved = De repository is gewijzigd sinds de lijst: vernieuw om samen te voegen
converge-choice-gone = Een gekozen kopie bestaat niet meer: controleer de ouders en de auteur
converge-fix =
    { $count ->
        [one] Los het conflict op: klik op het rode bestand
       *[other] Los { $count } conflicten op: klik op elk rood bestand
    }
converge-fixes-gone = De samenvoeging is gewijzigd: corrigeer de bestanden opnieuw
converge-clean = Geen conflicten, geen afstammelingen om te rebasen
converge-immutable = onveranderlijk
converge-not-in-revset = niet in de revset
converge-no-difference = De samengevoegde commit wijzigt geen bestanden
converge-merged = Samengevoegd

## Open dialog

open-title-merge = Een samenvoeging openen
open-title-diff = Een vergelijking openen
mode-merge = Samenvoegen
mode-diff = Vergelijken
start-merge = Samenvoegen
start-diff = Vergelijken
slot-base = Basis
slot-left = Links
slot-right = Rechts
slot-output = Uitvoer
choose-base = Het basisbestand kiezen
choose-left = Het linkerbestand kiezen
choose-right = Het rechterbestand kiezen
choose-output = Het uitvoerbestand kiezen
missing-slot = Kies een bestand voor ‘{ $slot }’

## Menus

menu-settings = Instellingen…
menu-save = Opslaan
menu-save-and-exit = Opslaan en stoppen
menu-save-copy-as = Kopie opslaan als…
menu-cancel = Annuleren
menu-edit = Wijzig
menu-merge = Samenvoegen
menu-go = Ga
menu-view = Weergave
menu-undo = Herstel
menu-redo = Opnieuw
menu-find = Zoek…
menu-go-to-line = Ga naar regel…
menu-copy-as-patch = Als patch kopiëren
menu-copy-difference-as-patch = Verschil als patch kopiëren
menu-toggle-left = Links aan/uit
menu-toggle-base = Basis aan/uit
menu-toggle-right = Rechts aan/uit
menu-clear-choice = Keuze wissen
menu-pick-selected-lines = Geselecteerde regels kiezen
menu-take-base = Basis nemen
menu-take-left = Links nemen
menu-take-right = Rechts nemen
menu-take-left-then-right = Links en dan rechts nemen
menu-take-right-then-left = Rechts en dan links nemen
menu-take-sorted-union = Gesorteerde vereniging nemen
menu-take-left-all-unresolved = Links nemen voor alle onopgeloste conflicten
menu-take-right-all-unresolved = Rechts nemen voor alle onopgeloste conflicten
menu-take-whole-left = Het hele linkerbestand nemen
menu-take-whole-right = Het hele rechterbestand nemen
menu-executable = Wijziging van uitvoerbaar-bit behouden
menu-carry-moved-edit = Bewerking naar verplaatst blok meenemen
menu-drop-duplicate = Duplicaat verwijderen
menu-next-difference = Volgend verschil
menu-previous-difference = Vorig verschil
menu-next-conflict = Volgend conflict
menu-previous-conflict = Vorig conflict
menu-go-to-move-end = Naar het andere eind van de verplaatsing
menu-go-to-file-list = Naar de bestandenlijst
menu-base-pane = Basispaneel
menu-blame = Herkomst
menu-syntax = Syntaxiskleuring
menu-soft-wrap = Regelomloop
menu-whitespace = Witruimte tonen
menu-collapse-unchanged = Ongewijzigd invouwen
menu-unified = Gecombineerde diffweergave
menu-scroll-sync = Resultaat synchroon scrollen

## Toolbar

tool-label-difference = Verschil
tool-label-conflict = Conflict
tool-label-left = Links
tool-label-right = Rechts
more = Meer
more-menu = Meer keuzes
more-base = Basis
more-left-then-right = Links en dan rechts
more-right-then-left = Rechts en dan links
more-none = Geen
tool-previous-difference = Vorig verschil
tool-next-difference = Volgend verschil
tool-previous-conflict = Vorig conflict
tool-next-conflict = Volgend conflict
tool-left = Links aan/uit in het huidige gebied
tool-base = Basis aan/uit in het huidige gebied
tool-right = Rechts aan/uit in het huidige gebied
tool-left-then-right = Links en dan rechts nemen in het huidige gebied
tool-right-then-left = Rechts en dan links nemen in het huidige gebied
tool-clear = De keuze van het huidige gebied wissen
tool-undo = Herstel
tool-redo = Opnieuw
tool-base-pane = Het basispaneel tonen of verbergen
tool-find = Zoek
tool-go-to-line = Naar een regel in het resultaat
tool-syntax = Syntaxiskleuren aan- of uitzetten
tool-soft-wrap = Regelomloop aan- of uitzetten
tool-whitespace = Witruimte tonen of verbergen
tool-executable = De wijziging van het uitvoerbaar-bit behouden of laten vallen

## Conflict badge and pick targets

pick-label = { $title } in gebied { $region } van { $regions }
pick-label-part = { $title } in gebied { $region } van { $regions }, gedeeltelijk
pick-label-unresolved = { $title } in gebied { $region } van { $regions }, onopgelost
pick-label-inherited = { $title } in gebied { $region } van { $regions }, onopgelost, geërfd
inherited-pill = geërfd
line-pick-label = Regel { $line } van { $title }
badge-conflict = Conflict { $number } van { $count }
badge-sides = { $kept } van { $sides } kanten
badge-all-resolved = alle opgelost
badge-resolved-one = Conflict opgelost
badge-resolved-all = Alle { $count } opgelost
badge-unresolved-of = { $unresolved } van { $count } onopgelost

## Panes

role-left = Links
role-right = Rechts
role-base = Basis
role-side = Kant { $number }
role-base-of = Basis { $number }
role-result = Resultaat
role-parent = Ouder
role-change = Wijziging
role-selected = Selectie
selection-markers = Dit bestand bevat conflictmarkeringen: behoud elk conflict in zijn geheel of laat het vallen
select-title = Wijzigingen selecteren
select-title-stage = Wijzigingen aan de index toevoegen
select-title-unstage = Wijzigingen uit de index halen
select-title-discard = Wijzigingen weggooien
select-title-move = Wijzigingen verplaatsen
select-title-restore = Wijzigingen herstellen
select-note-stage = Behouden wijzigingen gaan naar de index, en je bestanden blijven zoals ze zijn
select-note-unstage = Wat je laat vallen gaat uit de index, en je bestanden blijven zoals ze zijn
select-note-discard = Weggelaten wijzigingen verdwijnen uit je bestanden, en git bewaart geen kopie
select-note-move = Behouden wijzigingen gaan van { $source } naar { $destination }, en de andere blijven in { $source }
select-note-restore = Weggelaten wijzigingen verdwijnen uit { $source }
side-index = Index
side-working-tree = Werkmap
left-out-conflict = { $path } is weggelaten: het heeft een conflict, dat triad-merge resolve oplost
left-out-submodule = { $path } is weggelaten: het is een submodule of een andere repository
left-out-large = { $path } is weggelaten: het is groter dan max-file-size-mib
left-out-link = { $path } is weggelaten: het is een symbolische link en core.symlinks staat uit
left-out-special = { $path } is weggelaten: het is geen gewoon bestand
files-list = Gewijzigde bestanden
keep-all-files = Alle bestanden behouden
keep-file = { $path } behouden
file-kept = behouden
file-kept-part = deels behouden
file-dropped = vervallen
executable = uitvoerbaar
not-executable = niet uitvoerbaar
whole-absent = Geen bestand
whole-text = Tekst, { $encoding }
whole-empty = Leeg bestand
whole-binary = Binair bestand
whole-large = Bestand boven de groottelimiet
whole-link = Koppeling naar { $target }
image-unknown = Geen afbeelding die dit venster kan tonen
image-unreadable = Deze afbeelding kan niet worden gelezen: { $reason }
image-too-large = { $width } × { $height } pixels: boven de grens van { $max } pixels per zijde
whole-bytes =
    { $count ->
        [one] { $count } byte
       *[other] { $count } bytes
    }
cell-line = { $title }, regel { $line }: { $text }
cell-no-line = { $title }, geen regel
cell-no-line-deleted = { $title }, geen regel: { $deleted }
placeholder-nothing =
    { $count ->
        [one] Niets gekozen ({ $count } regel weggelaten)
       *[other] Niets gekozen ({ $count } regels weggelaten)
    }
placeholder-deleted =
    { $count ->
        [one] { $count } regel verwijderd ({ $roles })
       *[other] { $count } regels verwijderd ({ $roles })
    }
lines-deleted =
    { $count ->
        [one] { $count } regel verwijderd
       *[other] { $count } regels verwijderd
    }
collapse-side = { $title } invouwen
expand-side = { $title } uitvouwen
previous-match = Vorige overeenkomst in { $title }
next-match = Volgende overeenkomst in { $title }
match-count = { $number } van { $count }
go-to-line-prompt = Ga naar regel (1–{ $last }):
go-to-line-current = Huidige regel { $line } van { $last }
go-to-line-target = Ga naar regel { $line }
temporary-copy-banner = Alleen-lezen tijdelijke kopieën van { $tool }: voer triad-merge diff PATH uit om de werkkopie te bewerken
snapshot-failed-banner = Opgeslagen, maar jj heeft de opslag niet vastgelegd: { $error }
conflict-markers-file = Dit bestand bevat conflictmarkeringen: Oplossen opent de kanten ervan in het samenvoegvenster
conflict-markers-side = { $title } bevat een conflict, hier getoond met de markeringen
resolve-conflict = Oplossen
show-merge = Tonen als samenvoeging
show-diff = Tonen als diff
resolve-here = { $path } bevat een conflict en opent daarom hier om het op te lossen
stored-merge = Alleen-lezen: het conflict in { $title }
resolved-merge = Alleen-lezen: het conflict in { $conflicted }, zoals { $resolved } het oploste
resolved-merge-unmatched = Alleen-lezen: het conflict in { $conflicted }, zoals { $resolved } het oploste, behalve conflicten met gewijzigde buurregels
read-failed-banner = { $name } kon niet opnieuw worden geladen, dus het paneel houdt zijn tekst: { $error }
output-changed-banner = { $name } is op de schijf gewijzigd: Opslaan en stoppen overschrijft het
copy-to-right = Dit verschil naar rechts kopiëren
copy-to-left = Dit verschil naar links kopiëren
initial-base = B
initial-left = L
initial-right = R
moved-to-base = Verplaatst blok: naar het andere eind, basis regel { $line }
moved-to-left = Verplaatst blok: naar het andere eind, links regel { $line }
moved-to-right = Verplaatst blok: naar het andere eind, rechts regel { $line }
diff-pane-left = Links: { $name }
diff-pane-right = Rechts: { $name }
diff-pane-unified = Gecombineerde diff: { $left } tegen { $right }

## Status bar

repo-vcs = { $vcs }-repo
repo-none = geen repo
mode = { $vcs }-samenvoeging
mode-word = { $vcs }-samenvoeging per woord
encoding-utf8-bom = UTF-8 met BOM
encoding-utf16le-bom = UTF-16 LE met BOM
encoding-utf16be-bom = UTF-16 BE met BOM
encoding-utf8-as-windows-1252 = UTF-8 gelezen als Windows-1252
inputs-differ = { $encoding } (invoer verschilt)
word-merged = { $count } per woord samengevoegd
unresolved = { $count } onopgelost
mixed-endings = gemengde regeleinden
lookalike-character = { $code } { $name }, geen ASCII { $ascii }
journal-off-shared = geen journaal: deze samenvoeging is in een ander venster open
journal-off-unlocked = geen journaal: het kan niet worden vergrendeld
journal-off-kept = geen journaal: het journaal van een eerdere sessie blijft bewaard voor herstel
journal-off-full = geen journaal: het groeide voorbij { $mib } MiB
compare-whitespace = witruimte telt
compare-line-endings = regeleinden genegeerd
compare-trailing = witruimte aan regeleinde genegeerd
compare-amount = hoeveelheid witruimte genegeerd
compare-all = alle witruimte genegeerd
case-ignored = hoofdletterongevoelig
patterns-ignored = patronen genegeerd
blank-lines-ignored = lege regels genegeerd
diverge-whitespace-jj = witruimte anders vergeleken dan jj
diverge-case = hoofdletterongevoelig, anders dan { $vcs }
diverge-patterns = patronen genegeerd, anders dan { $vcs }
diverge-same-change-git = gelijke wijzigingen behouden, anders dan git
diverge-word-git = woorden samengevoegd, anders dan git
diverge-deep = conflicten binnenin gesplitst, anders dan { $vcs }
diverge-syntax = syntaxisgrenzen behouden, anders dan { $vcs }
copy-saved =
    { $count ->
        [0] Kopie opgeslagen, opgelost
        [one] Kopie opgeslagen met { $count } conflict
       *[other] Kopie opgeslagen met { $count } conflicten
    }
saved-selection = Opgeslagen
copy-saved-selection = Kopie opgeslagen
saved =
    { $count ->
        [0] Opgeslagen, opgelost
        [one] Opgeslagen met { $count } conflict
       *[other] Opgeslagen met { $count } conflicten
    }

## Result pane's right-click menu

choice-none = Geen
choice-base = Basis
choice-left = Links
choice-right = Rechts
choice-left-then-right = Links + rechts
choice-right-then-left = Rechts + links
action-sorted-union = Gesorteerde vereniging
suggested = Voorstel: { $action }
suggested-carry = Voorstel: bewerking van { $from } meenemen naar regel { $line }
suggested-drop = Voorstel: dubbel van regel { $line } verwijderen
edit-cut = Knip
edit-copy = Kopieer
edit-paste = Plak
edit-select-all = Selecteer alles

## Error details

err-cannot-read = kan { $path } niet lezen: { $detail }
err-cannot-read-plain = kan { $path } niet lezen
err-cannot-write = kan { $path } niet schrijven: { $detail }
err-cannot-save = kan { $path } niet opslaan: { $detail }
err-cannot-find = kan { $path } niet vinden: { $detail }
err-in = { $path }: { $detail }
err-at-rev = { $path } bij { $rev }: { $detail }
err-not-recorded = { $path } is geschreven, maar de repository heeft het opslaan niet vastgelegd: { $detail }
err-save-writing = een opslag schrijft de samenvoeging
err-no-output = de samenvoeging heeft geen uitvoer om te schrijven
err-save-running = er loopt een opslag
err-session-ended = de samenvoeging is beëindigd
err-read-only = de samenvoeging is alleen-lezen
err-encode = { $encoding } kan { $character } (U+{ $code }) op regel { $line } niet bevatten
err-binary = binair bestand: een NUL-byte in de eerste { $bytes } bytes
err-invalid-utf8 = ongeldige UTF-8 bij byte { $offset }
err-invalid-utf16 = ongepaard UTF-16-surrogaat bij byte { $offset }
err-odd-utf16 = UTF-16-bestand met een oneven aantal bytes
err-too-many-lines = de tekst bevat { $lines } regels, boven de limiet van { $limit } regels (max-file-size-mib)
err-not-a-repository = { $path } ligt niet in een git- of jj-repository
err-not-utf8-path = { $path } is geen UTF-8-pad
err-no-working-copy = { $path } heeft geen werkkopie
err-outside-repository = { $path } ligt buiten de repository
-run-update-stale = voer jj workspace update-stale uit en probeer opnieuw
err-stale-file = { $path } op schijf komt niet overeen met @; { -run-update-stale }
err-stale-workspace = de werkkopie in { $path } is verouderd; { -run-update-stale }
err-unknown-revision = onbekende revisie { $rev }
err-ambiguous-revision = revisie { $rev } is dubbelzinnig
err-shallow-history = de ondiepe kloon heeft geen geschiedenis vóór commit { $commit } om de laatste wijziging van { $path } te vinden; voer git fetch --unshallow uit en probeer opnieuw
err-conflicted-at = { $path } heeft conflicten bij { $rev }
err-no-index = { $name } heeft geen index
err-immutable = commit { $rev } is onveranderlijk
err-not-conflicted-at = { $path } heeft geen conflicten bij { $rev }
err-bad-config = { $key } heeft de onbekende waarde { $value }
err-backend = { $context }: { $detail }
err-not-a-file-conflict = { $path } is geen conflict van bestanden
err-not-in-solution = { $path } is geen bestand in de samengevoegde commit
err-crossed-changes = een kopie van { $change } stamt af van een andere divergente wijziging, en andersom; voeg er één apart samen met -r 'change_id(CHANGE)'
err-unknown-operation = geen bewerking { $op }: { $reason }
err-no-working-copy-at = de workspace heeft geen @ bij bewerking { $op }
err-not-a-destination = { $rev } is geen wijzigbare voorouder van @ in --into
err-whole-path-changed = wijziging { $change } zou een conflict geven in { $commit }, dat het pad later wijzigt
err-lines-into-existing = wijziging { $change }: een blok met gekozen regels kan alleen blijven of naar een nieuwe commit gaan
err-not-a-hunk = wijziging { $change } is geen blok; alleen een blok heeft regels
err-no-line = wijziging { $change } heeft geen { $side ->
        [removed] verwijderde
       *[added] toegevoegde
    } regel { $line }
err-no-lines = wijziging { $change }: het bereik van { $side ->
        [removed] verwijderde
       *[added] toegevoegde
    } regels is leeg
err-no-change = geen wijziging { $change }; er zijn er { $count }
err-no-commit = geen commit { $commit }; er zijn er { $count }
err-empty-commit = commit { $commit } krijgt geen wijziging
err-parallel-with-children = { $commit } heeft kinderen; --parallel splitst alleen een commit zonder kinderen
err-hidden-source = { $rev } noemt een verborgen commit: een latere operatie heeft hem herschreven of opgegeven
err-several-divergent = { $count } wijzigingen zijn divergent; geef er één op met -r 'change_id(CHANGE)': { $changes }
err-not-a-copy = { $copy } benoemt niet één kopie van { $change }
err-copy-descends = { $copy } stamt af van een andere kopie; de ouders ervan kunnen niet de ouders van de oplossing zijn
err-dragged-path = { $path } zou ook veranderen: verplaats een bestand en de map die het vervangt samen
err-repository-moved = de repository is gewijzigd sinds bewerking { $op }; toon de blokken opnieuw
err-divergences-moved = de repository is gewijzigd sinds bewerking { $op }; toon de uiteenlopende wijzigingen opnieuw
err-not-listing-token = { $token } is geen token van een lijst; toon de wijzigingen opnieuw
err-listing-changed = de wijzigingen wijken af van lijst { $token }; toon de wijzigingen opnieuw
err-git-in-progress = git { $command } is niet voltooid; voltooi of breek het eerst af
err-index-conflicted = de index bevat conflicten; los ze eerst op
err-working-copy-moved = de werkkopie is gewijzigd sinds lijst { $id }; toon de wijzigingen opnieuw
err-cannot-sign = commit.gpgsign staat aan, en triad kan commits niet ondertekenen
err-git-no-identity = user.name en user.email zijn niet ingesteld; git heeft ze nodig voor commits
err-git-staged-only = { $path } heeft een wijziging in de index die niet op schijf staat; voeg het eerst toe aan de index of haal het eruit
err-git-head-not-restored = HEAD staat nu op commit { $commit }, maar de index is niet geschreven: { $index }; HEAD kon niet terug: { $restore }
err-sparse-index = triad kan geen sparse index lezen; voer git sparse-checkout reapply --no-sparse-index uit
-see-op-log = zie jj op log
err-changed-since-absorb = de repository is gewijzigd sinds het absorberen, dat niet ongedaan wordt gemaakt; { -see-op-log }
err-changed-since-split = de repository is gewijzigd sinds het splitsen, dat niet ongedaan wordt gemaakt; { -see-op-log }
err-changed-since-preview = de repository is gewijzigd sinds de voorvertoning bij bewerking { $op }; { -nothing-written }
err-changed-during-write = de repository is gewijzigd tijdens het schrijven; { -nothing-written }; probeer het opnieuw
err-same-file = kan { $path } niet opslaan: beide kanten zijn dit bestand, met verschillende wijzigingen
err-edited-while-stale = de werkkopie bevat wijzigingen die zijn gemaakt terwijl ze verouderd was; voer jj workspace update-stale uit om ze vast te leggen
-nothing-written = er is niets geschreven
err-conflict-changed = { $path } in { $change } is gewijzigd sinds triad het las; { -nothing-written }
err-sides-changed = { $path }: jj las een conflict van { $after } kanten terug in plaats van een van { $before }
err-jj-config-load = kan de jj-configuratie { $path } niet lezen: { $detail }
err-jj-config-id = { $path }: geen jj-configuratie-id
err-jj-config-value = { $key } in de jj-configuratie: { $detail }
err-jj-config-value-in = { $path }: { $key } in de jj-configuratie: { $detail }
err-jj-config-get = bij het lezen van een jj-configuratiewaarde
err-jj-config-set = bij het instellen van een jj-configuratiewaarde
err-jj-config-find = bij het zoeken naar de jj-configuratie van de repository of workspace
err-auto-track = `snapshot.auto-track = { $text }` is geen fileset
err-git-ignores = bij het lezen van de negeerbestanden van git
err-jj-workspace = bij het laden van de jj-workspace
err-needs-jj = { $command } heeft een jj-repository nodig
err-commit-changes-moved = de wijzigingen van de commit zijn nu anders; er wordt niets geschreven
err-same-commit = de bron en het doel zijn dezelfde commit
err-never-changed = geen commit vóór de werkkopie heeft { $path } gewijzigd
err-parallel-changes = meerdere parallelle commits hebben { $path } het laatst gewijzigd: { $changes }. Geef de parent van een ervan op met --rev: { $example }
err-not-conflicted = { $path } heeft geen conflicten
err-still-conflicted = { $path } heeft in de latere versie nog conflicten
err-no-resolved-file = { $path } is in de latere versie geen bestand
err-term-binary = { $path } is een binair bestand, dus triad kan het niet samenvoegen
err-term-not-text = { $path }: { $term } is geen tekst: { $detail }
err-term-not-a-file = { $path }: { $term } is een { $kind }; alleen tekstconflicten zijn op te lossen
err-kind-symlink = symbolische koppeling
err-kind-submodule = submodule
err-kind-directory = map
err-deleted-everywhere = { $path } is aan elke kant verwijderd; niets om samen te voegen
err-empty-or-deleted = { $path } is aan de ene kant leeg en aan een andere kant verwijderd; behoud of verwijder het met de hand
err-conflict-moved = het conflict is buiten triad veranderd; het bestand blijft zoals het is
err-unstored-file = het bestand bevat wijzigingen die de repository niet heeft opgeslagen; verwijder het bestand met de hand om ze te laten vallen
err-resolved-in-tree = { $path } heeft geen conflictmarkeringen meer in de werkboom; markeer het als opgelost, of zet de markeringen terug om het opnieuw samen te voegen
err-tree-not-text = { $path }: het bestand in de werkboom is geen tekst ({ $detail }); zet de conflictmarkeringen terug, of los het met de hand op
err-not-a-directory = { $path } is geen map
err-mixed = diff neemt twee bestanden of twee mappen: { $dir } is een map, { $other } niet
err-overlap = kan { $file } en { $below } niet allebei behouden: { $file } zou een bestand en een map zijn
err-index-changed = { $path } is in de index van git gewijzigd sinds triad het las; { -nothing-written }
err-head-changed = { $path } is in de HEAD van git gewijzigd sinds triad het las; { -nothing-written }
err-file-changed = { $path } is op schijf gewijzigd sinds triad het las; { -nothing-written }
err-changed-in-save = { $path } is tijdens het opslaan op schijf gewijzigd en niet geschreven; bestanden ervoor wel
err-behind-link = { $path } ligt achter de symbolische koppeling { $link }
err-needs-git = { $command } heeft een git-repository nodig; gebruik in een jj-repository { $instead }
-resolve-with-jj = los op met `jj resolve`
err-git-in-jj = { $path } is een jj-repository, waar triad alleen met de semantiek van jj samenvoegt; { -resolve-with-jj }
err-git-in-jj-resolve = { $path } is de oplosmap van jj, waar triad alleen met de semantiek van jj samenvoegt; { -resolve-with-jj }
err-no-markers = geen conflictmarkeringen
err-unclosed = regel { $line }: het conflict is niet gesloten
err-nested = regel { $line }: een conflict begint binnen een ander
err-out-of-order = regel { $line }: de markering staat niet op zijn plaats
err-no-separator = regel { $line }: het conflict eindigt vóór zijn =======
err-bad-diff-line = regel { $line }: een diff-regel begint niet met ' ', '-' of '+'
err-marker-shape = regel { $line }: een conflict heeft minstens twee kanten en één basis minder nodig, gevonden { $sides } kanten en { $bases } bases
err-mixed-arity = regel { $line }: een conflict van { $found } kanten na conflicten van { $expected }
err-too-many-sides = regel { $line }: een conflict van { $sides } kanten; hoogstens { $max } worden gelezen
err-shape = een samenvoeging heeft minstens twee kanten en één basis minder dan kanten nodig, gevonden { $sides } kanten en { $bases } bases
err-journal-header = het journaal heeft geen volledige kopregel
err-journal-line = regel { $index } van het journaal is niet te lezen: { $detail }
err-journal-version = het journaal heeft formaat { $found }, niet { $expected }
err-journal-inputs = het journaal is voor andere invoer geschreven
err-journal-alignment = het journaal is voor een andere uitlijning van deze invoer geschreven, bijvoorbeeld door een andere versie van triad
err-journal-command = commando { $index } van het journaal is niet toe te passen: { $detail }
err-cannot-open-window = kan het venster niet openen: { $detail }
err-io-not-found = bestand of map bestaat niet
err-io-permission = toegang geweigerd
err-io-exists = het bestand bestaat al
err-io-is-directory = het is een map
err-io-not-directory = geen map
err-io-full = geen ruimte meer op het apparaat
err-io-read-only = het bestandssysteem is alleen-lezen

## gpui-component's text

component-replace = Vervangen
component-replace-all = Alles vervangen
component-clear = Wissen

err-content-limit = het bestand bevat { $actual } bytes of meer, boven de limiet van { $mib } MiB (max-file-size-mib)
err-marker-limit = conflictmarkeringen van { $width } tekens breed zouden { $actual } bytes beslaan, boven de limiet van { $mib } MiB (max-file-size-mib)
