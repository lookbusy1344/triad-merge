# The windows' text in traditional Chinese. `en.ftl` is the reference: it says how counts and
# names work. Chinese has one plural form, so counts need no selector.

## About window

about-title = 關於 triad
about-description = 三方合併與雙向比較
about-vcs-support = 為 Jujutsu 打造，完整支援 Git
about-version = 版本 { $version }
about-build-commit = 提交 { $commit }
about-build-commit-change = 提交 { $commit }，變更 { $change }

## Window parts

result-title = 結果
merge-toolbar = 合併工具
diff-toolbar = 比較工具
input-lines = 輸入行
go-to-line-field = 行號
no-matches = 無相符項目
close = 關閉
copy-message = 複製訊息
file-dialog-failed = 無法顯示檔案對話方塊：{ $error }
input-search-failed = 無法搜尋：{ $error }
origins-failed = 無法讀取行來源：{ $error }
watch-failed = 無法監視磁碟上的變更：{ $error }
settings-errors = 設定檔有錯誤：{ $errors }

## Save, cancel and restore questions

prompt-save-unresolved = 要在衝突未解決時儲存嗎？
prompt-save-with-conflicts = 連同衝突儲存
prompt-keep-editing = 繼續編輯
prompt-discard-detail = 捨棄不會寫入任何內容，合併在 git 或 jj 中仍未解決。
prompt-discard = 捨棄
prompt-cannot-write = 無法寫入輸出
prompt-cannot-record = 儲存庫未記錄此次儲存
prompt-no-output = 此視窗沒有輸出檔案。
prompt-quit = 結束
prompt-try-again = 重試
prompt-restore-session = 要還原上一個工作階段嗎？
prompt-restore-detail = 上次處理這些檔案的工作階段未解決就結束了。可以還原當時的選擇與編輯。
prompt-restore = 還原
prompt-start-over = 重新開始
prompt-cannot-restore = 無法還原工作階段
prompt-save-changes = 要儲存變更嗎？
prompt-close-choices = 不寫入選擇就關閉嗎？
prompt-close-choices-detail = 捨棄會關閉視窗，不寫入任何內容。
prompt-drop-fixes = 捨棄對檔案的修正？
prompt-drop-fixes-detail = 檔案將在其他父提交之上重新合併。
prompt-converge-conflicts = 保留 { $count } 個衝突並收斂？
prompt-converge-conflicts-detail = 合併後的提交會保留衝突。之後可用 triad-merge stack 解決。
prompt-refresh-choices = 重新列出變更嗎？
prompt-refresh-choices-detail = 重新整理會捨棄上次列出之後所做的選擇。
prompt-cannot-save = 無法儲存檔案
prompt-cannot-open = 無法開啟檔案
prompt-ok = 好
prompt-changed-detail = 重新載入並捨棄你的編輯，或保留你的版本稍後覆寫儲存。
prompt-reload = 重新載入
prompt-output-changed-detail = 合併開啟後，另一個程式修改了它。儲存並結束會覆寫這些修改。
prompt-keep-mine = 保留我的
prompt-working-copy-stale = 已儲存，但工作副本已過時
prompt-working-copy-stale-detail = jj 無法更新磁碟上的檔案。請先修正原因，例如唯讀資料夾，然後更新工作副本。
prompt-index-left-alone = 已儲存，但 git 索引維持不變
prompt-index-left-alone-detail = 衝突在 triad 之外發生了變化，例如 git add 或 git merge --abort。請執行 git add 暫存結果。
prompt-cannot-update-working-copy = 無法更新工作副本
prompt-update-working-copy = 更新工作副本
prompt-not-now = 稍後再說
prompt-changed-on-disk = { $name } 在磁碟上已變更。
prompt-descendants-changed = 儲存會改變 { $count } 個後代的衝突。
prompt-unresolved-detail = { $count } 個衝突保留標記，因此合併仍未解決。
prompt-unresolved-detail-git = { $count } 個衝突保留標記，因此合併仍未解決。之後 git mergetool 會還原該檔案；再次執行它即可還原此工作階段。

## Counts

count-commits = { $count } 個提交
count-files = { $count } 個檔案
count-versions = { $count } 個版本
count-hunks = { $count } 個差異區塊
changes-kept = 已保留 { $kept }/{ $count } 處變更
count-differences = { $count } 處差異
count-conflicts = { $count } 個衝突
count-inherited-conflicts = { $count } 個繼承的衝突
count-unchanged-lines = { $count } 行未變更
count-duplicated-blocks = { $count } 個重複區塊

## Conflicted commits (stack window)

