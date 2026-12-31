# The windows' text in Russian. `en.ftl` is the reference: it says how counts and names work.
# Russian counts take three forms: `[one]` (1, 21, 31…), `[few]` (2–4, 22–24…) and `[many]`
# (0, 5–20, 25–30…). `[many]` is the default.

## About window

about-title = О программе triad
about-description = Трёхстороннее слияние и двустороннее сравнение
about-vcs-support = Создано для Jujutsu, с полной поддержкой Git
about-version = Версия { $version }
about-build-commit = Коммит { $commit }
about-build-commit-change = Коммит { $commit }, изменение { $change }

## Window parts

result-title = Результат
merge-toolbar = Инструменты слияния
diff-toolbar = Инструменты сравнения
input-lines = Входные строки
go-to-line-field = Номер строки
no-matches = Нет совпадений
close = Закрыть
copy-message = Копировать сообщение
file-dialog-failed = Не удаётся показать окно выбора файла: { $error }
input-search-failed = Не удаётся выполнить поиск: { $error }
origins-failed = Не удаётся прочитать происхождение строк: { $error }
watch-failed = Не удаётся отслеживать изменения на диске: { $error }
settings-errors = В файле настроек есть ошибки: { $errors }

## Save, cancel and restore questions

prompt-save-unresolved = Сохранить с неразрешёнными конфликтами?
prompt-save-with-conflicts = Сохранить с конфликтами
prompt-keep-editing = Продолжить правку
prompt-discard-detail = «Отбросить» ничего не записывает, и слияние остаётся неразрешённым в git или jj.
prompt-discard = Отбросить
prompt-cannot-write = Не удаётся записать результат
prompt-cannot-record = Репозиторий не записал сохранение
prompt-no-output = У этого окна нет выходного файла.
prompt-quit = Выйти
prompt-try-again = Попробовать снова
prompt-restore-session = Восстановить предыдущий сеанс?
prompt-restore-detail = Прошлый сеанс с этими файлами завершился без разрешения. Его выбор и правки можно вернуть.
prompt-restore = Восстановить
prompt-start-over = Начать заново
prompt-cannot-restore = Не удаётся восстановить сеанс
prompt-save-changes = Сохранить изменения?
prompt-close-choices = Закрыть, не записав выбор?
prompt-close-choices-detail = «Отбросить» закрывает окно и ничего не записывает.
prompt-drop-fixes = Отбросить ваши исправления в файлах?
prompt-drop-fixes-detail = Файлы будут слиты заново поверх других родителей.
prompt-converge-conflicts =
    { $count ->
        [one] Свести с { $count } конфликтом?
        [few] Свести с { $count } конфликтами?
       *[many] Свести с { $count } конфликтами?
    }
prompt-converge-conflicts-detail = Объединённые коммиты сохранят конфликты. Разрешите их позже с помощью triad-merge stack.
prompt-refresh-choices = Перечислить изменения заново?
prompt-refresh-choices-detail = «Обновить» отбрасывает выбор, сделанный после последнего списка.
prompt-cannot-save = Не удаётся сохранить файл
prompt-cannot-open = Не удаётся открыть файл
prompt-ok = ОК
prompt-changed-detail = Перезагрузите файл и потеряйте правки или оставьте их и сохраните поверх позже.
prompt-reload = Перезагрузить
prompt-output-changed-detail = Другая программа изменила его после открытия слияния. «Сохранить и выйти» перезапишет эти изменения.
prompt-keep-mine = Оставить мою
prompt-working-copy-stale = Сохранено, но рабочая копия устарела
prompt-working-copy-stale-detail = jj не смог обновить файлы на диске. Устраните причину, например папку только для чтения, затем обновите рабочую копию.
prompt-index-left-alone = Сохранено, но индекс git оставлен как есть
prompt-index-left-alone-detail = Конфликт изменился вне triad, например через git add или git merge --abort. Выполните git add, чтобы проиндексировать результат.
prompt-cannot-update-working-copy = Не удаётся обновить рабочую копию
prompt-update-working-copy = Обновить рабочую копию
prompt-not-now = Не сейчас
prompt-changed-on-disk = Файл { $name } изменился на диске.
prompt-descendants-changed =
    { $count ->
        [one] Сохранение меняет конфликты { $count } потомка.
       *[many] Сохранение меняет конфликты { $count } потомков.
    }
prompt-unresolved-detail =
    { $count ->
        [one] { $count } конфликт сохраняет маркеры, поэтому слияние остаётся неразрешённым.
        [few] { $count } конфликта сохраняют маркеры, поэтому слияние остаётся неразрешённым.
       *[many] { $count } конфликтов сохраняют маркеры, поэтому слияние остаётся неразрешённым.
    }
prompt-unresolved-detail-git =
    { $count ->
        [one] { $count } конфликт сохраняет маркеры, поэтому слияние остаётся неразрешённым. Затем git mergetool откатит файл; запустите его снова, чтобы восстановить этот сеанс.
        [few] { $count } конфликта сохраняют маркеры, поэтому слияние остаётся неразрешённым. Затем git mergetool откатит файл; запустите его снова, чтобы восстановить этот сеанс.
       *[many] { $count } конфликтов сохраняют маркеры, поэтому слияние остаётся неразрешённым. Затем git mergetool откатит файл; запустите его снова, чтобы восстановить этот сеанс.
    }

