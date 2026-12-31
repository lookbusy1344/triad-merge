# The windows' text in Swedish. `en.ftl` is the reference: it says how counts and names work.

## About window

about-title = Om triad
about-description = Trevägssammanslagning och tvåvägsjämförelse
about-vcs-support = Byggt för Jujutsu, med fullt stöd för Git
about-version = Version { $version }
about-build-commit = Commit { $commit }
about-build-commit-change = Commit { $commit }, ändring { $change }

## Window parts

result-title = Resultat
merge-toolbar = Sammanslagningsverktyg
diff-toolbar = Jämförelseverktyg
input-lines = Indatarader
go-to-line-field = Radnummer
no-matches = Inga träffar
close = Stäng
copy-message = Kopiera meddelande
file-dialog-failed = Kan inte visa fildialogen: { $error }
input-search-failed = Kan inte söka: { $error }
origins-failed = Kan inte läsa radernas ursprung: { $error }
watch-failed = Kan inte bevaka ändringar på disken: { $error }
settings-errors = Inställningsfilen har fel: { $errors }

## Save, cancel and restore questions

prompt-save-unresolved = Spara med olösta konflikter?
prompt-save-with-conflicts = Spara med konflikter
prompt-keep-editing = Fortsätt redigera
prompt-discard-detail = Kassera skriver ingenting, och sammanslagningen förblir olöst i git eller jj.
prompt-discard = Kassera
prompt-cannot-write = Kan inte skriva utdata
prompt-cannot-record = Förrådet registrerade inte sparandet
prompt-no-output = Det här fönstret har ingen utdatafil.
prompt-quit = Avsluta
prompt-try-again = Försök igen
prompt-restore-session = Återställa förra sessionen?
prompt-restore-detail = En tidigare session med de här filerna avslutades olöst. Du kan återställa dess val och redigeringar.
prompt-restore = Återställ
prompt-start-over = Börja om
prompt-cannot-restore = Kan inte återställa sessionen
prompt-save-changes = Spara ändringarna?
prompt-close-choices = Stäng utan att skriva valen?
prompt-close-choices-detail = Kassera stänger fönstret och skriver ingenting.
prompt-drop-fixes = Kasta dina rättningar i filerna?
prompt-drop-fixes-detail = Filerna slås samman igen på de andra föräldrarna.
prompt-converge-conflicts =
    { $count ->
        [one] Sammanföra med { $count } konflikt?
       *[other] Sammanföra med { $count } konflikter?
    }
prompt-converge-conflicts-detail = De sammanslagna commiterna behåller konflikterna. Lös dem senare med triad-merge stack.
prompt-refresh-choices = Lista ändringarna igen?
prompt-refresh-choices-detail = Uppdatera kastar valen som gjorts sedan den senaste listningen.
prompt-cannot-save = Kan inte spara filen
prompt-cannot-open = Filen kan inte öppnas
prompt-ok = OK
prompt-changed-detail = Läs in den igen och förlora dina redigeringar, eller behåll dem och spara över den senare.
prompt-reload = Läs in igen
prompt-output-changed-detail = Ett annat program har ändrat den sedan sammanslagningen öppnades. Spara och avsluta skriver över de ändringarna.
prompt-keep-mine = Behåll min
prompt-working-copy-stale = Sparat, men arbetskopian är inaktuell
prompt-working-copy-stale-detail = jj kunde inte uppdatera filerna på disken. Åtgärda orsaken, till exempel en skrivskyddad mapp, och uppdatera sedan arbetskopian.
prompt-index-left-alone = Sparat, men gits index lämnas som det är
prompt-index-left-alone-detail = Konflikten har ändrats utanför triad, till exempel med git add eller git merge --abort. Kör git add för att lägga till resultatet i indexet.
prompt-cannot-update-working-copy = Kan inte uppdatera arbetskopian
prompt-update-working-copy = Uppdatera arbetskopian
prompt-not-now = Inte nu
prompt-changed-on-disk = { $name } har ändrats på disken.
prompt-descendants-changed =
    { $count ->
        [one] Att spara ändrar konflikterna hos { $count } ättling.
       *[other] Att spara ändrar konflikterna hos { $count } ättlingar.
    }
prompt-unresolved-detail =
    { $count ->
        [one] { $count } konflikt behåller sina markeringar, så sammanslagningen förblir olöst.
       *[other] { $count } konflikter behåller sina markeringar, så sammanslagningen förblir olöst.
    }
prompt-unresolved-detail-git =
    { $count ->
        [one] { $count } konflikt behåller sina markeringar, så sammanslagningen förblir olöst. git mergetool lägger sedan tillbaka filen; kör det igen för att återställa sessionen.
       *[other] { $count } konflikter behåller sina markeringar, så sammanslagningen förblir olöst. git mergetool lägger sedan tillbaka filen; kör det igen för att återställa sessionen.
    }

## Counts

count-commits =
    { $count ->
        [one] { $count } commit
       *[other] { $count } commits
    }
count-files =
    { $count ->
        [one] { $count } fil
       *[other] { $count } filer
    }