no-paths = 無
stack-title = 有衝突的提交
stack-empty = 沒有有衝突的提交
refresh = 重新整理
stack-preview = 預覽儲存
preview-running = 正在預覽儲存…
working-copy = 工作副本
no-description = （未設定描述）
commit-tooltip =
    變更 ID：{ $change }
    提交 ID：{ $commit }
    日期：{ $date }
inherited = （繼承）
inherited-from = （繼承自 { $origin }）
origin-divergent = （分歧）
origin-hidden = （隱藏）
stack-resolved = 已在 { $change } 中解決 { $path }
stack-saved-conflicts = 已在 { $change } 中連同衝突儲存 { $path }
stack-error = { $change } 中 { $path } 的合併以錯誤結束
stack-inherited = { $path } 繼承了 { $origin } 的衝突：請先在那裡解決
stack-inherited-hidden = { $path } 繼承了 { $origin } 的衝突
preview-resolves = 儲存會解決 { $change } 中的此路徑
preview-keeps = 儲存後 { $change } 中仍有衝突
preview-no-rebase = 沒有後代被重定基底

## Status icons

status-added = 已新增
status-modified = 已修改
status-deleted = 已刪除
status-moved = 已移動
status-copied = 已複製
status-conflicted = 有衝突

## Changed files (directory window)

dirs-title = 已變更的檔案
dirs-empty = 沒有不同的檔案
dirs-against = { $files }，比較 { $rev }
file-added = 已新增
file-deleted = 已刪除
file-modified = 已修改
file-renamed = 重新命名自 { $from }
file-copied = 複製自 { $from }
file-from = 來自 { $from }
file-undecodable = 無法解碼
file-binary = 二進位
file-image = 影像
file-special = 特殊檔案
file-label = { $path } { $change }
file-label-why = { $path } { $change }，{ $why }
at-operation = 操作 { $operation } 時的 @
no-file = { $name }（無檔案）

## History window

history-title = 「{ $path }」的歷史
history-empty = 沒有版本
history-compare-current = 與目前檔案比較
version-conflict = （衝突）
evolog-title = { $change } 的版本
interdiff-title = 自 { $short } 以來的 { $change }
dirs-since = { $files }，自 { $short } 以來
interdiff-rebased = { $short } 時的 { $change }（已重定基底）
interdiff-version = { $short } 時的 { $change }
evolog-no-difference = 與目前版本沒有差異
evolog-select-version = 選擇一個版本，查看此後該變更編輯了什麼
version-absent = （不存在）
version-current = 目前
version-no-changes = （無變更）
version-conflict-no-changes = （衝突，無變更）
version-other = （其他）

## Absorb window

absorb-title = 吸收
absorb-empty = 沒有可吸收的內容
absorb-done = 完成
absorb-whole-path-refused = 後面的提交會變更此檔案：請把它傳送到較新的提交或新提交
absorb-undo = 復原
absorb-undone = 已復原吸收
absorb-send-to = 傳送到 { $change }
absorb-dot-commit = 差異區塊 { $number } 進入 { $change }
absorb-dot-stays = 差異區塊 { $number } 留在 { $source }
absorb-new-commit = 新提交 { $commit }
absorb-send-to-new = 送到新提交 { $commit }
absorb-dot-new = 區塊 { $number } 進入新提交 { $commit }
absorb-new-description = 新提交 { $commit } 的描述
absorb-blocked-change = 新提交 { $commit } 沒有變更
absorb-blocked-description = 新提交 { $commit } 沒有描述
absorb-new-note = 已將 { $changes } 移入 { $commits }
count-new-commits = { $count } 個新提交
absorb-note = 已將 { $hunks } 吸收到 { $commits } 中
absorb-kept = { $count } 個差異區塊留在 { $source } 中
absorb-conflict = { $change } 現在在 { $paths } 中有衝突
absorb-conflict-gone = { $change } 在 { $paths } 中不再有衝突
absorb-conflict-help = 請用 triad-merge stack 解決，或用 jj undo 復原吸收
absorb-conflict-short = { $changes } 有新衝突：請復原，或執行 triad-merge stack
stays-in = 留在 { $source }
stays-no-commit = 留在 { $source }：沒有單一提交寫下它的全部行
stays-would-conflict = 留在 { $source }：會在 { $change } 中衝突
stays-whole-path = 留在 { $source }：整個檔案只去你傳送到的地方
working-copy-stale = 工作副本已過時：請執行 jj workspace update-stale
index-left-alone = 衝突在 triad 之外發生了變化：git 索引維持不變
absorb-skipped = 已略過 { $path }：{ $reason }

## Split window

