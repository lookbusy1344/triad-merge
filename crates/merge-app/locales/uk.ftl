# The windows' text in Ukrainian. `en.ftl` is the reference: it says how counts and names
# work. Ukrainian counts take three forms: `[one]` (1, 21, 31…), `[few]` (2–4, 22–24…) and
# `[many]` (0, 5–20, 25–30…). `[many]` is the default.

## About window

about-title = Про програму triad
about-description = Тристороннє злиття і двостороннє порівняння
about-vcs-support = Створено для Jujutsu, з повною підтримкою Git
about-version = Версія { $version }
about-build-commit = Коміт { $commit }
about-build-commit-change = Коміт { $commit }, зміна { $change }

## Window parts

result-title = Результат
merge-toolbar = Інструменти злиття
diff-toolbar = Інструменти порівняння
input-lines = Вхідні рядки
go-to-line-field = Номер рядка
no-matches = Немає збігів
close = Закрити
copy-message = Копіювати повідомлення
file-dialog-failed = Не вдається показати вікно вибору файлу: { $error }
input-search-failed = Не вдається виконати пошук: { $error }
origins-failed = Не вдається прочитати походження рядків: { $error }
watch-failed = Не вдається відстежувати зміни на диску: { $error }
settings-errors = У файлі налаштувань є помилки: { $errors }

## Save, cancel and restore questions

prompt-save-unresolved = Зберегти з нерозв’язаними конфліктами?
prompt-save-with-conflicts = Зберегти з конфліктами
prompt-keep-editing = Редагувати далі
prompt-discard-detail = «Відкинути» нічого не записує, і злиття лишається нерозв’язаним у git або jj.
prompt-discard = Відкинути
prompt-cannot-write = Не вдається записати результат
prompt-cannot-record = Репозиторій не записав збереження
prompt-no-output = У цього вікна немає вихідного файлу.
prompt-quit = Вийти
prompt-try-again = Спробувати ще раз
prompt-restore-session = Відновити попередній сеанс?
prompt-restore-detail = Попередній сеанс із цими файлами завершився без розв’язання. Його вибір і правки можна повернути.
prompt-restore = Відновити
prompt-start-over = Почати заново
prompt-cannot-restore = Не вдається відновити сеанс
prompt-save-changes = Зберегти зміни?
prompt-close-choices = Закрити, не записавши вибір?
prompt-close-choices-detail = «Відкинути» закриває вікно й нічого не записує.
prompt-drop-fixes = Відкинути ваші виправлення у файлах?
prompt-drop-fixes-detail = Файли буде злито знову поверх інших батьків.
prompt-converge-conflicts =
    { $count ->
        [one] Звести з { $count } конфліктом?
        [few] Звести з { $count } конфліктами?
       *[many] Звести з { $count } конфліктами?
    }
prompt-converge-conflicts-detail = Об’єднані коміти збережуть конфлікти. Розв’яжіть їх пізніше за допомогою triad-merge stack.
prompt-refresh-choices = Перелічити зміни знову?
prompt-refresh-choices-detail = «Оновити» відкидає вибір, зроблений після останнього списку.
prompt-cannot-save = Не вдається зберегти файл
prompt-cannot-open = Не вдається відкрити файл
prompt-ok = Гаразд
prompt-changed-detail = Перезавантажте файл і втратьте правки або залиште їх і збережіть поверх пізніше.
prompt-reload = Перезавантажити
prompt-output-changed-detail = Інша програма змінила його після відкриття злиття. «Зберегти і вийти» перезапише ці зміни.
prompt-keep-mine = Залишити мою
prompt-working-copy-stale = Збережено, але робоча копія застаріла
prompt-working-copy-stale-detail = jj не зміг оновити файли на диску. Усуньте причину, наприклад теку лише для читання, потім оновіть робочу копію.
prompt-index-left-alone = Збережено, але індекс git залишено як є
prompt-index-left-alone-detail = Конфлікт змінився поза triad, наприклад через git add або git merge --abort. Виконайте git add, щоб проіндексувати результат.
prompt-cannot-update-working-copy = Не вдається оновити робочу копію
prompt-update-working-copy = Оновити робочу копію
prompt-not-now = Не зараз
prompt-changed-on-disk = Файл { $name } змінився на диску.
prompt-descendants-changed =
    { $count ->
        [one] Збереження змінює конфлікти { $count } нащадка.
       *[many] Збереження змінює конфлікти { $count } нащадків.
    }
prompt-unresolved-detail =
    { $count ->
        [one] { $count } конфлікт зберігає маркери, тож злиття лишається нерозв’язаним.
        [few] { $count } конфлікти зберігають маркери, тож злиття лишається нерозв’язаним.
       *[many] { $count } конфліктів зберігають маркери, тож злиття лишається нерозв’язаним.
    }
prompt-unresolved-detail-git =
    { $count ->
        [one] { $count } конфлікт зберігає маркери, тож злиття лишається нерозв’язаним. Потім git mergetool відкотить файл; запустіть його знову, щоб відновити цей сеанс.
        [few] { $count } конфлікти зберігають маркери, тож злиття лишається нерозв’язаним. Потім git mergetool відкотить файл; запустіть його знову, щоб відновити цей сеанс.
       *[many] { $count } конфліктів зберігають маркери, тож злиття лишається нерозв’язаним. Потім git mergetool відкотить файл; запустіть його знову, щоб відновити цей сеанс.
    }