## Counts

count-commits =
    { $count ->
        [one] { $count } коммит
        [few] { $count } коммита
       *[many] { $count } коммитов
    }
count-files =
    { $count ->
        [one] { $count } файл
        [few] { $count } файла
       *[many] { $count } файлов
    }
count-versions =
    { $count ->
        [one] { $count } версия
        [few] { $count } версии
       *[many] { $count } версий
    }
count-hunks =
    { $count ->
        [one] { $count } фрагмент
        [few] { $count } фрагмента
       *[many] { $count } фрагментов
    }
changes-kept = Оставлено изменений: { $kept } из { $count }
count-differences =
    { $count ->
        [one] { $count } различие
        [few] { $count } различия
       *[many] { $count } различий
    }
count-conflicts =
    { $count ->
        [one] { $count } конфликт
        [few] { $count } конфликта
       *[many] { $count } конфликтов
    }
count-inherited-conflicts =
    { $count ->
        [one] { $count } унаследованный конфликт
        [few] { $count } унаследованных конфликта
       *[many] { $count } унаследованных конфликтов
    }
count-unchanged-lines =
    { $count ->
        [one] { $count } неизменённая строка
        [few] { $count } неизменённые строки
       *[many] { $count } неизменённых строк
    }
count-duplicated-blocks =
    { $count ->
        [one] { $count } повторённый блок
        [few] { $count } повторённых блока
       *[many] { $count } повторённых блоков
    }

## Conflicted commits (stack window)

no-paths = нет
stack-title = Коммиты с конфликтами
stack-empty = Нет коммитов с конфликтами
refresh = Обновить
stack-preview = Предпросмотр сохранения
preview-running = Предпросмотр сохранения…
working-copy = рабочая копия
no-description = (описание не задано)
commit-tooltip =
    ID изменения: { $change }
    ID коммита: { $commit }
    Дата: { $date }
inherited = (унаследован)
inherited-from = (унаследован от { $origin })
origin-divergent = (разошедшийся)
origin-hidden = (скрытый)
stack-resolved = { $path } разрешён в { $change }
stack-saved-conflicts = { $path } сохранён в { $change } с конфликтами
stack-error = Слияние { $path } в { $change } завершилось ошибкой
stack-inherited = { $path } наследует конфликт от { $origin }: сначала разрешите его там
stack-inherited-hidden = { $path } наследует конфликт от { $origin }
preview-resolves = Сохранение разрешит путь в { $change }
preview-keeps = После сохранения в { $change } останутся конфликты
preview-no-rebase = Ни один потомок не перебазируется

## Status icons

status-added = Добавлен
status-modified = Изменён
status-deleted = Удалён
status-moved = Перемещён
status-copied = Скопирован
status-conflicted = Конфликт

## Changed files (directory window)

dirs-title = Изменённые файлы
dirs-empty = Различающихся файлов нет
dirs-against = { $files } относительно { $rev }
file-added = добавлен
file-deleted = удалён
file-modified = изменён
file-renamed = переименован из { $from }
file-copied = скопирован из { $from }
file-from = из { $from }
file-undecodable = не декодируется
file-binary = двоичный
file-image = изображение
file-special = особый
file-label = { $path } { $change }
file-label-why = { $path } { $change }, { $why }
at-operation = @ на операции { $operation }
no-file = { $name } (нет файла)

## History window

history-title = История «{ $path }»
history-empty = Нет версий
history-compare-current = Сравнить с текущим файлом
version-conflict = (конфликт)
evolog-title = Версии { $change }
interdiff-title = { $change } с { $short }
dirs-since = { $files } с { $short }
interdiff-rebased = { $change } на { $short }, перебазировано
interdiff-version = { $change } на { $short }
evolog-no-difference = Нет отличий от текущей версии
evolog-select-version = Выберите версию, чтобы увидеть правки изменения с тех пор
version-absent = (отсутствует)
version-current = текущая
version-no-changes = (без изменений)
version-conflict-no-changes = (конфликт, без изменений)
version-other = (другое)

## Absorb window

absorb-title = Поглощение
absorb-empty = Нечего поглощать
absorb-done = Готово
absorb-whole-path-refused = Более поздний коммит меняет этот файл: отправьте его в более новый или новый коммит
absorb-undo = Отменить поглощение
absorb-undone = Поглощение отменено
absorb-send-to = Отправить в { $change }
absorb-dot-commit = Фрагмент { $number } уходит в { $change }
absorb-dot-stays = Фрагмент { $number } остаётся в { $source }
absorb-new-commit = Новый коммит { $commit }
absorb-send-to-new = Отправить в новый коммит { $commit }
absorb-dot-new = Фрагмент { $number } идёт в новый коммит { $commit }
absorb-new-description = Описание нового коммита { $commit }
absorb-blocked-change = В новом коммите { $commit } нет изменений
absorb-blocked-description = У нового коммита { $commit } нет описания
absorb-new-note = Перенесено { $changes } в { $commits }
count-new-commits =
    { $count ->
        [one] { $count } новый коммит
        [few] { $count } новых коммита
       *[many] { $count } новых коммитов
    }
