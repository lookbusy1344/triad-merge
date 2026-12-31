# The windows' text in Spanish. `en.ftl` is the reference: it says how counts and names work.

## About window

about-title = Acerca de triad
about-description = Fusión de tres vías y comparación de dos vías
about-vcs-support = Hecho para Jujutsu, con soporte completo de Git
about-version = Versión { $version }
about-build-commit = Commit { $commit }
about-build-commit-change = Commit { $commit }, cambio { $change }

## Window parts

result-title = Resultado
merge-toolbar = Herramientas de fusión
diff-toolbar = Herramientas de comparación
input-lines = Líneas de entrada
go-to-line-field = Número de línea
no-matches = Sin coincidencias
close = Cerrar
copy-message = Copiar mensaje
file-dialog-failed = No se puede mostrar el diálogo de archivos: { $error }
input-search-failed = No se puede buscar: { $error }
origins-failed = No se puede leer el origen de las líneas: { $error }
watch-failed = No se pueden vigilar los cambios en el disco: { $error }
settings-errors = El archivo de configuración tiene errores: { $errors }

## Save, cancel and restore questions

prompt-save-unresolved = ¿Guardar con conflictos sin resolver?
prompt-save-with-conflicts = Guardar con conflictos
prompt-keep-editing = Seguir editando
prompt-discard-detail = No se guarda nada. La fusión sigue sin resolver en git o jj.
prompt-discard = Descartar
prompt-cannot-write = No se puede escribir la salida
prompt-cannot-record = El repositorio no registró el guardado
prompt-no-output = Esta ventana no tiene archivo de salida.
prompt-quit = Salir
prompt-try-again = Reintentar
prompt-restore-session = ¿Restaurar la sesión anterior?
prompt-restore-detail = Una sesión anterior sobre estos archivos terminó sin resolver. Puedes recuperar sus elecciones y ediciones.
prompt-restore = Restaurar
prompt-start-over = Empezar de nuevo
prompt-cannot-restore = No se puede restaurar la sesión
prompt-save-changes = ¿Guardar los cambios?
prompt-close-choices = ¿Cerrar sin escribir las elecciones?
prompt-close-choices-detail = Descartar cierra la ventana y no escribe nada.
prompt-drop-fixes = ¿Descartar tus correcciones de los archivos?
prompt-drop-fixes-detail = Los archivos se fusionan de nuevo sobre los otros padres.
prompt-converge-conflicts =
    { $count ->
        [one] ¿Converger con { $count } conflicto?
       *[other] ¿Converger con { $count } conflictos?
    }
prompt-converge-conflicts-detail = Los commits fusionados conservan los conflictos. Resuélvelos después con triad-merge stack.
prompt-refresh-choices = ¿Listar los cambios de nuevo?
prompt-refresh-choices-detail = Actualizar descarta las elecciones hechas desde el último listado.
prompt-cannot-save = No se puede guardar el archivo
prompt-cannot-open = No se puede abrir el archivo
prompt-ok = Aceptar
prompt-changed-detail = Recárgalo y pierde tus ediciones, o consérvalas y sobrescríbelo más tarde.
prompt-reload = Recargar
prompt-output-changed-detail = Otro programa lo cambió después de abrir la fusión. Guardar y salir sobrescribe esos cambios.
prompt-keep-mine = Conservar la mía
prompt-working-copy-stale = Guardado, pero la copia de trabajo está desactualizada
prompt-working-copy-stale-detail = jj no pudo actualizar los archivos en disco. Corrige la causa, como una carpeta de solo lectura, y luego actualiza la copia de trabajo.
prompt-index-left-alone = Guardado, pero el índice de git queda como estaba
prompt-index-left-alone-detail = El conflicto cambió fuera de triad, por ejemplo con git add o git merge --abort. Ejecuta git add para añadir el resultado al índice.
prompt-cannot-update-working-copy = No se puede actualizar la copia de trabajo
prompt-update-working-copy = Actualizar copia de trabajo
prompt-not-now = Ahora no
prompt-changed-on-disk = { $name } cambió en el disco.
prompt-descendants-changed =
    { $count ->
        [one] Guardar cambia los conflictos de { $count } descendiente.
       *[other] Guardar cambia los conflictos de { $count } descendientes.
    }
prompt-unresolved-detail =
    { $count ->
        [one] { $count } conflicto conserva sus marcadores, así que la fusión sigue sin resolver.
       *[other] { $count } conflictos conservan sus marcadores, así que la fusión sigue sin resolver.
    }
prompt-unresolved-detail-git =
    { $count ->
        [one] { $count } conflicto conserva sus marcadores, así que la fusión sigue sin resolver. Después, git mergetool revierte el archivo; ejecútalo de nuevo para restaurar esta sesión.
       *[other] { $count } conflictos conservan sus marcadores, así que la fusión sigue sin resolver. Después, git mergetool revierte el archivo; ejecútalo de nuevo para restaurar esta sesión.
    }

## Counts

count-commits =
    { $count ->
        [one] { $count } commit
       *[other] { $count } commits
    }
count-files =
    { $count ->
        [one] { $count } archivo
       *[other] { $count } archivos
    }