count-changes = { $count } 處變更
split-title = 拆分成多個提交
split-write = 完成
split-add = 新增提交
split-save = 儲存提交並繼續
split-send-to = 傳送到提交 { $commit }
split-keep-in = 保留在 { $change }
id-menu = 複製 ID
copy-change-id = 複製變更 ID
copy-commit-id = 複製提交 ID
copy-operation-id = 複製操作 ID
split-remove = 移除提交
split-remove-title = 移除提交 { $commit }？
absorb-remove-title = 移除新提交 { $commit }？
remove-commit-detail = 回到 { $source } 的變更：{ $hunks }
remove-commit-answer = 移除
split-under = @ 之下
split-parallel = 並列
split-commit = 提交 { $number }
split-description = 提交 { $number } 的描述
split-note = 已將 { $changes } 拆分為 { $commits }
split-undone = 已復原拆分
split-dot-commit = 變更 { $number } 進入提交 { $commit }
split-dot-stays = 變更 { $number } 留在 { $change }
route-dot-divided = 變更 { $number } 按行拆分
route-count = { $target }：{ $changes }
route-count-rest = { $changes }進入其他 { $commits }
count-other-commits = { $count } 個提交
split-blocked-change = 提交 { $commit } 沒有變更
split-blocked-description = 提交 { $commit } 沒有描述
route-blocked-parallel = { $source } 有子提交：請選擇「{ $under }」，而不是「{ $parallel }」

## Converge window
converge-changes = { $count } 個分歧的變更
converge-copies = { $count } 個副本
converge-rebases = { $count } 個後代將重定基底
converge-gains = { $count } 個將出現衝突
converge-title = 收斂分歧的變更
converge-write = 完成
converge-write-tip = 在一次操作中收斂 { $count } 個變更
converge-empty = 沒有分歧的變更
converge-parents = 父提交
converge-description = 描述
converge-author = 作者
converge-choose-one = 請選擇{ $a }
converge-choose-two = 請選擇{ $a }和{ $b }
converge-choose-three = 請選擇{ $a }、{ $b }和{ $c }
converge-the-parents = 父提交
converge-the-description = 描述
converge-the-author = 作者
converge-descriptions-differ = 描述不同
converge-same-both = 兩個副本相同
converge-same-all = 所有副本相同
converge-copies-heading = 副本
converge-reason = 代理的理由：{ $reason }
converge-no-result = 尚無結果
converge-files = 合併後的提交：變更了 { $count } 個檔案
converge-age-now = 剛剛
converge-age-minutes = { $count } 分鐘前
converge-age-hours = { $count } 小時前
converge-age-days = { $count } 天前
converge-use-parents = 使用父提交
converge-use-description = 使用描述
converge-use-author = 使用作者
converge-take-parents = 將合併後的提交放在 { $copy } 的父提交之上，檔案可能會改變。
converge-take-description = 僅採用 { $copy } 的描述，檔案保持不變。
converge-take-author = 僅採用 { $copy } 的作者，檔案保持不變。
converge-parents-descend = 此副本是另一個副本的後代；它的父提交不能作為合併後的提交的父提交
converge-parents-first = 選擇父提交以檢視檔案
converge-field = 合併後的提交的描述
converge-field-prompt = 選擇或輸入描述
converge-previewing = 正在預覽合併…
converge-preview = 預覽：{ $effects }
converge-moved = 列出之後儲存庫已變更：請重新整理後再收斂
converge-choice-gone = 所選的副本已不存在：請檢查父提交和作者
converge-fix = 請解決 { $count } 個衝突：點擊紅色檔案
converge-fixes-gone = 合併已變更：請重新修正檔案
converge-clean = 沒有衝突，沒有需要重定基底的後代
converge-immutable = 不可變
converge-not-in-revset = 不在 revset 中
converge-no-difference = 合併後的提交未變更任何檔案
converge-merged = 已合併

## Open dialog

open-title-merge = 開啟合併
open-title-diff = 開啟比較
mode-merge = 合併
mode-diff = 比較
start-merge = 合併
start-diff = 比較
slot-base = 基準
slot-left = 左側
slot-right = 右側
slot-output = 輸出
choose-base = 選擇基準檔案
choose-left = 選擇左側檔案
choose-right = 選擇右側檔案
choose-output = 選擇輸出檔案
missing-slot = 請為「{ $slot }」選擇檔案

## Menus