absorb-note = Поглощено: { $hunks } в { $commits }
absorb-kept =
    { $count ->
        [one] { $count } фрагмент остаётся в { $source }
        [few] { $count } фрагмента остаются в { $source }
       *[many] { $count } фрагментов остаются в { $source }
    }
absorb-conflict = В { $change } теперь есть конфликт в { $paths }
absorb-conflict-gone = В { $change } больше нет конфликта в { $paths }
absorb-conflict-help = Разрешите с помощью triad-merge stack или отмените поглощение с помощью jj undo
absorb-conflict-short = Новый конфликт в { $changes }: отмените или запустите triad-merge stack
stays-in = Остаётся в { $source }
stays-no-commit = Остаётся в { $source }: ни один коммит не написал все его строки
stays-would-conflict = Остаётся в { $source }: возник бы конфликт в { $change }
stays-whole-path = Остаётся в { $source }: целый файл идёт только туда, куда вы его отправите
working-copy-stale = Рабочая копия устарела: jj workspace update-stale
index-left-alone = Конфликт изменился вне triad: индекс git оставлен как есть
absorb-skipped = Пропущен { $path }: { $reason }

## Split window

count-changes =
    { $count ->
        [one] { $count } изменение
        [few] { $count } изменения
       *[many] { $count } изменений
    }
split-title = Разделить на коммиты
split-write = Готово
split-add = Добавить коммит
split-save = Сохранить коммиты и продолжить
split-send-to = Отправить в коммит { $commit }
split-keep-in = Оставить в { $change }
id-menu = Копировать ID
copy-change-id = Копировать ID изменения
copy-commit-id = Копировать ID коммита
copy-operation-id = Копировать ID операции
split-remove = Удалить коммит
split-remove-title = Удалить коммит { $commit }?
absorb-remove-title = Удалить новый коммит { $commit }?
remove-commit-detail = Изменения, которые вернутся в { $source }: { $hunks }
remove-commit-answer = Удалить
split-under = Под @
split-parallel = Параллельно
split-commit = Коммит { $number }
split-description = Описание коммита { $number }
split-note = Разделено: { $changes } на { $commits }
split-undone = Разделение отменено
split-dot-commit = Изменение { $number } уходит в коммит { $commit }
split-dot-stays = Изменение { $number } остаётся в { $change }
route-dot-divided = Изменение { $number } разделено по строкам
route-count = { $target }: { $changes }
route-count-rest = В { $commits }: { $changes }
count-other-commits =
    { $count ->
        [one] { $count } другой коммит
        [few] { $count } других коммита
       *[many] { $count } других коммитов
    }
split-blocked-change = Коммит { $commit } не содержит изменений
split-blocked-description = У коммита { $commit } нет описания
route-blocked-parallel = У { $source } есть потомки: выберите «{ $under }» вместо «{ $parallel }»

## Converge window
converge-changes =
    { $count ->
        [one] { $count } разошедшееся изменение
        [few] { $count } разошедшихся изменения
       *[many] { $count } разошедшихся изменений
    }
converge-copies =
    { $count ->
        [one] { $count } копия
        [few] { $count } копии
       *[many] { $count } копий
    }
converge-rebases =
    { $count ->
        [one] { $count } потомок перебазируется
        [few] { $count } потомка перебазируются
       *[many] { $count } потомков перебазируются
    }
converge-gains =
    { $count ->
        [one] { $count } получит конфликт
        [few] { $count } получат конфликт
       *[many] { $count } получат конфликт
    }
converge-title = Сведение разошедшихся изменений
converge-write = Готово
converge-write-tip =
    { $count ->
        [one] Сводит { $count } изменение за одну операцию
        [few] Сводит { $count } изменения за одну операцию
       *[many] Сводит { $count } изменений за одну операцию
    }
converge-empty = Нет разошедшихся изменений
converge-parents = Родители
converge-description = Описание
converge-author = Автор
converge-choose-one = Выберите { $a }
converge-choose-two = Выберите { $a } и { $b }
converge-choose-three = Выберите { $a }, { $b } и { $c }
converge-the-parents = родителей
converge-the-description = описание
converge-the-author = автора
converge-descriptions-differ = описания различаются
converge-same-both = одинаково в обеих копиях
converge-same-all = одинаково во всех копиях
converge-copies-heading = Копии
converge-reason = Причина от агента: { $reason }
converge-no-result = Результата пока нет
converge-files =
    { $count ->
        [one] Объединённый коммит: { $count } файл изменён
        [few] Объединённый коммит: { $count } файла изменено
       *[many] Объединённый коммит: { $count } файлов изменено
    }
converge-age-now = только что
converge-age-minutes =
    { $count ->
        [one] { $count } минуту назад
        [few] { $count } минуты назад
       *[many] { $count } минут назад
    }
converge-age-hours =
    { $count ->
        [one] { $count } час назад
        [few] { $count } часа назад
       *[many] { $count } часов назад
    }
converge-age-days =
    { $count ->
        [one] { $count } день назад
        [few] { $count } дня назад
       *[many] { $count } дней назад
    }
