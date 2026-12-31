# The windows' text in German. `en.ftl` is the reference: it says how counts and names work.

## About window

about-title = Über triad
about-description = Drei-Wege-Merge und Zwei-Wege-Vergleich
about-vcs-support = Für Jujutsu gebaut, mit voller Git-Unterstützung
about-version = Version { $version }
about-build-commit = Commit { $commit }
about-build-commit-change = Commit { $commit }, Change { $change }

## Window parts

result-title = Ergebnis
merge-toolbar = Merge-Werkzeuge
diff-toolbar = Vergleichswerkzeuge
input-lines = Eingabezeilen
go-to-line-field = Zeilennummer
no-matches = Keine Treffer
close = Schließen
copy-message = Meldung kopieren
file-dialog-failed = Der Dateidialog kann nicht angezeigt werden: { $error }
input-search-failed = Suche nicht möglich: { $error }
origins-failed = Die Zeilenherkunft kann nicht gelesen werden: { $error }
watch-failed = Änderungen auf dem Datenträger können nicht überwacht werden: { $error }
settings-errors = Die Konfigurationsdatei hat Fehler: { $errors }

## Save, cancel and restore questions

prompt-save-unresolved = Mit ungelösten Konflikten speichern?
prompt-save-with-conflicts = Mit Konflikten speichern
prompt-keep-editing = Weiter bearbeiten
prompt-discard-detail = Verwerfen schreibt nichts, und der Merge bleibt in git oder jj ungelöst.
prompt-discard = Verwerfen
prompt-cannot-write = Die Ausgabe kann nicht geschrieben werden
prompt-cannot-record = Das Repository hat das Speichern nicht aufgezeichnet
prompt-no-output = Dieses Fenster hat keine Ausgabedatei.
prompt-quit = Beenden
prompt-try-again = Erneut versuchen
prompt-restore-session = Vorige Sitzung wiederherstellen?
prompt-restore-detail = Eine frühere Sitzung für diese Dateien endete ungelöst. Ihre Auswahl und Bearbeitungen lassen sich wiederherstellen.
prompt-restore = Wiederherstellen
prompt-start-over = Neu beginnen
prompt-cannot-restore = Die Sitzung kann nicht wiederhergestellt werden
prompt-save-changes = Änderungen speichern?
prompt-close-choices = Schließen, ohne die Auswahl zu schreiben?
prompt-close-choices-detail = Verwerfen schließt das Fenster und schreibt nichts.
prompt-drop-fixes = Deine Korrekturen an den Dateien verwerfen?
prompt-drop-fixes-detail = Die Dateien werden auf den anderen Eltern neu zusammengeführt.
prompt-converge-conflicts =
    { $count ->
        [one] Mit { $count } Konflikt zusammenführen?
       *[other] Mit { $count } Konflikten zusammenführen?
    }
prompt-converge-conflicts-detail = Die zusammengeführten Commits behalten die Konflikte. Löse sie später mit triad-merge stack.
prompt-refresh-choices = Die Änderungen erneut auflisten?
prompt-refresh-choices-detail = Aktualisieren verwirft die Auswahl seit der letzten Auflistung.
prompt-cannot-save = Die Datei kann nicht gespeichert werden
prompt-cannot-open = Die Datei lässt sich nicht öffnen
prompt-ok = OK
prompt-changed-detail = Neu laden und die Bearbeitungen verlieren, oder die eigenen behalten und später darüber speichern.
prompt-reload = Neu laden
prompt-output-changed-detail = Ein anderes Programm hat sie seit dem Öffnen geändert. Speichern und beenden überschreibt diese Änderungen.
prompt-keep-mine = Meine behalten
prompt-working-copy-stale = Gespeichert, aber die Arbeitskopie ist veraltet
prompt-working-copy-stale-detail = jj konnte die Dateien auf der Festplatte nicht aktualisieren. Beheben Sie die Ursache, etwa einen schreibgeschützten Ordner, und aktualisieren Sie dann die Arbeitskopie.
prompt-index-left-alone = Gespeichert, aber der Git-Index bleibt unverändert
prompt-index-left-alone-detail = Der Konflikt wurde außerhalb von triad geändert, etwa durch git add oder git merge --abort. Führen Sie git add aus, um das Ergebnis vorzumerken.
prompt-cannot-update-working-copy = Die Arbeitskopie kann nicht aktualisiert werden
prompt-update-working-copy = Arbeitskopie aktualisieren
prompt-not-now = Nicht jetzt
prompt-changed-on-disk = { $name } wurde auf der Festplatte geändert.
prompt-descendants-changed =
    { $count ->
        [one] Speichern ändert die Konflikte von { $count } Nachfolger.
       *[other] Speichern ändert die Konflikte von { $count } Nachfolgern.
    }
prompt-unresolved-detail =
    { $count ->
        [one] { $count } Konflikt behält seine Markierungen, der Merge bleibt also ungelöst.
       *[other] { $count } Konflikte behalten ihre Markierungen, der Merge bleibt also ungelöst.
    }
prompt-unresolved-detail-git =
    { $count ->
        [one] { $count } Konflikt behält seine Markierungen, der Merge bleibt also ungelöst. git mergetool setzt die Datei danach zurück; ein erneuter Aufruf stellt diese Sitzung wieder her.
       *[other] { $count } Konflikte behalten ihre Markierungen, der Merge bleibt also ungelöst. git mergetool setzt die Datei danach zurück; ein erneuter Aufruf stellt diese Sitzung wieder her.
    }

## Counts

count-commits =
    { $count ->
        [one] { $count } Commit
       *[other] { $count } Commits
    }
count-files =
    { $count ->
        [one] { $count } Datei
       *[other] { $count } Dateien
    }