count-versions =
    { $count ->
        [one] { $count } version
       *[other] { $count } versioner
    }
count-hunks =
    { $count ->
        [one] { $count } stycke
       *[other] { $count } stycken
    }
changes-kept =
    { $count ->
        [one] { $kept } av { $count } ändring behållen
       *[other] { $kept } av { $count } ändringar behållna
    }
count-differences =
    { $count ->
        [one] { $count } skillnad
       *[other] { $count } skillnader
    }
count-conflicts =
    { $count ->
        [one] { $count } konflikt
       *[other] { $count } konflikter
    }
count-inherited-conflicts =
    { $count ->
        [one] { $count } ärvd konflikt
       *[other] { $count } ärvda konflikter
    }
count-unchanged-lines =
    { $count ->
        [one] { $count } oförändrad rad
       *[other] { $count } oförändrade rader
    }
count-duplicated-blocks =
    { $count ->
        [one] { $count } dubblerat block
       *[other] { $count } dubblerade block
    }

## Conflicted commits (stack window)

no-paths = inga
stack-title = Commits med konflikter
stack-empty = Inga commits med konflikter
refresh = Uppdatera
stack-preview = Förhandsgranska sparande
preview-running = Förhandsvisar sparandet…
working-copy = arbetskopia
no-description = (ingen beskrivning)
commit-tooltip =
    Ändrings-ID: { $change }
    Commit-ID: { $commit }
    Datum: { $date }
inherited = (ärvd)
inherited-from = (ärvd från { $origin })
origin-divergent = (divergerande)
origin-hidden = (dold)
stack-resolved = { $path } löst i { $change }
stack-saved-conflicts = { $path } sparad i { $change } med konflikter
stack-error = Sammanslagningen av { $path } i { $change } slutade med ett fel
stack-inherited = { $path } ärver sin konflikt från { $origin }: lös den där först
stack-inherited-hidden = { $path } ärver sin konflikt från { $origin }
preview-resolves = Att spara löser sökvägen i { $change }
preview-keeps = Att spara lämnar konflikter i { $change }
preview-no-rebase = Ingen ättling ombaseras

## Status icons

status-added = Tillagd
status-modified = Ändrad
status-deleted = Borttagen
status-moved = Flyttad
status-copied = Kopierad
status-conflicted = Konflikt

## Changed files (directory window)

dirs-title = Ändrade filer
dirs-empty = Inga filer skiljer sig
dirs-against = { $files } mot { $rev }
file-added = tillagd
file-deleted = borttagen
file-modified = ändrad
file-renamed = omdöpt från { $from }
file-copied = kopierad från { $from }
file-from = från { $from }
file-undecodable = kan inte avkodas
file-binary = binär
file-image = bild
file-special = särskild
file-label = { $path } { $change }
file-label-why = { $path } { $change }, { $why }
at-operation = @ vid operation { $operation }
no-file = { $name } (ingen fil)

## History window

history-title = Historik för ”{ $path }”
history-empty = Inga versioner
history-compare-current = Jämför med den aktuella filen
version-conflict = (konflikt)
evolog-title = Versioner av { $change }
interdiff-title = { $change } sedan { $short }
dirs-since = { $files } sedan { $short }
interdiff-rebased = { $change } vid { $short }, ombaserad
interdiff-version = { $change } vid { $short }
evolog-no-difference = Ingen skillnad mot den aktuella versionen
evolog-select-version = Välj en version för att se vad ändringen har redigerat sedan dess
version-absent = (saknas)
version-current = aktuell
version-no-changes = (inga ändringar)
version-conflict-no-changes = (konflikt, inga ändringar)
version-other = (annan)

## Absorb window

absorb-title = Absorbera
absorb-empty = Inget att absorbera
absorb-done = Klar
absorb-whole-path-refused = En senare commit ändrar filen: skicka den till en nyare eller ny commit
absorb-undo = Ångra
absorb-undone = Absorberingen är ångrad
absorb-send-to = Skicka till { $change }
absorb-dot-commit = Hunk { $number } går till { $change }
absorb-dot-stays = Hunk { $number } stannar i { $source }
absorb-new-commit = Ny commit { $commit }
absorb-send-to-new = Skicka till ny commit { $commit }
absorb-dot-new = Hunk { $number } går till ny commit { $commit }
absorb-new-description = Beskrivning av ny commit { $commit }
absorb-blocked-change = Ny commit { $commit } har ingen ändring
absorb-blocked-description = Ny commit { $commit } har ingen beskrivning
absorb-new-note = Flyttade { $changes } till { $commits }
count-new-commits =
    { $count ->
        [one] { $count } ny commit
       *[other] { $count } nya commits
    }
absorb-note = { $hunks } absorberade i { $commits }
absorb-kept =
    { $count ->
        [one] { $count } stycke blir kvar i { $source }
       *[other] { $count } stycken blir kvar i { $source }
    }