converge-use-parents = Взять родителей
converge-use-description = Взять описание
converge-use-author = Взять автора
converge-take-parents = Помещает объединённый коммит поверх родителей { $copy }. Это может изменить файлы.
converge-take-description = Берёт только описание из { $copy }. Файлы не меняются.
converge-take-author = Берёт только автора из { $copy }. Файлы не меняются.
converge-parents-descend = Эта копия — потомок другой копии; её родители не могут быть родителями объединённого коммита
converge-parents-first = Выберите родителей, чтобы увидеть файлы
converge-field = Описание объединённого коммита
converge-field-prompt = Выберите или введите описание
converge-previewing = Предпросмотр слияния…
converge-preview = Предпросмотр: { $effects }
converge-moved = Репозиторий изменился после построения списка: обновите его, чтобы свести
converge-choice-gone = Выбранной копии больше нет: проверьте родительские коммиты и автора
converge-fix =
    { $count ->
        [one] Разрешите { $count } конфликт: нажмите красный файл
        [few] Разрешите { $count } конфликта: нажмите каждый красный файл
       *[many] Разрешите { $count } конфликтов: нажмите каждый красный файл
    }
converge-fixes-gone = Слияние изменилось: исправьте файлы ещё раз
converge-clean = Нет конфликтов, нет потомков для перебазирования
converge-immutable = неизменяемый
converge-not-in-revset = вне revset
converge-no-difference = Объединённый коммит не меняет файлов
converge-merged = Объединённые

## Open dialog

open-title-merge = Открыть слияние
open-title-diff = Открыть сравнение
mode-merge = Слияние
mode-diff = Сравнение
start-merge = Слить
start-diff = Сравнить
slot-base = База
slot-left = Слева
slot-right = Справа
slot-output = Результат
choose-base = Выбрать базовый файл
choose-left = Выбрать левый файл
choose-right = Выбрать правый файл
choose-output = Выбрать выходной файл
missing-slot = Выберите файл для «{ $slot }»

## Menus

menu-settings = Настройки…
menu-save = Сохранить
menu-save-and-exit = Сохранить и выйти
menu-save-copy-as = Сохранить копию как…
menu-cancel = Отмена
menu-edit = Правка
menu-merge = Слияние
menu-go = Переход
menu-view = Вид
menu-undo = Отменить
menu-redo = Повторить
menu-find = Найти…
menu-go-to-line = Перейти к строке…
menu-copy-as-patch = Скопировать как патч
menu-copy-difference-as-patch = Скопировать различие как патч
menu-toggle-left = Переключить левую
menu-toggle-base = Переключить базу
menu-toggle-right = Переключить правую
menu-clear-choice = Сбросить выбор
menu-pick-selected-lines = Выбрать выделенные строки
menu-take-base = Взять базу
menu-take-left = Взять левую
menu-take-right = Взять правую
menu-take-left-then-right = Взять левую, затем правую
menu-take-right-then-left = Взять правую, затем левую
menu-take-sorted-union = Взять отсортированное объединение
menu-take-left-all-unresolved = Взять левую сторону во всех неразрешённых конфликтах
menu-take-right-all-unresolved = Взять правую сторону во всех неразрешённых конфликтах
menu-take-whole-left = Взять весь левый файл
menu-take-whole-right = Взять весь правый файл
menu-executable = Оставить изменение бита исполнения
menu-carry-moved-edit = Перенести правку в перемещённый блок
menu-drop-duplicate = Удалить повтор
menu-next-difference = Следующее различие
menu-previous-difference = Предыдущее различие
menu-next-conflict = Следующий конфликт
menu-previous-conflict = Предыдущий конфликт
menu-go-to-move-end = К другому концу перемещения
menu-go-to-file-list = К списку файлов
menu-base-pane = Панель базы
menu-blame = Авторство
menu-syntax = Подсветка синтаксиса
menu-soft-wrap = Перенос строк
menu-whitespace = Пробельные символы
menu-collapse-unchanged = Свернуть неизменённое
menu-unified = Единый вид
menu-scroll-sync = Синхронная прокрутка результата

## Toolbar

tool-label-difference = Различие
tool-label-conflict = Конфликт
tool-label-left = Слева
tool-label-right = Справа
more = Ещё
more-menu = Другие варианты
more-base = База
more-left-then-right = Слева, затем справа
more-right-then-left = Справа, затем слева
more-none = Ничего
tool-previous-difference = Предыдущее различие
tool-next-difference = Следующее различие
tool-previous-conflict = Предыдущий конфликт
tool-next-conflict = Следующий конфликт
tool-left = Переключить левую в текущей области
tool-base = Переключить базу в текущей области
tool-right = Переключить правую в текущей области
tool-left-then-right = Взять левую, затем правую в текущей области
tool-right-then-left = Взять правую, затем левую в текущей области
tool-clear = Сбросить выбор текущей области
tool-undo = Отменить
tool-redo = Повторить
tool-base-pane = Показать или скрыть панель базы
tool-find = Найти
tool-go-to-line = Перейти к строке результата
tool-syntax = Включить или выключить цвета синтаксиса
tool-soft-wrap = Включить или выключить перенос строк
tool-whitespace = Показать или скрыть пробельные символы
tool-executable = Оставить или отбросить изменение бита исполнения

