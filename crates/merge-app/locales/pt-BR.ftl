# The windows' text in Brazilian Portuguese. `en.ftl` is the reference: it says how counts and
# names work. Portuguese counts 0 and 1 as singular (`[one]`).

## About window

about-title = Sobre o triad
about-description = Mesclagem de três vias e comparação de duas vias
about-vcs-support = Feito para Jujutsu, com suporte completo a Git
about-version = Versão { $version }
about-build-commit = Commit { $commit }
about-build-commit-change = Commit { $commit }, alteração { $change }

## Window parts

result-title = Resultado
merge-toolbar = Ferramentas de mesclagem
diff-toolbar = Ferramentas de comparação
input-lines = Linhas de entrada
go-to-line-field = Número da linha
no-matches = Nenhuma ocorrência
close = Fechar
copy-message = Copiar mensagem
file-dialog-failed = Não é possível mostrar a caixa de diálogo de arquivos: { $error }
input-search-failed = Não é possível pesquisar: { $error }
origins-failed = Não é possível ler a origem das linhas: { $error }
watch-failed = Não é possível monitorar as alterações no disco: { $error }
settings-errors = O arquivo de configuração tem erros: { $errors }

## Save, cancel and restore questions

prompt-save-unresolved = Salvar com conflitos não resolvidos?
prompt-save-with-conflicts = Salvar com conflitos
prompt-keep-editing = Continuar editando
prompt-discard-detail = Nada é gravado. A mesclagem continua sem resolução no git ou jj.
prompt-discard = Descartar
prompt-cannot-write = Não é possível gravar a saída
prompt-cannot-record = O repositório não registrou o salvamento
prompt-no-output = Sem arquivo de saída.
prompt-quit = Sair
prompt-try-again = Tentar novamente
prompt-restore-session = Restaurar a sessão anterior?
prompt-restore-detail = Uma sessão anterior nestes arquivos terminou sem resolução. Suas escolhas e edições podem ser recuperadas.
prompt-restore = Restaurar
prompt-start-over = Recomeçar
prompt-cannot-restore = Não é possível restaurar a sessão
prompt-save-changes = Salvar as alterações?
prompt-close-choices = Fechar sem gravar as escolhas?
prompt-close-choices-detail = Descartar fecha a janela e não grava nada.
prompt-drop-fixes = Descartar suas correções nos arquivos?
prompt-drop-fixes-detail = Os arquivos são mesclados novamente sobre os outros pais.
prompt-converge-conflicts =
    { $count ->
        [one] Convergir com { $count } conflito?
       *[other] Convergir com { $count } conflitos?
    }
prompt-converge-conflicts-detail = Os commits mesclados mantêm os conflitos. Resolva-os depois com triad-merge stack.
prompt-refresh-choices = Listar as alterações de novo?
prompt-refresh-choices-detail = Atualizar descarta as escolhas feitas desde a última listagem.
prompt-cannot-save = Não é possível salvar o arquivo
prompt-cannot-open = Não é possível abrir o arquivo
prompt-ok = OK
prompt-changed-detail = Recarregue e perca suas edições, ou mantenha sua versão e salve por cima depois.
prompt-reload = Recarregar
prompt-output-changed-detail = Outro programa o alterou depois que a mesclagem foi aberta. Salvar e sair sobrescreve essas alterações.
prompt-keep-mine = Manter a minha
prompt-working-copy-stale = Salvo, mas a cópia de trabalho está desatualizada
prompt-working-copy-stale-detail = O jj não conseguiu atualizar os arquivos no disco. Corrija a causa, como uma pasta somente leitura, e depois atualize a cópia de trabalho.
prompt-index-left-alone = Salvo, mas o índice do git fica como estava
prompt-index-left-alone-detail = O conflito mudou fora do triad, por exemplo com git add ou git merge --abort. Execute git add para adicionar o resultado ao índice.
prompt-cannot-update-working-copy = Não é possível atualizar a cópia de trabalho
prompt-update-working-copy = Atualizar cópia de trabalho
prompt-not-now = Agora não
prompt-changed-on-disk = { $name } mudou no disco.
prompt-descendants-changed =
    { $count ->
        [one] Salvar altera os conflitos de { $count } descendente.
       *[other] Salvar altera os conflitos de { $count } descendentes.
    }
prompt-unresolved-detail =
    { $count ->
        [one] { $count } conflito mantém seus marcadores, então a mesclagem continua não resolvida.
       *[other] { $count } conflitos mantêm seus marcadores, então a mesclagem continua não resolvida.
    }
prompt-unresolved-detail-git =
    { $count ->
        [one] { $count } conflito mantém seus marcadores, então a mesclagem continua não resolvida. Depois, o git mergetool reverte o arquivo; execute-o de novo para restaurar esta sessão.
       *[other] { $count } conflitos mantêm seus marcadores, então a mesclagem continua não resolvida. Depois, o git mergetool reverte o arquivo; execute-o de novo para restaurar esta sessão.
    }

## Counts

count-commits =
    { $count ->
        [one] { $count } commit
       *[other] { $count } commits
    }