absorb-conflict = { $change } har nu en konflikt i { $paths }
absorb-conflict-gone = { $change } har inte längre någon konflikt i { $paths }
absorb-conflict-help = Lös med triad-merge stack, eller ångra absorberingen med jj undo
absorb-conflict-short = Ny konflikt i { $changes }: ångra, eller kör triad-merge stack
stays-in = Stannar i { $source }
stays-no-commit = Stannar i { $source }: ingen enskild commit skrev dess rader
stays-would-conflict = Stannar i { $source }: det skulle ge en konflikt i { $change }
stays-whole-path = Stannar i { $source }: en hel fil går bara dit du skickar den
working-copy-stale = Arbetskopian är inaktuell: kör jj workspace update-stale
index-left-alone = Konflikten har ändrats utanför triad: gits index lämnas som det är
absorb-skipped = { $path } hoppades över: { $reason }

## Split window

count-changes =
    { $count ->
        [one] { $count } ändring
       *[other] { $count } ändringar
    }
split-title = Dela upp i commits
split-write = Klar
split-add = Lägg till en commit
split-save = Spara commitarna och fortsätt
split-send-to = Skicka till commit { $commit }
split-keep-in = Behåll i { $change }
id-menu = Kopiera ID
copy-change-id = Kopiera ändrings-ID
copy-commit-id = Kopiera commit-ID
copy-operation-id = Kopiera operations-ID
split-remove = Ta bort commit
split-remove-title = Ta bort commit { $commit }?
absorb-remove-title = Ta bort ny commit { $commit }?
remove-commit-detail = Ändringar som går tillbaka till { $source }: { $hunks }
remove-commit-answer = Ta bort
split-under = Under @
split-parallel = Parallellt
split-commit = Commit { $number }
split-description = Beskrivning av commit { $number }
split-note = { $changes } delade i { $commits }
split-undone = Uppdelningen är ångrad
split-dot-commit = Ändring { $number } går till commit { $commit }
split-dot-stays = Ändring { $number } stannar i { $change }
route-dot-divided = Ändring { $number } är uppdelad per rad
route-count = { $target }: { $changes }
route-count-rest = { $changes } går till { $commits }
count-other-commits =
    { $count ->
        [one] { $count } annan commit
       *[other] { $count } andra commits
    }
split-blocked-change = Commit { $commit } har ingen ändring
split-blocked-description = Commit { $commit } har ingen beskrivning
route-blocked-parallel = { $source } har barn: välj ”{ $under }” i stället för ”{ $parallel }”

## Converge window
converge-changes =
    { $count ->
        [one] { $count } divergerande ändring
       *[other] { $count } divergerande ändringar
    }
converge-copies =
    { $count ->
        [one] { $count } kopia
       *[other] { $count } kopior
    }
converge-rebases =
    { $count ->
        [one] { $count } ättling ombaseras
       *[other] { $count } ättlingar ombaseras
    }
converge-gains =
    { $count ->
        [one] { $count } får en konflikt
       *[other] { $count } får en konflikt
    }
converge-title = Sammanför divergerande ändringar
converge-write = Klar
converge-write-tip =
    { $count ->
        [one] Sammanför { $count } ändring i en operation
       *[other] Sammanför { $count } ändringar i en operation
    }
converge-empty = Inga divergerande ändringar
converge-parents = Föräldrar
converge-description = Beskrivning
converge-author = Författare
converge-choose-one = Välj { $a }
converge-choose-two = Välj { $a } och { $b }
converge-choose-three = Välj { $a }, { $b } och { $c }
converge-the-parents = föräldrar
converge-the-description = beskrivning
converge-the-author = författare
converge-descriptions-differ = beskrivningarna skiljer sig
converge-same-both = samma i båda kopiorna
converge-same-all = samma i alla kopior
converge-copies-heading = Kopior
converge-reason = Agentens skäl: { $reason }
converge-no-result = Inget resultat än
converge-files =
    { $count ->
        [one] Sammanslagen commit: { $count } fil ändrad
       *[other] Sammanslagen commit: { $count } filer ändrade
    }
converge-age-now = just nu
converge-age-minutes =
    { $count ->
        [one] för { $count } minut sedan
       *[other] för { $count } minuter sedan
    }
converge-age-hours =
    { $count ->
        [one] för { $count } timme sedan
       *[other] för { $count } timmar sedan
    }
converge-age-days =
    { $count ->
        [one] för { $count } dag sedan
       *[other] för { $count } dagar sedan
    }
converge-use-parents = Använd föräldrar
converge-use-description = Använd beskrivning
converge-use-author = Använd författare
converge-take-parents = Placerar den sammanslagna commiten på föräldrarna till { $copy }. Det kan ändra filerna.
converge-take-description = Tar bara beskrivningen från { $copy }. Filerna ändras inte.
converge-take-author = Tar bara författaren från { $copy }. Filerna ändras inte.
converge-parents-descend = Kopian härstammar från en annan kopia; dess föräldrar kan inte vara den sammanslagna commitens föräldrar
converge-parents-first = Välj föräldrar för att se filerna
converge-field = Den sammanslagna commitens beskrivning
converge-field-prompt = Välj eller skriv en beskrivning
converge-previewing = Förhandsvisar sammanslagningen…
converge-preview = Förhandsvisning: { $effects }
converge-moved = Förrådet har ändrats sedan listan gjordes: uppdatera den för att sammanföra
converge-choice-gone = En kopia som du valde finns inte längre: kontrollera föräldrarna och författaren
converge-fix =
    { $count ->
        [one] Lös konflikten: klicka på den röda filen
       *[other] Lös { $count } konflikter: klicka på varje röd fil
    }