## Conflict badge and pick targets

pick-label = { $title } в области { $region } из { $regions }
pick-label-part = { $title } в области { $region } из { $regions }, частично
pick-label-unresolved = { $title } в области { $region } из { $regions }, не разрешено
pick-label-inherited = { $title } в области { $region } из { $regions }, не разрешено, унаследовано
inherited-pill = унаследован
line-pick-label = Строка { $line } в { $title }
badge-conflict = Конфликт { $number } из { $count }
badge-sides = { $kept } из { $sides } сторон
badge-all-resolved = все разрешены
badge-resolved-one = Конфликт разрешён
badge-resolved-all = Все { $count } разрешены
badge-unresolved-of = Не разрешено: { $unresolved } из { $count }

## Panes

role-left = Слева
role-right = Справа
role-base = База
role-side = Сторона { $number }
role-base-of = База { $number }
role-result = Результат
role-parent = Родитель
role-change = Изменение
role-selected = Выбранное
selection-markers = Этот файл содержит маркеры конфликта: оставляйте или отбрасывайте каждый конфликт целиком
select-title = Выбрать изменения
select-title-stage = Добавить изменения в индекс
select-title-unstage = Убрать изменения из индекса
select-title-discard = Отбросить изменения
select-title-move = Переместить изменения
select-title-restore = Восстановить изменения
select-note-stage = Оставленные изменения попадут в индекс, а файлы не изменятся
select-note-unstage = Отброшенные изменения уйдут из индекса, а файлы не изменятся
select-note-discard = Отброшенные изменения будут удалены из файлов, и git не сохранит их копии
select-note-move = Оставленные изменения перейдут из { $source } в { $destination }, остальные останутся в { $source }
select-note-restore = Отброшенные изменения будут удалены из { $source }
side-index = Индекс
side-working-tree = Рабочее дерево
left-out-conflict = { $path } пропущен: в файле конфликт, его разрешает triad-merge resolve
left-out-submodule = { $path } пропущен: это подмодуль или другой репозиторий
left-out-large = { $path } пропущен: файл больше max-file-size-mib
left-out-link = { $path } пропущен: это символическая ссылка, а core.symlinks отключён
left-out-special = { $path } пропущен: это не обычный файл
files-list = Изменённые файлы
keep-all-files = Оставить все файлы
keep-file = Оставить { $path }
file-kept = оставлено
file-kept-part = оставлено частично
file-dropped = отброшено
executable = исполняемый
not-executable = не исполняемый
whole-absent = Нет файла
whole-text = Текст, { $encoding }
whole-empty = Пустой файл
whole-binary = Двоичный файл
whole-large = Файл сверх ограничения размера
whole-link = Ссылка на { $target }
image-unknown = Это не изображение, которое может показать это окно
image-unreadable = Не удаётся прочитать это изображение: { $reason }
image-too-large = { $width } × { $height } пикселей: больше предела в { $max } пикселей на сторону
whole-bytes =
    { $count ->
        [one] { $count } байт
        [few] { $count } байта
        [many] { $count } байт
       *[other] { $count } байта
    }
cell-line = { $title }, строка { $line }: { $text }
cell-no-line = { $title }, нет строки
cell-no-line-deleted = { $title }, нет строки: { $deleted }
placeholder-nothing =
    { $count ->
        [one] Ничего не выбрано (отброшена { $count } строка)
        [few] Ничего не выбрано (отброшено { $count } строки)
       *[many] Ничего не выбрано (отброшено { $count } строк)
    }
placeholder-deleted =
    { $count ->
        [one] Удалена { $count } строка ({ $roles })
        [few] Удалено { $count } строки ({ $roles })
       *[many] Удалено { $count } строк ({ $roles })
    }
lines-deleted =
    { $count ->
        [one] Удалена { $count } строка
        [few] Удалено { $count } строки
       *[many] Удалено { $count } строк
    }
collapse-side = Свернуть { $title }
expand-side = Развернуть { $title }
previous-match = Предыдущее совпадение в «{ $title }»
next-match = Следующее совпадение в «{ $title }»
match-count = { $number } из { $count }
go-to-line-prompt = Перейти к строке (1–{ $last }):
go-to-line-current = Текущая строка { $line } из { $last }
go-to-line-target = Перейти к строке { $line }
temporary-copy-banner = Временные копии от { $tool } только для чтения: чтобы редактировать рабочую копию, запустите triad-merge diff PATH
snapshot-failed-banner = Сохранено, но jj не записал сохранение: { $error }
conflict-markers-file = Этот файл содержит маркеры конфликта: «Разрешить» открывает его стороны в окне слияния
conflict-markers-side = { $title } содержит конфликт, показанный здесь с маркерами
resolve-conflict = Разрешить
show-merge = Показать как слияние
show-diff = Показать как diff
resolve-here = В { $path } есть конфликт, поэтому файл открыт здесь для разрешения
stored-merge = Только для чтения: конфликт в { $title }
resolved-merge = Только для чтения: конфликт в { $conflicted } так, как его разрешила версия { $resolved }
resolved-merge-unmatched = Только для чтения: конфликт в { $conflicted } так, как его разрешила версия { $resolved }, кроме конфликтов с изменёнными соседними строками
read-failed-banner = Не удалось перезагрузить { $name }, поэтому панель сохраняет свой текст: { $error }
output-changed-banner = { $name } изменён на диске: «Сохранить и выйти» перезапишет его
copy-to-right = Скопировать это различие вправо
copy-to-left = Скопировать это различие влево
initial-base = Б
initial-left = Л
initial-right = П
moved-to-base = Перемещённый блок: перейти к другому концу, строка { $line } базы
moved-to-left = Перемещённый блок: перейти к другому концу, строка { $line } слева
moved-to-right = Перемещённый блок: перейти к другому концу, строка { $line } справа
diff-pane-left = Слева: { $name }
diff-pane-right = Справа: { $name }
diff-pane-unified = Единый вид: { $left } против { $right }

