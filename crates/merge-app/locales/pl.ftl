# The windows' text in Polish. `en.ftl` is the reference: it says how counts and names work.
# Polish counts take three forms for whole numbers: `[one]` (1 alone), `[few]` (2–4, 22–24…,
# but not 12–14) and `[many]` (0, 5–21, 25–31…). `[many]` is the default.

## About window

about-title = O programie triad
about-description = Scalanie trójstronne i porównanie dwustronne
about-vcs-support = Stworzony dla Jujutsu, z pełną obsługą Git
about-version = Wersja { $version }
about-build-commit = Commit { $commit }
about-build-commit-change = Commit { $commit }, zmiana { $change }

## Window parts

result-title = Wynik
merge-toolbar = Narzędzia scalania
diff-toolbar = Narzędzia porównania
input-lines = Wiersze wejściowe
go-to-line-field = Numer wiersza
no-matches = Brak dopasowań
close = Zamknij
copy-message = Kopiuj komunikat
file-dialog-failed = Nie można pokazać okna wyboru pliku: { $error }
input-search-failed = Nie można wyszukać: { $error }
origins-failed = Nie można odczytać pochodzenia wierszy: { $error }
watch-failed = Nie można śledzić zmian na dysku: { $error }
settings-errors = Plik ustawień zawiera błędy: { $errors }

## Save, cancel and restore questions

prompt-save-unresolved = Zapisać z nierozwiązanymi konfliktami?
prompt-save-with-conflicts = Zapisz z konfliktami
prompt-keep-editing = Edytuj dalej
prompt-discard-detail = Odrzucenie niczego nie zapisuje, a scalanie pozostaje nierozwiązane w git lub jj.
prompt-discard = Odrzuć
prompt-cannot-write = Nie można zapisać wyniku
prompt-cannot-record = Repozytorium nie zarejestrowało zapisu
prompt-no-output = To okno nie ma pliku wyjściowego.
prompt-quit = Zakończ
prompt-try-again = Spróbuj ponownie
prompt-restore-session = Przywrócić poprzednią sesję?
prompt-restore-detail = Poprzednia sesja z tymi plikami zakończyła się bez rozwiązania. Możesz przywrócić wybory i edycje.
prompt-restore = Przywróć
prompt-start-over = Zacznij od nowa
prompt-cannot-restore = Nie można przywrócić sesji
prompt-save-changes = Zapisać zmiany?
prompt-close-choices = Zamknąć bez zapisania wyborów?
prompt-close-choices-detail = Odrzuć zamyka okno i niczego nie zapisuje.
prompt-drop-fixes = Odrzucić poprawki w plikach?
prompt-drop-fixes-detail = Pliki zostaną scalone ponownie na innych rodzicach.
prompt-converge-conflicts =
    { $count ->
        [one] Uzgodnić z { $count } konfliktem?
        [few] Uzgodnić z { $count } konfliktami?
       *[many] Uzgodnić z { $count } konfliktami?
    }
prompt-converge-conflicts-detail = Scalone commity zachowają konflikty. Rozwiąż je później za pomocą triad-merge stack.
prompt-refresh-choices = Wyświetlić zmiany ponownie?
prompt-refresh-choices-detail = Odświeżenie odrzuci wybory dokonane od ostatniego wyświetlenia listy.
prompt-cannot-save = Nie można zapisać pliku
prompt-cannot-open = Nie można otworzyć pliku
prompt-ok = OK
prompt-changed-detail = Wczytaj go ponownie i utrać edycje albo zachowaj je i nadpisz go później.
prompt-reload = Wczytaj ponownie
prompt-output-changed-detail = Inny program zmienił go po otwarciu scalania. Zapisz i zakończ nadpisze te zmiany.
prompt-keep-mine = Zachowaj moją
prompt-working-copy-stale = Zapisano, ale kopia robocza jest nieaktualna
prompt-working-copy-stale-detail = jj nie mógł zaktualizować plików na dysku. Usuń przyczynę, na przykład folder tylko do odczytu, a potem zaktualizuj kopię roboczą.
prompt-index-left-alone = Zapisano, ale indeks gita pozostaje bez zmian
prompt-index-left-alone-detail = Konflikt zmienił się poza triad, na przykład przez git add lub git merge --abort. Uruchom git add, aby dodać wynik do indeksu.
prompt-cannot-update-working-copy = Nie można zaktualizować kopii roboczej
prompt-update-working-copy = Zaktualizuj kopię roboczą
prompt-not-now = Nie teraz
prompt-changed-on-disk = Plik { $name } zmienił się na dysku.
prompt-descendants-changed =
    { $count ->
        [one] Zapis zmienia konflikty { $count } potomka.
       *[many] Zapis zmienia konflikty { $count } potomków.
    }
prompt-unresolved-detail =
    { $count ->
        [one] { $count } konflikt zachowuje znaczniki, więc scalanie pozostaje nierozwiązane.
        [few] { $count } konflikty zachowują znaczniki, więc scalanie pozostaje nierozwiązane.
       *[many] { $count } konfliktów zachowuje znaczniki, więc scalanie pozostaje nierozwiązane.
    }
prompt-unresolved-detail-git =
    { $count ->
        [one] { $count } konflikt zachowuje znaczniki, więc scalanie pozostaje nierozwiązane. Potem git mergetool cofnie zmiany w pliku; uruchom go ponownie, aby przywrócić tę sesję.
        [few] { $count } konflikty zachowują znaczniki, więc scalanie pozostaje nierozwiązane. Potem git mergetool cofnie zmiany w pliku; uruchom go ponownie, aby przywrócić tę sesję.
       *[many] { $count } konfliktów zachowuje znaczniki, więc scalanie pozostaje nierozwiązane. Potem git mergetool cofnie zmiany w pliku; uruchom go ponownie, aby przywrócić tę sesję.
    }