## Counts

count-commits =
    { $count ->
        [one] { $count } коміт
        [few] { $count } коміти
       *[many] { $count } комітів
    }
count-files =
    { $count ->
        [one] { $count } файл
        [few] { $count } файли
       *[many] { $count } файлів
    }
count-versions =
    { $count ->
        [one] { $count } версія
        [few] { $count } версії
       *[many] { $count } версій
    }
count-hunks =
    { $count ->
        [one] { $count } фрагмент
        [few] { $count } фрагменти
       *[many] { $count } фрагментів
    }
changes-kept = Збережено змін: { $kept } з { $count }
count-differences =
    { $count ->
        [one] { $count } відмінність
        [few] { $count } відмінності
       *[many] { $count } відмінностей
    }
count-conflicts =
    { $count ->
        [one] { $count } конфлікт
        [few] { $count } конфлікти
       *[many] { $count } конфліктів
    }
count-inherited-conflicts =
    { $count ->
        [one] { $count } успадкований конфлікт
        [few] { $count } успадковані конфлікти
       *[many] { $count } успадкованих конфліктів
    }
count-unchanged-lines =
    { $count ->
        [one] { $count } незмінений рядок
        [few] { $count } незмінені рядки
       *[many] { $count } незмінених рядків
    }
count-duplicated-blocks =
    { $count ->
        [one] { $count } повторений блок
        [few] { $count } повторені блоки
       *[many] { $count } повторених блоків
    }

## Conflicted commits (stack window)

no-paths = немає
stack-title = Коміти з конфліктами
stack-empty = Немає комітів з конфліктами
refresh = Оновити
stack-preview = Попередній перегляд збереження
preview-running = Попередній перегляд збереження…
working-copy = робоча копія
no-description = (опис не задано)
commit-tooltip =
    ID зміни: { $change }
    ID коміту: { $commit }
    Дата: { $date }
inherited = (успадкований)
inherited-from = (успадкований від { $origin })
origin-divergent = (розбіжний)
origin-hidden = (прихований)
stack-resolved = { $path } розв’язано в { $change }
stack-saved-conflicts = { $path } збережено в { $change } з конфліктами
stack-error = Злиття { $path } у { $change } завершилося помилкою
stack-inherited = { $path } успадковує конфлікт від { $origin }: спершу розвʼяжіть його там
stack-inherited-hidden = { $path } успадковує конфлікт від { $origin }
preview-resolves = Збереження розв’яже шлях у { $change }
preview-keeps = Після збереження в { $change } лишаться конфлікти
preview-no-rebase = Жоден нащадок не перебазовується

## Status icons

status-added = Додано
status-modified = Змінено
status-deleted = Видалено
status-moved = Переміщено
status-copied = Скопійовано
status-conflicted = Конфлікт

## Changed files (directory window)

dirs-title = Змінені файли
dirs-empty = Файлів, що відрізняються, немає
dirs-against = { $files } відносно { $rev }
file-added = додано
file-deleted = видалено
file-modified = змінено
file-renamed = перейменовано з { $from }
file-copied = скопійовано з { $from }
file-from = з { $from }
file-undecodable = не декодується
file-binary = двійковий
file-image = зображення
file-special = особливий
file-label = { $path } { $change }
file-label-why = { $path } { $change }, { $why }
at-operation = @ на операції { $operation }
no-file = { $name } (немає файлу)

## History window

history-title = Історія «{ $path }»
history-empty = Немає версій
history-compare-current = Порівняти з поточним файлом
version-conflict = (конфлікт)
evolog-title = Версії { $change }
interdiff-title = { $change } з { $short }
dirs-since = { $files } з { $short }
interdiff-rebased = { $change } на { $short }, перебазовано
interdiff-version = { $change } на { $short }
evolog-no-difference = Немає відмінностей від поточної версії
evolog-select-version = Виберіть версію, щоб побачити правки зміни відтоді
version-absent = (відсутній)
version-current = поточна
version-no-changes = (без змін)
version-conflict-no-changes = (конфлікт, без змін)
version-other = (інше)

## Absorb window

absorb-title = Поглинання
absorb-empty = Нічого поглинати
absorb-done = Готово
absorb-whole-path-refused = Пізніший коміт змінює цей файл: надішліть його в новіший або новий коміт
absorb-undo = Скасувати поглинання
absorb-undone = Поглинання скасовано
absorb-send-to = Надіслати в { $change }
absorb-dot-commit = Фрагмент { $number } іде в { $change }
absorb-dot-stays = Фрагмент { $number } лишається в { $source }
absorb-new-commit = Новий коміт { $commit }
absorb-send-to-new = Надіслати в новий коміт { $commit }
absorb-dot-new = Фрагмент { $number } іде в новий коміт { $commit }
absorb-new-description = Опис нового коміту { $commit }
absorb-blocked-change = У новому коміті { $commit } немає змін
absorb-blocked-description = У нового коміту { $commit } немає опису
absorb-new-note = Перенесено { $changes } у { $commits }
count-new-commits =
    { $count ->
        [one] { $count } новий коміт
        [few] { $count } нові коміти
       *[many] { $count } нових комітів
    }