menu-settings = 設定…
menu-save = 儲存
menu-save-and-exit = 儲存並結束
menu-save-copy-as = 另存副本…
menu-cancel = 取消
menu-edit = 編輯
menu-merge = 合併
menu-go = 前往
menu-view = 顯示方式
menu-undo = 復原
menu-redo = 重做
menu-find = 尋找…
menu-go-to-line = 前往行…
menu-copy-as-patch = 複製為修補檔
menu-copy-difference-as-patch = 將差異複製為修補檔
menu-toggle-left = 切換左側
menu-toggle-base = 切換基準
menu-toggle-right = 切換右側
menu-clear-choice = 清除選擇
menu-pick-selected-lines = 選取所選行
menu-take-base = 採用基準
menu-take-left = 採用左側
menu-take-right = 採用右側
menu-take-left-then-right = 先左後右
menu-take-right-then-left = 先右後左
menu-take-sorted-union = 採用排序聯集
menu-take-left-all-unresolved = 在所有未解決的衝突中採用左側
menu-take-right-all-unresolved = 在所有未解決的衝突中採用右側
menu-take-whole-left = 採用整個左側檔案
menu-take-whole-right = 採用整個右側檔案
menu-executable = 保留可執行位元變更
menu-carry-moved-edit = 將編輯帶到移動的區塊
menu-drop-duplicate = 刪除重複
menu-next-difference = 下一處差異
menu-previous-difference = 上一處差異
menu-next-conflict = 下一個衝突
menu-previous-conflict = 上一個衝突
menu-go-to-move-end = 前往移動的另一端
menu-go-to-file-list = 前往檔案清單
menu-base-pane = 基準窗格
menu-blame = 追溯
menu-syntax = 語法突顯
menu-soft-wrap = 自動換行
menu-whitespace = 顯示空白字元
menu-collapse-unchanged = 摺疊未變更的行
menu-unified = 統一差異檢視
menu-scroll-sync = 同步結果捲動

## Toolbar

tool-label-difference = 差異
tool-label-conflict = 衝突
tool-label-left = 左側
tool-label-right = 右側
more = 更多
more-menu = 更多選擇
more-base = 基準
more-left-then-right = 先左後右
more-right-then-left = 先右後左
more-none = 無
tool-previous-difference = 上一處差異
tool-next-difference = 下一處差異
tool-previous-conflict = 上一個衝突
tool-next-conflict = 下一個衝突
tool-left = 在目前區域切換左側
tool-base = 在目前區域切換基準
tool-right = 在目前區域切換右側
tool-left-then-right = 在目前區域採用先左後右
tool-right-then-left = 在目前區域採用先右後左
tool-clear = 清除目前區域的選擇
tool-undo = 復原
tool-redo = 重做
tool-base-pane = 顯示或隱藏基準窗格
tool-find = 尋找
tool-go-to-line = 前往結果中的某一行
tool-syntax = 開啟或關閉語法色彩
tool-soft-wrap = 開啟或關閉自動換行
tool-whitespace = 顯示或隱藏空白字元
tool-executable = 保留或放棄可執行位元變更

## Conflict badge and pick targets

pick-label = { $title }，第 { $region }/{ $regions } 個區域
pick-label-part = { $title }，第 { $region }/{ $regions } 個區域，部分
pick-label-unresolved = { $title }，第 { $region }/{ $regions } 個區域，未解決
pick-label-inherited = { $title }，第 { $region }/{ $regions } 個區域，未解決，繼承
inherited-pill = 繼承
line-pick-label = { $title }，第 { $line } 行
badge-conflict = 衝突 { $number }/{ $count }
badge-sides = { $kept }/{ $sides } 方
badge-all-resolved = 全部已解決
badge-resolved-one = 衝突已解決
badge-resolved-all = { $count } 個全部已解決
badge-unresolved-of = { $unresolved }/{ $count } 未解決

## Panes