## Counts

count-commits =
    { $count ->
        [one] { $count } commit
        [few] { $count } commity
       *[many] { $count } commitów
    }
count-files =
    { $count ->
        [one] { $count } plik
        [few] { $count } pliki
       *[many] { $count } plików
    }
count-versions =
    { $count ->
        [one] { $count } wersja
        [few] { $count } wersje
       *[many] { $count } wersji
    }
count-hunks =
    { $count ->
        [one] { $count } fragment
        [few] { $count } fragmenty
       *[many] { $count } fragmentów
    }
changes-kept = Zachowane zmiany: { $kept } z { $count }
count-differences =
    { $count ->
        [one] { $count } różnica
        [few] { $count } różnice
       *[many] { $count } różnic
    }
count-conflicts =
    { $count ->
        [one] { $count } konflikt
        [few] { $count } konflikty
       *[many] { $count } konfliktów
    }
count-inherited-conflicts =
    { $count ->
        [one] { $count } odziedziczony konflikt
        [few] { $count } odziedziczone konflikty
       *[many] { $count } odziedziczonych konfliktów
    }
count-unchanged-lines =
    { $count ->
        [one] { $count } niezmieniony wiersz
        [few] { $count } niezmienione wiersze
       *[many] { $count } niezmienionych wierszy
    }
count-duplicated-blocks =
    { $count ->
        [one] { $count } powielony blok
        [few] { $count } powielone bloki
       *[many] { $count } powielonych bloków
    }

## Conflicted commits (stack window)

no-paths = brak
stack-title = Commity z konfliktami
stack-empty = Brak commitów z konfliktami
refresh = Odśwież
stack-preview = Podgląd zapisu
preview-running = Podgląd zapisu…
working-copy = kopia robocza
no-description = (brak opisu)
commit-tooltip =
    ID zmiany: { $change }
    ID commitu: { $commit }
    Data: { $date }
inherited = (odziedziczony)
inherited-from = (odziedziczony z { $origin })
origin-divergent = (rozbieżny)
origin-hidden = (ukryty)
stack-resolved = Rozwiązano { $path } w { $change }
stack-saved-conflicts = Zapisano { $path } w { $change } z konfliktami
stack-error = Scalanie { $path } w { $change } zakończyło się błędem
stack-inherited = { $path } dziedziczy konflikt z { $origin }: najpierw rozwiąż go tam
stack-inherited-hidden = { $path } dziedziczy konflikt z { $origin }
preview-resolves = Zapis rozwiąże ścieżkę w { $change }
preview-keeps = Po zapisie w { $change } zostaną konflikty
preview-no-rebase = Żaden potomek nie zostanie przebazowany

## Status icons

status-added = Dodany
status-modified = Zmieniony
status-deleted = Usunięty
status-moved = Przeniesiony
status-copied = Skopiowany
status-conflicted = Konflikt

## Changed files (directory window)

dirs-title = Zmienione pliki
dirs-empty = Żadne pliki się nie różnią
dirs-against = { $files } względem { $rev }
file-added = dodany
file-deleted = usunięty
file-modified = zmieniony
file-renamed = zmieniono nazwę z { $from }
file-copied = skopiowany z { $from }
file-from = z { $from }
file-undecodable = nie do odkodowania
file-binary = binarny
file-image = obraz
file-special = specjalny
file-label = { $path } { $change }
file-label-why = { $path } { $change }, { $why }
at-operation = @ przy operacji { $operation }
no-file = { $name } (brak pliku)

## History window

history-title = Historia „{ $path }”
history-empty = Brak wersji
history-compare-current = Porównaj z bieżącym plikiem
version-conflict = (konflikt)
evolog-title = Wersje { $change }
interdiff-title = { $change } od { $short }
dirs-since = { $files } od { $short }
interdiff-rebased = { $change } w { $short }, po przebazowaniu
interdiff-version = { $change } w { $short }
evolog-no-difference = Brak różnic względem bieżącej wersji
evolog-select-version = Wybierz wersję, aby zobaczyć, co zmiana od tamtej pory edytowała
version-absent = (brak)
version-current = bieżąca
version-no-changes = (bez zmian)
version-conflict-no-changes = (konflikt, bez zmian)
version-other = (inna)

## Absorb window

absorb-title = Wchłanianie
absorb-empty = Nie ma czego wchłonąć
absorb-done = Gotowe
absorb-whole-path-refused = Późniejszy commit zmienia ten plik: wyślij go do nowszego lub nowego commita
absorb-undo = Cofnij
absorb-undone = Wchłonięcie zostało cofnięte
absorb-send-to = Wyślij do { $change }
absorb-dot-commit = Fragment { $number } trafia do { $change }
absorb-dot-stays = Fragment { $number } zostaje w { $source }
absorb-new-commit = Nowy commit { $commit }
absorb-send-to-new = Wyślij do nowego commita { $commit }
absorb-dot-new = Fragment { $number } trafia do nowego commita { $commit }
absorb-new-description = Opis nowego commita { $commit }
absorb-blocked-change = Nowy commit { $commit } nie ma zmian
absorb-blocked-description = Nowy commit { $commit } nie ma opisu
absorb-new-note = Przeniesiono { $changes } do { $commits }
count-new-commits =
    { $count ->
        [one] { $count } nowego commita
        [few] { $count } nowe commity
       *[many] { $count } nowych commitów
    }
absorb-note = Wchłonięto { $hunks } do { $commits }
absorb-kept =
    { $count ->
        [one] { $count } fragment zostaje w { $source }
        [few] { $count } fragmenty zostają w { $source }
       *[many] { $count } fragmentów zostaje w { $source }
    }