absorb-note = Поглинуто: { $hunks } у { $commits }
absorb-kept =
    { $count ->
        [one] { $count } фрагмент залишається в { $source }
        [few] { $count } фрагменти залишаються в { $source }
       *[many] { $count } фрагментів залишається в { $source }
    }
absorb-conflict = { $change } тепер має конфлікт у { $paths }
absorb-conflict-gone = { $change } більше не має конфлікту в { $paths }
absorb-conflict-help = Розв’яжіть за допомогою triad-merge stack або скасуйте поглинання за допомогою jj undo
absorb-conflict-short = Новий конфлікт у { $changes }: скасуйте або запустіть triad-merge stack
stays-in = Лишається в { $source }
stays-no-commit = Лишається в { $source }: жоден окремий коміт не написав усі його рядки
stays-would-conflict = Лишається в { $source }: виник би конфлікт у { $change }
stays-whole-path = Лишається в { $source }: цілий файл іде лише туди, куди ви його надішлете
working-copy-stale = Робоча копія застаріла: jj workspace update-stale
index-left-alone = Конфлікт змінився поза triad: індекс git залишено як є
absorb-skipped = Пропущено { $path }: { $reason }

## Split window

count-changes =
    { $count ->
        [one] { $count } зміна
        [few] { $count } зміни
       *[many] { $count } змін
    }
split-title = Розділити на коміти
split-write = Готово
split-add = Додати коміт
split-save = Зберегти коміти й продовжити
split-send-to = Надіслати в коміт { $commit }
split-keep-in = Залишити в { $change }
id-menu = Копіювати ID
copy-change-id = Копіювати ID зміни
copy-commit-id = Копіювати ID коміту
copy-operation-id = Копіювати ID операції
split-remove = Видалити коміт
split-remove-title = Видалити коміт { $commit }?
absorb-remove-title = Видалити новий коміт { $commit }?
remove-commit-detail = Зміни, які повернуться до { $source }: { $hunks }
remove-commit-answer = Видалити
split-under = Під @
split-parallel = Паралельно
split-commit = Коміт { $number }
split-description = Опис коміту { $number }
split-note = Розділено: { $changes } на { $commits }
split-undone = Розділення скасовано
split-dot-commit = Зміна { $number } іде в коміт { $commit }
split-dot-stays = Зміна { $number } лишається в { $change }
route-dot-divided = Зміну { $number } поділено за рядками
route-count = { $target }: { $changes }
route-count-rest = До { $commits }: { $changes }
count-other-commits =
    { $count ->
        [one] { $count } іншого коміту
       *[other] { $count } інших комітів
    }
split-blocked-change = Коміт { $commit } не має змін
split-blocked-description = Коміт { $commit } не має опису
route-blocked-parallel = { $source } має нащадків: виберіть «{ $under }» замість «{ $parallel }»

## Converge window
converge-changes =
    { $count ->
        [one] { $count } розбіжна зміна
        [few] { $count } розбіжні зміни
       *[many] { $count } розбіжних змін
    }
converge-copies =
    { $count ->
        [one] { $count } копія
        [few] { $count } копії
       *[many] { $count } копій
    }
converge-rebases =
    { $count ->
        [one] { $count } нащадок перебазується
        [few] { $count } нащадки перебазуються
       *[many] { $count } нащадків перебазуються
    }
converge-gains =
    { $count ->
        [one] { $count } отримає конфлікт
        [few] { $count } отримають конфлікт
       *[many] { $count } отримають конфлікт
    }
converge-title = Зведення розбіжних змін
converge-write = Готово
converge-write-tip =
    { $count ->
        [one] Зводить { $count } зміну за одну операцію
        [few] Зводить { $count } зміни за одну операцію
       *[many] Зводить { $count } змін за одну операцію
    }
converge-empty = Немає розбіжних змін
converge-parents = Батьки
converge-description = Опис
converge-author = Автор
converge-choose-one = Виберіть { $a }
converge-choose-two = Виберіть { $a } та { $b }
converge-choose-three = Виберіть { $a }, { $b } та { $c }
converge-the-parents = батьків
converge-the-description = опис
converge-the-author = автора
converge-descriptions-differ = описи відрізняються
converge-same-both = однаково в обох копіях
converge-same-all = однаково в усіх копіях
converge-copies-heading = Копії
converge-reason = Причина від агента: { $reason }
converge-no-result = Результату ще немає
converge-files =
    { $count ->
        [one] Об’єднаний коміт: { $count } файл змінено
        [few] Об’єднаний коміт: { $count } файли змінено
       *[many] Об’єднаний коміт: { $count } файлів змінено
    }
converge-age-now = щойно
converge-age-minutes =
    { $count ->
        [one] { $count } хвилину тому
        [few] { $count } хвилини тому
       *[many] { $count } хвилин тому
    }
converge-age-hours =
    { $count ->
        [one] { $count } годину тому
        [few] { $count } години тому
       *[many] { $count } годин тому
    }
converge-age-days =
    { $count ->
        [one] { $count } день тому
        [few] { $count } дні тому
       *[many] { $count } днів тому
    }