count-files =
    { $count ->
        [one] { $count } arquivo
       *[other] { $count } arquivos
    }
count-versions =
    { $count ->
        [one] { $count } versão
       *[other] { $count } versões
    }
count-hunks =
    { $count ->
        [one] { $count } trecho
       *[other] { $count } trechos
    }
changes-kept =
    { $count ->
        [one] { $kept } de { $count } alteração mantida
       *[other] { $kept } de { $count } alterações mantidas
    }
count-differences =
    { $count ->
        [one] { $count } diferença
       *[other] { $count } diferenças
    }
count-conflicts =
    { $count ->
        [one] { $count } conflito
       *[other] { $count } conflitos
    }
count-inherited-conflicts =
    { $count ->
        [one] { $count } conflito herdado
       *[other] { $count } conflitos herdados
    }
count-unchanged-lines =
    { $count ->
        [one] { $count } linha inalterada
       *[other] { $count } linhas inalteradas
    }
count-duplicated-blocks =
    { $count ->
        [one] { $count } bloco duplicado
       *[other] { $count } blocos duplicados
    }

## Conflicted commits (stack window)

no-paths = nenhum
stack-title = Commits com conflitos
stack-empty = Nenhum commit com conflitos
refresh = Atualizar
stack-preview = Prévia do salvamento
preview-running = Gerando prévia do salvamento…
working-copy = cópia de trabalho
no-description = (sem descrição)
commit-tooltip =
    ID da alteração: { $change }
    ID do commit: { $commit }
    Data: { $date }
inherited = (herdado)
inherited-from = (herdado de { $origin })
origin-divergent = (divergente)
origin-hidden = (oculto)
stack-resolved = { $path } resolvido em { $change }
stack-saved-conflicts = { $path } salvo em { $change } com conflitos
stack-error = A mesclagem de { $path } em { $change } terminou com um erro
stack-inherited = { $path } herda o conflito de { $origin }: resolva-o lá primeiro
stack-inherited-hidden = { $path } herda o conflito de { $origin }
preview-resolves = Salvar resolve o caminho em { $change }
preview-keeps = Salvar mantém conflitos em { $change }
preview-no-rebase = Nenhum descendente é rebaseado

## Status icons

status-added = Adicionado
status-modified = Modificado
status-deleted = Excluído
status-moved = Movido
status-copied = Copiado
status-conflicted = Em conflito

## Changed files (directory window)

dirs-title = Arquivos alterados
dirs-empty = Nenhum arquivo difere
dirs-against = { $files } em relação a { $rev }
file-added = adicionado
file-deleted = excluído
file-modified = modificado
file-renamed = renomeado de { $from }
file-copied = copiado de { $from }
file-from = de { $from }
file-undecodable = não decodificável
file-binary = binário
file-image = imagem
file-special = especial
file-label = { $path } { $change }
file-label-why = { $path } { $change }, { $why }
at-operation = @ na operação { $operation }
no-file = { $name } (sem arquivo)

## History window

history-title = Histórico de “{ $path }”
history-empty = Nenhuma versão
history-compare-current = Comparar com o arquivo atual
version-conflict = (conflito)
evolog-title = Versões de { $change }
interdiff-title = { $change } desde { $short }
dirs-since = { $files } desde { $short }
interdiff-rebased = { $change } em { $short }, com rebase
interdiff-version = { $change } em { $short }
evolog-no-difference = Nenhuma diferença em relação à versão atual
evolog-select-version = Selecione uma versão para ver o que a alteração editou desde então
version-absent = (ausente)
version-current = atual
version-no-changes = (sem alterações)
version-conflict-no-changes = (conflito, sem alterações)
version-other = (outro)

## Absorb window

absorb-title = Absorver
absorb-empty = Nada para absorver
absorb-done = Concluído
absorb-whole-path-refused = Um commit posterior muda este arquivo: envie-o para um commit mais recente ou novo
absorb-undo = Desfazer
absorb-undone = A absorção foi desfeita
absorb-send-to = Enviar para { $change }
absorb-dot-commit = O trecho { $number } vai para { $change }
absorb-dot-stays = O trecho { $number } fica em { $source }
absorb-new-commit = Commit novo { $commit }
absorb-send-to-new = Enviar para o commit novo { $commit }
absorb-dot-new = O trecho { $number } vai para o commit novo { $commit }
absorb-new-description = Descrição do commit novo { $commit }
absorb-blocked-change = O commit novo { $commit } não tem mudanças
absorb-blocked-description = O commit novo { $commit } não tem descrição
absorb-new-note = { $changes } movidas para { $commits }
count-new-commits =
    { $count ->
        [one] { $count } commit novo
       *[other] { $count } commits novos
    }
absorb-note = Absorção de { $hunks } em { $commits }
absorb-kept =
    { $count ->
        [one] { $count } trecho fica em { $source }
       *[other] { $count } trechos ficam em { $source }
    }