count-versions =
    { $count ->
        [one] { $count } versión
       *[other] { $count } versiones
    }
count-hunks =
    { $count ->
        [one] { $count } fragmento
       *[other] { $count } fragmentos
    }
changes-kept =
    { $count ->
        [one] { $kept } de { $count } cambio conservado
       *[other] { $kept } de { $count } cambios conservados
    }
count-differences =
    { $count ->
        [one] { $count } diferencia
       *[other] { $count } diferencias
    }
count-conflicts =
    { $count ->
        [one] { $count } conflicto
       *[other] { $count } conflictos
    }
count-inherited-conflicts =
    { $count ->
        [one] { $count } conflicto heredado
       *[other] { $count } conflictos heredados
    }
count-unchanged-lines =
    { $count ->
        [one] { $count } línea sin cambios
       *[other] { $count } líneas sin cambios
    }
count-duplicated-blocks =
    { $count ->
        [one] { $count } bloque duplicado
       *[other] { $count } bloques duplicados
    }

## Conflicted commits (stack window)

no-paths = ninguno
stack-title = Commits con conflictos
stack-empty = No hay commits con conflictos
refresh = Actualizar
stack-preview = Vista previa del guardado
preview-running = Previsualizando el guardado…
working-copy = copia de trabajo
no-description = (sin descripción)
commit-tooltip =
    ID de cambio: { $change }
    ID de commit: { $commit }
    Fecha: { $date }
inherited = (heredado)
inherited-from = (heredado de { $origin })
origin-divergent = (divergente)
origin-hidden = (oculto)
stack-resolved = { $path } resuelto en { $change }
stack-saved-conflicts = { $path } guardado en { $change } con conflictos
stack-error = La fusión de { $path } en { $change } terminó con un error
stack-inherited = { $path } hereda su conflicto de { $origin }: resuélvelo allí primero
stack-inherited-hidden = { $path } hereda su conflicto de { $origin }
preview-resolves = Guardar resuelve la ruta en { $change }
preview-keeps = Guardar mantiene conflictos en { $change }
preview-no-rebase = No se aplica rebase a ningún commit descendiente

## Status icons

status-added = Añadido
status-modified = Modificado
status-deleted = Eliminado
status-moved = Movido
status-copied = Copiado
status-conflicted = En conflicto

## Changed files (directory window)

dirs-title = Archivos modificados
dirs-empty = Ningún archivo difiere
dirs-against = { $files } respecto a { $rev }
file-added = añadido
file-deleted = eliminado
file-modified = modificado
file-renamed = renombrado desde { $from }
file-copied = copiado desde { $from }
file-from = desde { $from }
file-undecodable = no decodificable
file-binary = binario
file-image = imagen
file-special = especial
file-label = { $path } { $change }
file-label-why = { $path } { $change }, { $why }
at-operation = @ en la operación { $operation }
no-file = { $name } (sin archivo)

## History window

history-title = Historial de “{ $path }”
history-empty = No hay versiones
history-compare-current = Comparar con el archivo actual
version-conflict = (conflicto)
evolog-title = Versiones de { $change }
interdiff-title = { $change } desde { $short }
dirs-since = { $files } desde { $short }
interdiff-rebased = { $change } en { $short } (tras el rebase)
interdiff-version = { $change } en { $short }
evolog-no-difference = Sin diferencias con la versión actual
evolog-select-version = Selecciona una versión para ver qué editó el cambio desde entonces
version-absent = (ausente)
version-current = actual
version-no-changes = (sin cambios)
version-conflict-no-changes = (conflicto, sin cambios)
version-other = (otro)

## Absorb window

absorb-title = Absorber
absorb-empty = Nada que absorber
absorb-done = Hecho
absorb-whole-path-refused = Un commit posterior cambia este archivo: envíalo a un commit más reciente o nuevo
absorb-undo = Deshacer
absorb-undone = La absorción se deshizo
absorb-send-to = Enviar a { $change }
absorb-dot-commit = El fragmento { $number } va a { $change }
absorb-dot-stays = El fragmento { $number } se queda en { $source }
absorb-new-commit = Commit nuevo { $commit }
absorb-send-to-new = Enviar al commit nuevo { $commit }
absorb-dot-new = El fragmento { $number } va al commit nuevo { $commit }
absorb-new-description = Descripción del commit nuevo { $commit }
absorb-blocked-change = El commit nuevo { $commit } no tiene cambios
absorb-blocked-description = El commit nuevo { $commit } no tiene descripción
absorb-new-note = Se movieron { $changes } a { $commits }
count-new-commits =
    { $count ->
        [one] { $count } commit nuevo
       *[other] { $count } commits nuevos
    }
absorb-note = Se absorbieron { $hunks } en { $commits }
absorb-kept =
    { $count ->
        [one] { $count } fragmento se queda en { $source }
       *[other] { $count } fragmentos se quedan en { $source }
    }