## Status bar

repo-vcs = репозиторий { $vcs }
repo-none = без репо
mode = слияние { $vcs }
mode-word = слияние { $vcs } по словам
encoding-utf8-bom = UTF-8 с BOM
encoding-utf16le-bom = UTF-16 LE с BOM
encoding-utf16be-bom = UTF-16 BE с BOM
encoding-utf8-as-windows-1252 = UTF-8, прочитанный как Windows-1252
inputs-differ = { $encoding } (входы различаются)
word-merged = Слито по словам: { $count }
unresolved = Не разрешено: { $count }
mixed-endings = смешанные концы строк
lookalike-character = { $code } { $name }, не ASCII { $ascii }
journal-off-shared = без журнала: это слияние открыто в другом окне
journal-off-unlocked = без журнала: его не удаётся заблокировать
journal-off-kept = без журнала: журнал прежнего сеанса сохранён для восстановления
journal-off-full = без журнала: он превысил { $mib } МиБ
compare-whitespace = пробельные символы значимы
compare-line-endings = концы строк игнорируются
compare-trailing = пробельные символы в конце строк игнорируются
compare-amount = количество пробельных символов игнорируется
compare-all = все пробельные символы игнорируются
case-ignored = регистр игнорируется
patterns-ignored = шаблоны игнорируются
blank-lines-ignored = пустые строки игнорируются
diverge-whitespace-jj = пробельные символы сравниваются иначе, чем в jj
diverge-case = регистр игнорируется, в отличие от { $vcs }
diverge-patterns = шаблоны игнорируются, в отличие от { $vcs }
diverge-same-change-git = одинаковые изменения сохранены, в отличие от git
diverge-word-git = слова слиты, в отличие от git
diverge-deep = конфликты разделены внутри, в отличие от { $vcs }
diverge-syntax = границы синтаксиса соблюдены, в отличие от { $vcs }
copy-saved =
    { $count ->
        [0] Копия сохранена, всё разрешено
        [one] Копия сохранена с { $count } конфликтом
       *[many] Копия сохранена с { $count } конфликтами
    }
saved-selection = Сохранено
copy-saved-selection = Копия сохранена
saved =
    { $count ->
        [0] Сохранено, всё разрешено
        [one] Сохранено с { $count } конфликтом
       *[many] Сохранено с { $count } конфликтами
    }

## Result pane's right-click menu

choice-none = Ничего
choice-base = База
choice-left = Слева
choice-right = Справа
choice-left-then-right = Слева + справа
choice-right-then-left = Справа + слева
action-sorted-union = Отсортированное объединение
suggested = Предложение: { $action }
suggested-carry = Предложение: перенести правку «{ $from }» в строку { $line }
suggested-drop = Предложение: удалить повтор строки { $line }
edit-cut = Вырезать
edit-copy = Копировать
edit-paste = Вставить
edit-select-all = Выбрать всё

## Error details