absorb-conflict = { $change } agora tem um conflito em { $paths }
absorb-conflict-gone = { $change } não tem mais conflito em { $paths }
absorb-conflict-help = Resolva com triad-merge stack ou desfaça a absorção com jj undo
absorb-conflict-short = Novo conflito em { $changes }: desfaça ou execute triad-merge stack
stays-in = Fica em { $source }
stays-no-commit = Fica em { $source }: nenhum commit sozinho escreveu suas linhas
stays-would-conflict = Fica em { $source }: causaria um conflito em { $change }
stays-whole-path = Fica em { $source }: um arquivo inteiro vai só para onde você o enviar
working-copy-stale = Cópia de trabalho desatualizada: jj workspace update-stale
index-left-alone = O conflito mudou fora do triad: o índice do git fica como estava
absorb-skipped = { $path } ignorado: { $reason }

## Split window

count-changes =
    { $count ->
        [one] { $count } alteração
       *[other] { $count } alterações
    }
split-title = Dividir em commits
split-write = Concluído
split-add = Adicionar commit
split-save = Salvar os commits e continuar
split-send-to = Enviar para o commit { $commit }
split-keep-in = Manter em { $change }
id-menu = Copiar ID
copy-change-id = Copiar ID da alteração
copy-commit-id = Copiar ID do commit
copy-operation-id = Copiar ID da operação
split-remove = Remover commit
split-remove-title = Remover o commit { $commit }?
absorb-remove-title = Remover o commit novo { $commit }?
remove-commit-detail = Alterações que voltam para { $source }: { $hunks }
remove-commit-answer = Remover
split-under = Sob @
split-parallel = Em paralelo
split-commit = Commit { $number }
split-description = Descrição do commit { $number }
split-note = Divisão de { $changes } em { $commits }
split-undone = A divisão foi desfeita
split-dot-commit = A alteração { $number } vai para o commit { $commit }
split-dot-stays = A alteração { $number } fica em { $change }
route-dot-divided = A mudança { $number } está dividida por linhas
route-count = { $target }: { $changes }
route-count-rest = { $changes } vão para { $commits }
count-other-commits =
    { $count ->
        [one] { $count } outro commit
       *[other] { $count } outros commits
    }
split-blocked-change = O commit { $commit } não tem alteração
split-blocked-description = O commit { $commit } não tem descrição
route-blocked-parallel = { $source } tem filhos: escolha “{ $under }” em vez de “{ $parallel }”

## Converge window
converge-changes =
    { $count ->
        [one] { $count } alteração divergente
       *[other] { $count } alterações divergentes
    }
converge-copies =
    { $count ->
        [one] { $count } cópia
       *[other] { $count } cópias
    }
converge-rebases =
    { $count ->
        [one] { $count } descendente é rebaseado
       *[other] { $count } descendentes são rebaseados
    }
converge-gains =
    { $count ->
        [one] { $count } recebe um conflito
       *[other] { $count } recebem um conflito
    }
converge-title = Convergir alterações divergentes
converge-write = Concluído
converge-write-tip =
    { $count ->
        [one] Converge { $count } alteração em uma operação
       *[other] Converge { $count } alterações em uma operação
    }
converge-empty = Nenhuma alteração divergente
converge-parents = Pais
converge-description = Descrição
converge-author = Autor
converge-choose-one = Escolha { $a }
converge-choose-two = Escolha { $a } e { $b }
converge-choose-three = Escolha { $a }, { $b } e { $c }
converge-the-parents = os pais
converge-the-description = a descrição
converge-the-author = o autor
converge-descriptions-differ = descrições diferentes
converge-same-both = igual nas duas cópias
converge-same-all = igual em todas as cópias
converge-copies-heading = Cópias
converge-reason = Motivo do agente: { $reason }
converge-no-result = Ainda sem resultado
converge-files =
    { $count ->
        [one] Commit mesclado: { $count } arquivo alterado
       *[other] Commit mesclado: { $count } arquivos alterados
    }
converge-age-now = agora mesmo
converge-age-minutes =
    { $count ->
        [one] há { $count } minuto
       *[other] há { $count } minutos
    }
converge-age-hours =
    { $count ->
        [one] há { $count } hora
       *[other] há { $count } horas
    }
converge-age-days =
    { $count ->
        [one] há { $count } dia
       *[other] há { $count } dias
    }
converge-use-parents = Usar os pais
converge-use-description = Usar a descrição
converge-use-author = Usar o autor
converge-take-parents = Coloca o commit mesclado sobre os pais de { $copy }. Isso pode mudar os arquivos.
converge-take-description = Usa só a descrição de { $copy }. Os arquivos não mudam.
converge-take-author = Usa só o autor de { $copy }. Os arquivos não mudam.
converge-parents-descend = Esta cópia descende de outra cópia; os pais dela não podem ser os pais do commit mesclado
converge-parents-first = Escolha os pais para ver os arquivos
converge-field = Descrição do commit mesclado
converge-field-prompt = Escolha ou digite uma descrição
converge-previewing = Gerando prévia da mesclagem…
converge-preview = Prévia: { $effects }
converge-moved = O repositório mudou desde a lista: atualize-a para convergir
converge-choice-gone = Uma cópia escolhida não existe mais: verifique os pais e o autor
converge-fix =
    { $count ->
        [one] Resolva o conflito: clique no arquivo vermelho
       *[other] Resolva { $count } conflitos: clique em cada arquivo vermelho
    }