absorb-conflict = { $change } ma teraz konflikt w { $paths }
absorb-conflict-gone = { $change } nie ma już konfliktu w { $paths }
absorb-conflict-help = Rozwiąż za pomocą triad-merge stack albo cofnij wchłonięcie za pomocą jj undo
absorb-conflict-short = Nowy konflikt w { $changes }: cofnij albo uruchom triad-merge stack
stays-in = Zostaje w { $source }
stays-no-commit = Zostaje w { $source }: żaden pojedynczy commit nie napisał jego wierszy
stays-would-conflict = Zostaje w { $source }: powstałby konflikt w { $change }
stays-whole-path = Zostaje w { $source }: cały plik idzie tylko tam, gdzie go wyślesz
working-copy-stale = Kopia robocza nieaktualna: uruchom jj workspace update-stale
index-left-alone = Konflikt zmienił się poza triad: indeks gita pozostaje bez zmian
absorb-skipped = Pominięto { $path }: { $reason }

## Split window

count-changes =
    { $count ->
        [one] { $count } zmiana
        [few] { $count } zmiany
       *[many] { $count } zmian
    }
split-title = Podziel na commity
split-write = Gotowe
split-add = Dodaj commit
split-save = Zapisz commity i kontynuuj
split-send-to = Wyślij do commita { $commit }
split-keep-in = Zostaw w { $change }
id-menu = Kopiuj ID
copy-change-id = Kopiuj ID zmiany
copy-commit-id = Kopiuj ID commitu
copy-operation-id = Kopiuj ID operacji
split-remove = Usuń commit
split-remove-title = Usunąć commit { $commit }?
absorb-remove-title = Usunąć nowy commit { $commit }?
remove-commit-detail = Zmiany, które wracają do { $source }: { $hunks }
remove-commit-answer = Usuń
split-under = Pod @
split-parallel = Równolegle
split-commit = Commit { $number }
split-description = Opis commitu { $number }
split-note = Podzielono { $changes } na { $commits }
split-undone = Podział został cofnięty
split-dot-commit = Zmiana { $number } trafia do commitu { $commit }
split-dot-stays = Zmiana { $number } zostaje w { $change }
route-dot-divided = Zmiana { $number } jest podzielona na wiersze
route-count = { $target }: { $changes }
route-count-rest = Do { $commits }: { $changes }
count-other-commits =
    { $count ->
        [one] { $count } innego commita
       *[other] { $count } innych commitów
    }
split-blocked-change = Commit { $commit } nie ma żadnej zmiany
split-blocked-description = Commit { $commit } nie ma opisu
route-blocked-parallel = { $source } ma potomków: wybierz „{ $under }” zamiast „{ $parallel }”

## Converge window
converge-changes =
    { $count ->
        [one] { $count } rozbieżna zmiana
        [few] { $count } rozbieżne zmiany
       *[many] { $count } rozbieżnych zmian
    }
converge-copies =
    { $count ->
        [one] { $count } kopia
        [few] { $count } kopie
       *[many] { $count } kopii
    }
converge-rebases =
    { $count ->
        [one] { $count } potomek zostanie przebazowany
        [few] { $count } potomkowie zostaną przebazowani
       *[many] { $count } potomków zostanie przebazowanych
    }
converge-gains =
    { $count ->
        [one] { $count } otrzyma konflikt
        [few] { $count } otrzymają konflikt
       *[many] { $count } otrzyma konflikt
    }
converge-title = Uzgadnianie rozbieżnych zmian
converge-write = Gotowe
converge-write-tip =
    { $count ->
        [one] Uzgadnia { $count } zmianę w jednej operacji
        [few] Uzgadnia { $count } zmiany w jednej operacji
       *[many] Uzgadnia { $count } zmian w jednej operacji
    }
converge-empty = Brak rozbieżnych zmian
converge-parents = Rodzice
converge-description = Opis
converge-author = Autor
converge-choose-one = Wybierz { $a }
converge-choose-two = Wybierz { $a } i { $b }
converge-choose-three = Wybierz { $a }, { $b } i { $c }
converge-the-parents = rodziców
converge-the-description = opis
converge-the-author = autora
converge-descriptions-differ = różne opisy
converge-same-both = bez różnic w obu kopiach
converge-same-all = bez różnic we wszystkich kopiach
converge-copies-heading = Kopie
converge-reason = Powód agenta: { $reason }
converge-no-result = Jeszcze brak wyniku
converge-files =
    { $count ->
        [one] Scalony commit: { $count } zmieniony plik
        [few] Scalony commit: { $count } zmienione pliki
       *[many] Scalony commit: { $count } zmienionych plików
    }
converge-age-now = przed chwilą
converge-age-minutes =
    { $count ->
        [one] { $count } minutę temu
        [few] { $count } minuty temu
       *[many] { $count } minut temu
    }
converge-age-hours =
    { $count ->
        [one] { $count } godzinę temu
        [few] { $count } godziny temu
       *[many] { $count } godzin temu
    }
converge-age-days =
    { $count ->
        [one] { $count } dzień temu
        [few] { $count } dni temu
       *[many] { $count } dni temu
    }