absorb-conflict = { $change } tiene ahora un conflicto en { $paths }
absorb-conflict-gone = { $change } ya no tiene un conflicto en { $paths }
absorb-conflict-help = Resuelve con triad-merge stack o deshaz la absorción con jj undo
absorb-conflict-short = Nuevo conflicto en { $changes }: deshaz o ejecuta triad-merge stack
stays-in = Se queda en { $source }
stays-no-commit = Se queda en { $source }: ningún commit escribió todas sus líneas
stays-would-conflict = Se queda en { $source }: causaría un conflicto en { $change }
stays-whole-path = Se queda en { $source }: un archivo entero va solo adonde lo envíes
working-copy-stale = Copia de trabajo desactualizada: jj workspace update-stale
index-left-alone = El conflicto cambió fuera de triad: el índice de git queda como estaba
absorb-skipped = Se omitió { $path }: { $reason }

## Split window

count-changes =
    { $count ->
        [one] { $count } cambio
       *[other] { $count } cambios
    }
split-title = Dividir en commits
split-write = Hecho
split-add = Añadir commit
split-save = Guardar los commits y continuar
split-send-to = Enviar al commit { $commit }
split-keep-in = Mantener en { $change }
id-menu = Copiar ID
copy-change-id = Copiar ID de cambio
copy-commit-id = Copiar ID de commit
copy-operation-id = Copiar ID de operación
split-remove = Quitar commit
split-remove-title = ¿Quitar el commit { $commit }?
absorb-remove-title = ¿Quitar el commit nuevo { $commit }?
remove-commit-detail = Cambios que vuelven a { $source }: { $hunks }
remove-commit-answer = Quitar
split-under = Bajo @
split-parallel = En paralelo
split-commit = Commit { $number }
split-description = Descripción del commit { $number }
split-note = Se dividieron { $changes } en { $commits }
split-undone = La división se deshizo
split-dot-commit = El cambio { $number } va al commit { $commit }
split-dot-stays = El cambio { $number } se queda en { $change }
route-dot-divided = El cambio { $number } está dividido por líneas
route-count = { $target }: { $changes }
route-count-rest = { $changes } van a { $commits }
count-other-commits =
    { $count ->
        [one] { $count } commit más
       *[other] { $count } commits más
    }
split-blocked-change = El commit { $commit } no tiene ningún cambio
split-blocked-description = El commit { $commit } no tiene descripción
route-blocked-parallel = { $source } tiene hijos: elige “{ $under }” en lugar de “{ $parallel }”

## Converge window
converge-changes =
    { $count ->
        [one] { $count } cambio divergente
       *[other] { $count } cambios divergentes
    }
converge-copies =
    { $count ->
        [one] { $count } copia
       *[other] { $count } copias
    }
converge-rebases =
    { $count ->
        [one] { $count } descendiente se rebasa
       *[other] { $count } descendientes se rebasan
    }
converge-gains =
    { $count ->
        [one] { $count } recibe un conflicto
       *[other] { $count } reciben un conflicto
    }
converge-title = Converger cambios divergentes
converge-write = Hecho
converge-write-tip =
    { $count ->
        [one] Converge { $count } cambio en una operación
       *[other] Converge { $count } cambios en una operación
    }
converge-empty = No hay cambios divergentes
converge-parents = Padres
converge-description = Descripción
converge-author = Autor
converge-choose-one = Elige { $a }
converge-choose-two = Elige { $a } y { $b }
converge-choose-three = Elige { $a }, { $b } y { $c }
converge-the-parents = los padres
converge-the-description = la descripción
converge-the-author = el autor
converge-descriptions-differ = descripciones distintas
converge-same-both = igual en ambas copias
converge-same-all = igual en todas las copias
converge-copies-heading = Copias
converge-reason = Motivo del agente: { $reason }
converge-no-result = Aún no hay resultado
converge-files =
    { $count ->
        [one] Commit fusionado: { $count } archivo modificado
       *[other] Commit fusionado: { $count } archivos modificados
    }
converge-age-now = ahora mismo
converge-age-minutes =
    { $count ->
        [one] hace { $count } minuto
       *[other] hace { $count } minutos
    }
converge-age-hours =
    { $count ->
        [one] hace { $count } hora
       *[other] hace { $count } horas
    }
converge-age-days =
    { $count ->
        [one] hace { $count } día
       *[other] hace { $count } días
    }
converge-use-parents = Usar los padres
converge-use-description = Usar la descripción
converge-use-author = Usar el autor
converge-take-parents = Coloca el commit fusionado sobre los padres de { $copy }. Esto puede cambiar los archivos.
converge-take-description = Toma solo la descripción de { $copy }. Los archivos no cambian.
converge-take-author = Toma solo el autor de { $copy }. Los archivos no cambian.
converge-parents-descend = Esta copia desciende de otra copia; sus padres no pueden ser los padres del commit fusionado
converge-parents-first = Elige los padres para ver los archivos
converge-field = Descripción del commit fusionado
converge-field-prompt = Elige o escribe una descripción
converge-previewing = Previsualizando la fusión…
converge-preview = Vista previa: { $effects }
converge-moved = El repositorio cambió desde la lista: actualízala para converger
converge-choice-gone = Una copia que elegiste ya no existe: comprueba los padres y el autor
converge-fix =
    { $count ->
        [one] Resuelve el conflicto: haz clic en el archivo rojo
       *[other] Resuelve { $count } conflictos: haz clic en cada archivo rojo
    }