converge-fixes-gone = A mesclagem mudou: corrija os arquivos novamente
converge-clean = Sem conflitos, sem descendentes para rebasear
converge-immutable = imutável
converge-not-in-revset = fora do revset
converge-no-difference = O commit mesclado não altera nenhum arquivo
converge-merged = Mesclados

## Open dialog

open-title-merge = Abrir uma mesclagem
open-title-diff = Abrir uma comparação
mode-merge = Mesclagem
mode-diff = Comparação
start-merge = Mesclar
start-diff = Comparar
slot-base = Base
slot-left = Esquerda
slot-right = Direita
slot-output = Saída
choose-base = Escolher o arquivo base
choose-left = Escolher o arquivo da esquerda
choose-right = Escolher o arquivo da direita
choose-output = Escolher o arquivo de saída
missing-slot = Escolha um arquivo para “{ $slot }”

## Menus

menu-settings = Configurações…
menu-save = Salvar
menu-save-and-exit = Salvar e sair
menu-save-copy-as = Salvar cópia como…
menu-cancel = Cancelar
menu-edit = Editar
menu-merge = Mesclagem
menu-go = Ir
menu-view = Exibir
menu-undo = Desfazer
menu-redo = Refazer
menu-find = Localizar…
menu-go-to-line = Ir para a linha…
menu-copy-as-patch = Copiar como patch
menu-copy-difference-as-patch = Copiar diferença como patch
menu-toggle-left = Alternar esquerda
menu-toggle-base = Alternar base
menu-toggle-right = Alternar direita
menu-clear-choice = Limpar escolha
menu-pick-selected-lines = Escolher linhas selecionadas
menu-take-base = Usar base
menu-take-left = Usar esquerda
menu-take-right = Usar direita
menu-take-left-then-right = Usar esquerda, depois direita
menu-take-right-then-left = Usar direita, depois esquerda
menu-take-sorted-union = Usar união ordenada
menu-take-left-all-unresolved = Usar a esquerda em todos os conflitos não resolvidos
menu-take-right-all-unresolved = Usar a direita em todos os conflitos não resolvidos
menu-take-whole-left = Usar todo o arquivo esquerdo
menu-take-whole-right = Usar todo o arquivo direito
menu-executable = Manter mudança do bit de execução
menu-carry-moved-edit = Levar a edição ao bloco movido
menu-drop-duplicate = Remover duplicata
menu-next-difference = Próxima diferença
menu-previous-difference = Diferença anterior
menu-next-conflict = Próximo conflito
menu-previous-conflict = Conflito anterior
menu-go-to-move-end = Ir à outra ponta da movimentação
menu-go-to-file-list = Ir à lista de arquivos
menu-base-pane = Painel base
menu-blame = Autoria
menu-syntax = Realce de sintaxe
menu-soft-wrap = Quebra automática de linha
menu-whitespace = Espaços em branco
menu-collapse-unchanged = Recolher linhas inalteradas
menu-unified = Unificada
menu-scroll-sync = Rolar resultado em sincronia

## Toolbar

tool-label-difference = Diferença
tool-label-conflict = Conflito
tool-label-left = Esquerda
tool-label-right = Direita
more = Mais
more-menu = Mais escolhas
more-base = Base
more-left-then-right = Esquerda, depois direita
more-right-then-left = Direita, depois esquerda
more-none = Nenhuma
tool-previous-difference = Diferença anterior
tool-next-difference = Próxima diferença
tool-previous-conflict = Conflito anterior
tool-next-conflict = Próximo conflito
tool-left = Alternar esquerda na região atual
tool-base = Alternar base na região atual
tool-right = Alternar direita na região atual
tool-left-then-right = Usar esquerda, depois direita na região atual
tool-right-then-left = Usar direita, depois esquerda na região atual
tool-clear = Limpar a escolha da região atual
tool-undo = Desfazer
tool-redo = Refazer
tool-base-pane = Mostrar ou ocultar o painel base
tool-find = Localizar
tool-go-to-line = Ir a uma linha do resultado
tool-syntax = Ligar ou desligar as cores de sintaxe
tool-soft-wrap = Ligar ou desligar a quebra automática de linha
tool-whitespace = Mostrar ou ocultar espaços em branco
tool-executable = Manter ou descartar a mudança do bit de execução

## Conflict badge and pick targets

pick-label = { $title } na região { $region } de { $regions }
pick-label-part = { $title } na região { $region } de { $regions }, em parte
pick-label-unresolved = { $title } na região { $region } de { $regions }, não resolvido
pick-label-inherited = { $title } na região { $region } de { $regions }, não resolvido, herdado
inherited-pill = herdado
line-pick-label = Linha { $line } de { $title }
badge-conflict = Conflito { $number } de { $count }
badge-sides = { $kept } de { $sides } lados
badge-all-resolved = todos resolvidos
badge-resolved-one = Conflito resolvido
badge-resolved-all = Todos os { $count } resolvidos
badge-unresolved-of = { $unresolved } de { $count } não resolvidos