role-left = 左側
role-right = 右側
role-base = 基準
role-side = 第 { $number } 方
role-base-of = 基準 { $number }
role-result = 結果
role-parent = 父版本
role-change = 變更
role-selected = 所選
selection-markers = 此檔案含有衝突標記：請整體保留或放棄每個衝突
select-title = 選取變更
select-title-stage = 暫存變更
select-title-unstage = 取消暫存變更
select-title-discard = 捨棄變更
select-title-move = 移動變更
select-title-restore = 還原變更
select-note-stage = 保留的變更會進入索引，你的檔案維持原樣
select-note-unstage = 放棄的變更會移出索引，你的檔案維持原樣
select-note-discard = 放棄的變更會從檔案中刪除，git 不保留副本
select-note-move = 保留的變更會從 { $source } 移到 { $destination }，其餘的留在 { $source }
select-note-restore = 放棄的變更會從 { $source } 中刪除
side-index = 索引
side-working-tree = 工作樹
left-out-conflict = 已略過 { $path }：它有衝突，請使用 triad-merge resolve
left-out-submodule = 已略過 { $path }：它是子模組或另一個儲存庫
left-out-large = 已略過 { $path }：它超過 max-file-size-mib
left-out-link = 已略過 { $path }：它是符號連結，而 core.symlinks 已關閉
left-out-special = 已略過 { $path }：它不是一般檔案
files-list = 已變更的檔案
keep-all-files = 保留所有檔案
keep-file = 保留 { $path }
file-kept = 已保留
file-kept-part = 部分保留
file-dropped = 已放棄
executable = 可執行
not-executable = 不可執行
whole-absent = 無檔案
whole-text = 文字，{ $encoding }
whole-empty = 空檔案
whole-binary = 二進位檔案
whole-large = 超出大小限制的檔案
whole-link = 指向 { $target } 的連結
image-unknown = 不是此視窗能顯示的影像
image-unreadable = 無法讀取此影像：{ $reason }
image-too-large = { $width } × { $height } 像素：超過每邊 { $max } 像素的上限
whole-bytes =
    { $count ->
       *[other] { $count } 位元組
    }
cell-line = { $title }，第 { $line } 行：{ $text }
cell-no-line = { $title }，無此行
cell-no-line-deleted = { $title }，無此行：{ $deleted }
placeholder-nothing = 未選擇（捨棄 { $count } 行）
placeholder-deleted = 已刪除 { $count } 行（{ $roles }）
lines-deleted = 已刪除 { $count } 行
collapse-side = 摺疊 { $title }
expand-side = 展開 { $title }
previous-match = { $title } 中的上一個相符項目
next-match = { $title } 中的下一個相符項目
match-count = { $number }/{ $count }
go-to-line-prompt = 前往行（1–{ $last }）：
go-to-line-current = 目前第 { $line } 行，共 { $last } 行
go-to-line-target = 前往第 { $line } 行
temporary-copy-banner = 來自 { $tool } 的唯讀暫存副本：若要編輯工作副本，請執行 triad-merge diff PATH
snapshot-failed-banner = 已儲存，但 jj 未記錄此次儲存：{ $error }
conflict-markers-file = 此檔案含有衝突標記：按「解決」可在合併視窗中開啟其各方內容
conflict-markers-side = { $title } 含有衝突，此處以標記形式顯示
resolve-conflict = 解決
show-merge = 以合併顯示
show-diff = 以差異顯示
resolve-here = { $path } 含有衝突，因此在此處開啟以解決
stored-merge = 唯讀：{ $title } 中的衝突
resolved-merge = 唯讀：{ $conflicted } 中的衝突，依 { $resolved } 的解決方式顯示
resolved-merge-unmatched = 唯讀：{ $conflicted } 中的衝突，依 { $resolved } 的解決方式顯示（相鄰行被修改的衝突除外）
read-failed-banner = 無法重新載入 { $name }，窗格保留其文字：{ $error }
output-changed-banner = { $name } 在磁碟上被修改：儲存並結束會覆寫它
copy-to-right = 將此差異複製到右側
copy-to-left = 將此差異複製到左側
initial-base = 基
initial-left = 左
initial-right = 右
moved-to-base = 移動的區塊：前往其另一端，基準第 { $line } 行
moved-to-left = 移動的區塊：前往其另一端，左側第 { $line } 行
moved-to-right = 移動的區塊：前往其另一端，右側第 { $line } 行
diff-pane-left = 左側：{ $name }
diff-pane-right = 右側：{ $name }
diff-pane-unified = 統一差異檢視：{ $left } 與 { $right } 比較

## Status bar

repo-vcs = { $vcs } 儲存庫
repo-none = 無儲存庫
mode = { $vcs } 合併
mode-word = { $vcs } 逐詞合併
encoding-utf8-bom = UTF-8 含 BOM
encoding-utf16le-bom = UTF-16 LE 含 BOM
encoding-utf16be-bom = UTF-16 BE 含 BOM
encoding-utf8-as-windows-1252 = 以 Windows-1252 讀取的 UTF-8
inputs-differ = { $encoding }（輸入不同）
word-merged = { $count } 處逐詞合併
unresolved = { $count } 個未解決
mixed-endings = 換行字元混用
lookalike-character = { $code } { $name }（不是 ASCII { $ascii }）
journal-off-shared = 無日誌：此合併已在另一個視窗中開啟
journal-off-unlocked = 無日誌：無法鎖定日誌
journal-off-kept = 無日誌：保留先前工作階段的日誌以供還原
journal-off-full = 無日誌：日誌超過了 { $mib } MiB
compare-whitespace = 空白有意義
compare-line-endings = 忽略換行字元
compare-trailing = 忽略行尾空白
compare-amount = 忽略空白數量
compare-all = 忽略所有空白
case-ignored = 忽略大小寫
patterns-ignored = 忽略模式
blank-lines-ignored = 忽略空行
diverge-whitespace-jj = 空白比較方式與 jj 不同
diverge-case = 忽略大小寫，與 { $vcs } 不同
diverge-patterns = 忽略模式，與 { $vcs } 不同
diverge-same-change-git = 保留相同變更，與 git 不同
diverge-word-git = 逐詞合併，與 git 不同
diverge-deep = 衝突內部拆分，與 { $vcs } 不同
diverge-syntax = 保留語法邊界，與 { $vcs } 不同
copy-saved =
    { $count ->
        [0] 副本已儲存，已解決
       *[other] 副本已儲存，含 { $count } 個衝突
    }