err-cannot-read = не удаётся прочитать { $path }: { $detail }
err-cannot-read-plain = не удаётся прочитать { $path }
err-cannot-write = не удаётся записать { $path }: { $detail }
err-cannot-save = не удаётся сохранить { $path }: { $detail }
err-cannot-find = не удаётся найти { $path }: { $detail }
err-in = { $path }: { $detail }
err-at-rev = { $path } в { $rev }: { $detail }
err-not-recorded = { $path } записан, но репозиторий не зафиксировал сохранение: { $detail }
err-save-writing = идёт запись слияния
err-no-output = у слияния нет вывода для записи
err-save-running = идёт сохранение
err-session-ended = слияние завершено
err-read-only = слияние доступно только для чтения
err-encode = { $encoding } не может содержать { $character } (U+{ $code }) в строке { $line }
err-binary = двоичный файл: байт NUL в первых { $bytes } байтах
err-invalid-utf8 = недопустимый UTF-8 в байте { $offset }
err-invalid-utf16 = непарный суррогат UTF-16 в байте { $offset }
err-odd-utf16 = файл UTF-16 с нечётным числом байтов
err-too-many-lines = число строк в тексте: { $lines }, сверх предела { $limit } (max-file-size-mib)
err-not-a-repository = { $path } не находится в репозитории git или jj
err-not-utf8-path = { $path } — не путь UTF-8
err-no-working-copy = у { $path } нет рабочей копии
err-outside-repository = { $path } находится вне репозитория
-run-update-stale = выполните jj workspace update-stale и повторите
err-stale-file = { $path } на диске не совпадает с @; { -run-update-stale }
err-stale-workspace = рабочая копия в { $path } устарела; { -run-update-stale }
err-unknown-revision = неизвестная ревизия { $rev }
err-ambiguous-revision = ревизия { $rev } неоднозначна
err-shallow-history = в неполном клоне нет истории до коммита { $commit }, чтобы найти последнее изменение { $path }; выполните git fetch --unshallow и повторите
err-conflicted-at = в { $path } есть конфликты в { $rev }
err-no-index = у { $name } нет индекса
err-immutable = коммит { $rev } неизменяем
err-not-conflicted-at = в { $path } нет конфликтов в { $rev }
err-bad-config = у { $key } неизвестное значение { $value }
err-backend = { $context }: { $detail }
err-not-a-file-conflict = { $path } — не конфликт файлов
err-not-in-solution = { $path } — не файл в объединённом коммите
err-crossed-changes = копия { $change } происходит от другого расходящегося изменения, и наоборот; сведите одно отдельно с помощью -r 'change_id(CHANGE)'
err-unknown-operation = нет операции { $op }: { $reason }
err-no-working-copy-at = у рабочей области нет @ в операции { $op }
err-not-a-destination = { $rev } — не изменяемый предок @ в --into
err-whole-path-changed = изменение { $change } даст конфликт в { $commit }, который позже меняет его путь
err-lines-into-existing = изменение { $change }: фрагмент с выбранными строками может только остаться или пойти в новый коммит
err-not-a-hunk = изменение { $change } — не фрагмент; строки есть только у фрагмента
err-no-line = в изменении { $change } нет { $side ->
        [removed] удалённой
       *[added] добавленной
    } строки { $line }
err-no-lines = изменение { $change }: диапазон { $side ->
        [removed] удалённых
       *[added] добавленных
    } строк пуст