## Panes

role-left = Esquerda
role-right = Direita
role-base = Base
role-side = Lado { $number }
role-base-of = Base { $number }
role-result = Resultado
role-parent = Pai
role-change = Alteração
role-selected = Seleção
selection-markers = Este arquivo contém marcadores de conflito: mantenha ou descarte cada conflito por inteiro
select-title = Selecionar alterações
select-title-stage = Adicionar alterações ao índice
select-title-unstage = Remover alterações do índice
select-title-discard = Descartar alterações
select-title-move = Mover alterações
select-title-restore = Restaurar alterações
select-note-stage = As alterações mantidas vão para o índice, e seus arquivos ficam como estão
select-note-unstage = As alterações descartadas saem do índice, e seus arquivos ficam como estão
select-note-discard = As alterações descartadas são removidas dos seus arquivos, e o git não guarda cópia delas
select-note-move = As alterações mantidas vão de { $source } para { $destination }, e as outras ficam em { $source }
select-note-restore = As alterações descartadas são removidas de { $source }
side-index = Índice
side-working-tree = Árvore de trabalho
left-out-conflict = { $path } ficou de fora: tem um conflito, que triad-merge resolve trata
left-out-submodule = { $path } ficou de fora: é um submódulo ou outro repositório
left-out-large = { $path } ficou de fora: passa de max-file-size-mib
left-out-link = { $path } ficou de fora: é um link simbólico, e core.symlinks está desativado
left-out-special = { $path } ficou de fora: não é um arquivo comum
files-list = Arquivos alterados
keep-all-files = Manter todos os arquivos
keep-file = Manter { $path }
file-kept = mantido
file-kept-part = mantido em parte
file-dropped = descartado
executable = executável
not-executable = não executável
whole-absent = Nenhum arquivo
whole-text = Texto, { $encoding }
whole-empty = Arquivo vazio
whole-binary = Arquivo binário
whole-large = Arquivo acima do limite de tamanho
whole-link = Link para { $target }
image-unknown = Não é uma imagem que esta janela possa mostrar
image-unreadable = Não é possível ler esta imagem: { $reason }
image-too-large = { $width } × { $height } pixels: acima do limite de { $max } pixels por lado
whole-bytes =
    { $count ->
        [one] { $count } byte
       *[other] { $count } bytes
    }
cell-line = { $title }, linha { $line }: { $text }
cell-no-line = { $title }, sem linha
cell-no-line-deleted = { $title }, sem linha: { $deleted }
placeholder-nothing =
    { $count ->
        [one] Nada escolhido ({ $count } linha descartada)
       *[other] Nada escolhido ({ $count } linhas descartadas)
    }
placeholder-deleted =
    { $count ->
        [one] { $count } linha excluída ({ $roles })
       *[other] { $count } linhas excluídas ({ $roles })
    }
lines-deleted =
    { $count ->
        [one] { $count } linha excluída
       *[other] { $count } linhas excluídas
    }
collapse-side = Recolher { $title }
expand-side = Expandir { $title }
previous-match = Ocorrência anterior em { $title }
next-match = Próxima ocorrência em { $title }
match-count = { $number } de { $count }
go-to-line-prompt = Ir para a linha (1–{ $last }):
go-to-line-current = Linha atual { $line } de { $last }
go-to-line-target = Ir para a linha { $line }
temporary-copy-banner = Cópias temporárias somente leitura do { $tool }: para editar a cópia de trabalho, execute triad-merge diff PATH
snapshot-failed-banner = Salvo, mas o jj não registrou o salvamento: { $error }
conflict-markers-file = Este arquivo contém marcadores de conflito: Resolver abre os lados dele na janela de mesclagem
conflict-markers-side = { $title } contém um conflito, mostrado aqui com os marcadores
resolve-conflict = Resolver
show-merge = Mostrar como mesclagem
show-diff = Mostrar como diff
resolve-here = { $path } contém um conflito, por isso abre aqui para ser resolvido
stored-merge = Somente leitura: o conflito em { $title }
resolved-merge = Somente leitura: o conflito em { $conflicted }, como { $resolved } o resolveu
resolved-merge-unmatched = Somente leitura: o conflito em { $conflicted }, como { $resolved } o resolveu, exceto conflitos com linhas vizinhas alteradas
read-failed-banner = Não foi possível recarregar { $name }, então o painel mantém seu texto: { $error }
output-changed-banner = { $name } mudou no disco: Salvar e sair o sobrescreve
copy-to-right = Copiar esta diferença para a direita
copy-to-left = Copiar esta diferença para a esquerda
initial-base = B
initial-left = E
initial-right = D
moved-to-base = Bloco movido: ir à outra ponta, linha { $line } da base
moved-to-left = Bloco movido: ir à outra ponta, linha { $line } da esquerda
moved-to-right = Bloco movido: ir à outra ponta, linha { $line } da direita
diff-pane-left = Esquerda: { $name }
diff-pane-right = Direita: { $name }
diff-pane-unified = Unificada: { $left } contra { $right }