count-versions =
    { $count ->
        [one] { $count } Version
       *[other] { $count } Versionen
    }
count-hunks =
    { $count ->
        [one] { $count } Hunk
       *[other] { $count } Hunks
    }
changes-kept =
    { $count ->
        [one] { $kept } von { $count } Änderung behalten
       *[other] { $kept } von { $count } Änderungen behalten
    }
count-differences =
    { $count ->
        [one] { $count } Unterschied
       *[other] { $count } Unterschiede
    }
count-conflicts =
    { $count ->
        [one] { $count } Konflikt
       *[other] { $count } Konflikte
    }
count-inherited-conflicts =
    { $count ->
        [one] { $count } geerbter Konflikt
       *[other] { $count } geerbte Konflikte
    }
count-unchanged-lines =
    { $count ->
        [one] { $count } unveränderte Zeile
       *[other] { $count } unveränderte Zeilen
    }
count-duplicated-blocks =
    { $count ->
        [one] { $count } doppelter Block
       *[other] { $count } doppelte Blöcke
    }

## Conflicted commits (stack window)

no-paths = keine
stack-title = Commits mit Konflikten
stack-empty = Keine Commits mit Konflikten
refresh = Aktualisieren
stack-preview = Speichervorschau
preview-running = Vorschau des Speicherns…
working-copy = Arbeitskopie
no-description = (keine Beschreibung)
commit-tooltip =
    Change-ID: { $change }
    Commit-ID: { $commit }
    Datum: { $date }
inherited = (geerbt)
inherited-from = (geerbt von { $origin })
origin-divergent = (divergent)
origin-hidden = (verborgen)
stack-resolved = { $path } in { $change } gelöst
stack-saved-conflicts = { $path } in { $change } mit Konflikten gespeichert
stack-error = Der Merge von { $path } in { $change } endete mit einem Fehler
stack-inherited = { $path } erbt seinen Konflikt von { $origin }: zuerst dort lösen
stack-inherited-hidden = { $path } erbt seinen Konflikt von { $origin }
preview-resolves = Speichern löst den Pfad in { $change }
preview-keeps = Speichern lässt Konflikte in { $change }
preview-no-rebase = Kein Rebase für Nachfolge-Commits

## Status icons

status-added = Hinzugefügt
status-modified = Geändert
status-deleted = Gelöscht
status-moved = Verschoben
status-copied = Kopiert
status-conflicted = Konflikt

## Changed files (directory window)

dirs-title = Geänderte Dateien
dirs-empty = Keine Dateien unterscheiden sich
dirs-against = { $files } gegenüber { $rev }
file-added = hinzugefügt
file-deleted = gelöscht
file-modified = geändert
file-renamed = umbenannt von { $from }
file-copied = kopiert von { $from }
file-from = von { $from }
file-undecodable = nicht dekodierbar
file-binary = binär
file-image = Bild
file-special = speziell
file-label = { $path } { $change }
file-label-why = { $path } { $change }, { $why }
at-operation = @ bei Operation { $operation }
no-file = { $name } (keine Datei)

## History window

history-title = Verlauf von „{ $path }“
history-empty = Keine Versionen
history-compare-current = Mit der aktuellen Datei vergleichen
version-conflict = (Konflikt)
evolog-title = Versionen von { $change }
interdiff-title = { $change } seit { $short }
dirs-since = { $files } seit { $short }
interdiff-rebased = { $change } bei { $short } (nach Rebase)
interdiff-version = { $change } bei { $short }
evolog-no-difference = Kein Unterschied zur aktuellen Version
evolog-select-version = Eine Version auswählen, um die Bearbeitungen der Änderung seitdem zu sehen
version-absent = (fehlt)
version-current = aktuell
version-no-changes = (keine Änderungen)
version-conflict-no-changes = (Konflikt, keine Änderungen)
version-other = (anderes)

## Absorb window

absorb-title = Absorbieren
absorb-empty = Nichts zu absorbieren
absorb-done = Fertig
absorb-whole-path-refused = Ein späterer Commit ändert diese Datei: an einen neueren oder neuen Commit senden
absorb-undo = Widerrufen
absorb-undone = Das Absorbieren ist widerrufen
absorb-send-to = An { $change } senden
absorb-dot-commit = Hunk { $number } geht in { $change }
absorb-dot-stays = Hunk { $number } bleibt in { $source }
absorb-new-commit = Neuer Commit { $commit }
absorb-send-to-new = An neuen Commit { $commit } senden
absorb-dot-new = Hunk { $number } geht in neuen Commit { $commit }
absorb-new-description = Beschreibung von neuem Commit { $commit }
absorb-blocked-change = Neuer Commit { $commit } hat keine Änderung
absorb-blocked-description = Neuer Commit { $commit } hat keine Beschreibung
absorb-new-note = { $changes } in { $commits } verschoben
count-new-commits =
    { $count ->
        [one] { $count } neuen Commit
       *[other] { $count } neue Commits
    }
absorb-note = { $hunks } in { $commits } absorbiert
absorb-kept =
    { $count ->
        [one] { $count } Hunk bleibt in { $source }
       *[other] { $count } Hunks bleiben in { $source }
    }
absorb-conflict = { $change } hat jetzt einen Konflikt in { $paths }
absorb-conflict-gone = { $change } hat keinen Konflikt mehr in { $paths }
absorb-conflict-help = Mit triad-merge stack auflösen oder das Absorbieren mit jj undo widerrufen
absorb-conflict-short = Neuer Konflikt in { $changes }: widerrufen oder triad-merge stack ausführen
stays-in = Bleibt in { $source }
stays-no-commit = Bleibt in { $source }: kein einzelner Commit hat seine Zeilen geschrieben
stays-would-conflict = Bleibt in { $source }: es gäbe einen Konflikt in { $change }
stays-whole-path = Bleibt in { $source }: eine ganze Datei geht nur dorthin, wohin du sie schickst
working-copy-stale = Arbeitskopie ist veraltet: jj workspace update-stale
index-left-alone = Der Konflikt hat sich außerhalb von triad geändert: Der Git-Index bleibt unverändert
absorb-skipped = { $path } übersprungen: { $reason }