converge-fixes-gone = Sammanslagningen har ändrats: rätta filerna igen
converge-clean = Inga konflikter, inga ättlingar att ombasera
converge-immutable = oföränderlig
converge-not-in-revset = inte i revset
converge-no-difference = Den sammanslagna commiten ändrar inga filer
converge-merged = Sammanslagna

## Open dialog

open-title-merge = Öppna en sammanslagning
open-title-diff = Öppna en jämförelse
mode-merge = Slå samman
mode-diff = Jämför
start-merge = Slå samman
start-diff = Jämför
slot-base = Bas
slot-left = Vänster
slot-right = Höger
slot-output = Utdata
choose-base = Välj basfilen
choose-left = Välj vänster fil
choose-right = Välj höger fil
choose-output = Välj utdatafilen
missing-slot = Välj en fil för ”{ $slot }”

## Menus

menu-settings = Inställningar…
menu-save = Spara
menu-save-and-exit = Spara och avsluta
menu-save-copy-as = Spara kopia som…
menu-cancel = Avbryt
menu-edit = Redigera
menu-merge = Sammanslagning
menu-go = Gå
menu-view = Visa
menu-undo = Ångra
menu-redo = Gör om
menu-find = Sök…
menu-go-to-line = Gå till rad…
menu-copy-as-patch = Kopiera som patch
menu-copy-difference-as-patch = Kopiera skillnad som patch
menu-toggle-left = Växla vänster
menu-toggle-base = Växla bas
menu-toggle-right = Växla höger
menu-clear-choice = Rensa val
menu-pick-selected-lines = Välj markerade rader
menu-take-base = Ta bas
menu-take-left = Ta vänster
menu-take-right = Ta höger
menu-take-left-then-right = Ta vänster, sedan höger
menu-take-right-then-left = Ta höger, sedan vänster
menu-take-sorted-union = Ta sorterad union
menu-take-left-all-unresolved = Ta vänster i alla olösta konflikter
menu-take-right-all-unresolved = Ta höger i alla olösta konflikter
menu-take-whole-left = Ta hela vänstra filen
menu-take-whole-right = Ta hela högra filen
menu-executable = Behåll ändring av körbarhetsbiten
menu-carry-moved-edit = För ändringen till flyttat block
menu-drop-duplicate = Ta bort dubblett
menu-next-difference = Nästa skillnad
menu-previous-difference = Föregående skillnad
menu-next-conflict = Nästa konflikt
menu-previous-conflict = Föregående konflikt
menu-go-to-move-end = Gå till flyttens andra ände
menu-go-to-file-list = Gå till fillistan
menu-base-pane = Baspanel
menu-blame = Ursprung
menu-syntax = Syntaxmarkering
menu-soft-wrap = Radbrytning
menu-whitespace = Visa blanktecken
menu-collapse-unchanged = Fäll ihop oförändrat
menu-unified = Enspaltsvy
menu-scroll-sync = Rulla resultatet synkront

## Toolbar

tool-label-difference = Skillnad
tool-label-conflict = Konflikt
tool-label-left = Vänster
tool-label-right = Höger
more = Mer
more-menu = Fler val
more-base = Bas
more-left-then-right = Vänster, sedan höger
more-right-then-left = Höger, sedan vänster
more-none = Inget
tool-previous-difference = Föregående skillnad
tool-next-difference = Nästa skillnad
tool-previous-conflict = Föregående konflikt
tool-next-conflict = Nästa konflikt
tool-left = Växla vänster i aktuellt område
tool-base = Växla bas i aktuellt område
tool-right = Växla höger i aktuellt område
tool-left-then-right = Ta vänster, sedan höger i aktuellt område
tool-right-then-left = Ta höger, sedan vänster i aktuellt område
tool-clear = Rensa valet i aktuellt område
tool-undo = Ångra
tool-redo = Gör om
tool-base-pane = Visa eller dölj baspanelen
tool-find = Sök
tool-go-to-line = Gå till en rad i resultatet
tool-syntax = Slå på eller av syntaxfärger
tool-soft-wrap = Slå på eller av radbrytning
tool-whitespace = Visa eller dölj blanktecken
tool-executable = Behåll eller släpp ändringen av körbarhetsbiten

## Conflict badge and pick targets

pick-label = { $title } i område { $region } av { $regions }
pick-label-part = { $title } i område { $region } av { $regions }, delvis
pick-label-unresolved = { $title } i område { $region } av { $regions }, olöst
pick-label-inherited = { $title } i område { $region } av { $regions }, olöst, ärvd
inherited-pill = ärvd
line-pick-label = Rad { $line } i { $title }
badge-conflict = Konflikt { $number } av { $count }
badge-sides = { $kept } av { $sides } sidor
badge-all-resolved = alla lösta
badge-resolved-one = Konflikten löst
badge-resolved-all = Alla { $count } lösta
badge-unresolved-of = { $unresolved } av { $count } olösta