saved-selection = 已儲存
copy-saved-selection = 已儲存副本
saved =
    { $count ->
        [0] 已儲存，已解決
       *[other] 已儲存，含 { $count } 個衝突
    }

## Result pane's right-click menu

choice-none = 無
choice-base = 基準
choice-left = 左側
choice-right = 右側
choice-left-then-right = 左側 + 右側
choice-right-then-left = 右側 + 左側
action-sorted-union = 排序聯集
suggested = 建議：{ $action }
suggested-carry = 建議：將{ $from }的編輯帶到第 { $line } 行
suggested-drop = 建議：刪除第 { $line } 行的重複
edit-cut = 剪下
edit-copy = 拷貝
edit-paste = 貼上
edit-select-all = 全選

## Error details

err-cannot-read = 無法讀取 { $path }：{ $detail }
err-cannot-read-plain = 無法讀取 { $path }
err-cannot-write = 無法寫入 { $path }：{ $detail }
err-cannot-save = 無法儲存 { $path }：{ $detail }
err-cannot-find = 找不到 { $path }：{ $detail }
err-in = { $path }：{ $detail }
err-at-rev = { $rev } 中的 { $path }：{ $detail }
err-not-recorded = { $path } 已寫入，但儲存庫未記錄此次儲存：{ $detail }
err-save-writing = 正在儲存合併
err-no-output = 合併沒有可寫入的輸出
err-save-running = 正在儲存
err-session-ended = 合併已結束
err-read-only = 此合併為唯讀
err-encode = { $encoding } 無法容納第 { $line } 行的 { $character }（U+{ $code }）
err-binary = 二進位檔案：前 { $bytes } 個位元組中有 NUL 位元組
err-invalid-utf8 = 位元組偏移量 { $offset } 處的 UTF-8 無效
err-invalid-utf16 = 第 { $offset } 位元組處有未配對的 UTF-16 代理字元
err-odd-utf16 = 位元組數為奇數的 UTF-16 檔案
err-too-many-lines = 文字有 { $lines } 行，超過 { $limit } 行上限（max-file-size-mib）
err-not-a-repository = { $path } 不在 git 或 jj 儲存庫中
err-not-utf8-path = { $path } 不是 UTF-8 路徑
err-no-working-copy = { $path } 沒有工作副本
err-outside-repository = { $path } 在儲存庫之外
-run-update-stale = 請執行 jj workspace update-stale 後重試
err-stale-file = 磁碟上的 { $path } 與 @ 不一致；{ -run-update-stale }
err-stale-workspace = { $path } 中的工作副本已過時；{ -run-update-stale }
err-unknown-revision = 未知的修訂 { $rev }
err-ambiguous-revision = 修訂 { $rev } 有歧義
err-shallow-history = 淺層複製沒有提交 { $commit } 之前的歷史，無法找到 { $path } 的最後變更；請執行 git fetch --unshallow 後重試
err-conflicted-at = { $path } 在 { $rev } 中有衝突
err-no-index = { $name } 沒有索引
err-immutable = 提交 { $rev } 不可變更
err-not-conflicted-at = { $path } 在 { $rev } 中沒有衝突
err-bad-config = { $key } 的值 { $value } 未知
err-backend = { $context }：{ $detail }
err-not-a-file-conflict = { $path } 不是檔案之間的衝突
err-not-in-solution = { $path } 不是合併後的提交中的檔案
err-crossed-changes = { $change } 的副本與另一個分歧變更的副本互為後代；請單獨收斂其中一個：-r 'change_id(CHANGE)'
err-unknown-operation = 沒有操作 { $op }：{ $reason }
err-no-working-copy-at = 工作區在操作 { $op } 時沒有 @
err-not-a-destination = --into 中的 { $rev } 不是 @ 的可變祖先
err-whole-path-changed = 變更 { $change } 會在 { $commit } 中衝突，該提交之後變更了它的路徑
err-lines-into-existing = 變更 { $change }：選了行的差異區塊只能留下或進入新提交
err-not-a-hunk = 變更 { $change } 不是差異區塊；只有差異區塊有行
err-no-line = 變更 { $change } 沒有{ $side ->
        [removed] 刪除的
       *[added] 新增的
    }第 { $line } 行