## Split window

count-changes =
    { $count ->
        [one] { $count } Änderung
       *[other] { $count } Änderungen
    }
split-title = In Commits aufteilen
split-write = Fertig
split-add = Commit hinzufügen
split-save = Die Commits speichern und weitermachen
split-send-to = An Commit { $commit } senden
split-keep-in = In { $change } behalten
id-menu = ID kopieren
copy-change-id = Change-ID kopieren
copy-commit-id = Commit-ID kopieren
copy-operation-id = Operations-ID kopieren
split-remove = Commit entfernen
split-remove-title = Commit { $commit } entfernen?
absorb-remove-title = Neuen Commit { $commit } entfernen?
remove-commit-detail = Änderungen, die zurück nach { $source } gehen: { $hunks }
remove-commit-answer = Entfernen
split-under = Unter @
split-parallel = Parallel
split-commit = Commit { $number }
split-description = Beschreibung von Commit { $number }
split-note = { $changes } in { $commits } aufgeteilt
split-undone = Das Aufteilen ist widerrufen
split-dot-commit = Änderung { $number } geht in Commit { $commit }
split-dot-stays = Änderung { $number } bleibt in { $change }
route-dot-divided = Änderung { $number } ist nach Zeilen geteilt
route-count = { $target }: { $changes }
route-count-rest = { $changes } gehen in { $commits }
count-other-commits =
    { $count ->
        [one] { $count } anderen Commit
       *[other] { $count } andere Commits
    }
split-blocked-change = Commit { $commit } hat keine Änderung
split-blocked-description = Commit { $commit } hat keine Beschreibung
route-blocked-parallel = { $source } hat Kinder: „{ $under }“ statt „{ $parallel }“ wählen

## Converge window
converge-changes =
    { $count ->
        [one] { $count } divergente Änderung
       *[other] { $count } divergente Änderungen
    }
converge-copies =
    { $count ->
        [one] { $count } Kopie
       *[other] { $count } Kopien
    }
converge-rebases =
    { $count ->
        [one] { $count } Nachfahre wird rebased
       *[other] { $count } Nachfahren werden rebased
    }
converge-gains =
    { $count ->
        [one] { $count } bekommt einen Konflikt
       *[other] { $count } bekommen einen Konflikt
    }
converge-title = Divergente Änderungen zusammenführen
converge-write = Fertig
converge-write-tip =
    { $count ->
        [one] Führt { $count } Änderung in einer Operation zusammen
       *[other] Führt { $count } Änderungen in einer Operation zusammen
    }
converge-empty = Keine divergenten Änderungen
converge-parents = Eltern
converge-description = Beschreibung
converge-author = Autor
converge-choose-one = { $a } wählen
converge-choose-two = { $a } und { $b } wählen
converge-choose-three = { $a }, { $b } und { $c } wählen
converge-the-parents = Eltern
converge-the-description = Beschreibung
converge-the-author = Autor
converge-descriptions-differ = Beschreibungen verschieden
converge-same-both = in beiden Kopien gleich
converge-same-all = in allen Kopien gleich
converge-copies-heading = Kopien
converge-reason = Begründung des Agenten: { $reason }
converge-no-result = Noch kein Ergebnis
converge-files =
    { $count ->
        [one] Zusammengeführter Commit: { $count } Datei geändert
       *[other] Zusammengeführter Commit: { $count } Dateien geändert
    }
converge-age-now = gerade eben
converge-age-minutes =
    { $count ->
        [one] vor { $count } Minute
       *[other] vor { $count } Minuten
    }
converge-age-hours =
    { $count ->
        [one] vor { $count } Stunde
       *[other] vor { $count } Stunden
    }
converge-age-days =
    { $count ->
        [one] vor { $count } Tag
       *[other] vor { $count } Tagen
    }
converge-use-parents = Eltern verwenden
converge-use-description = Beschreibung verwenden
converge-use-author = Autor verwenden
converge-take-parents = Setzt den zusammengeführten Commit auf die Eltern von { $copy }. Das kann die Dateien ändern.
converge-take-description = Übernimmt nur die Beschreibung von { $copy }. Die Dateien bleiben gleich.
converge-take-author = Übernimmt nur den Autor von { $copy }. Die Dateien bleiben gleich.
converge-parents-descend = Diese Kopie stammt von einer anderen Kopie ab; ihre Eltern können nicht die Eltern des zusammengeführten Commits sein
converge-parents-first = Eltern wählen, um die Dateien zu sehen
converge-field = Beschreibung des zusammengeführten Commits
converge-field-prompt = Beschreibung wählen oder eingeben
converge-previewing = Vorschau der Zusammenführung…
converge-preview = Vorschau: { $effects }
converge-moved = Das Repository hat sich seit der Auflistung geändert: zum Zusammenführen aktualisieren
converge-choice-gone = Eine gewählte Kopie ist nicht mehr vorhanden: prüfen Sie die Eltern und den Autor
converge-fix =
    { $count ->
        [one] Löse den Konflikt: Klicke auf die rote Datei
       *[other] Löse { $count } Konflikte: Klicke auf jede rote Datei
    }