## Panes

role-left = Vänster
role-right = Höger
role-base = Bas
role-side = Sida { $number }
role-base-of = Bas { $number }
role-result = Resultat
role-parent = Förälder
role-change = Ändring
role-selected = Urval
selection-markers = Filen innehåller konfliktmarkeringar: behåll eller släpp varje konflikt i sin helhet
select-title = Välj ändringar
select-title-stage = Lägg till ändringar i indexet
select-title-unstage = Ta bort ändringar från indexet
select-title-discard = Kasta ändringar
select-title-move = Flytta ändringar
select-title-restore = Återställ ändringar
select-note-stage = Ändringar du behåller läggs i indexet, och filerna förblir som de är
select-note-unstage = Ändringar du släpper lämnar indexet, och filerna förblir som de är
select-note-discard = Ändringar du släpper tas bort ur filerna, och git behåller ingen kopia av dem
select-note-move = Ändringar du behåller flyttas från { $source } till { $destination }, och de andra stannar i { $source }
select-note-restore = Ändringar du släpper tas bort ur { $source }
side-index = Index
side-working-tree = Arbetskatalog
left-out-conflict = { $path } utelämnas: filen har en konflikt, som triad-merge resolve löser
left-out-submodule = { $path } utelämnas: det är en undermodul eller ett annat förråd
left-out-large = { $path } utelämnas: filen är större än max-file-size-mib
left-out-link = { $path } utelämnas: det är en symbolisk länk och core.symlinks är av
left-out-special = { $path } utelämnas: det är ingen vanlig fil
files-list = Ändrade filer
keep-all-files = Behåll alla filer
keep-file = Behåll { $path }
file-kept = behållen
file-kept-part = delvis behållen
file-dropped = släppt
executable = körbar
not-executable = inte körbar
whole-absent = Ingen fil
whole-text = Text, { $encoding }
whole-empty = Tom fil
whole-binary = Binärfil
whole-large = Fil över storleksgränsen
whole-link = Länk till { $target }
image-unknown = Inte en bild som det här fönstret kan visa
image-unreadable = Det går inte att läsa den här bilden: { $reason }
image-too-large = { $width } × { $height } pixlar: över gränsen på { $max } pixlar per sida
whole-bytes =
    { $count ->
        [one] { $count } byte
       *[other] { $count } byte
    }
cell-line = { $title }, rad { $line }: { $text }
cell-no-line = { $title }, ingen rad
cell-no-line-deleted = { $title }, ingen rad: { $deleted }
placeholder-nothing =
    { $count ->
        [one] Inget valt ({ $count } rad utelämnad)
       *[other] Inget valt ({ $count } rader utelämnade)
    }
placeholder-deleted =
    { $count ->
        [one] { $count } rad borttagen ({ $roles })
       *[other] { $count } rader borttagna ({ $roles })
    }
lines-deleted =
    { $count ->
        [one] { $count } rad borttagen
       *[other] { $count } rader borttagna
    }
collapse-side = Fäll ihop { $title }
expand-side = Fäll ut { $title }
previous-match = Föregående träff i { $title }
next-match = Nästa träff i { $title }
match-count = { $number } av { $count }
go-to-line-prompt = Gå till rad (1–{ $last }):
go-to-line-current = Aktuell rad { $line } av { $last }
go-to-line-target = Gå till rad { $line }
temporary-copy-banner = Skrivskyddade tillfälliga kopior från { $tool }: kör triad-merge diff PATH för att redigera arbetskopian
snapshot-failed-banner = Sparad, men jj registrerade inte sparningen: { $error }
conflict-markers-file = Filen innehåller konfliktmarkeringar: Lös öppnar dess sidor i sammanslagningsfönstret
conflict-markers-side = { $title } innehåller en konflikt, som visas här med sina markeringar
resolve-conflict = Lös
show-merge = Visa som sammanfogning
show-diff = Visa som diff
resolve-here = { $path } innehåller en konflikt och öppnas därför här för att lösas
stored-merge = Skrivskyddad: konflikten i { $title }
resolved-merge = Skrivskyddad: konflikten i { $conflicted }, så som { $resolved } löste den
resolved-merge-unmatched = Skrivskyddad: konflikten i { $conflicted }, så som { $resolved } löste den, utom konflikter med ändrade grannrader
read-failed-banner = { $name } kunde inte läsas in igen, så panelen behåller sin text: { $error }
output-changed-banner = { $name } har ändrats på disken: Spara och avsluta skriver över den
copy-to-right = Kopiera den här skillnaden till höger
copy-to-left = Kopiera den här skillnaden till vänster
initial-base = B
initial-left = V
initial-right = H
moved-to-base = Flyttat block: gå till andra änden, bas rad { $line }
moved-to-left = Flyttat block: gå till andra änden, vänster rad { $line }
moved-to-right = Flyttat block: gå till andra änden, höger rad { $line }
diff-pane-left = Vänster: { $name }
diff-pane-right = Höger: { $name }
diff-pane-unified = Enspaltsvy: { $left } mot { $right }