converge-use-parents = Взяти батьків
converge-use-description = Взяти опис
converge-use-author = Взяти автора
converge-take-parents = Розміщує об’єднаний коміт поверх батьків { $copy }. Це може змінити файли.
converge-take-description = Бере лише опис із { $copy }. Файли не змінюються.
converge-take-author = Бере лише автора з { $copy }. Файли не змінюються.
converge-parents-descend = Ця копія — нащадок іншої копії; її батьки не можуть бути батьками об’єднаного коміту
converge-parents-first = Виберіть батьків, щоб побачити файли
converge-field = Опис об’єднаного коміту
converge-field-prompt = Виберіть або введіть опис
converge-previewing = Попередній перегляд злиття…
converge-preview = Попередній перегляд: { $effects }
converge-moved = Репозиторій змінився після побудови списку: оновіть його, щоб звести
converge-choice-gone = Вибраної копії вже немає: перевірте батьківські коміти й автора
converge-fix =
    { $count ->
        [one] Розв’яжіть { $count } конфлікт: натисніть червоний файл
        [few] Розв’яжіть { $count } конфлікти: натисніть кожен червоний файл
       *[many] Розв’яжіть { $count } конфліктів: натисніть кожен червоний файл
    }
converge-fixes-gone = Злиття змінилося: виправте файли ще раз
converge-clean = Немає конфліктів, немає нащадків для перебазування
converge-immutable = незмінний
converge-not-in-revset = поза revset
converge-no-difference = Об’єднаний коміт не змінює файлів
converge-merged = Об’єднані

## Open dialog

open-title-merge = Відкрити злиття
open-title-diff = Відкрити порівняння
mode-merge = Злиття
mode-diff = Порівняння
start-merge = Злити
start-diff = Порівняти
slot-base = База
slot-left = Ліворуч
slot-right = Праворуч
slot-output = Результат
choose-base = Вибрати базовий файл
choose-left = Вибрати лівий файл
choose-right = Вибрати правий файл
choose-output = Вибрати вихідний файл
missing-slot = Виберіть файл для «{ $slot }»

## Menus

menu-settings = Налаштування…
menu-save = Зберегти
menu-save-and-exit = Зберегти і вийти
menu-save-copy-as = Зберегти копію як…
menu-cancel = Скасувати
menu-edit = Редагування
menu-merge = Злиття
menu-go = Перехід
menu-view = Вигляд
menu-undo = Скасувати дію
menu-redo = Повторити
menu-find = Знайти…
menu-go-to-line = Перейти до рядка…
menu-copy-as-patch = Скопіювати як патч
menu-copy-difference-as-patch = Скопіювати відмінність як патч
menu-toggle-left = Перемкнути ліву
menu-toggle-base = Перемкнути базу
menu-toggle-right = Перемкнути праву
menu-clear-choice = Скинути вибір
menu-pick-selected-lines = Вибрати виділені рядки
menu-take-base = Взяти базу
menu-take-left = Взяти ліву
menu-take-right = Взяти праву
menu-take-left-then-right = Взяти ліву, потім праву
menu-take-right-then-left = Взяти праву, потім ліву
menu-take-sorted-union = Взяти відсортоване об’єднання
menu-take-left-all-unresolved = Взяти лівий бік у всіх нерозв’язаних конфліктах
menu-take-right-all-unresolved = Взяти правий бік у всіх нерозв’язаних конфліктах
menu-take-whole-left = Взяти весь лівий файл
menu-take-whole-right = Взяти весь правий файл
menu-executable = Залишити зміну біта виконання
menu-carry-moved-edit = Перенести правку в переміщений блок
menu-drop-duplicate = Видалити повтор
menu-next-difference = Наступна відмінність
menu-previous-difference = Попередня відмінність
menu-next-conflict = Наступний конфлікт
menu-previous-conflict = Попередній конфлікт
menu-go-to-move-end = До іншого кінця переміщення
menu-go-to-file-list = До списку файлів
menu-base-pane = Панель бази
menu-blame = Походження
menu-syntax = Підсвічування синтаксису
menu-soft-wrap = Перенесення рядків
menu-whitespace = Пробільні символи
menu-collapse-unchanged = Згорнути незмінене
menu-unified = Єдиний вигляд
menu-scroll-sync = Синхронне прокручування результату

## Toolbar

tool-label-difference = Відмінність
tool-label-conflict = Конфлікт
tool-label-left = Ліворуч
tool-label-right = Праворуч
more = Ще
more-menu = Інші варіанти
more-base = База
more-left-then-right = Ліворуч, потім праворуч
more-right-then-left = Праворуч, потім ліворуч
more-none = Нічого
tool-previous-difference = Попередня відмінність
tool-next-difference = Наступна відмінність
tool-previous-conflict = Попередній конфлікт
tool-next-conflict = Наступний конфлікт
tool-left = Перемкнути ліву в поточній області
tool-base = Перемкнути базу в поточній області
tool-right = Перемкнути праву в поточній області
tool-left-then-right = Взяти ліву, потім праву в поточній області
tool-right-then-left = Взяти праву, потім ліву в поточній області
tool-clear = Скинути вибір поточної області
tool-undo = Скасувати дію
tool-redo = Повторити
tool-base-pane = Показати або сховати панель бази
tool-find = Знайти
tool-go-to-line = Перейти до рядка результату
tool-syntax = Увімкнути або вимкнути кольори синтаксису
tool-soft-wrap = Увімкнути або вимкнути перенесення рядків
tool-whitespace = Показати або сховати пробільні символи
tool-executable = Залишити або відкинути зміну біта виконання