## Status bar

repo-vcs = repo { $vcs }
repo-none = sem repo
mode = mesclagem { $vcs }
mode-word = mesclagem { $vcs } por palavra
encoding-utf8-bom = UTF-8 com BOM
encoding-utf16le-bom = UTF-16 LE com BOM
encoding-utf16be-bom = UTF-16 BE com BOM
encoding-utf8-as-windows-1252 = UTF-8 lido como Windows-1252
inputs-differ = { $encoding } (as entradas diferem)
word-merged =
    { $count ->
        [one] { $count } mesclado por palavra
       *[other] { $count } mesclados por palavra
    }
unresolved =
    { $count ->
        [one] { $count } não resolvido
       *[other] { $count } não resolvidos
    }
mixed-endings = finais de linha mistos
lookalike-character = { $code } { $name }, não é o ASCII { $ascii }
journal-off-shared = sem diário: esta mesclagem está aberta em outra janela
journal-off-unlocked = sem diário: não é possível bloqueá-lo
journal-off-kept = sem diário: o diário de uma sessão anterior é mantido para restauração
journal-off-full = sem diário: passou de { $mib } MiB
compare-whitespace = espaços em branco contam
compare-line-endings = finais de linha ignorados
compare-trailing = espaços em branco finais ignorados
compare-amount = quantidade de espaços em branco ignorada
compare-all = todos os espaços em branco ignorados
case-ignored = sem distinção de caixa
patterns-ignored = padrões ignorados
blank-lines-ignored = linhas em branco ignoradas
diverge-whitespace-jj = comparação de espaços difere do jj
diverge-case = sem distinção de caixa, ao contrário do { $vcs }
diverge-patterns = padrões ignorados, ao contrário do { $vcs }
diverge-same-change-git = alterações iguais mantidas, ao contrário do git
diverge-word-git = palavras mescladas, ao contrário do git
diverge-deep = conflitos divididos por dentro, ao contrário do { $vcs }
diverge-syntax = limites de sintaxe mantidos, ao contrário do { $vcs }
copy-saved =
    { $count ->
        [0] Cópia salva, resolvida
        [one] Cópia salva com { $count } conflito
       *[other] Cópia salva com { $count } conflitos
    }
saved-selection = Salvo
copy-saved-selection = Cópia salva
saved =
    { $count ->
        [0] Salvo, resolvido
        [one] Salvo com { $count } conflito
       *[other] Salvo com { $count } conflitos
    }

## Result pane's right-click menu

choice-none = Nenhuma
choice-base = Base
choice-left = Esquerda
choice-right = Direita
choice-left-then-right = Esquerda + direita
choice-right-then-left = Direita + esquerda
action-sorted-union = União ordenada
suggested = Sugestão: { $action }
suggested-carry = Sugestão: levar a edição de { $from } à linha { $line }
suggested-drop = Sugestão: remover a duplicata da linha { $line }
edit-cut = Recortar
edit-copy = Copiar
edit-paste = Colar
edit-select-all = Selecionar tudo

## Error details

err-cannot-read = não é possível ler { $path }: { $detail }
err-cannot-read-plain = não é possível ler { $path }
err-cannot-write = não é possível gravar { $path }: { $detail }
err-cannot-save = não é possível salvar { $path }: { $detail }
err-cannot-find = não é possível encontrar { $path }: { $detail }
err-in = { $path }: { $detail }
err-at-rev = { $path } em { $rev }: { $detail }
err-not-recorded = { $path } foi gravado, mas o repositório não registrou o salvamento: { $detail }
err-save-writing = um salvamento está gravando a mesclagem
err-no-output = a mesclagem não tem saída para gravar
err-save-running = há um salvamento em andamento
err-session-ended = a mesclagem terminou
err-read-only = a mesclagem é somente leitura
err-encode = { $encoding } não comporta { $character } (U+{ $code }) na linha { $line }
err-binary = arquivo binário: um byte NUL nos primeiros { $bytes } bytes
err-invalid-utf8 = UTF-8 inválido no byte { $offset }
err-invalid-utf16 = substituto UTF-16 sem par no byte { $offset }
err-odd-utf16 = arquivo UTF-16 com número ímpar de bytes
err-too-many-lines = o texto tem { $lines } linhas, acima do limite de { $limit } linhas (max-file-size-mib)
err-not-a-repository = { $path } não está dentro de um repositório git ou jj
err-not-utf8-path = { $path } não é um caminho UTF-8
err-no-working-copy = { $path } não tem cópia de trabalho
err-outside-repository = { $path } está fora do repositório
-run-update-stale = execute jj workspace update-stale e tente novamente
err-stale-file = { $path } no disco não corresponde a @; { -run-update-stale }
err-stale-workspace = a cópia de trabalho em { $path } está desatualizada; { -run-update-stale }
err-unknown-revision = revisão desconhecida { $rev }
err-ambiguous-revision = a revisão { $rev } é ambígua
err-shallow-history = o clone raso não tem histórico anterior ao commit { $commit } para encontrar a última alteração de { $path }; execute git fetch --unshallow e tente novamente
err-conflicted-at = { $path } tem conflitos em { $rev }
err-no-index = { $name } não tem índice
err-immutable = o commit { $rev } é imutável
err-not-conflicted-at = { $path } não tem conflitos em { $rev }
err-bad-config = { $key } tem o valor desconhecido { $value }
err-backend = { $context }: { $detail }
err-not-a-file-conflict = { $path } não é um conflito de arquivos
err-not-in-solution = { $path } não é um arquivo do commit mesclado
err-crossed-changes = uma cópia de { $change } descende de outra mudança divergente, e vice-versa; faça convergir uma só com -r 'change_id(CHANGE)'
err-unknown-operation = nenhuma operação { $op }: { $reason }
err-no-working-copy-at = o workspace não tem @ na operação { $op }
err-not-a-destination = { $rev } não é um ancestral mutável de @ em --into
err-whole-path-changed = a mudança { $change } entraria em conflito em { $commit }, que muda o caminho depois
err-lines-into-existing = mudança { $change }: um bloco com linhas escolhidas só pode ficar ou ir para um commit novo
err-not-a-hunk = a mudança { $change } não é um bloco; só um bloco tem linhas
err-no-line = a mudança { $change } não tem a linha { $side ->
        [removed] removida
       *[added] adicionada
    } { $line }