converge-use-parents = Użyj rodziców
converge-use-description = Użyj opisu
converge-use-author = Użyj autora
converge-take-parents = Umieszcza scalony commit na rodzicach { $copy }. Może to zmienić pliki.
converge-take-description = Bierze tylko opis z { $copy }. Pliki się nie zmieniają.
converge-take-author = Bierze tylko autora z { $copy }. Pliki się nie zmieniają.
converge-parents-descend = Ta kopia jest potomkiem innej kopii; jej rodzice nie mogą być rodzicami scalonego commita
converge-parents-first = Wybierz rodziców, aby zobaczyć pliki
converge-field = Opis scalonego commita
converge-field-prompt = Wybierz lub wpisz opis
converge-previewing = Podgląd scalenia…
converge-preview = Podgląd: { $effects }
converge-moved = Repozytorium zmieniło się od czasu listy: odśwież ją, aby uzgodnić
converge-choice-gone = Wybrana kopia już nie istnieje: sprawdź rodziców i autora
converge-fix =
    { $count ->
        [one] Rozwiąż { $count } konflikt: kliknij czerwony plik
        [few] Rozwiąż { $count } konflikty: kliknij każdy czerwony plik
       *[many] Rozwiąż { $count } konfliktów: kliknij każdy czerwony plik
    }
converge-fixes-gone = Scalenie się zmieniło: popraw pliki ponownie
converge-clean = Brak konfliktów, brak potomków do rebase
converge-immutable = niezmienny
converge-not-in-revset = poza revsetem
converge-no-difference = Scalony commit nie zmienia żadnych plików
converge-merged = Scalone

## Open dialog

open-title-merge = Otwórz scalanie
open-title-diff = Otwórz porównanie
mode-merge = Scal
mode-diff = Porównaj
start-merge = Scal
start-diff = Porównaj
slot-base = Baza
slot-left = Lewa
slot-right = Prawa
slot-output = Wynik
choose-base = Wybierz plik bazowy
choose-left = Wybierz lewy plik
choose-right = Wybierz prawy plik
choose-output = Wybierz plik wyjściowy
missing-slot = Wybierz plik dla „{ $slot }”

## Menus

menu-settings = Ustawienia…
menu-save = Zapisz
menu-save-and-exit = Zapisz i zakończ
menu-save-copy-as = Zapisz kopię jako…
menu-cancel = Anuluj
menu-edit = Edycja
menu-merge = Scalanie
menu-go = Przejdź
menu-view = Widok
menu-undo = Cofnij
menu-redo = Ponów
menu-find = Znajdź…
menu-go-to-line = Przejdź do wiersza…
menu-copy-as-patch = Skopiuj jako łatkę
menu-copy-difference-as-patch = Skopiuj różnicę jako łatkę
menu-toggle-left = Przełącz lewą
menu-toggle-base = Przełącz bazę
menu-toggle-right = Przełącz prawą
menu-clear-choice = Wyczyść wybór
menu-pick-selected-lines = Wybierz zaznaczone wiersze
menu-take-base = Weź bazę
menu-take-left = Weź lewą
menu-take-right = Weź prawą
menu-take-left-then-right = Weź lewą, potem prawą
menu-take-right-then-left = Weź prawą, potem lewą
menu-take-sorted-union = Weź posortowaną sumę zbiorów
menu-take-left-all-unresolved = Weź lewą stronę we wszystkich nierozwiązanych konfliktach
menu-take-right-all-unresolved = Weź prawą stronę we wszystkich nierozwiązanych konfliktach
menu-take-whole-left = Weź cały lewy plik
menu-take-whole-right = Weź cały prawy plik
menu-executable = Zachowaj zmianę bitu wykonywalności
menu-carry-moved-edit = Przenieś edycję do przeniesionego bloku
menu-drop-duplicate = Usuń duplikat
menu-next-difference = Następna różnica
menu-previous-difference = Poprzednia różnica
menu-next-conflict = Następny konflikt
menu-previous-conflict = Poprzedni konflikt
menu-go-to-move-end = Do drugiego końca przeniesienia
menu-go-to-file-list = Do listy plików
menu-base-pane = Panel bazy
menu-blame = Pochodzenie
menu-syntax = Podświetlanie składni
menu-soft-wrap = Zawijanie wierszy
menu-whitespace = Pokaż białe znaki
menu-collapse-unchanged = Zwiń niezmienione
menu-unified = Widok ujednolicony
menu-scroll-sync = Synchronizuj przewijanie wyniku

## Toolbar

tool-label-difference = Różnica
tool-label-conflict = Konflikt
tool-label-left = Lewa
tool-label-right = Prawa
more = Więcej
more-menu = Więcej wyborów
more-base = Baza
more-left-then-right = Lewa, potem prawa
more-right-then-left = Prawa, potem lewa
more-none = Nic
tool-previous-difference = Poprzednia różnica
tool-next-difference = Następna różnica
tool-previous-conflict = Poprzedni konflikt
tool-next-conflict = Następny konflikt
tool-left = Przełącz lewą w bieżącym obszarze
tool-base = Przełącz bazę w bieżącym obszarze
tool-right = Przełącz prawą w bieżącym obszarze
tool-left-then-right = Weź lewą, potem prawą w bieżącym obszarze
tool-right-then-left = Weź prawą, potem lewą w bieżącym obszarze
tool-clear = Wyczyść wybór bieżącego obszaru
tool-undo = Cofnij
tool-redo = Ponów
tool-base-pane = Pokaż lub ukryj panel bazy
tool-find = Znajdź
tool-go-to-line = Przejdź do wiersza wyniku
tool-syntax = Włącz lub wyłącz kolory składni
tool-soft-wrap = Włącz lub wyłącz zawijanie wierszy
tool-whitespace = Pokaż lub ukryj białe znaki
tool-executable = Zachowaj lub odrzuć zmianę bitu wykonywalności

## Conflict badge and pick targets