## Conflict badge and pick targets

pick-label = { $title } в області { $region } з { $regions }
pick-label-part = { $title } в області { $region } з { $regions }, частково
pick-label-unresolved = { $title } в області { $region } з { $regions }, не розв’язано
pick-label-inherited = { $title } в області { $region } з { $regions }, не розв’язано, успадковано
inherited-pill = успадкований
line-pick-label = Рядок { $line } у { $title }
badge-conflict = Конфлікт { $number } з { $count }
badge-sides = { $kept } з { $sides } сторін
badge-all-resolved = усі розв’язано
badge-resolved-one = Конфлікт розв’язано
badge-resolved-all = Усі { $count } розв’язано
badge-unresolved-of = Не розв’язано: { $unresolved } з { $count }

## Panes

role-left = Ліворуч
role-right = Праворуч
role-base = База
role-side = Сторона { $number }
role-base-of = База { $number }
role-result = Результат
role-parent = Батьківська
role-change = Зміна
role-selected = Вибране
selection-markers = Цей файл містить маркери конфлікту: залишайте або відкидайте кожен конфлікт цілком
select-title = Вибрати зміни
select-title-stage = Додати зміни до індексу
select-title-unstage = Прибрати зміни з індексу
select-title-discard = Відкинути зміни
select-title-move = Перемістити зміни
select-title-restore = Відновити зміни
select-note-stage = Залишені зміни потраплять до індексу, а файли не зміняться
select-note-unstage = Відкинуті зміни вийдуть з індексу, а файли не зміняться
select-note-discard = Відкинуті зміни буде вилучено з файлів, і git не збереже їхньої копії
select-note-move = Залишені зміни перейдуть з { $source } до { $destination }, а решта залишиться в { $source }
select-note-restore = Відкинуті зміни буде вилучено з { $source }
side-index = Індекс
side-working-tree = Робоче дерево
left-out-conflict = { $path } пропущено: файл має конфлікт, його розвʼязує triad-merge resolve
left-out-submodule = { $path } пропущено: це підмодуль або інший репозиторій
left-out-large = { $path } пропущено: файл перевищує max-file-size-mib
left-out-link = { $path } пропущено: це символічне посилання, а core.symlinks вимкнено
left-out-special = { $path } пропущено: це не звичайний файл
files-list = Змінені файли
keep-all-files = Залишити всі файли
keep-file = Залишити { $path }
file-kept = залишено
file-kept-part = залишено частково
file-dropped = відкинуто
executable = виконуваний
not-executable = не виконуваний
whole-absent = Немає файлу
whole-text = Текст, { $encoding }
whole-empty = Порожній файл
whole-binary = Двійковий файл
whole-large = Файл понад обмеження розміру
whole-link = Посилання на { $target }
image-unknown = Це не зображення, яке може показати це вікно
image-unreadable = Не вдається прочитати це зображення: { $reason }
image-too-large = { $width } × { $height } пікселів: більше межі в { $max } пікселів на сторону
whole-bytes =
    { $count ->
        [one] { $count } байт
        [few] { $count } байти
        [many] { $count } байтів
       *[other] { $count } байта
    }
cell-line = { $title }, рядок { $line }: { $text }
cell-no-line = { $title }, немає рядка
cell-no-line-deleted = { $title }, немає рядка: { $deleted }
placeholder-nothing =
    { $count ->
        [one] Нічого не вибрано (відкинуто { $count } рядок)
        [few] Нічого не вибрано (відкинуто { $count } рядки)
       *[many] Нічого не вибрано (відкинуто { $count } рядків)
    }
placeholder-deleted =
    { $count ->
        [one] Видалено { $count } рядок ({ $roles })
        [few] Видалено { $count } рядки ({ $roles })
       *[many] Видалено { $count } рядків ({ $roles })
    }
lines-deleted =
    { $count ->
        [one] Видалено { $count } рядок
        [few] Видалено { $count } рядки
       *[many] Видалено { $count } рядків
    }
collapse-side = Згорнути { $title }
expand-side = Розгорнути { $title }
previous-match = Попередній збіг у «{ $title }»
next-match = Наступний збіг у «{ $title }»
match-count = { $number } з { $count }
go-to-line-prompt = Перейти до рядка (1–{ $last }):
go-to-line-current = Поточний рядок { $line } з { $last }
go-to-line-target = Перейти до рядка { $line }
temporary-copy-banner = Тимчасові копії від { $tool } лише для читання: щоб редагувати робочу копію, запустіть triad-merge diff PATH
snapshot-failed-banner = Збережено, але jj не записав збереження: { $error }
conflict-markers-file = Цей файл містить маркери конфлікту: «Розв’язати» відкриває його сторони у вікні злиття
conflict-markers-side = { $title } містить конфлікт, показаний тут із маркерами
resolve-conflict = Розв’язати
show-merge = Показати як злиття
show-diff = Показати як diff
resolve-here = У { $path } є конфлікт, тому файл відкрито тут для розв’язання
stored-merge = Лише для читання: конфлікт у { $title }
resolved-merge = Лише для читання: конфлікт у { $conflicted } так, як його розв’язала версія { $resolved }
resolved-merge-unmatched = Лише для читання: конфлікт у { $conflicted } так, як його розв’язала версія { $resolved }, крім конфліктів зі зміненими сусідніми рядками
read-failed-banner = Не вдалося перезавантажити { $name }, тож панель зберігає свій текст: { $error }
output-changed-banner = { $name } змінено на диску: «Зберегти і вийти» перезапише його
copy-to-right = Скопіювати цю відмінність праворуч
copy-to-left = Скопіювати цю відмінність ліворуч
initial-base = Б
initial-left = Л
initial-right = П
moved-to-base = Переміщений блок: до іншого кінця, рядок { $line } бази
moved-to-left = Переміщений блок: до іншого кінця, рядок { $line } ліворуч
moved-to-right = Переміщений блок: до іншого кінця, рядок { $line } праворуч
diff-pane-left = Ліворуч: { $name }
diff-pane-right = Праворуч: { $name }
diff-pane-unified = Єдиний вигляд: { $left } проти { $right }