converge-fixes-gone = La fusión cambió: corrige los archivos de nuevo
converge-clean = Sin conflictos, sin descendientes que rebasar
converge-immutable = inmutable
converge-not-in-revset = fuera del revset
converge-no-difference = El commit fusionado no cambia ningún archivo
converge-merged = Fusionados

## Open dialog

open-title-merge = Abrir una fusión
open-title-diff = Abrir una comparación
mode-merge = Fusión
mode-diff = Comparación
start-merge = Fusionar
start-diff = Comparar
slot-base = Base
slot-left = Izquierda
slot-right = Derecha
slot-output = Salida
choose-base = Elegir el archivo base
choose-left = Elegir el archivo izquierdo
choose-right = Elegir el archivo derecho
choose-output = Elegir el archivo de salida
missing-slot = Elige un archivo para { $slot }

## Menus

menu-settings = Ajustes…
menu-save = Guardar
menu-save-and-exit = Guardar y salir
menu-save-copy-as = Guardar copia como…
menu-cancel = Cancelar
menu-edit = Edición
menu-merge = Fusión
menu-go = Ir
menu-view = Ver
menu-undo = Deshacer
menu-redo = Rehacer
menu-find = Buscar…
menu-go-to-line = Ir a la línea…
menu-copy-as-patch = Copiar como parche
menu-copy-difference-as-patch = Copiar diferencia como parche
menu-toggle-left = Alternar izquierda
menu-toggle-base = Alternar base
menu-toggle-right = Alternar derecha
menu-clear-choice = Borrar elección
menu-pick-selected-lines = Elegir líneas seleccionadas
menu-take-base = Tomar base
menu-take-left = Tomar izquierda
menu-take-right = Tomar derecha
menu-take-left-then-right = Tomar izquierda, luego derecha
menu-take-right-then-left = Tomar derecha, luego izquierda
menu-take-sorted-union = Tomar unión ordenada
menu-take-left-all-unresolved = Tomar la izquierda en todos los conflictos sin resolver
menu-take-right-all-unresolved = Tomar la derecha en todos los conflictos sin resolver
menu-take-whole-left = Tomar todo el archivo izquierdo
menu-take-whole-right = Tomar todo el archivo derecho
menu-executable = Conservar cambio del bit de ejecución
menu-carry-moved-edit = Llevar la edición al bloque movido
menu-drop-duplicate = Quitar duplicado
menu-next-difference = Diferencia siguiente
menu-previous-difference = Diferencia anterior
menu-next-conflict = Conflicto siguiente
menu-previous-conflict = Conflicto anterior
menu-go-to-move-end = Ir al otro extremo del movimiento
menu-go-to-file-list = Ir a la lista de archivos
menu-base-pane = Panel base
menu-blame = Autoría
menu-syntax = Resaltado de sintaxis
menu-soft-wrap = Ajuste de línea
menu-whitespace = Espacios en blanco
menu-collapse-unchanged = Contraer sin cambios
menu-unified = Unificada
menu-scroll-sync = Desplazar resultado en sincronía

## Toolbar

tool-label-difference = Diferencia
tool-label-conflict = Conflicto
tool-label-left = Izquierda
tool-label-right = Derecha
more = Más
more-menu = Más elecciones
more-base = Base
more-left-then-right = Izquierda, luego derecha
more-right-then-left = Derecha, luego izquierda
more-none = Ninguna
tool-previous-difference = Diferencia anterior
tool-next-difference = Diferencia siguiente
tool-previous-conflict = Conflicto anterior
tool-next-conflict = Conflicto siguiente
tool-left = Alternar izquierda en la región actual
tool-base = Alternar base en la región actual
tool-right = Alternar derecha en la región actual
tool-left-then-right = Tomar izquierda, luego derecha en la región actual
tool-right-then-left = Tomar derecha, luego izquierda en la región actual
tool-clear = Borrar la elección de la región actual
tool-undo = Deshacer
tool-redo = Rehacer
tool-base-pane = Mostrar u ocultar el panel base
tool-find = Buscar
tool-go-to-line = Ir a una línea del resultado
tool-syntax = Activar o desactivar los colores de sintaxis
tool-soft-wrap = Activar o desactivar el ajuste de línea
tool-whitespace = Mostrar u ocultar espacios en blanco
tool-executable = Conservar o descartar el cambio del bit de ejecución

## Conflict badge and pick targets

pick-label = { $title } en la región { $region } de { $regions }
pick-label-part = { $title } en la región { $region } de { $regions }, en parte
pick-label-unresolved = { $title } en la región { $region } de { $regions }, sin resolver
pick-label-inherited = { $title } en la región { $region } de { $regions }, sin resolver, heredado
inherited-pill = heredado
line-pick-label = Línea { $line } de { $title }
badge-conflict = Conflicto { $number } de { $count }
badge-sides = { $kept } de { $sides } lados
badge-all-resolved = todos resueltos
badge-resolved-one = Conflicto resuelto
badge-resolved-all = Los { $count } resueltos
badge-unresolved-of = { $unresolved } de { $count } sin resolver