pick-label = { $title } w obszarze { $region } z { $regions }
pick-label-part = { $title } w obszarze { $region } z { $regions }, częściowo
pick-label-unresolved = { $title } w obszarze { $region } z { $regions }, nierozwiązany
pick-label-inherited = { $title } w obszarze { $region } z { $regions }, nierozwiązany, odziedziczony
inherited-pill = odziedziczony
line-pick-label = Wiersz { $line } w { $title }
badge-conflict = Konflikt { $number } z { $count }
badge-sides = { $kept } z { $sides } stron
badge-all-resolved = wszystkie rozwiązane
badge-resolved-one = Konflikt rozwiązany
badge-resolved-all = Wszystkie rozwiązane: { $count }
badge-unresolved-of = Nierozwiązane: { $unresolved } z { $count }

## Panes

role-left = Lewa
role-right = Prawa
role-base = Baza
role-side = Strona { $number }
role-base-of = Baza { $number }
role-result = Wynik
role-parent = Rodzic
role-change = Zmiana
role-selected = Wybór
selection-markers = Ten plik zawiera znaczniki konfliktu: zachowaj lub odrzuć każdy konflikt w całości
select-title = Wybierz zmiany
select-title-stage = Dodaj zmiany do indeksu
select-title-unstage = Usuń zmiany z indeksu
select-title-discard = Odrzuć zmiany
select-title-move = Przenieś zmiany
select-title-restore = Przywróć zmiany
select-note-stage = Zachowane zmiany trafią do indeksu, a pliki pozostaną bez zmian
select-note-unstage = Odrzucone zmiany opuszczą indeks, a pliki pozostaną bez zmian
select-note-discard = Odrzucone zmiany zostaną usunięte z plików, a git nie zachowa ich kopii
select-note-move = Zachowane zmiany przejdą z { $source } do { $destination }, a pozostałe zostaną w { $source }
select-note-restore = Odrzucone zmiany zostaną usunięte z { $source }
side-index = Indeks
side-working-tree = Drzewo robocze
left-out-conflict = { $path } pominięto: zawiera konflikt, który rozwiązuje triad-merge resolve
left-out-submodule = { $path } pominięto: to moduł podrzędny lub inne repozytorium
left-out-large = { $path } pominięto: przekracza max-file-size-mib
left-out-link = { $path } pominięto: to dowiązanie symboliczne, a core.symlinks jest wyłączone
left-out-special = { $path } pominięto: to nie jest zwykły plik
files-list = Zmienione pliki
keep-all-files = Zachowaj wszystkie pliki
keep-file = Zachowaj { $path }
file-kept = zachowano
file-kept-part = zachowano częściowo
file-dropped = odrzucono
executable = wykonywalny
not-executable = niewykonywalny
whole-absent = Brak pliku
whole-text = Tekst, { $encoding }
whole-empty = Pusty plik
whole-binary = Plik binarny
whole-large = Plik ponad limit rozmiaru
whole-link = Dowiązanie do { $target }
image-unknown = To nie jest obraz, który to okno może pokazać
image-unreadable = Nie można odczytać tego obrazu: { $reason }
image-too-large = { $width } × { $height } pikseli: ponad limit { $max } pikseli na bok
whole-bytes =
    { $count ->
        [one] { $count } bajt
        [few] { $count } bajty
        [many] { $count } bajtów
       *[other] { $count } bajta
    }
cell-line = { $title }, wiersz { $line }: { $text }
cell-no-line = { $title }, brak wiersza
cell-no-line-deleted = { $title }, brak wiersza: { $deleted }
placeholder-nothing =
    { $count ->
        [one] Nic nie wybrano (pominięto { $count } wiersz)
        [few] Nic nie wybrano (pominięto { $count } wiersze)
       *[many] Nic nie wybrano (pominięto { $count } wierszy)
    }
placeholder-deleted =
    { $count ->
        [one] Usunięto { $count } wiersz ({ $roles })
        [few] Usunięto { $count } wiersze ({ $roles })
       *[many] Usunięto { $count } wierszy ({ $roles })
    }
lines-deleted =
    { $count ->
        [one] Usunięto { $count } wiersz
        [few] Usunięto { $count } wiersze
       *[many] Usunięto { $count } wierszy
    }
collapse-side = Zwiń { $title }
expand-side = Rozwiń { $title }
previous-match = Poprzednie dopasowanie w { $title }
next-match = Następne dopasowanie w { $title }
match-count = { $number } z { $count }
go-to-line-prompt = Przejdź do wiersza (1–{ $last }):
go-to-line-current = Bieżący wiersz { $line } z { $last }
go-to-line-target = Przejdź do wiersza { $line }
temporary-copy-banner = Tymczasowe kopie tylko do odczytu z { $tool }: aby edytować kopię roboczą, uruchom triad-merge diff PATH
snapshot-failed-banner = Zapisano, ale jj nie zarejestrował zapisu: { $error }
conflict-markers-file = Ten plik zawiera znaczniki konfliktu: Rozwiąż otwiera jego strony w oknie scalania
conflict-markers-side = { $title } zawiera konflikt, pokazany tu ze znacznikami
resolve-conflict = Rozwiąż
show-merge = Pokaż jako scalenie
show-diff = Pokaż jako diff
resolve-here = { $path } zawiera konflikt, więc otwiera się tutaj do rozwiązania
stored-merge = Tylko do odczytu: konflikt w { $title }
resolved-merge = Tylko do odczytu: konflikt w { $conflicted }, tak jak rozwiązała go wersja { $resolved }
resolved-merge-unmatched = Tylko do odczytu: konflikt w { $conflicted }, tak jak rozwiązała go wersja { $resolved }, poza konfliktami ze zmienionymi sąsiednimi wierszami
read-failed-banner = Nie udało się ponownie wczytać { $name }, więc panel zachowuje swój tekst: { $error }
output-changed-banner = { $name } zmienił się na dysku: Zapisz i zakończ go nadpisze
copy-to-right = Skopiuj tę różnicę na prawo
copy-to-left = Skopiuj tę różnicę na lewo
initial-base = B
initial-left = L
initial-right = P
moved-to-base = Przeniesiony blok: do drugiego końca, baza wiersz { $line }
moved-to-left = Przeniesiony blok: do drugiego końca, lewa wiersz { $line }
moved-to-right = Przeniesiony blok: do drugiego końca, prawa wiersz { $line }
diff-pane-left = Lewa: { $name }
diff-pane-right = Prawa: { $name }
diff-pane-unified = Widok ujednolicony: { $left } względem { $right }