converge-fixes-gone = Die Zusammenführung hat sich geändert: Korrigiere die Dateien erneut
converge-clean = Keine Konflikte, keine Nachfahren zum Rebasen
converge-immutable = unveränderlich
converge-not-in-revset = nicht im Revset
converge-no-difference = Der zusammengeführte Commit ändert keine Dateien
converge-merged = Zusammengeführt

## Open dialog

open-title-merge = Merge öffnen
open-title-diff = Vergleich öffnen
mode-merge = Merge
mode-diff = Vergleich
start-merge = Mergen
start-diff = Vergleichen
slot-base = Basis
slot-left = Links
slot-right = Rechts
slot-output = Ausgabe
choose-base = Basisdatei wählen
choose-left = Linke Datei wählen
choose-right = Rechte Datei wählen
choose-output = Ausgabedatei wählen
missing-slot = Eine Datei für „{ $slot }“ wählen

## Menus

menu-settings = Einstellungen…
menu-save = Speichern
menu-save-and-exit = Speichern und beenden
menu-save-copy-as = Kopie speichern unter…
menu-cancel = Abbrechen
menu-edit = Bearbeiten
menu-merge = Merge
menu-go = Gehe zu
menu-view = Darstellung
menu-undo = Widerrufen
menu-redo = Wiederholen
menu-find = Suchen…
menu-go-to-line = Gehe zu Zeile…
menu-copy-as-patch = Als Patch kopieren
menu-copy-difference-as-patch = Unterschied als Patch kopieren
menu-toggle-left = Links umschalten
menu-toggle-base = Basis umschalten
menu-toggle-right = Rechts umschalten
menu-clear-choice = Auswahl löschen
menu-pick-selected-lines = Ausgewählte Zeilen übernehmen
menu-take-base = Basis übernehmen
menu-take-left = Links übernehmen
menu-take-right = Rechts übernehmen
menu-take-left-then-right = Links, dann rechts übernehmen
menu-take-right-then-left = Rechts, dann links übernehmen
menu-take-sorted-union = Sortierte Vereinigung übernehmen
menu-take-left-all-unresolved = Links für alle ungelösten Konflikte übernehmen
menu-take-right-all-unresolved = Rechts für alle ungelösten Konflikte übernehmen
menu-take-whole-left = Ganze linke Datei übernehmen
menu-take-whole-right = Ganze rechte Datei übernehmen
menu-executable = Änderung des Ausführungsbits behalten
menu-carry-moved-edit = Änderung in verschobenen Block übertragen
menu-drop-duplicate = Duplikat entfernen
menu-next-difference = Nächster Unterschied
menu-previous-difference = Vorheriger Unterschied
menu-next-conflict = Nächster Konflikt
menu-previous-conflict = Vorheriger Konflikt
menu-go-to-move-end = Zum anderen Ende der Verschiebung
menu-go-to-file-list = Zur Dateiliste
menu-base-pane = Basisbereich
menu-blame = Herkunft
menu-syntax = Syntaxhervorhebung
menu-soft-wrap = Zeilenumbruch
menu-whitespace = Leerraum zeigen
menu-collapse-unchanged = Unverändertes einklappen
menu-unified = Einspaltige Ansicht
menu-scroll-sync = Ergebnis synchron scrollen

## Toolbar

tool-label-difference = Unterschied
tool-label-conflict = Konflikt
tool-label-left = Links
tool-label-right = Rechts
more = Mehr
more-menu = Weitere Auswahlen
more-base = Basis
more-left-then-right = Links, dann rechts
more-right-then-left = Rechts, dann links
more-none = Keine
tool-previous-difference = Vorheriger Unterschied
tool-next-difference = Nächster Unterschied
tool-previous-conflict = Vorheriger Konflikt
tool-next-conflict = Nächster Konflikt
tool-left = Links im aktuellen Bereich umschalten
tool-base = Basis im aktuellen Bereich umschalten
tool-right = Rechts im aktuellen Bereich umschalten
tool-left-then-right = Links, dann rechts im aktuellen Bereich übernehmen
tool-right-then-left = Rechts, dann links im aktuellen Bereich übernehmen
tool-clear = Auswahl des aktuellen Bereichs löschen
tool-undo = Widerrufen
tool-redo = Wiederholen
tool-base-pane = Basisbereich zeigen oder ausblenden
tool-find = Suchen
tool-go-to-line = Zu einer Zeile im Ergebnis gehen
tool-syntax = Syntaxfarben ein- oder ausschalten
tool-soft-wrap = Zeilenumbruch ein- oder ausschalten
tool-whitespace = Leerraum zeigen oder ausblenden
tool-executable = Änderung des Ausführungsbits behalten oder verwerfen

## Conflict badge and pick targets

pick-label = { $title } in Bereich { $region } von { $regions }
pick-label-part = { $title } in Bereich { $region } von { $regions }, teilweise
pick-label-unresolved = { $title } in Bereich { $region } von { $regions }, ungelöst
pick-label-inherited = { $title } in Bereich { $region } von { $regions }, ungelöst, geerbt
inherited-pill = geerbt
line-pick-label = Zeile { $line } von { $title }
badge-conflict = Konflikt { $number } von { $count }
badge-sides = { $kept } von { $sides } Seiten
badge-all-resolved = alle gelöst
badge-resolved-one = Konflikt gelöst
badge-resolved-all = Alle { $count } gelöst
badge-unresolved-of = { $unresolved } von { $count } ungelöst

## Panes