## Status bar

repo-vcs = репозиторій { $vcs }
repo-none = без репо
mode = злиття { $vcs }
mode-word = злиття { $vcs } за словами
encoding-utf8-bom = UTF-8 з BOM
encoding-utf16le-bom = UTF-16 LE з BOM
encoding-utf16be-bom = UTF-16 BE з BOM
encoding-utf8-as-windows-1252 = UTF-8, прочитаний як Windows-1252
inputs-differ = { $encoding } (входи відрізняються)
word-merged = Злито за словами: { $count }
unresolved = Не розв’язано: { $count }
mixed-endings = змішані кінці рядків
lookalike-character = { $code } { $name }, не ASCII { $ascii }
journal-off-shared = без журналу: це злиття відкрите в іншому вікні
journal-off-unlocked = без журналу: його не вдається заблокувати
journal-off-kept = без журналу: журнал попереднього сеансу збережено для відновлення
journal-off-full = без журналу: він перевищив { $mib } МіБ
compare-whitespace = пробільні символи значущі
compare-line-endings = кінці рядків ігноруються
compare-trailing = пробільні символи в кінці рядків ігноруються
compare-amount = кількість пробільних символів ігнорується
compare-all = усі пробільні символи ігноруються
case-ignored = регістр ігнорується
patterns-ignored = шаблони ігноруються
blank-lines-ignored = порожні рядки ігноруються
diverge-whitespace-jj = пробільні символи порівнюються інакше, ніж у jj
diverge-case = регістр ігнорується, на відміну від { $vcs }
diverge-patterns = шаблони ігноруються, на відміну від { $vcs }
diverge-same-change-git = однакові зміни збережено, на відміну від git
diverge-word-git = слова злито, на відміну від git
diverge-deep = конфлікти розділено всередині, на відміну від { $vcs }
diverge-syntax = межі синтаксису дотримано, на відміну від { $vcs }
copy-saved =
    { $count ->
        [0] Копію збережено, усе розв’язано
        [one] Копію збережено з { $count } конфліктом
       *[many] Копію збережено з { $count } конфліктами
    }
saved-selection = Збережено
copy-saved-selection = Копію збережено
saved =
    { $count ->
        [0] Збережено, усе розв’язано
        [one] Збережено з { $count } конфліктом
       *[many] Збережено з { $count } конфліктами
    }

## Result pane's right-click menu

choice-none = Нічого
choice-base = База
choice-left = Ліворуч
choice-right = Праворуч
choice-left-then-right = Ліворуч + праворуч
choice-right-then-left = Праворуч + ліворуч
action-sorted-union = Відсортоване об’єднання
suggested = Пропозиція: { $action }
suggested-carry = Пропозиція: перенести правку «{ $from }» у рядок { $line }
suggested-drop = Пропозиція: видалити повтор рядка { $line }
edit-cut = Вирізати
edit-copy = Копіювати
edit-paste = Вставити
edit-select-all = Виділити все

## Error details