## Status bar

repo-vcs = repozytorium { $vcs }
repo-none = brak repo
mode = scalanie { $vcs }
mode-word = scalanie { $vcs } po słowach
encoding-utf8-bom = UTF-8 z BOM
encoding-utf16le-bom = UTF-16 LE z BOM
encoding-utf16be-bom = UTF-16 BE z BOM
encoding-utf8-as-windows-1252 = UTF-8 odczytany jako Windows-1252
inputs-differ = { $encoding } (wejścia się różnią)
word-merged = Scalone po słowach: { $count }
unresolved = Nierozwiązane: { $count }
mixed-endings = mieszane końce wierszy
lookalike-character = { $code } { $name }, nie ASCII { $ascii }
journal-off-shared = brak dziennika: to scalanie jest otwarte w innym oknie
journal-off-unlocked = brak dziennika: nie można go zablokować
journal-off-kept = brak dziennika: dziennik wcześniejszej sesji zostaje zachowany do przywrócenia
journal-off-full = brak dziennika: przekroczył { $mib } MiB
compare-whitespace = białe znaki mają znaczenie
compare-line-endings = końce wierszy pomijane
compare-trailing = białe znaki na końcu wierszy pomijane
compare-amount = liczba białych znaków pomijana
compare-all = wszystkie białe znaki pomijane
case-ignored = wielkość liter pomijana
patterns-ignored = wzorce pomijane
blank-lines-ignored = puste wiersze pomijane
diverge-whitespace-jj = białe znaki porównywane inaczej niż w jj
diverge-case = wielkość liter pomijana, inaczej niż w { $vcs }
diverge-patterns = wzorce pomijane, inaczej niż w { $vcs }
diverge-same-change-git = takie same zmiany zachowane, inaczej niż w git
diverge-word-git = słowa scalone, inaczej niż w git
diverge-deep = konflikty podzielone wewnątrz, inaczej niż w { $vcs }
diverge-syntax = granice składni zachowane, inaczej niż w { $vcs }
copy-saved =
    { $count ->
        [0] Kopia zapisana, rozwiązana
        [one] Kopia zapisana z { $count } konfliktem
       *[many] Kopia zapisana z konfliktami: { $count }
    }
saved-selection = Zapisano
copy-saved-selection = Zapisano kopię
saved =
    { $count ->
        [0] Zapisano, rozwiązano
        [one] Zapisano z { $count } konfliktem
       *[many] Zapisano z konfliktami: { $count }
    }

## Result pane's right-click menu

choice-none = Nic
choice-base = Baza
choice-left = Lewa
choice-right = Prawa
choice-left-then-right = Lewa + prawa
choice-right-then-left = Prawa + lewa
action-sorted-union = Posortowana suma zbiorów
suggested = Sugestia: { $action }
suggested-carry = Sugestia: przenieś edycję z { $from } do wiersza { $line }
suggested-drop = Sugestia: usuń duplikat wiersza { $line }
edit-cut = Wytnij
edit-copy = Kopiuj
edit-paste = Wklej
edit-select-all = Zaznacz wszystko

## Error details

err-cannot-read = nie można odczytać { $path }: { $detail }
err-cannot-read-plain = nie można odczytać { $path }
err-cannot-write = nie można zapisać { $path }: { $detail }
err-cannot-save = nie można zachować { $path }: { $detail }
err-cannot-find = nie można znaleźć { $path }: { $detail }
err-in = { $path }: { $detail }
err-at-rev = { $path } w { $rev }: { $detail }
err-not-recorded = { $path } jest zapisany, ale repozytorium nie odnotowało zapisu: { $detail }
err-save-writing = trwa zapisywanie scalenia
err-no-output = scalenie nie ma wyjścia do zapisania
err-save-running = trwa zapisywanie
err-session-ended = scalanie zostało zakończone
err-read-only = scalanie jest tylko do odczytu
err-encode = { $encoding } nie może zawierać { $character } (U+{ $code }) w wierszu { $line }
err-binary = plik binarny: bajt NUL wśród pierwszych { $bytes } bajtów
err-invalid-utf8 = nieprawidłowy UTF-8 w bajcie { $offset }
err-invalid-utf16 = niesparowany surogat UTF-16 w bajcie { $offset }
err-odd-utf16 = plik UTF-16 z nieparzystą liczbą bajtów
err-too-many-lines = liczba wierszy tekstu: { $lines }, ponad limit { $limit } (max-file-size-mib)
err-not-a-repository = { $path } nie leży w repozytorium git ani jj
err-not-utf8-path = { $path } nie jest ścieżką UTF-8
err-no-working-copy = { $path } nie ma kopii roboczej
err-outside-repository = { $path } leży poza repozytorium
-run-update-stale = uruchom jj workspace update-stale i spróbuj ponownie
err-stale-file = { $path } na dysku nie odpowiada @; { -run-update-stale }
err-stale-workspace = kopia robocza w { $path } jest nieaktualna; { -run-update-stale }
err-unknown-revision = nieznana rewizja { $rev }
err-ambiguous-revision = rewizja { $rev } jest niejednoznaczna
err-shallow-history = płytki klon nie ma historii sprzed commita { $commit }, aby znaleźć ostatnią zmianę { $path }; uruchom git fetch --unshallow i spróbuj ponownie
err-conflicted-at = { $path } ma konflikty w { $rev }
err-no-index = { $name } nie ma indeksu
err-immutable = commit { $rev } jest niezmienny
err-not-conflicted-at = { $path } nie ma konfliktów w { $rev }
err-bad-config = { $key } ma nieznaną wartość { $value }
err-backend = { $context }: { $detail }
err-not-a-file-conflict = { $path } nie jest konfliktem plików
err-not-in-solution = { $path } nie jest plikiem w scalonym commicie
err-crossed-changes = kopia { $change } pochodzi od innej rozbieżnej zmiany i odwrotnie; uzgodnij jedną osobno za pomocą -r 'change_id(CHANGE)'
err-unknown-operation = brak operacji { $op }: { $reason }
err-no-working-copy-at = obszar roboczy nie ma @ w operacji { $op }
err-not-a-destination = { $rev } nie jest zmiennym przodkiem @ w --into
err-whole-path-changed = zmiana { $change } dałaby konflikt w { $commit }, który później zmienia jej ścieżkę
err-lines-into-existing = zmiana { $change }: fragment z wybranymi wierszami może tylko zostać albo trafić do nowego commita
err-not-a-hunk = zmiana { $change } nie jest fragmentem; tylko fragment ma wiersze
err-no-line = zmiana { $change } nie ma { $side ->
        [removed] usuniętego
       *[added] dodanego
    } wiersza { $line }