## Panes

role-left = Izquierda
role-right = Derecha
role-base = Base
role-side = Lado { $number }
role-base-of = Base { $number }
role-result = Resultado
role-parent = Anterior
role-change = Cambio
role-selected = Selección
selection-markers = Este archivo contiene marcas de conflicto: conserva o descarta cada conflicto entero
select-title = Seleccionar cambios
select-title-stage = Añadir cambios al índice
select-title-unstage = Quitar cambios del índice
select-title-discard = Descartar cambios
select-title-move = Mover cambios
select-title-restore = Restaurar cambios
select-note-stage = Los cambios que conservas van al índice y tus archivos quedan como están
select-note-unstage = Los cambios que descartas salen del índice y tus archivos quedan como están
select-note-discard = Los cambios que descartas se eliminan de tus archivos, y git no guarda copia de ellos
select-note-move = Los cambios que conservas pasan de { $source } a { $destination }, y los demás quedan en { $source }
select-note-restore = Los cambios que descartas se eliminan de { $source }
side-index = Índice
side-working-tree = Árbol de trabajo
left-out-conflict = { $path } queda fuera: tiene un conflicto, que resuelve triad-merge resolve
left-out-submodule = { $path } queda fuera: es un submódulo u otro repositorio
left-out-large = { $path } queda fuera: supera max-file-size-mib
left-out-link = { $path } queda fuera: es un enlace simbólico y core.symlinks está desactivado
left-out-special = { $path } queda fuera: no es un archivo normal
files-list = Archivos modificados
keep-all-files = Conservar todos los archivos
keep-file = Conservar { $path }
file-kept = conservado
file-kept-part = conservado en parte
file-dropped = descartado
executable = ejecutable
not-executable = no ejecutable
whole-absent = Sin archivo
whole-text = Texto, { $encoding }
whole-empty = Archivo vacío
whole-binary = Archivo binario
whole-large = Archivo por encima del límite de tamaño
whole-link = Enlace a { $target }
image-unknown = No es una imagen que esta ventana pueda mostrar
image-unreadable = No se puede leer esta imagen: { $reason }
image-too-large = { $width } × { $height } píxeles: supera el límite de { $max } píxeles por lado
whole-bytes =
    { $count ->
        [one] { $count } byte
       *[other] { $count } bytes
    }
cell-line = { $title }, línea { $line }: { $text }
cell-no-line = { $title }, sin línea
cell-no-line-deleted = { $title }, sin línea: { $deleted }
placeholder-nothing =
    { $count ->
        [one] Nada elegido ({ $count } línea descartada)
       *[other] Nada elegido ({ $count } líneas descartadas)
    }
placeholder-deleted =
    { $count ->
        [one] { $count } línea eliminada ({ $roles })
       *[other] { $count } líneas eliminadas ({ $roles })
    }
lines-deleted =
    { $count ->
        [one] { $count } línea eliminada
       *[other] { $count } líneas eliminadas
    }
collapse-side = Contraer { $title }
expand-side = Expandir { $title }
previous-match = Coincidencia anterior en { $title }
next-match = Coincidencia siguiente en { $title }
match-count = { $number } de { $count }
go-to-line-prompt = Ir a la línea (1–{ $last }):
go-to-line-current = Línea actual { $line } de { $last }
go-to-line-target = Ir a la línea { $line }
temporary-copy-banner = Copias temporales de solo lectura de { $tool }: para editar la copia de trabajo, ejecuta triad-merge diff PATH
snapshot-failed-banner = Guardado, pero jj no registró el guardado: { $error }
conflict-markers-file = Este archivo contiene marcas de conflicto: Resolver abre sus lados en la ventana de fusión
conflict-markers-side = { $title } contiene un conflicto, que se muestra aquí con sus marcas
resolve-conflict = Resolver
show-merge = Mostrar como fusión
show-diff = Mostrar como diff
resolve-here = { $path } tiene un conflicto, por eso se abre aquí para resolverlo
stored-merge = Solo lectura: el conflicto de { $title }
resolved-merge = Solo lectura: el conflicto de { $conflicted }, tal como lo resolvió { $resolved }
resolved-merge-unmatched = Solo lectura: el conflicto de { $conflicted }, tal como lo resolvió { $resolved }, salvo conflictos con líneas vecinas cambiadas
read-failed-banner = No se pudo recargar { $name }, así que su panel conserva su texto: { $error }
output-changed-banner = { $name } cambió en el disco: Guardar y salir lo sobrescribe
copy-to-right = Copiar esta diferencia a la derecha
copy-to-left = Copiar esta diferencia a la izquierda
initial-base = B
initial-left = I
initial-right = D
moved-to-base = Bloque movido: ir a su otro extremo, línea { $line } de la base
moved-to-left = Bloque movido: ir a su otro extremo, línea { $line } de la izquierda
moved-to-right = Bloque movido: ir a su otro extremo, línea { $line } de la derecha
diff-pane-left = Izquierda: { $name }
diff-pane-right = Derecha: { $name }
diff-pane-unified = Unificada: { $left } frente a { $right }