role-left = Links
role-right = Rechts
role-base = Basis
role-side = Seite { $number }
role-base-of = Basis { $number }
role-result = Ergebnis
role-parent = Vorher
role-change = Änderung
role-selected = Auswahl
selection-markers = Diese Datei enthält Konfliktmarkierungen: jeden Konflikt ganz behalten oder verwerfen
select-title = Änderungen auswählen
select-title-stage = Änderungen vormerken
select-title-unstage = Vormerkung aufheben
select-title-discard = Änderungen verwerfen
select-title-move = Änderungen verschieben
select-title-restore = Änderungen zurücksetzen
select-note-stage = Behaltene Änderungen kommen in den Index, die Dateien bleiben, wie sie sind
select-note-unstage = Verworfene Änderungen verlassen den Index, die Dateien bleiben, wie sie sind
select-note-discard = Verworfene Änderungen werden aus den Dateien entfernt, und git behält keine Kopie davon
select-note-move = Behaltene Änderungen kommen von { $source } nach { $destination }, die anderen bleiben in { $source }
select-note-restore = Verworfene Änderungen werden aus { $source } entfernt
side-index = Index
side-working-tree = Arbeitsverzeichnis
left-out-conflict = { $path } wird ausgelassen: Die Datei hat einen Konflikt, den triad-merge resolve löst
left-out-submodule = { $path } wird ausgelassen: Es ist ein Submodul oder ein anderes Repository
left-out-large = { $path } wird ausgelassen: Die Datei überschreitet max-file-size-mib
left-out-link = { $path } wird ausgelassen: Es ist ein symbolischer Link, und core.symlinks ist aus
left-out-special = { $path } wird ausgelassen: Es ist keine reguläre Datei
files-list = Geänderte Dateien
keep-all-files = Alle Dateien behalten
keep-file = { $path } behalten
file-kept = behalten
file-kept-part = teilweise behalten
file-dropped = verworfen
executable = ausführbar
not-executable = nicht ausführbar
whole-absent = Keine Datei
whole-text = Text, { $encoding }
whole-empty = Leere Datei
whole-binary = Binärdatei
whole-large = Datei über der Größengrenze
whole-link = Verknüpfung zu { $target }
image-unknown = Kein Bild, das dieses Fenster zeigen kann
image-unreadable = Dieses Bild kann nicht gelesen werden: { $reason }
image-too-large = { $width } × { $height } Pixel: über der Grenze von { $max } Pixeln je Seite
whole-bytes =
    { $count ->
        [one] { $count } Byte
       *[other] { $count } Bytes
    }
cell-line = { $title }, Zeile { $line }: { $text }
cell-no-line = { $title }, keine Zeile
cell-no-line-deleted = { $title }, keine Zeile: { $deleted }
placeholder-nothing =
    { $count ->
        [one] Nichts gewählt ({ $count } Zeile verworfen)
       *[other] Nichts gewählt ({ $count } Zeilen verworfen)
    }
placeholder-deleted =
    { $count ->
        [one] { $count } Zeile gelöscht ({ $roles })
       *[other] { $count } Zeilen gelöscht ({ $roles })
    }
lines-deleted =
    { $count ->
        [one] { $count } Zeile gelöscht
       *[other] { $count } Zeilen gelöscht
    }
collapse-side = { $title } einklappen
expand-side = { $title } ausklappen
previous-match = Vorheriger Treffer in { $title }
next-match = Nächster Treffer in { $title }
match-count = { $number } von { $count }
go-to-line-prompt = Gehe zu Zeile (1–{ $last }):
go-to-line-current = Aktuelle Zeile { $line } von { $last }
go-to-line-target = Gehe zu Zeile { $line }
temporary-copy-banner = Schreibgeschützte temporäre Kopien von { $tool }: Um die Arbeitskopie zu bearbeiten, triad-merge diff PATH ausführen
snapshot-failed-banner = Gespeichert, aber jj hat das Speichern nicht erfasst: { $error }
conflict-markers-file = Diese Datei enthält Konfliktmarkierungen: Lösen öffnet ihre Seiten im Merge-Fenster
conflict-markers-side = { $title } enthält einen Konflikt, hier mit seinen Markierungen gezeigt
resolve-conflict = Lösen
show-merge = Als Zusammenführung zeigen
show-diff = Als Diff zeigen
resolve-here = { $path } hat einen Konflikt und öffnet sich deshalb hier zum Lösen
stored-merge = Schreibgeschützt: der Konflikt in { $title }
resolved-merge = Schreibgeschützt: der Konflikt in { $conflicted }, wie { $resolved } ihn gelöst hat
resolved-merge-unmatched = Schreibgeschützt: der Konflikt in { $conflicted }, wie { $resolved } ihn gelöst hat, außer Konflikten mit geänderten Nachbarzeilen
read-failed-banner = { $name } konnte nicht neu geladen werden, der Bereich behält seinen Text: { $error }
output-changed-banner = { $name } wurde auf der Festplatte geändert: Speichern und beenden überschreibt die Datei
copy-to-right = Diesen Unterschied nach rechts kopieren
copy-to-left = Diesen Unterschied nach links kopieren
initial-base = B
initial-left = L
initial-right = R
moved-to-base = Verschobener Block: zum anderen Ende, Basis Zeile { $line }
moved-to-left = Verschobener Block: zum anderen Ende, links Zeile { $line }
moved-to-right = Verschobener Block: zum anderen Ende, rechts Zeile { $line }
diff-pane-left = Links: { $name }
diff-pane-right = Rechts: { $name }
diff-pane-unified = Einspaltige Ansicht: { $left } gegen { $right }

## Status bar