err-no-lines = 變更 { $change }：{ $side ->
        [removed] 刪除的
       *[added] 新增的
    }行的範圍為空
err-no-change = 沒有變更 { $change }；共有 { $count } 個
err-no-commit = 沒有提交 { $commit }；共有 { $count } 個
err-empty-commit = 提交 { $commit } 沒有分到任何變更
err-parallel-with-children = { $commit } 有子提交；--parallel 只拆分沒有子提交的提交
err-hidden-source = { $rev } 指向隱藏的提交：後來的操作已重寫或放棄了它
err-several-divergent = 有 { $count } 個分歧的變更；請用 -r 'change_id(CHANGE)' 指定一個：{ $changes }
err-not-a-copy = { $copy } 未指定 { $change } 的唯一副本
err-copy-descends = { $copy } 是另一個副本的後代；其父提交不能作為解決結果的父提交
err-dragged-path = { $path } 也會改變：請將檔案和取代它的目錄一起移動
err-repository-moved = 自操作 { $op } 以來儲存庫已變更；請重新列出差異區塊
err-divergences-moved = 自操作 { $op } 以來儲存庫已變更；請重新列出分歧的變更
err-not-listing-token = { $token } 不是清單的權杖；請重新列出變更
err-listing-changed = 變更與清單 { $token } 不同；請重新列出變更
err-git-in-progress = git { $command } 尚未完成；請先完成或中止它
err-index-conflicted = 索引中有衝突；請先解決
err-working-copy-moved = 自清單 { $id } 以來工作副本已變更；請重新列出變更
err-cannot-sign = commit.gpgsign 已開啟，而 triad 無法為提交簽名
err-git-no-identity = 未設定 user.name 和 user.email；git 提交需要它們
err-git-staged-only = { $path } 有不在磁碟上的已暫存變更；請先暫存或取消暫存
err-git-head-not-restored = HEAD 已移動到提交 { $commit }，但索引未寫入：{ $index }；HEAD 無法復原：{ $restore }
err-sparse-index = triad 無法讀取稀疏索引；請執行 git sparse-checkout reapply --no-sparse-index
-see-op-log = 請查看 jj op log
err-changed-since-absorb = 吸收之後儲存庫已變更，因此未復原；{ -see-op-log }
err-changed-since-split = 拆分之後儲存庫已變更，因此未復原；{ -see-op-log }
err-changed-since-preview = 自操作 { $op } 的預覽以來儲存庫已變更；{ -nothing-written }
err-changed-during-write = 寫入期間儲存庫已變更；{ -nothing-written }；請重試
err-same-file = 無法儲存 { $path }：兩側是同一個檔案，且編輯不同
err-edited-while-stale = 工作副本含有在過時期間所做的編輯；請執行 jj workspace update-stale 以記錄它們
-nothing-written = 未寫入任何內容
err-conflict-changed = { $change } 中的 { $path } 在 triad 讀取後已變更；{ -nothing-written }
err-sides-changed = { $path }：原本有 { $before } 方的衝突，經 jj 重新讀取後變成了 { $after } 方
err-jj-config-load = 無法讀取 jj 設定 { $path }：{ $detail }
err-jj-config-id = { $path }：不是 jj 設定 ID
err-jj-config-value = jj 設定中的 { $key }：{ $detail }
err-jj-config-value-in = { $path }：jj 設定中的 { $key }：{ $detail }
err-jj-config-get = 讀取 jj 設定值
err-jj-config-set = 設定 jj 設定值
err-jj-config-find = 尋找儲存庫或工作區的 jj 設定
err-auto-track = `snapshot.auto-track = { $text }` 不是 fileset
err-git-ignores = 讀取 git 的忽略檔案
err-jj-workspace = 載入 jj 工作區
err-needs-jj = { $command } 需要 jj 儲存庫
err-commit-changes-moved = 提交的變更已不同；未寫入任何內容
err-same-commit = 來源和目標是同一個提交
err-never-changed = 工作副本之前沒有提交變更過 { $path }
err-parallel-changes = 多個平行提交最後變更了 { $path }：{ $changes }。請用 --rev 指定其中一個的父提交：{ $example }
err-not-conflicted = { $path } 沒有衝突
err-still-conflicted = { $path } 在較新的版本中仍有衝突
err-no-resolved-file = { $path } 在較新的版本中不是檔案
err-term-binary = { $path } 是二進位檔案，triad 無法合併
err-term-not-text = { $path }：{ $term } 不是文字：{ $detail }
err-term-not-a-file = { $path }：{ $term } 是{ $kind }；只能解決文字衝突
err-kind-symlink = 符號連結
err-kind-submodule = 子模組
err-kind-directory = 目錄
err-deleted-everywhere = { $path } 在每一方都已刪除；沒有可合併的內容
err-empty-or-deleted = { $path } 在一方為空，在另一方已刪除；請手動保留或刪除該檔案
err-conflict-moved = 衝突在 triad 之外發生了變化；檔案維持不變
err-unstored-file = 檔案含有儲存庫尚未儲存的變更；如要捨棄，請手動刪除該檔案
err-resolved-in-tree = { $path } 在工作樹中已沒有衝突標記；請將其標記為已解決，或放回標記以重新合併
err-tree-not-text = { $path }：工作樹中的檔案不是文字（{ $detail }）；請放回衝突標記，或手動解決
err-not-a-directory = { $path } 不是目錄
err-mixed = diff 需要兩個檔案或兩個目錄：{ $dir } 是目錄，{ $other } 不是
err-overlap = 無法同時保留 { $file } 和 { $below }：{ $file } 會既是檔案又是目錄
err-index-changed = triad 讀取後，{ $path } 在 git 索引中已變更；{ -nothing-written }
err-head-changed = triad 讀取後，{ $path } 在 git 的 HEAD 中已變更；{ -nothing-written }
err-file-changed = triad 讀取後，{ $path } 在磁碟上已變更；{ -nothing-written }
err-changed-in-save = { $path } 在儲存期間於磁碟上已變更，未寫入；其之前的檔案已寫入
err-behind-link = { $path } 位於符號連結 { $link } 之後
err-needs-git = { $command } 需要 git 儲存庫；在 jj 儲存庫中請使用 { $instead }
-resolve-with-jj = 請用 `jj resolve` 解決
err-git-in-jj = { $path } 是 jj 儲存庫，triad 在此只按 jj 的語意合併；{ -resolve-with-jj }
err-git-in-jj-resolve = { $path } 是 jj 的解決目錄，triad 在此只按 jj 的語意合併；{ -resolve-with-jj }
err-no-markers = 沒有衝突標記
err-unclosed = 第 { $line } 行：衝突未關閉
err-nested = 第 { $line } 行：衝突在另一個衝突內部開始
err-out-of-order = 第 { $line } 行：標記順序錯誤
err-no-separator = 第 { $line } 行：衝突在其 ======= 之前結束
err-bad-diff-line = 第 { $line } 行：diff 行不以 ' '、'-' 或 '+' 開頭
err-marker-shape = 第 { $line } 行：衝突至少需要兩方，且基準比方數少一個，實際為 { $sides } 方、{ $bases } 個基準
err-mixed-arity = 第 { $line } 行：在 { $expected } 方的衝突之後出現 { $found } 方的衝突
err-too-many-sides = 第 { $line } 行：衝突有 { $sides } 方；最多讀取 { $max } 方
err-shape = 合併至少需要兩方，且基準比方數少一個，實際為 { $sides } 方、{ $bases } 個基準
err-journal-header = 日誌沒有完整的標頭行
err-journal-line = 無法解析日誌第 { $index } 行：{ $detail }
err-journal-version = 日誌格式為 { $found }，而不是 { $expected }
err-journal-inputs = 日誌是為其他輸入寫的
err-journal-alignment = 日誌是為這些輸入的另一種對齊寫的，例如來自另一個版本的 triad
err-journal-command = 無法套用日誌中的命令 { $index }：{ $detail }
err-cannot-open-window = 無法開啟視窗：{ $detail }
err-io-not-found = 沒有該檔案或目錄
err-io-permission = 權限被拒
err-io-exists = 檔案已存在
err-io-is-directory = 這是一個目錄
err-io-not-directory = 不是目錄
err-io-full = 裝置上沒有剩餘空間
err-io-read-only = 檔案系統為唯讀

## gpui-component's text

component-replace = 取代
component-replace-all = 全部取代
component-clear = 清除

err-content-limit = 檔案有 { $actual } 位元組或更多，超過 { $mib } MiB 上限（max-file-size-mib）
err-marker-limit = 寬 { $width } 個字元的衝突標記將佔用 { $actual } 位元組，超過 { $mib } MiB 上限（max-file-size-mib）