## Status bar

repo-vcs = repo { $vcs }
repo-none = sin repo
mode = fusión { $vcs }
mode-word = fusión { $vcs } por palabra
encoding-utf8-bom = UTF-8 con BOM
encoding-utf16le-bom = UTF-16 LE con BOM
encoding-utf16be-bom = UTF-16 BE con BOM
encoding-utf8-as-windows-1252 = UTF-8 leído como Windows-1252
inputs-differ = { $encoding } (las entradas difieren)
word-merged =
    { $count ->
        [one] { $count } fusionado por palabra
       *[other] { $count } fusionados por palabra
    }
unresolved = { $count } sin resolver
mixed-endings = finales mixtos
lookalike-character = { $code } { $name }, no es ASCII { $ascii }
journal-off-shared = sin diario: esta fusión está abierta en otra ventana
journal-off-unlocked = sin diario: no se puede bloquear
journal-off-kept = sin diario: se conserva el diario de una sesión anterior para restaurarlo
journal-off-full = sin diario: superó { $mib } MiB
compare-whitespace = espacios significativos
compare-line-endings = finales de línea ignorados
compare-trailing = espacios finales ignorados
compare-amount = cantidad de espacios ignorada
compare-all = todos los espacios ignorados
case-ignored = sin distinguir mayúsculas
patterns-ignored = patrones ignorados
blank-lines-ignored = líneas vacías ignoradas
diverge-whitespace-jj = comparación de espacios distinta de jj
diverge-case = sin distinguir mayúsculas, a diferencia de { $vcs }
diverge-patterns = patrones ignorados, a diferencia de { $vcs }
diverge-same-change-git = cambios iguales conservados, a diferencia de git
diverge-word-git = palabras fusionadas, a diferencia de git
diverge-deep = conflictos divididos por dentro, a diferencia de { $vcs }
diverge-syntax = límites de sintaxis respetados, a diferencia de { $vcs }
copy-saved =
    { $count ->
        [0] Copia guardada, resuelta
        [one] Copia guardada con { $count } conflicto
       *[other] Copia guardada con { $count } conflictos
    }
saved-selection = Guardado
copy-saved-selection = Copia guardada
saved =
    { $count ->
        [0] Guardado, resuelto
        [one] Guardado con { $count } conflicto
       *[other] Guardado con { $count } conflictos
    }

## Result pane's right-click menu

choice-none = Ninguna
choice-base = Base
choice-left = Izquierda
choice-right = Derecha
choice-left-then-right = Izquierda + derecha
choice-right-then-left = Derecha + izquierda
action-sorted-union = Unión ordenada
suggested = Sugerido: { $action }
suggested-carry = Sugerido: llevar la edición de { $from } a la línea { $line }
suggested-drop = Sugerido: quitar el duplicado de la línea { $line }
edit-cut = Cortar
edit-copy = Copiar
edit-paste = Pegar
edit-select-all = Seleccionar todo

## Error details

err-cannot-read = no se puede leer { $path }: { $detail }
err-cannot-read-plain = no se puede leer { $path }
err-cannot-write = no se puede escribir { $path }: { $detail }
err-cannot-save = no se puede guardar { $path }: { $detail }
err-cannot-find = no se encuentra { $path }: { $detail }
err-in = { $path }: { $detail }
err-at-rev = { $path } en { $rev }: { $detail }
err-not-recorded = { $path } está escrito, pero el repositorio no registró el guardado: { $detail }
err-save-writing = un guardado está escribiendo la fusión
err-no-output = la fusión no tiene salida que escribir
err-save-running = hay un guardado en curso
err-session-ended = la fusión ha terminado
err-read-only = la fusión es de solo lectura
err-encode = { $encoding } no puede contener { $character } (U+{ $code }) en la línea { $line }
err-binary = archivo binario: un byte NUL en los primeros { $bytes } bytes
err-invalid-utf8 = UTF-8 no válido en el byte { $offset }
err-invalid-utf16 = sustituto UTF-16 sin pareja en el byte { $offset }
err-odd-utf16 = archivo UTF-16 con un número impar de bytes
err-too-many-lines = el texto tiene { $lines } líneas, más del límite de { $limit } líneas (max-file-size-mib)
err-not-a-repository = { $path } no está dentro de un repositorio git ni jj
err-not-utf8-path = { $path } no es una ruta UTF-8
err-no-working-copy = { $path } no tiene copia de trabajo
err-outside-repository = { $path } está fuera del repositorio
-run-update-stale = ejecuta jj workspace update-stale y vuelve a intentarlo
err-stale-file = { $path } en disco no coincide con @; { -run-update-stale }
err-stale-workspace = la copia de trabajo en { $path } está desactualizada; { -run-update-stale }
err-unknown-revision = revisión desconocida { $rev }
err-ambiguous-revision = la revisión { $rev } es ambigua
err-shallow-history = el clon superficial no tiene historial anterior al commit { $commit } para encontrar el último cambio de { $path }; ejecuta git fetch --unshallow y vuelve a intentarlo
err-conflicted-at = { $path } tiene conflictos en { $rev }
err-no-index = { $name } no tiene índice
err-immutable = el commit { $rev } es inmutable
err-not-conflicted-at = { $path } no tiene conflictos en { $rev }
err-bad-config = { $key } tiene el valor desconocido { $value }
err-backend = { $context }: { $detail }
err-not-a-file-conflict = { $path } no es un conflicto de archivos
err-not-in-solution = { $path } no es un archivo del commit fusionado
err-crossed-changes = una copia de { $change } desciende de otro cambio divergente, y a la inversa; converge uno solo con -r 'change_id(CHANGE)'
err-unknown-operation = no existe la operación { $op }: { $reason }
err-no-working-copy-at = el espacio de trabajo no tiene @ en la operación { $op }
err-not-a-destination = { $rev } no es un ancestro mutable de @ en --into
err-whole-path-changed = el cambio { $change } entraría en conflicto en { $commit }, que cambia su ruta más tarde
err-lines-into-existing = cambio { $change }: un bloque con líneas elegidas solo puede quedarse o ir a un commit nuevo
err-not-a-hunk = el cambio { $change } no es un bloque; solo un bloque tiene líneas
err-no-line = el cambio { $change } no tiene la línea { $side ->
        [removed] eliminada
       *[added] añadida
    } { $line }