repo-vcs = { $vcs }-Repo
repo-none = kein Repo
mode = { $vcs }-Merge
mode-word = { $vcs }-Merge nach Wörtern
encoding-utf8-bom = UTF-8 mit BOM
encoding-utf16le-bom = UTF-16 LE mit BOM
encoding-utf16be-bom = UTF-16 BE mit BOM
encoding-utf8-as-windows-1252 = UTF-8, gelesen als Windows-1252
inputs-differ = { $encoding } (Eingaben unterscheiden sich)
word-merged = { $count } nach Wörtern gemergt
unresolved = { $count } ungelöst
mixed-endings = gemischte Zeilenenden
lookalike-character = { $code } { $name }, kein ASCII { $ascii }
journal-off-shared = kein Journal: diese Zusammenführung ist in einem anderen Fenster offen
journal-off-unlocked = kein Journal: es lässt sich nicht sperren
journal-off-kept = kein Journal: das Journal einer früheren Sitzung bleibt für eine Wiederherstellung
journal-off-full = kein Journal: es wuchs über { $mib } MiB
compare-whitespace = Leerraum zählt
compare-line-endings = Zeilenenden ignoriert
compare-trailing = Leerraum am Zeilenende ignoriert
compare-amount = Leerraummenge ignoriert
compare-all = jeder Leerraum ignoriert
case-ignored = Groß-/Kleinschreibung ignoriert
patterns-ignored = Muster ignoriert
blank-lines-ignored = Leerzeilen ignoriert
diverge-whitespace-jj = Leerraum anders als in jj verglichen
diverge-case = Groß-/Kleinschreibung ignoriert, anders als { $vcs }
diverge-patterns = Muster ignoriert, anders als { $vcs }
diverge-same-change-git = gleiche Änderungen behalten, anders als git
diverge-word-git = Wörter gemergt, anders als git
diverge-deep = Konflikte innen geteilt, anders als { $vcs }
diverge-syntax = Syntaxgrenzen eingehalten, anders als { $vcs }
copy-saved =
    { $count ->
        [0] Kopie gespeichert, gelöst
        [one] Kopie mit { $count } Konflikt gespeichert
       *[other] Kopie mit { $count } Konflikten gespeichert
    }
saved-selection = Gespeichert
copy-saved-selection = Kopie gespeichert
saved =
    { $count ->
        [0] Gespeichert, gelöst
        [one] Mit { $count } Konflikt gespeichert
       *[other] Mit { $count } Konflikten gespeichert
    }

## Result pane's right-click menu

choice-none = Keine
choice-base = Basis
choice-left = Links
choice-right = Rechts
choice-left-then-right = Links + rechts
choice-right-then-left = Rechts + links
action-sorted-union = Sortierte Vereinigung
suggested = Vorschlag: { $action }
suggested-carry = Vorschlag: Bearbeitung von { $from } in Zeile { $line } übertragen
suggested-drop = Vorschlag: Duplikat von Zeile { $line } entfernen
edit-cut = Ausschneiden
edit-copy = Kopieren
edit-paste = Einsetzen
edit-select-all = Alles auswählen

## Error details

err-cannot-read = { $path } kann nicht gelesen werden: { $detail }
err-cannot-read-plain = { $path } kann nicht gelesen werden
err-cannot-write = { $path } kann nicht geschrieben werden: { $detail }
err-cannot-save = { $path } kann nicht gespeichert werden: { $detail }
err-cannot-find = { $path } nicht gefunden: { $detail }
err-in = { $path }: { $detail }
err-at-rev = { $path } bei { $rev }: { $detail }
err-not-recorded = { $path } ist geschrieben, aber das Repository hat das Speichern nicht erfasst: { $detail }
err-save-writing = ein Speichervorgang schreibt die Zusammenführung
err-no-output = die Zusammenführung hat keine Ausgabe zum Schreiben
err-save-running = ein Speichervorgang läuft
err-session-ended = die Zusammenführung ist beendet
err-read-only = die Zusammenführung ist schreibgeschützt
err-encode = { $encoding } kann { $character } (U+{ $code }) in Zeile { $line } nicht darstellen
err-binary = Binärdatei: ein NUL-Byte in den ersten { $bytes } Bytes
err-invalid-utf8 = ungültiges UTF-8 bei Byte { $offset }
err-invalid-utf16 = ungepaartes UTF-16-Surrogat bei Byte { $offset }
err-odd-utf16 = UTF-16-Datei mit ungerader Byteanzahl
err-too-many-lines = der Text enthält { $lines } Zeilen, über der Grenze von { $limit } Zeilen (max-file-size-mib)
err-not-a-repository = { $path } liegt in keinem git- oder jj-Repository
err-not-utf8-path = { $path } ist kein UTF-8-Pfad
err-no-working-copy = { $path } hat keine Arbeitskopie
err-outside-repository = { $path } liegt außerhalb des Repositorys
-run-update-stale = führen Sie jj workspace update-stale aus und versuchen Sie es erneut
err-stale-file = { $path } auf der Festplatte stimmt nicht mit @ überein; { -run-update-stale }
err-stale-workspace = die Arbeitskopie in { $path } ist veraltet; { -run-update-stale }
err-unknown-revision = unbekannte Revision { $rev }
err-ambiguous-revision = Revision { $rev } ist mehrdeutig
err-shallow-history = der flache Klon enthält keine Historie vor Commit { $commit }, um die letzte Änderung von { $path } zu finden; führen Sie git fetch --unshallow aus und versuchen Sie es erneut
err-conflicted-at = { $path } hat bei { $rev } Konflikte
err-no-index = { $name } hat keinen Index
err-immutable = Commit { $rev } ist unveränderlich
err-not-conflicted-at = { $path } hat bei { $rev } keine Konflikte
err-bad-config = { $key } hat den unbekannten Wert { $value }
err-backend = { $context }: { $detail }
err-not-a-file-conflict = { $path } ist kein Konflikt von Dateien
err-not-in-solution = { $path } ist keine Datei im zusammengeführten Commit
err-crossed-changes = eine Kopie von { $change } stammt von einer anderen divergenten Änderung ab und umgekehrt; führe eine allein zusammen mit -r 'change_id(CHANGE)'
err-unknown-operation = keine Operation { $op }: { $reason }
err-no-working-copy-at = der Workspace hat bei Operation { $op } kein @
err-not-a-destination = { $rev } ist in --into kein veränderlicher Vorfahre von @
err-whole-path-changed = Änderung { $change } würde in { $commit } einen Konflikt ergeben, der ihren Pfad später ändert
err-lines-into-existing = Änderung { $change }: ein Hunk mit Zeilenwahl kann nur bleiben oder in einen neuen Commit gehen
err-not-a-hunk = Änderung { $change } ist kein Hunk; nur ein Hunk hat Zeilen
err-no-line = Änderung { $change } hat keine { $side ->
        [removed] entfernte
       *[added] hinzugefügte
    } Zeile { $line }