err-cannot-read = не вдається прочитати { $path }: { $detail }
err-cannot-read-plain = не вдається прочитати { $path }
err-cannot-write = не вдається записати { $path }: { $detail }
err-cannot-save = не вдається зберегти { $path }: { $detail }
err-cannot-find = не вдається знайти { $path }: { $detail }
err-in = { $path }: { $detail }
err-at-rev = { $path } у { $rev }: { $detail }
err-not-recorded = { $path } записано, але репозиторій не зафіксував збереження: { $detail }
err-save-writing = триває запис злиття
err-no-output = злиття не має виводу для запису
err-save-running = триває збереження
err-session-ended = злиття завершено
err-read-only = злиття доступне лише для читання
err-encode = { $encoding } не може містити { $character } (U+{ $code }) у рядку { $line }
err-binary = двійковий файл: байт NUL у перших { $bytes } байтах
err-invalid-utf8 = неприпустимий UTF-8 у байті { $offset }
err-invalid-utf16 = непарний сурогат UTF-16 у байті { $offset }
err-odd-utf16 = файл UTF-16 з непарною кількістю байтів
err-too-many-lines = кількість рядків у тексті: { $lines }, понад межу { $limit } (max-file-size-mib)
err-not-a-repository = { $path } не міститься в репозиторії git чи jj
err-not-utf8-path = { $path } — не шлях UTF-8
err-no-working-copy = { $path } не має робочої копії
err-outside-repository = { $path } поза репозиторієм
-run-update-stale = виконайте jj workspace update-stale і спробуйте ще раз
err-stale-file = { $path } на диску не відповідає @; { -run-update-stale }
err-stale-workspace = робоча копія в { $path } застаріла; { -run-update-stale }
err-unknown-revision = невідома ревізія { $rev }
err-ambiguous-revision = ревізія { $rev } неоднозначна
err-shallow-history = неповний клон не має історії до коміту { $commit }, щоб знайти останню зміну { $path }; виконайте git fetch --unshallow і спробуйте ще раз
err-conflicted-at = { $path } має конфлікти в { $rev }
err-no-index = { $name } не має індексу
err-immutable = коміт { $rev } незмінний
err-not-conflicted-at = { $path } не має конфліктів у { $rev }
err-bad-config = { $key } має невідоме значення { $value }
err-backend = { $context }: { $detail }
err-not-a-file-conflict = { $path } — не конфлікт файлів
err-not-in-solution = { $path } — не файл в об’єднаному коміті
err-crossed-changes = копія { $change } походить від іншої розбіжної зміни, і навпаки; зведіть одну окремо за допомогою -r 'change_id(CHANGE)'
err-unknown-operation = немає операції { $op }: { $reason }
err-no-working-copy-at = робоча область не має @ в операції { $op }
err-not-a-destination = { $rev } — не змінний предок @ в --into
err-whole-path-changed = зміна { $change } дасть конфлікт у { $commit }, який пізніше змінює її шлях
err-lines-into-existing = зміна { $change }: фрагмент із вибраними рядками може лише лишитися або піти в новий коміт
err-not-a-hunk = зміна { $change } — не фрагмент; рядки має лише фрагмент
err-no-line = у зміні { $change } немає { $side ->
        [removed] вилученого
       *[added] доданого
    } рядка { $line }
err-no-lines = зміна { $change }: діапазон { $side ->
        [removed] вилучених
       *[added] доданих
    } рядків порожній