err-no-change = нет изменения { $change }; всего изменений: { $count }
err-no-commit = нет коммита { $commit }; всего коммитов: { $count }
err-empty-commit = коммит { $commit } не получает ни одного изменения
err-parallel-with-children = у { $commit } есть потомки; --parallel делит только коммит без потомков
err-hidden-source = { $rev } указывает на скрытый коммит: более поздняя операция переписала или отбросила его
err-several-divergent = расходящихся изменений: { $count }; укажите одно через -r 'change_id(CHANGE)': { $changes }
err-not-a-copy = { $copy } не указывает на одну копию изменения { $change }
err-copy-descends = { $copy } — потомок другой копии; его родительские коммиты не могут быть родительскими для решения
err-dragged-path = { $path } тоже изменится: переносите файл и заменяющий его каталог вместе
err-repository-moved = репозиторий изменился после операции { $op }; получите список фрагментов заново
err-divergences-moved = репозиторий изменился после операции { $op }; получите список разошедшихся изменений заново
err-not-listing-token = { $token } не является токеном списка; получите список изменений заново
err-listing-changed = изменения отличаются от списка { $token }; получите список изменений заново
err-git-in-progress = git { $command } не завершён; сначала завершите или прервите его
err-index-conflicted = индекс содержит конфликты; сначала разрешите их
err-working-copy-moved = рабочая копия изменилась после списка { $id }; получите список изменений заново
err-cannot-sign = commit.gpgsign включён, а triad не умеет подписывать коммиты
err-git-no-identity = user.name и user.email не заданы; git нужны они для коммитов
err-git-staged-only = { $path } имеет проиндексированное изменение, которого нет на диске; сначала проиндексируйте файл или уберите его из индекса
err-git-head-not-restored = HEAD перемещён на коммит { $commit }, но индекс не записан: { $index }; вернуть HEAD не удалось: { $restore }
err-sparse-index = triad не может прочитать разреженный индекс; выполните git sparse-checkout reapply --no-sparse-index
-see-op-log = см. jj op log
err-changed-since-absorb = репозиторий изменился после поглощения, поэтому оно не отменено; { -see-op-log }
err-changed-since-split = репозиторий изменился после разделения, поэтому оно не отменено; { -see-op-log }
err-changed-since-preview = репозиторий изменился после предпросмотра на операции { $op }; { -nothing-written }
err-changed-during-write = репозиторий изменился во время записи; { -nothing-written }; попробуйте ещё раз
err-same-file = не удаётся сохранить { $path }: обе стороны — этот файл, с разными правками
err-edited-while-stale = в рабочей копии есть правки, сделанные, пока она была устаревшей; выполните jj workspace update-stale, чтобы записать их
-nothing-written = ничего не записано
err-conflict-changed = { $path } в { $change } изменился после чтения triad; { -nothing-written }
err-sides-changed = { $path }: jj прочитал конфликт с числом сторон { $after } вместо { $before }
err-jj-config-load = не удаётся прочитать конфигурацию jj { $path }: { $detail }
err-jj-config-id = { $path }: не идентификатор конфигурации jj
err-jj-config-value = { $key } в конфигурации jj: { $detail }
err-jj-config-value-in = { $path }: { $key } в конфигурации jj: { $detail }
err-jj-config-get = чтение значения конфигурации jj
err-jj-config-set = установка значения конфигурации jj
err-jj-config-find = поиск конфигурации jj репозитория или рабочей области
err-auto-track = `snapshot.auto-track = { $text }` — не набор файлов (fileset)
err-git-ignores = чтение файлов игнорирования git
err-jj-workspace = загрузка рабочей области jj
err-needs-jj = { $command } требует репозиторий jj
err-commit-changes-moved = изменения коммита теперь другие; ничего не записано
err-same-commit = источник и назначение — один и тот же коммит
err-never-changed = ни один коммит до рабочей копии не менял { $path }
err-parallel-changes = несколько параллельных коммитов последними изменили { $path }: { $changes }. Укажите родителя одного из них через --rev: { $example }
err-not-conflicted = в { $path } нет конфликтов
err-still-conflicted = в { $path } в более поздней версии всё ещё есть конфликты
err-no-resolved-file = { $path } в более поздней версии не является файлом
err-term-binary = { $path } — двоичный файл, поэтому triad не может его слить
err-term-not-text = { $path }: { $term } — не текст: { $detail }
err-term-not-a-file = { $path }: { $term } — { $kind }; разрешать можно только текстовые конфликты
err-kind-symlink = символическая ссылка
err-kind-submodule = подмодуль
err-kind-directory = каталог
err-deleted-everywhere = { $path } удалён на всех сторонах; сливать нечего
err-empty-or-deleted = { $path } пуст на одной стороне и удалён на другой; оставьте или удалите его вручную
err-conflict-moved = конфликт изменился вне triad; файл оставлен как есть
err-unstored-file = файл содержит изменения, которых нет в репозитории; чтобы отбросить их, удалите файл вручную
err-resolved-in-tree = в { $path } не осталось маркеров конфликта в рабочем дереве; отметьте его как разрешённый или верните маркеры, чтобы слить заново
err-tree-not-text = { $path }: файл в рабочем дереве — не текст ({ $detail }); верните маркеры конфликта или разрешите вручную
err-not-a-directory = { $path } — не каталог
err-mixed = diff принимает два файла или два каталога: { $dir } — каталог, { $other } — нет
err-overlap = нельзя оставить и { $file }, и { $below }: { $file } был бы файлом и каталогом
err-index-changed = { $path } изменился в индексе git после чтения triad; { -nothing-written }
err-head-changed = { $path } изменился в HEAD git после чтения triad; { -nothing-written }
err-file-changed = { $path } изменился на диске после чтения triad; { -nothing-written }
err-changed-in-save = { $path } изменился на диске во время сохранения и не записан; файлы перед ним записаны
err-behind-link = { $path } находится за символической ссылкой { $link }
err-needs-git = { $command } требует репозиторий git; в репозитории jj используйте { $instead }
-resolve-with-jj = разрешайте через `jj resolve`
err-git-in-jj = { $path } — репозиторий jj, где triad сливает только по семантике jj; { -resolve-with-jj }
err-git-in-jj-resolve = { $path } — каталог разрешения jj, где triad сливает только по семантике jj; { -resolve-with-jj }
err-no-markers = нет маркеров конфликта
err-unclosed = строка { $line }: конфликт не закрыт
err-nested = строка { $line }: конфликт начинается внутри другого
err-out-of-order = строка { $line }: маркер стоит не по порядку
err-no-separator = строка { $line }: конфликт заканчивается до своего =======
err-bad-diff-line = строка { $line }: строка diff начинается не с ' ', '-' и не с '+'
err-marker-shape = строка { $line }: конфликту нужны хотя бы две стороны и на одну базу меньше; сторон: { $sides }, баз: { $bases }
err-mixed-arity = строка { $line }: конфликт с числом сторон { $found } после конфликтов с числом { $expected }
err-too-many-sides = строка { $line }: конфликт с числом сторон { $sides }; читается не более { $max }
err-shape = слиянию нужны хотя бы две стороны и на одну базу меньше, чем сторон; сторон: { $sides }, баз: { $bases }
err-journal-header = в журнале нет целой строки заголовка
err-journal-line = строку { $index } журнала не удаётся разобрать: { $detail }
err-journal-version = журнал в формате { $found }, а не { $expected }
err-journal-inputs = журнал записан для других входных файлов
err-journal-alignment = журнал записан для другого выравнивания этих входных файлов, например другой версией triad
err-journal-command = команда { $index } журнала не применяется: { $detail }
err-cannot-open-window = не удаётся открыть окно: { $detail }
err-io-not-found = нет такого файла или каталога
err-io-permission = доступ запрещён
err-io-exists = файл уже существует
err-io-is-directory = это каталог
err-io-not-directory = это не каталог
err-io-full = на устройстве нет места
err-io-read-only = файловая система только для чтения

## gpui-component's text

component-replace = Заменить
component-replace-all = Заменить все
component-clear = Очистить

err-content-limit = файл содержит { $actual } байт или больше, сверх предела { $mib } МиБ (max-file-size-mib)
err-marker-limit = маркеры конфликта шириной { $width } символов заняли бы { $actual } байт, сверх предела { $mib } МиБ (max-file-size-mib)