err-no-lines = mudança { $change }: o intervalo de linhas { $side ->
        [removed] removidas
       *[added] adicionadas
    } está vazio
err-no-change = nenhuma alteração { $change }; há { $count }
err-no-commit = nenhum commit { $commit }; há { $count }
err-empty-commit = o commit { $commit } não recebe nenhuma alteração
err-parallel-with-children = { $commit } tem filhos; --parallel divide apenas um commit sem filhos
err-hidden-source = { $rev } nomeia um commit oculto: uma operação posterior o reescreveu ou abandonou
err-several-divergent = { $count } mudanças são divergentes; indique uma com -r 'change_id(CHANGE)': { $changes }
err-not-a-copy = { $copy } não nomeia uma única cópia de { $change }
err-copy-descends = { $copy } descende de outra cópia; os pais dela não podem ser os da solução
err-dragged-path = { $path } também mudaria: mova juntos um arquivo e o diretório que o substitui
err-repository-moved = o repositório mudou desde a operação { $op }; liste os blocos novamente
err-divergences-moved = o repositório mudou desde a operação { $op }; liste as alterações divergentes novamente
err-not-listing-token = { $token } não é o token de uma listagem; liste as mudanças novamente
err-listing-changed = as mudanças diferem da listagem { $token }; liste as mudanças novamente
err-git-in-progress = git { $command } não terminou; termine ou cancele primeiro
err-index-conflicted = o índice contém conflitos; resolva-os primeiro
err-working-copy-moved = a cópia de trabalho mudou desde a lista { $id }; liste as alterações novamente
err-cannot-sign = commit.gpgsign está ativo, e o triad não consegue assinar commits
err-git-no-identity = user.name e user.email não estão definidos; o git precisa deles para commits
err-git-staged-only = { $path } tem uma alteração no índice que não está no disco; primeiro adicione-o ao índice ou remova-o dele
err-git-head-not-restored = HEAD passou para o commit { $commit }, mas o índice não foi gravado: { $index }; HEAD não pôde voltar: { $restore }
err-sparse-index = o triad não consegue ler um índice esparso; execute git sparse-checkout reapply --no-sparse-index
-see-op-log = consulte jj op log
err-changed-since-absorb = o repositório mudou desde a absorção, que não é desfeita; { -see-op-log }
err-changed-since-split = o repositório mudou desde a divisão, que não é desfeita; { -see-op-log }
err-changed-since-preview = o repositório mudou desde a prévia na operação { $op }; { -nothing-written }
err-changed-during-write = o repositório mudou durante a gravação; { -nothing-written }; tente novamente
err-same-file = não é possível salvar { $path }: os dois lados são este arquivo, com edições diferentes
err-edited-while-stale = a cópia de trabalho tem edições feitas enquanto estava desatualizada; execute jj workspace update-stale para registrá-las
-nothing-written = nada foi gravado
err-conflict-changed = { $path } em { $change } mudou desde que o triad o leu; { -nothing-written }
err-sides-changed = { $path }: o jj releu um conflito de { $after } lados em vez de um de { $before }
err-jj-config-load = não é possível ler a configuração do jj { $path }: { $detail }
err-jj-config-id = { $path }: não é um id de configuração do jj
err-jj-config-value = { $key } na configuração do jj: { $detail }
err-jj-config-value-in = { $path }: { $key } na configuração do jj: { $detail }
err-jj-config-get = ao ler um valor de configuração do jj
err-jj-config-set = ao definir um valor de configuração do jj
err-jj-config-find = ao procurar a configuração do jj do repositório ou do workspace
err-auto-track = `snapshot.auto-track = { $text }` não é um fileset
err-git-ignores = ao ler os arquivos de exclusão do git
err-jj-workspace = ao carregar o workspace do jj
err-needs-jj = { $command } precisa de um repositório jj
err-commit-changes-moved = as alterações do commit agora são diferentes; nada é gravado
err-same-commit = a origem e o destino são o mesmo commit
err-never-changed = nenhum commit antes da cópia de trabalho alterou { $path }
err-parallel-changes = vários commits paralelos foram os últimos a alterar { $path }: { $changes }. Informe o pai de um deles com --rev: { $example }
err-not-conflicted = { $path } não tem conflitos
err-still-conflicted = { $path } ainda tem conflitos na versão posterior
err-no-resolved-file = { $path } não é um arquivo na versão posterior
err-term-binary = { $path } é um arquivo binário, então o triad não pode mesclá-lo
err-term-not-text = { $path }: { $term } não é texto: { $detail }
err-term-not-a-file = { $path }: { $term } é um { $kind }; só conflitos de texto podem ser resolvidos
err-kind-symlink = link simbólico
err-kind-submodule = submódulo
err-kind-directory = diretório
err-deleted-everywhere = { $path } foi excluído em todos os lados; nada a mesclar
err-empty-or-deleted = { $path } está vazio em um lado e excluído em outro; mantenha-o ou exclua-o manualmente
err-conflict-moved = o conflito mudou fora do triad; o arquivo fica como estava
err-unstored-file = o arquivo contém alterações que o repositório não armazenou; exclua o arquivo manualmente para descartá-las
err-resolved-in-tree = { $path } não tem mais marcadores de conflito na árvore de trabalho; marque-o como resolvido ou restaure seus marcadores para mesclá-lo de novo
err-tree-not-text = { $path }: o arquivo da árvore de trabalho não é texto ({ $detail }); restaure seus marcadores de conflito ou resolva-o manualmente
err-not-a-directory = { $path } não é um diretório
err-mixed = diff recebe dois arquivos ou dois diretórios: { $dir } é um diretório, { $other } não
err-overlap = não é possível manter { $file } e { $below } ao mesmo tempo: { $file } seria um arquivo e um diretório
err-index-changed = { $path } mudou no índice do git desde que o triad o leu; { -nothing-written }
err-head-changed = { $path } mudou no HEAD do git desde que o triad o leu; { -nothing-written }
err-file-changed = { $path } mudou no disco desde que o triad o leu; { -nothing-written }
err-changed-in-save = { $path } mudou no disco durante o salvamento e não foi gravado; os arquivos anteriores foram
err-behind-link = { $path } está atrás do link simbólico { $link }
err-needs-git = { $command } precisa de um repositório git; em um repositório jj, use { $instead }
-resolve-with-jj = resolva com `jj resolve`
err-git-in-jj = { $path } é um repositório jj, onde o triad mescla apenas com a semântica do jj; { -resolve-with-jj }
err-git-in-jj-resolve = { $path } é o diretório de resolução do jj, onde o triad mescla apenas com a semântica do jj; { -resolve-with-jj }
err-no-markers = nenhum marcador de conflito
err-unclosed = linha { $line }: o conflito não está fechado
err-nested = linha { $line }: um conflito começa dentro de outro
err-out-of-order = linha { $line }: o marcador está fora de ordem
err-no-separator = linha { $line }: o conflito termina antes do seu =======
err-bad-diff-line = linha { $line }: uma linha de diff não começa com ' ', '-' nem '+'
err-marker-shape = linha { $line }: um conflito precisa de pelo menos dois lados e uma base a menos, encontrados { $sides } lados e { $bases } bases
err-mixed-arity = linha { $line }: um conflito de { $found } lados após conflitos de { $expected }
err-too-many-sides = linha { $line }: um conflito de { $sides } lados; no máximo { $max } são lidos
err-shape = uma mesclagem precisa de pelo menos dois lados e uma base a menos que os lados, encontrados { $sides } lados e { $bases } bases
err-journal-header = o diário não tem uma linha de cabeçalho completa
err-journal-line = a linha { $index } do diário não pode ser analisada: { $detail }
err-journal-version = o diário tem o formato { $found }, não { $expected }
err-journal-inputs = o diário foi gravado para outras entradas
err-journal-alignment = o diário foi gravado para outro alinhamento destas entradas, como um de outra versão do triad
err-journal-command = o comando { $index } do diário não se aplica: { $detail }
err-cannot-open-window = não é possível abrir a janela: { $detail }
err-io-not-found = arquivo ou diretório inexistente
err-io-permission = permissão negada
err-io-exists = o arquivo já existe
err-io-is-directory = é um diretório
err-io-not-directory = não é um diretório
err-io-full = não há espaço no dispositivo
err-io-read-only = o sistema de arquivos é somente leitura

## gpui-component's text

component-replace = Substituir
component-replace-all = Substituir tudo
component-clear = Limpar

err-content-limit = o arquivo tem { $actual } bytes ou mais, acima do limite de { $mib } MiB (max-file-size-mib)
err-marker-limit = marcadores de conflito com { $width } caracteres de largura ocupariam { $actual } bytes, acima do limite de { $mib } MiB (max-file-size-mib)