err-no-change = немає зміни { $change }; усього змін: { $count }
err-no-commit = немає коміту { $commit }; усього комітів: { $count }
err-empty-commit = коміт { $commit } не отримує жодної зміни
err-parallel-with-children = { $commit } має нащадків; --parallel ділить лише коміт без нащадків
err-hidden-source = { $rev } вказує на прихований коміт: пізніша операція переписала або відкинула його
err-several-divergent = розбіжних змін: { $count }; укажіть одну через -r 'change_id(CHANGE)': { $changes }
err-not-a-copy = { $copy } не вказує на одну копію зміни { $change }
err-copy-descends = { $copy } — нащадок іншої копії; його батьківські коміти не можуть бути батьківськими для розв’язку
err-dragged-path = { $path } теж зміниться: переносьте файл і каталог, що його замінює, разом
err-repository-moved = репозиторій змінився після операції { $op }; отримайте список фрагментів знову
err-divergences-moved = репозиторій змінився після операції { $op }; отримайте список розбіжних змін знову
err-not-listing-token = { $token } не є токеном списку; отримайте список змін знову
err-listing-changed = зміни відрізняються від списку { $token }; отримайте список змін знову
err-git-in-progress = git { $command } не завершено; спершу завершіть або перервіть його
err-index-conflicted = індекс містить конфлікти; спершу розв’яжіть їх
err-working-copy-moved = робоча копія змінилася після списку { $id }; отримайте список змін знову
err-cannot-sign = commit.gpgsign увімкнено, а triad не вміє підписувати коміти
err-git-no-identity = user.name і user.email не задано; git потребує їх для комітів
err-git-staged-only = { $path } має проіндексовану зміну, якої немає на диску; спершу проіндексуйте файл або приберіть його з індексу
err-git-head-not-restored = HEAD переміщено на коміт { $commit }, але індекс не записано: { $index }; повернути HEAD не вдалося: { $restore }
err-sparse-index = triad не може прочитати розріджений індекс; виконайте git sparse-checkout reapply --no-sparse-index
-see-op-log = див. jj op log
err-changed-since-absorb = репозиторій змінився після поглинання, тому його не скасовано; { -see-op-log }
err-changed-since-split = репозиторій змінився після розділення, тому його не скасовано; { -see-op-log }
err-changed-since-preview = репозиторій змінився після попереднього перегляду на операції { $op }; { -nothing-written }
err-changed-during-write = репозиторій змінився під час запису; { -nothing-written }; спробуйте ще раз
err-same-file = не вдається зберегти { $path }: обидві сторони — цей файл, з різними правками
err-edited-while-stale = робоча копія містить правки, зроблені, поки вона була застарілою; виконайте jj workspace update-stale, щоб записати їх
-nothing-written = нічого не записано
err-conflict-changed = { $path } у { $change } змінився після читання triad; { -nothing-written }
err-sides-changed = { $path }: jj прочитав конфлікт із кількістю сторін { $after } замість { $before }
err-jj-config-load = не вдається прочитати конфігурацію jj { $path }: { $detail }
err-jj-config-id = { $path }: не ідентифікатор конфігурації jj
err-jj-config-value = { $key } у конфігурації jj: { $detail }
err-jj-config-value-in = { $path }: { $key } у конфігурації jj: { $detail }
err-jj-config-get = читання значення конфігурації jj
err-jj-config-set = встановлення значення конфігурації jj
err-jj-config-find = пошук конфігурації jj репозиторію чи робочої області
err-auto-track = `snapshot.auto-track = { $text }` — не набір файлів (fileset)
err-git-ignores = читання файлів ігнорування git
err-jj-workspace = завантаження робочої області jj
err-needs-jj = { $command } потребує репозиторію jj
err-commit-changes-moved = зміни коміту тепер інші; нічого не записано
err-same-commit = джерело і призначення — той самий коміт
err-never-changed = жоден коміт перед робочою копією не змінював { $path }
err-parallel-changes = кілька паралельних комітів останніми змінили { $path }: { $changes }. Укажіть батьківський коміт одного з них через --rev: { $example }
err-not-conflicted = { $path } не має конфліктів
err-still-conflicted = { $path } досі має конфлікти в пізнішій версії
err-no-resolved-file = { $path } не є файлом у пізнішій версії
err-term-binary = { $path } — двійковий файл, тому triad не може його злити
err-term-not-text = { $path }: { $term } — не текст: { $detail }
err-term-not-a-file = { $path }: { $term } — { $kind }; розв’язати можна лише текстові конфлікти
err-kind-symlink = символічне посилання
err-kind-submodule = підмодуль
err-kind-directory = каталог
err-deleted-everywhere = { $path } видалено на всіх сторонах; нічого зливати
err-empty-or-deleted = { $path } порожній на одній стороні й видалений на іншій; залиште або видаліть його вручну
err-conflict-moved = конфлікт змінився поза triad; файл залишено як є
err-unstored-file = файл містить зміни, яких немає в репозиторії; щоб відкинути їх, видаліть файл вручну
err-resolved-in-tree = { $path } більше не має маркерів конфлікту в робочому дереві; позначте його як розв’язаний або поверніть маркери, щоб злити знову
err-tree-not-text = { $path }: файл у робочому дереві — не текст ({ $detail }); поверніть маркери конфлікту або розв’яжіть вручну
err-not-a-directory = { $path } — не каталог
err-mixed = diff приймає два файли або два каталоги: { $dir } — каталог, { $other } — ні
err-overlap = неможливо залишити і { $file }, і { $below }: { $file } був би файлом і каталогом
err-index-changed = { $path } змінився в індексі git після читання triad; { -nothing-written }
err-head-changed = { $path } змінився в HEAD git після читання triad; { -nothing-written }
err-file-changed = { $path } змінився на диску після читання triad; { -nothing-written }
err-changed-in-save = { $path } змінився на диску під час збереження, тому не записаний; файли перед ним записано
err-behind-link = { $path } розташований за символічним посиланням { $link }
err-needs-git = { $command } потребує репозиторію git; у репозиторії jj використовуйте { $instead }
-resolve-with-jj = розв’язуйте через `jj resolve`
err-git-in-jj = { $path } — репозиторій jj, де triad зливає лише за семантикою jj; { -resolve-with-jj }
err-git-in-jj-resolve = { $path } — каталог розв’язання jj, де triad зливає лише за семантикою jj; { -resolve-with-jj }
err-no-markers = немає маркерів конфлікту
err-unclosed = рядок { $line }: конфлікт не закрито
err-nested = рядок { $line }: конфлікт починається всередині іншого
err-out-of-order = рядок { $line }: маркер стоїть не на своєму місці
err-no-separator = рядок { $line }: конфлікт закінчується до свого =======
err-bad-diff-line = рядок { $line }: рядок diff не починається ні з ' ', ні з '-', ні з '+'
err-marker-shape = рядок { $line }: конфлікту потрібні щонайменше дві сторони й на одну базу менше; сторін: { $sides }, баз: { $bases }
err-mixed-arity = рядок { $line }: конфлікт із кількістю сторін { $found } після конфліктів із кількістю { $expected }
err-too-many-sides = рядок { $line }: конфлікт із кількістю сторін { $sides }; читається не більше { $max }
err-shape = злиттю потрібні щонайменше дві сторони й на одну базу менше, ніж сторін; сторін: { $sides }, баз: { $bases }
err-journal-header = журнал не має цілого рядка заголовка
err-journal-line = рядок { $index } журналу не вдається розібрати: { $detail }
err-journal-version = журнал має формат { $found }, а не { $expected }
err-journal-inputs = журнал записано для інших вхідних файлів
err-journal-alignment = журнал записано для іншого вирівнювання цих вхідних файлів, наприклад іншою версією triad
err-journal-command = команда { $index } журналу не застосовується: { $detail }
err-cannot-open-window = не вдається відкрити вікно: { $detail }
err-io-not-found = немає такого файлу чи каталогу
err-io-permission = доступ заборонено
err-io-exists = файл уже існує
err-io-is-directory = це каталог
err-io-not-directory = це не каталог
err-io-full = на пристрої немає місця
err-io-read-only = файлова система лише для читання

## gpui-component's text

component-replace = Замінити
component-replace-all = Замінити все
component-clear = Очистити

err-content-limit = файл містить { $actual } байтів або більше, понад межу { $mib } МіБ (max-file-size-mib)
err-marker-limit = маркери конфлікту завширшки { $width } символів зайняли б { $actual } байтів, понад межу { $mib } МіБ (max-file-size-mib)