err-no-lines = Änderung { $change }: der Bereich { $side ->
        [removed] entfernter
       *[added] hinzugefügter
    } Zeilen ist leer
err-no-change = keine Änderung { $change }; es gibt { $count }
err-no-commit = kein Commit { $commit }; es gibt { $count }
err-empty-commit = Commit { $commit } erhält keine Änderung
err-parallel-with-children = { $commit } hat Kinder; --parallel teilt nur einen Commit ohne Kinder
err-hidden-source = { $rev } bezeichnet einen verborgenen Commit: eine spätere Operation hat ihn umgeschrieben oder aufgegeben
err-several-divergent = { $count } Änderungen sind divergent; eine mit -r 'change_id(CHANGE)' angeben: { $changes }
err-not-a-copy = { $copy } bezeichnet nicht genau eine Kopie von { $change }
err-copy-descends = { $copy } ist ein Nachfahre einer anderen Kopie; seine Eltern können nicht die Eltern der Lösung sein
err-dragged-path = { $path } würde sich auch ändern: Datei und ersetzendes Verzeichnis gemeinsam verschieben
err-repository-moved = das Repository hat sich seit Operation { $op } geändert; Hunks erneut auflisten
err-divergences-moved = das Repository hat sich seit Operation { $op } geändert; divergente Änderungen erneut auflisten
err-not-listing-token = { $token } ist kein Token einer Auflistung; Änderungen erneut auflisten
err-listing-changed = die Änderungen weichen von Auflistung { $token } ab; Änderungen erneut auflisten
err-git-in-progress = git { $command } ist nicht abgeschlossen; zuerst abschließen oder abbrechen
err-index-conflicted = der Index enthält Konflikte; zuerst auflösen
err-working-copy-moved = die Arbeitskopie hat sich seit Liste { $id } geändert; Änderungen erneut auflisten
err-cannot-sign = commit.gpgsign ist aktiv, und triad kann Commits nicht signieren
err-git-no-identity = user.name und user.email sind nicht gesetzt; git benötigt sie für Commits
err-git-staged-only = { $path } enthält eine vorgemerkte Änderung, die auf dem Datenträger fehlt; zuerst vormerken oder Vormerkung aufheben
err-git-head-not-restored = HEAD steht jetzt auf Commit { $commit }, aber der Index wurde nicht geschrieben: { $index }; HEAD konnte nicht zurückgesetzt werden: { $restore }
err-sparse-index = triad kann keinen Sparse-Index lesen; git sparse-checkout reapply --no-sparse-index ausführen
-see-op-log = siehe jj op log
err-changed-since-absorb = das Repository hat sich seit dem Absorbieren geändert, das nicht widerrufen wird; { -see-op-log }
err-changed-since-split = das Repository hat sich seit dem Aufteilen geändert, das nicht widerrufen wird; { -see-op-log }
err-changed-since-preview = das Repository hat sich seit der Vorschau bei Operation { $op } geändert; { -nothing-written }
err-changed-during-write = das Repository hat sich während des Schreibens geändert; { -nothing-written }; versuchen Sie es erneut
err-same-file = { $path } kann nicht gespeichert werden: beide Seiten sind diese Datei, mit unterschiedlichen Änderungen
err-edited-while-stale = die Arbeitskopie enthält Änderungen, die gemacht wurden, während sie veraltet war; führen Sie jj workspace update-stale aus, um sie zu erfassen
-nothing-written = nichts wurde geschrieben
err-conflict-changed = { $path } in { $change } hat sich geändert, seit triad es gelesen hat; { -nothing-written }
err-sides-changed = { $path }: jj las einen Konflikt mit { $after } Seiten statt einem mit { $before } zurück
err-jj-config-load = jj-Konfiguration { $path } kann nicht gelesen werden: { $detail }
err-jj-config-id = { $path }: keine jj-Konfigurations-ID
err-jj-config-value = { $key } in der jj-Konfiguration: { $detail }
err-jj-config-value-in = { $path }: { $key } in der jj-Konfiguration: { $detail }
err-jj-config-get = beim Lesen eines jj-Konfigurationswerts
err-jj-config-set = beim Setzen eines jj-Konfigurationswerts
err-jj-config-find = beim Suchen der jj-Konfiguration des Repositorys oder Workspaces
err-auto-track = `snapshot.auto-track = { $text }` ist kein Fileset
err-git-ignores = beim Lesen der Ignore-Dateien von git
err-jj-workspace = beim Laden des jj-Workspaces
err-needs-jj = { $command } benötigt ein jj-Repository
err-commit-changes-moved = Die Änderungen des Commits sind jetzt andere; nichts wird geschrieben
err-same-commit = Quelle und Ziel sind derselbe Commit
err-never-changed = kein Commit vor der Arbeitskopie hat { $path } geändert
err-parallel-changes = mehrere parallele Commits haben { $path } zuletzt geändert: { $changes }. Den Parent eines davon mit --rev angeben: { $example }
err-not-conflicted = { $path } hat keine Konflikte
err-still-conflicted = { $path } hat in der späteren Version noch Konflikte
err-no-resolved-file = { $path } ist in der späteren Version keine Datei
err-term-binary = { $path } ist eine Binärdatei, daher kann triad sie nicht zusammenführen
err-term-not-text = { $path }: { $term } ist kein Text: { $detail }
err-term-not-a-file = { $path }: { $term } ist ein { $kind }; nur Textkonflikte lassen sich lösen
err-kind-symlink = symbolischer Link
err-kind-submodule = Submodul
err-kind-directory = Verzeichnis
err-deleted-everywhere = { $path } ist auf jeder Seite gelöscht; nichts zusammenzuführen
err-empty-or-deleted = { $path } ist auf einer Seite leer und auf einer anderen gelöscht; behalten oder löschen Sie die Datei von Hand
err-conflict-moved = der Konflikt hat sich außerhalb von triad geändert; die Datei bleibt unverändert
err-unstored-file = die Datei enthält Änderungen, die das Repository nicht gespeichert hat; löschen Sie die Datei von Hand, um sie zu verwerfen
err-resolved-in-tree = { $path } hat im Arbeitsbaum keine Konfliktmarker mehr; markieren Sie es als gelöst oder setzen Sie die Marker zurück, um es erneut zusammenzuführen
err-tree-not-text = { $path }: die Datei im Arbeitsbaum ist kein Text ({ $detail }); stellen Sie die Konfliktmarker wieder her oder lösen Sie es von Hand
err-not-a-directory = { $path } ist kein Verzeichnis
err-mixed = diff nimmt zwei Dateien oder zwei Verzeichnisse: { $dir } ist ein Verzeichnis, { $other } nicht
err-overlap = { $file } und { $below } lassen sich nicht beide behalten: { $file } wäre Datei und Verzeichnis zugleich
err-index-changed = { $path } hat sich im git-Index geändert, seit triad es gelesen hat; { -nothing-written }
err-head-changed = { $path } hat sich in gits HEAD geändert, seit triad es gelesen hat; { -nothing-written }
err-file-changed = { $path } hat sich auf der Festplatte geändert, seit triad es gelesen hat; { -nothing-written }
err-changed-in-save = { $path } hat sich während des Speicherns auf der Festplatte geändert und wurde nicht geschrieben; Dateien davor schon
err-behind-link = { $path } liegt hinter dem symbolischen Link { $link }
err-needs-git = { $command } benötigt ein git-Repository; in einem jj-Repository { $instead } verwenden
-resolve-with-jj = lösen Sie mit `jj resolve`
err-git-in-jj = { $path } ist ein jj-Repository, in dem triad nur mit der Semantik von jj zusammenführt; { -resolve-with-jj }
err-git-in-jj-resolve = { $path } ist das Auflösungsverzeichnis von jj, in dem triad nur mit der Semantik von jj zusammenführt; { -resolve-with-jj }
err-no-markers = keine Konfliktmarker
err-unclosed = Zeile { $line }: der Konflikt ist nicht geschlossen
err-nested = Zeile { $line }: ein Konflikt beginnt innerhalb eines anderen
err-out-of-order = Zeile { $line }: der Marker steht an falscher Stelle
err-no-separator = Zeile { $line }: der Konflikt endet vor seinem =======
err-bad-diff-line = Zeile { $line }: eine Diff-Zeile beginnt weder mit ' ' noch mit '-' oder '+'
err-marker-shape = Zeile { $line }: ein Konflikt braucht mindestens zwei Seiten und eine Basis weniger, gefunden { $sides } Seiten und { $bases } Basen
err-mixed-arity = Zeile { $line }: ein Konflikt mit { $found } Seiten nach Konflikten mit { $expected }
err-too-many-sides = Zeile { $line }: ein Konflikt mit { $sides } Seiten; höchstens { $max } werden gelesen
err-shape = eine Zusammenführung braucht mindestens zwei Seiten und eine Basis weniger als Seiten, gefunden { $sides } Seiten und { $bases } Basen
err-journal-header = das Journal hat keine vollständige Kopfzeile
err-journal-line = Zeile { $index } des Journals lässt sich nicht lesen: { $detail }
err-journal-version = das Journal hat das Format { $found }, nicht { $expected }
err-journal-inputs = das Journal wurde für andere Eingaben geschrieben
err-journal-alignment = das Journal wurde für eine andere Ausrichtung dieser Eingaben geschrieben, etwa von einer anderen triad-Version
err-journal-command = Befehl { $index } des Journals lässt sich nicht anwenden: { $detail }
err-cannot-open-window = das Fenster kann nicht geöffnet werden: { $detail }
err-io-not-found = Datei oder Verzeichnis nicht gefunden
err-io-permission = Zugriff verweigert
err-io-exists = die Datei existiert bereits
err-io-is-directory = es ist ein Verzeichnis
err-io-not-directory = kein Verzeichnis
err-io-full = kein Speicherplatz mehr auf dem Gerät
err-io-read-only = das Dateisystem ist schreibgeschützt

## gpui-component's text

component-replace = Ersetzen
component-replace-all = Alle ersetzen
component-clear = Leeren

err-content-limit = die Datei enthält { $actual } Bytes oder mehr, über der Grenze von { $mib } MiB (max-file-size-mib)
err-marker-limit = Konfliktmarkierungen mit { $width } Zeichen Breite würden { $actual } Bytes belegen, über der Grenze von { $mib } MiB (max-file-size-mib)