## Status bar

repo-vcs = { $vcs }-förråd
repo-none = inget förråd
mode = { $vcs }-sammanslagning
mode-word = { $vcs }-sammanslagning per ord
encoding-utf8-bom = UTF-8 med BOM
encoding-utf16le-bom = UTF-16 LE med BOM
encoding-utf16be-bom = UTF-16 BE med BOM
encoding-utf8-as-windows-1252 = UTF-8 läst som Windows-1252
inputs-differ = { $encoding } (indata skiljer sig)
word-merged =
    { $count ->
        [one] { $count } sammanslagen ord för ord
       *[other] { $count } sammanslagna ord för ord
    }
unresolved =
    { $count ->
        [one] { $count } olöst
       *[other] { $count } olösta
    }
mixed-endings = blandade radslut
lookalike-character = { $code } { $name }, inte ASCII { $ascii }
journal-off-shared = ingen journal: den här sammanslagningen är öppen i ett annat fönster
journal-off-unlocked = ingen journal: den kan inte låsas
journal-off-kept = ingen journal: en tidigare sessions journal sparas för återställning
journal-off-full = ingen journal: den växte förbi { $mib } MiB
compare-whitespace = blanktecken räknas
compare-line-endings = radslut ignoreras
compare-trailing = blanktecken i radslut ignoreras
compare-amount = mängden blanktecken ignoreras
compare-all = alla blanktecken ignoreras
case-ignored = skiftläge ignoreras
patterns-ignored = mönster ignoreras
blank-lines-ignored = tomma rader ignoreras
diverge-whitespace-jj = blanktecken jämförs annorlunda än jj
diverge-case = skiftläge ignoreras, till skillnad från { $vcs }
diverge-patterns = mönster ignoreras, till skillnad från { $vcs }
diverge-same-change-git = samma ändringar behålls, till skillnad från git
diverge-word-git = ord sammanslagna, till skillnad från git
diverge-deep = konflikter delade inuti, till skillnad från { $vcs }
diverge-syntax = syntaxgränser behållna, till skillnad från { $vcs }
copy-saved =
    { $count ->
        [0] Kopia sparad, löst
        [one] Kopia sparad med { $count } konflikt
       *[other] Kopia sparad med { $count } konflikter
    }
saved-selection = Sparad
copy-saved-selection = Kopia sparad
saved =
    { $count ->
        [0] Sparad, löst
        [one] Sparad med { $count } konflikt
       *[other] Sparad med { $count } konflikter
    }

## Result pane's right-click menu

choice-none = Inget
choice-base = Bas
choice-left = Vänster
choice-right = Höger
choice-left-then-right = Vänster + höger
choice-right-then-left = Höger + vänster
action-sorted-union = Sorterad union
suggested = Förslag: { $action }
suggested-carry = Förslag: för redigeringen från { $from } till rad { $line }
suggested-drop = Förslag: ta bort dubbletten av rad { $line }
edit-cut = Klipp ut
edit-copy = Kopiera
edit-paste = Klistra in
edit-select-all = Markera alla

## Error details

err-cannot-read = kan inte läsa { $path }: { $detail }
err-cannot-read-plain = kan inte läsa { $path }
err-cannot-write = kan inte skriva { $path }: { $detail }
err-cannot-save = kan inte spara { $path }: { $detail }
err-cannot-find = hittar inte { $path }: { $detail }
err-in = { $path }: { $detail }
err-at-rev = { $path } vid { $rev }: { $detail }
err-not-recorded = { $path } är skriven, men förrådet registrerade inte sparandet: { $detail }
err-save-writing = en sparning skriver sammanslagningen
err-no-output = sammanslagningen har ingen utdata att skriva
err-save-running = en sparning pågår
err-session-ended = sammanslagningen har avslutats
err-read-only = sammanfogningen är skrivskyddad
err-encode = { $encoding } kan inte rymma { $character } (U+{ $code }) på rad { $line }
err-binary = binärfil: en NUL-byte bland de första { $bytes } byten
err-invalid-utf8 = ogiltig UTF-8 vid byte { $offset }
err-invalid-utf16 = oparat UTF-16-surrogat vid byte { $offset }
err-odd-utf16 = UTF-16-fil med ett udda antal byte
err-too-many-lines = texten innehåller { $lines } rader, över gränsen på { $limit } rader (max-file-size-mib)
err-not-a-repository = { $path } ligger inte i något git- eller jj-förråd
err-not-utf8-path = { $path } är ingen UTF-8-sökväg
err-no-working-copy = { $path } har ingen arbetskopia
err-outside-repository = { $path } ligger utanför förrådet
-run-update-stale = kör jj workspace update-stale och försök igen
err-stale-file = { $path } på disken stämmer inte med @; { -run-update-stale }
err-stale-workspace = arbetskopian i { $path } är inaktuell; { -run-update-stale }
err-unknown-revision = okänd revision { $rev }
err-ambiguous-revision = revisionen { $rev } är tvetydig
err-shallow-history = den ytliga klonen har ingen historik före commit { $commit } för att hitta den senaste ändringen av { $path }; kör git fetch --unshallow och försök igen
err-conflicted-at = { $path } har konflikter vid { $rev }
err-no-index = { $name } har inget index
err-immutable = commit { $rev } är oföränderlig
err-not-conflicted-at = { $path } har inga konflikter vid { $rev }
err-bad-config = { $key } har det okända värdet { $value }
err-backend = { $context }: { $detail }
err-not-a-file-conflict = { $path } är ingen konflikt mellan filer
err-not-in-solution = { $path } är ingen fil i den sammanslagna commiten
err-crossed-changes = en kopia av { $change } härstammar från en annan divergerande ändring, och tvärtom; sammanför en för sig med -r 'change_id(CHANGE)'
err-unknown-operation = ingen operation { $op }: { $reason }
err-no-working-copy-at = arbetsytan har inget @ vid operation { $op }
err-not-a-destination = { $rev } är ingen föränderlig förfader till @ i --into
err-whole-path-changed = ändring { $change } skulle ge en konflikt i { $commit }, som ändrar sökvägen senare
err-lines-into-existing = ändring { $change }: ett stycke med valda rader kan bara stanna eller gå till en ny commit
err-not-a-hunk = ändring { $change } är inte ett stycke; bara ett stycke har rader
err-no-line = ändring { $change } har ingen { $side ->
        [removed] borttagen
       *[added] tillagd
    } rad { $line }