err-no-lines = cambio { $change }: el rango de líneas { $side ->
        [removed] eliminadas
       *[added] añadidas
    } está vacío
err-no-change = no existe el cambio { $change }; hay { $count }
err-no-commit = no existe el commit { $commit }; hay { $count }
err-empty-commit = el commit { $commit } no recibe ningún cambio
err-parallel-with-children = { $commit } tiene hijos; --parallel solo divide un commit sin hijos
err-hidden-source = { $rev } nombra un commit oculto: una operación posterior lo reescribió o abandonó
err-several-divergent = { $count } cambios son divergentes; indica uno con -r 'change_id(CHANGE)': { $changes }
err-not-a-copy = { $copy } no nombra una sola copia de { $change }
err-copy-descends = { $copy } desciende de otra copia; sus padres no pueden ser los de la solución
err-dragged-path = { $path } también cambiaría: mueve juntos un archivo y el directorio que lo sustituye
err-repository-moved = el repositorio cambió desde la operación { $op }; vuelve a listar los bloques
err-divergences-moved = el repositorio cambió desde la operación { $op }; vuelve a listar los cambios divergentes
err-not-listing-token = { $token } no es el token de una lista; vuelve a listar los cambios
err-listing-changed = los cambios difieren de la lista { $token }; vuelve a listar los cambios
err-git-in-progress = git { $command } no ha terminado; termínelo o cancélelo primero
err-index-conflicted = el índice contiene conflictos; resuélvalos primero
err-working-copy-moved = la copia de trabajo cambió desde la lista { $id }; vuelve a listar los cambios
err-cannot-sign = commit.gpgsign está activo y triad no puede firmar commits
err-git-no-identity = user.name y user.email no están definidos; git los necesita para hacer commits
err-git-staged-only = { $path } tiene un cambio en el índice que no está en disco; añádelo al índice o retíralo de él primero
err-git-head-not-restored = HEAD pasó al commit { $commit }, pero el índice no se escribió: { $index }; HEAD no pudo volver atrás: { $restore }
err-sparse-index = triad no puede leer un índice disperso; ejecuta git sparse-checkout reapply --no-sparse-index
-see-op-log = consulta jj op log
err-changed-since-absorb = el repositorio cambió desde la absorción, que no se deshace; { -see-op-log }
err-changed-since-split = el repositorio cambió desde la división, que no se deshace; { -see-op-log }
err-changed-since-preview = el repositorio cambió desde la vista previa en la operación { $op }; { -nothing-written }
err-changed-during-write = el repositorio cambió durante la escritura; { -nothing-written }; inténtalo de nuevo
err-same-file = no se puede guardar { $path }: ambos lados son este archivo, con cambios distintos
err-edited-while-stale = la copia de trabajo tiene cambios hechos mientras estaba desactualizada; ejecuta jj workspace update-stale para registrarlos
-nothing-written = no se ha escrito nada
err-conflict-changed = { $path } en { $change } cambió desde que triad lo leyó; { -nothing-written }
err-sides-changed = { $path }: jj releyó un conflicto de { $after } lados en lugar de uno de { $before }
err-jj-config-load = no se puede leer la configuración de jj { $path }: { $detail }
err-jj-config-id = { $path }: no es un id de configuración de jj
err-jj-config-value = { $key } en la configuración de jj: { $detail }
err-jj-config-value-in = { $path }: { $key } en la configuración de jj: { $detail }
err-jj-config-get = al leer un valor de configuración de jj
err-jj-config-set = al establecer un valor de configuración de jj
err-jj-config-find = al buscar la configuración de jj del repositorio o del espacio de trabajo
err-auto-track = `snapshot.auto-track = { $text }` no es un fileset
err-git-ignores = al leer los archivos de exclusión de git
err-jj-workspace = al cargar el espacio de trabajo de jj
err-needs-jj = { $command } necesita un repositorio jj
err-commit-changes-moved = los cambios del commit ahora son distintos; no se escribe nada
err-same-commit = el origen y el destino son el mismo commit
err-never-changed = ningún commit anterior a la copia de trabajo cambió { $path }
err-parallel-changes = varios commits paralelos fueron los últimos en cambiar { $path }: { $changes }. Indique el padre de uno con --rev: { $example }
err-not-conflicted = { $path } no tiene conflictos
err-still-conflicted = { $path } sigue con conflictos en la versión posterior
err-no-resolved-file = { $path } no es un archivo en la versión posterior
err-term-binary = { $path } es un archivo binario, así que triad no puede fusionarlo
err-term-not-text = { $path }: { $term } no es texto: { $detail }
err-term-not-a-file = { $path }: { $term } es un { $kind }; solo se pueden resolver conflictos de texto
err-kind-symlink = enlace simbólico
err-kind-submodule = submódulo
err-kind-directory = directorio
err-deleted-everywhere = { $path } está eliminado en todos los lados; no hay nada que fusionar
err-empty-or-deleted = { $path } está vacío en un lado y eliminado en otro; consérvalo o elimínalo a mano
err-conflict-moved = el conflicto cambió fuera de triad; el archivo queda como estaba
err-unstored-file = el archivo contiene cambios que el repositorio no ha almacenado; elimina el archivo a mano para descartarlos
err-resolved-in-tree = { $path } ya no tiene marcadores de conflicto en el árbol de trabajo; márcalo como resuelto o restaura sus marcadores para fusionarlo de nuevo
err-tree-not-text = { $path }: el archivo del árbol de trabajo no es texto ({ $detail }); restaura sus marcadores de conflicto o resuélvelo a mano
err-not-a-directory = { $path } no es un directorio
err-mixed = diff toma dos archivos o dos directorios: { $dir } es un directorio, { $other } no
err-overlap = no se pueden conservar a la vez { $file } y { $below }: { $file } sería un archivo y un directorio
err-index-changed = { $path } cambió en el índice de git desde que triad lo leyó; { -nothing-written }
err-head-changed = { $path } cambió en el HEAD de git desde que triad lo leyó; { -nothing-written }
err-file-changed = { $path } cambió en el disco desde que triad lo leyó; { -nothing-written }
err-changed-in-save = { $path } cambió en el disco mientras se guardaba y no se ha escrito; los archivos anteriores sí
err-behind-link = { $path } está detrás del enlace simbólico { $link }
err-needs-git = { $command } necesita un repositorio git; en un repositorio jj, usa { $instead }
-resolve-with-jj = resuelve con `jj resolve`
err-git-in-jj = { $path } es un repositorio jj, donde triad fusiona solo con la semántica de jj; { -resolve-with-jj }
err-git-in-jj-resolve = { $path } es el directorio de resolución de jj, donde triad fusiona solo con la semántica de jj; { -resolve-with-jj }
err-no-markers = no hay marcadores de conflicto
err-unclosed = línea { $line }: el conflicto no está cerrado
err-nested = línea { $line }: un conflicto empieza dentro de otro
err-out-of-order = línea { $line }: el marcador está fuera de orden
err-no-separator = línea { $line }: el conflicto termina antes de su =======
err-bad-diff-line = línea { $line }: una línea de diff no empieza ni por ' ', ni por '-' ni por '+'
err-marker-shape = línea { $line }: un conflicto necesita al menos dos lados y una base menos, hay { $sides } lados y { $bases } bases
err-mixed-arity = línea { $line }: un conflicto de { $found } lados tras conflictos de { $expected }
err-too-many-sides = línea { $line }: un conflicto de { $sides } lados; se leen como máximo { $max }
err-shape = una fusión necesita al menos dos lados y una base menos que lados, hay { $sides } lados y { $bases } bases
err-journal-header = el diario no tiene una línea de cabecera completa
err-journal-line = la línea { $index } del diario no se puede analizar: { $detail }
err-journal-version = el diario tiene el formato { $found }, no { $expected }
err-journal-inputs = el diario se escribió para otras entradas
err-journal-alignment = el diario se escribió para otra alineación de estas entradas, como una de otra versión de triad
err-journal-command = el comando { $index } del diario no se aplica: { $detail }
err-cannot-open-window = no se puede abrir la ventana: { $detail }
err-io-not-found = no existe el archivo o directorio
err-io-permission = permiso denegado
err-io-exists = el archivo ya existe
err-io-is-directory = es un directorio
err-io-not-directory = no es un directorio
err-io-full = no queda espacio en el dispositivo
err-io-read-only = el sistema de archivos es de solo lectura

## gpui-component's text

component-replace = Reemplazar
component-replace-all = Reemplazar todo
component-clear = Borrar

err-content-limit = el archivo tiene { $actual } bytes o más, más del límite de { $mib } MiB (max-file-size-mib)
err-marker-limit = marcadores de conflicto de { $width } caracteres de ancho ocuparían { $actual } bytes, más del límite de { $mib } MiB (max-file-size-mib)