err-no-lines = zmiana { $change }: zakres { $side ->
        [removed] usuniętych
       *[added] dodanych
    } wierszy jest pusty
err-no-change = brak zmiany { $change }; liczba zmian: { $count }
err-no-commit = brak commita { $commit }; liczba commitów: { $count }
err-empty-commit = commit { $commit } nie dostaje żadnej zmiany
err-parallel-with-children = { $commit } ma potomków; --parallel dzieli tylko commit bez potomków
err-hidden-source = { $rev } wskazuje ukryty commit: późniejsza operacja go przepisała lub porzuciła
err-several-divergent = liczba rozbieżnych zmian: { $count }; wskaż jedną przez -r 'change_id(CHANGE)': { $changes }
err-not-a-copy = { $copy } nie wskazuje jednej kopii zmiany { $change }
err-copy-descends = { $copy } jest potomkiem innej kopii; jego rodzice nie mogą być rodzicami rozwiązania
err-dragged-path = { $path } też by się zmienił: przenieś razem plik i katalog, który go zastępuje
err-repository-moved = repozytorium zmieniło się od operacji { $op }; wyświetl fragmenty ponownie
err-divergences-moved = repozytorium zmieniło się od operacji { $op }; wyświetl rozbieżne zmiany ponownie
err-not-listing-token = { $token } nie jest tokenem listy; wyświetl zmiany ponownie
err-listing-changed = zmiany różnią się od listy { $token }; wyświetl zmiany ponownie
err-git-in-progress = git { $command } nie został ukończony; najpierw go ukończ lub przerwij
err-index-conflicted = indeks zawiera konflikty; najpierw je rozwiąż
err-working-copy-moved = kopia robocza zmieniła się od listy { $id }; wyświetl zmiany ponownie
err-cannot-sign = commit.gpgsign jest włączone, a triad nie umie podpisywać commitów
err-git-no-identity = user.name i user.email nie są ustawione; git potrzebuje ich do commitów
err-git-staged-only = { $path } ma zmianę w indeksie, której nie ma na dysku; najpierw dodaj go do indeksu albo z niego usuń
err-git-head-not-restored = HEAD wskazuje teraz commit { $commit }, ale indeks nie został zapisany: { $index }; nie udało się cofnąć HEAD: { $restore }
err-sparse-index = triad nie umie odczytać indeksu rzadkiego; uruchom git sparse-checkout reapply --no-sparse-index
-see-op-log = zobacz jj op log
err-changed-since-absorb = repozytorium zmieniło się od wchłonięcia, które nie zostaje cofnięte; { -see-op-log }
err-changed-since-split = repozytorium zmieniło się od podziału, który nie zostaje cofnięty; { -see-op-log }
err-changed-since-preview = repozytorium zmieniło się od podglądu przy operacji { $op }; { -nothing-written }
err-changed-during-write = repozytorium zmieniło się podczas zapisu; { -nothing-written }; spróbuj ponownie
err-same-file = nie można zapisać { $path }: obie strony to ten plik, z różnymi zmianami
err-edited-while-stale = kopia robocza zawiera zmiany wprowadzone, gdy była nieaktualna; uruchom jj workspace update-stale, aby je zapisać
-nothing-written = niczego nie zapisano
err-conflict-changed = { $path } w { $change } zmienił się od odczytu przez triad; { -nothing-written }
err-sides-changed = { $path }: jj odczytał konflikt o liczbie stron { $after } zamiast { $before }
err-jj-config-load = nie można odczytać konfiguracji jj { $path }: { $detail }
err-jj-config-id = { $path }: to nie jest identyfikator konfiguracji jj
err-jj-config-value = { $key } w konfiguracji jj: { $detail }
err-jj-config-value-in = { $path }: { $key } w konfiguracji jj: { $detail }
err-jj-config-get = odczyt wartości konfiguracji jj
err-jj-config-set = ustawianie wartości konfiguracji jj
err-jj-config-find = wyszukiwanie konfiguracji jj repozytorium lub obszaru roboczego
err-auto-track = `snapshot.auto-track = { $text }` nie jest zbiorem plików (fileset)
err-git-ignores = odczyt plików ignorowania git
err-jj-workspace = wczytywanie obszaru roboczego jj
err-needs-jj = { $command } wymaga repozytorium jj
err-commit-changes-moved = zmiany w commicie są teraz inne; nic nie zapisano
err-same-commit = źródło i cel to ten sam commit
err-never-changed = żaden commit przed kopią roboczą nie zmienił { $path }
err-parallel-changes = kilka równoległych commitów jako ostatnie zmieniło { $path }: { $changes }. Podaj rodzica jednego z nich przez --rev: { $example }
err-not-conflicted = { $path } nie ma konfliktów
err-still-conflicted = { $path } ma nadal konflikty w późniejszej wersji
err-no-resolved-file = { $path } nie jest plikiem w późniejszej wersji
err-term-binary = { $path } to plik binarny, więc triad nie może go scalić
err-term-not-text = { $path }: { $term } nie jest tekstem: { $detail }
err-term-not-a-file = { $path }: { $term } to { $kind }; rozwiązać można tylko konflikty tekstowe
err-kind-symlink = dowiązanie symboliczne
err-kind-submodule = podmoduł
err-kind-directory = katalog
err-deleted-everywhere = { $path } jest usunięty po każdej stronie; nie ma czego scalać
err-empty-or-deleted = { $path } jest pusty po jednej stronie, a usunięty po innej; zachowaj go lub usuń ręcznie
err-conflict-moved = konflikt zmienił się poza triad; plik pozostaje bez zmian
err-unstored-file = plik zawiera zmiany, których repozytorium nie zapisało; aby je odrzucić, usuń plik ręcznie
err-resolved-in-tree = { $path } nie ma już znaczników konfliktu w drzewie roboczym; oznacz go jako rozwiązany albo przywróć znaczniki, aby scalić go ponownie
err-tree-not-text = { $path }: plik w drzewie roboczym nie jest tekstem ({ $detail }); przywróć znaczniki konfliktu albo rozwiąż go ręcznie
err-not-a-directory = { $path } nie jest katalogiem
err-mixed = diff przyjmuje dwa pliki albo dwa katalogi: { $dir } jest katalogiem, { $other } nie
err-overlap = nie można zachować jednocześnie { $file } i { $below }: { $file } byłby plikiem i katalogiem
err-index-changed = { $path } zmienił się w indeksie gita od odczytu przez triad; { -nothing-written }
err-head-changed = { $path } zmienił się w HEAD gita od odczytu przez triad; { -nothing-written }
err-file-changed = { $path } zmienił się na dysku od odczytu przez triad; { -nothing-written }
err-changed-in-save = { $path } zmienił się na dysku podczas zapisu i nie został zapisany; pliki przed nim zostały
err-behind-link = { $path } leży za dowiązaniem symbolicznym { $link }
err-needs-git = { $command } wymaga repozytorium git; w repozytorium jj użyj { $instead }
-resolve-with-jj = rozwiąż przez `jj resolve`
err-git-in-jj = { $path } to repozytorium jj, w którym triad scala wyłącznie według semantyki jj; { -resolve-with-jj }
err-git-in-jj-resolve = { $path } to katalog rozwiązywania jj, w którym triad scala wyłącznie według semantyki jj; { -resolve-with-jj }
err-no-markers = brak znaczników konfliktu
err-unclosed = wiersz { $line }: konflikt nie jest zamknięty
err-nested = wiersz { $line }: konflikt zaczyna się wewnątrz innego
err-out-of-order = wiersz { $line }: znacznik jest w złej kolejności
err-no-separator = wiersz { $line }: konflikt kończy się przed swoim =======
err-bad-diff-line = wiersz { $line }: wiersz diff nie zaczyna się od ' ', '-' ani '+'
err-marker-shape = wiersz { $line }: konflikt wymaga co najmniej dwóch stron i o jedną bazę mniej, stron: { $sides }, baz: { $bases }
err-mixed-arity = wiersz { $line }: konflikt o liczbie stron { $found } po konfliktach o liczbie stron { $expected }
err-too-many-sides = wiersz { $line }: konflikt o liczbie stron { $sides }; odczytywanych jest najwyżej { $max }
err-shape = scalenie wymaga co najmniej dwóch stron i o jedną bazę mniej niż stron, stron: { $sides }, baz: { $bases }
err-journal-header = dziennik nie ma pełnego wiersza nagłówka
err-journal-line = nie można przetworzyć wiersza { $index } dziennika: { $detail }
err-journal-version = dziennik ma format { $found }, a nie { $expected }
err-journal-inputs = dziennik zapisano dla innych danych wejściowych
err-journal-alignment = dziennik zapisano dla innego wyrównania tych danych wejściowych, na przykład przez inną wersję triad
err-journal-command = polecenia { $index } dziennika nie da się zastosować: { $detail }
err-cannot-open-window = nie można otworzyć okna: { $detail }
err-io-not-found = nie ma takiego pliku ani katalogu
err-io-permission = brak uprawnień
err-io-exists = plik już istnieje
err-io-is-directory = to jest katalog
err-io-not-directory = to nie jest katalog
err-io-full = brak miejsca na urządzeniu
err-io-read-only = system plików jest tylko do odczytu

## gpui-component's text

component-replace = Zamień
component-replace-all = Zamień wszystko
component-clear = Wyczyść

err-content-limit = plik ma { $actual } bajtów lub więcej, ponad limit { $mib } MiB (max-file-size-mib)
err-marker-limit = znaczniki konfliktu o szerokości { $width } znaków zajęłyby { $actual } bajtów, ponad limit { $mib } MiB (max-file-size-mib)