err-no-lines = ändring { $change }: intervallet av { $side ->
        [removed] borttagna
       *[added] tillagda
    } rader är tomt
err-no-change = ingen ändring { $change }; det finns { $count }
err-no-commit = ingen commit { $commit }; det finns { $count }
err-empty-commit = commit { $commit } får ingen ändring
err-parallel-with-children = { $commit } har barn; --parallel delar bara en commit utan barn
err-hidden-source = { $rev } anger en dold commit: en senare operation har skrivit om eller övergett den
err-several-divergent = { $count } ändringar är divergenta; ange en med -r 'change_id(CHANGE)': { $changes }
err-not-a-copy = { $copy } anger inte exakt en kopia av { $change }
err-copy-descends = { $copy } härstammar från en annan kopia; dess föräldrar kan inte vara lösningens föräldrar
err-dragged-path = { $path } skulle också ändras: flytta en fil och katalogen som ersätter den tillsammans
err-repository-moved = förrådet har ändrats sedan operation { $op }; lista styckena igen
err-divergences-moved = förrådet har ändrats sedan operation { $op }; lista de divergerande ändringarna igen
err-not-listing-token = { $token } är inte en listas token; lista ändringarna igen
err-listing-changed = ändringarna skiljer sig från listan { $token }; lista ändringarna igen
err-git-in-progress = git { $command } är inte klart; slutför eller avbryt det först
err-index-conflicted = indexet innehåller konflikter; lös dem först
err-working-copy-moved = arbetskopian har ändrats sedan lista { $id }; lista ändringarna igen
err-cannot-sign = commit.gpgsign är på, och triad kan inte signera incheckningar
err-git-no-identity = user.name och user.email är inte satta; git behöver dem för incheckningar
err-git-staged-only = { $path } har en ändring i indexet som saknas på disken; lägg först till den i indexet eller ta bort den därifrån
err-git-head-not-restored = HEAD flyttades till commit { $commit }, men indexet skrevs inte: { $index }; HEAD kunde inte flyttas tillbaka: { $restore }
err-sparse-index = triad kan inte läsa ett glest index; kör git sparse-checkout reapply --no-sparse-index
-see-op-log = se jj op log
err-changed-since-absorb = förrådet har ändrats sedan absorberingen, som inte ångras; { -see-op-log }
err-changed-since-split = förrådet har ändrats sedan uppdelningen, som inte ångras; { -see-op-log }
err-changed-since-preview = förrådet har ändrats sedan förhandsvisningen vid operation { $op }; { -nothing-written }
err-changed-during-write = förrådet ändrades under skrivningen; { -nothing-written }; försök igen
err-same-file = kan inte spara { $path }: båda sidorna är den här filen, med olika ändringar
err-edited-while-stale = arbetskopian har ändringar gjorda medan den var inaktuell; kör jj workspace update-stale för att registrera dem
-nothing-written = inget har skrivits
err-conflict-changed = { $path } i { $change } har ändrats sedan triad läste den; { -nothing-written }
err-sides-changed = { $path }: jj läste tillbaka en konflikt med { $after } sidor i stället för en med { $before }
err-jj-config-load = kan inte läsa jj:s konfiguration { $path }: { $detail }
err-jj-config-id = { $path }: inget jj-konfigurations-id
err-jj-config-value = { $key } i jj:s konfiguration: { $detail }
err-jj-config-value-in = { $path }: { $key } i jj:s konfiguration: { $detail }
err-jj-config-get = vid läsning av ett jj-konfigurationsvärde
err-jj-config-set = vid inställning av ett jj-konfigurationsvärde
err-jj-config-find = vid sökning efter förrådets eller arbetsytans jj-konfiguration
err-auto-track = `snapshot.auto-track = { $text }` är inget fileset
err-git-ignores = vid läsning av gits ignore-filer
err-jj-workspace = vid inläsning av jj-arbetsytan
err-needs-jj = { $command } kräver ett jj-förråd
err-commit-changes-moved = ändringarna i commiten är annorlunda nu; inget skrivs
err-same-commit = källan och målet är samma commit
err-never-changed = ingen commit före arbetskopian har ändrat { $path }
err-parallel-changes = flera parallella commits ändrade { $path } senast: { $changes }. Ange föräldern till en av dem med --rev: { $example }
err-not-conflicted = { $path } har inga konflikter
err-still-conflicted = { $path } har fortfarande konflikter i den senare versionen
err-no-resolved-file = { $path } är ingen fil i den senare versionen
err-term-binary = { $path } är en binärfil, så triad kan inte slå samman den
err-term-not-text = { $path }: { $term } är inte text: { $detail }
err-term-not-a-file = { $path }: { $term } är en { $kind }; bara textkonflikter kan lösas
err-kind-symlink = symbolisk länk
err-kind-submodule = undermodul
err-kind-directory = katalog
err-deleted-everywhere = { $path } är borttagen på alla sidor; inget att slå samman
err-empty-or-deleted = { $path } är tom på en sida och borttagen på en annan; behåll eller ta bort den för hand
err-conflict-moved = konflikten har ändrats utanför triad; filen lämnas som den är
err-unstored-file = filen innehåller ändringar som förrådet inte har lagrat; ta bort filen för hand för att slänga dem
err-resolved-in-tree = { $path } har inga konfliktmarkörer kvar i arbetsträdet; markera den som löst, eller sätt tillbaka markörerna för att slå samman den igen
err-tree-not-text = { $path }: filen i arbetsträdet är inte text ({ $detail }); sätt tillbaka konfliktmarkörerna, eller lös den för hand
err-not-a-directory = { $path } är ingen katalog
err-mixed = diff tar två filer eller två kataloger: { $dir } är en katalog, { $other } är det inte
err-overlap = kan inte behålla både { $file } och { $below }: { $file } skulle vara både fil och katalog
err-index-changed = { $path } har ändrats i gits index sedan triad läste den; { -nothing-written }
err-head-changed = { $path } har ändrats i gits HEAD sedan triad läste den; { -nothing-written }
err-file-changed = { $path } har ändrats på disken sedan triad läste den; { -nothing-written }
err-changed-in-save = { $path } ändrades på disken medan det sparades och har inte skrivits; filer före den har skrivits
err-behind-link = { $path } ligger bakom den symboliska länken { $link }
err-needs-git = { $command } kräver ett git-förråd; använd { $instead } i ett jj-förråd
-resolve-with-jj = lös med `jj resolve`
err-git-in-jj = { $path } är ett jj-förråd, där triad slår samman enbart med jj:s semantik; { -resolve-with-jj }
err-git-in-jj-resolve = { $path } är jj:s lösningskatalog, där triad slår samman enbart med jj:s semantik; { -resolve-with-jj }
err-no-markers = inga konfliktmarkörer
err-unclosed = rad { $line }: konflikten är inte stängd
err-nested = rad { $line }: en konflikt börjar inuti en annan
err-out-of-order = rad { $line }: markören står i fel ordning
err-no-separator = rad { $line }: konflikten slutar före sin =======
err-bad-diff-line = rad { $line }: en diff-rad börjar varken med ' ', '-' eller '+'
err-marker-shape = rad { $line }: en konflikt behöver minst två sidor och en bas färre, fann { $sides } sidor och { $bases } baser
err-mixed-arity = rad { $line }: en konflikt med { $found } sidor efter konflikter med { $expected }
err-too-many-sides = rad { $line }: en konflikt med { $sides } sidor; högst { $max } läses
err-shape = en sammanslagning behöver minst två sidor och en bas färre än sidor, fann { $sides } sidor och { $bases } baser
err-journal-header = journalen saknar en hel rubrikrad
err-journal-line = rad { $index } i journalen kan inte tolkas: { $detail }
err-journal-version = journalen har format { $found }, inte { $expected }
err-journal-inputs = journalen skrevs för andra indata
err-journal-alignment = journalen skrevs för en annan justering av dessa indata, till exempel av en annan version av triad
err-journal-command = kommando { $index } i journalen går inte att tillämpa: { $detail }
err-cannot-open-window = kan inte öppna fönstret: { $detail }
err-io-not-found = filen eller katalogen finns inte
err-io-permission = åtkomst nekad
err-io-exists = filen finns redan
err-io-is-directory = det är en katalog
err-io-not-directory = ingen katalog
err-io-full = inget utrymme kvar på enheten
err-io-read-only = filsystemet är skrivskyddat

## gpui-component's text

component-replace = Ersätt
component-replace-all = Ersätt alla
component-clear = Rensa

err-content-limit = filen innehåller { $actual } byte eller mer, över gränsen på { $mib } MiB (max-file-size-mib)
err-marker-limit = konfliktmarkeringar { $width } tecken breda skulle ta { $actual } byte, över gränsen på { $mib } MiB (max-file-size-mib)
