# The windows' text in Japanese. `en.ftl` is the reference: it says how counts and names
# work. Japanese has one plural form, so counts need no selector.

## About window

about-title = triad について
about-description = 3 方向マージと 2 方向比較
about-vcs-support = Jujutsu 向けに設計、Git も完全サポート
about-version = バージョン { $version }
about-build-commit = コミット { $commit }
about-build-commit-change = コミット { $commit }、変更 { $change }

## Window parts

result-title = 結果
merge-toolbar = マージツール
diff-toolbar = 比較ツール
input-lines = 入力行
go-to-line-field = 行番号
no-matches = 一致なし
close = 閉じる
copy-message = メッセージをコピー
file-dialog-failed = ファイルダイアログを表示できません: { $error }
input-search-failed = 検索できません: { $error }
origins-failed = 行の由来を読み取れません: { $error }
watch-failed = ディスク上の変更を監視できません: { $error }
settings-errors = 設定ファイルにエラーがあります: { $errors }

## Save, cancel and restore questions

prompt-save-unresolved = 未解決の競合を残したまま保存しますか？
prompt-save-with-conflicts = 競合を残して保存
prompt-keep-editing = 編集を続ける
prompt-discard-detail = 破棄すると何も書き込まれず、マージは git または jj で未解決のままです。
prompt-discard = 破棄
prompt-cannot-write = 出力を書き込めません
prompt-cannot-record = リポジトリが保存を記録しませんでした
prompt-no-output = このウィンドウには出力ファイルがありません。
prompt-quit = 終了
prompt-try-again = 再試行
prompt-restore-session = 前回のセッションを復元しますか？
prompt-restore-detail = これらのファイルの前回のセッションは未解決のまま終了しました。選択と編集を復元できます。
prompt-restore = 復元
prompt-start-over = 最初からやり直す
prompt-cannot-restore = セッションを復元できません
prompt-save-changes = 変更を保存しますか？
prompt-close-choices = 選択を書き込まずに閉じますか？
prompt-close-choices-detail = 破棄するとウィンドウを閉じ、何も書き込みません。
prompt-drop-fixes = ファイルの修正を破棄しますか？
prompt-drop-fixes-detail = ファイルは別の親の上で再びマージされます。
prompt-converge-conflicts = { $count } 件の競合を残して収束しますか？
prompt-converge-conflicts-detail = マージしたコミットに競合が残ります。後で triad-merge stack で解決してください。
prompt-refresh-choices = 変更を一覧し直しますか？
prompt-refresh-choices-detail = 更新すると、前回の一覧以降の選択を破棄します。
prompt-cannot-save = ファイルを保存できません
prompt-cannot-open = ファイルを開けません
prompt-ok = OK
prompt-changed-detail = 再読み込みして編集を破棄するか、自分の版を保持して後で上書き保存します。
prompt-reload = 再読み込み
prompt-output-changed-detail = マージを開いた後に別のプログラムが変更しました。保存して終了すると、その変更を上書きします。
prompt-keep-mine = 自分の版を保持
prompt-working-copy-stale = 保存しましたが、作業コピーが古くなっています
prompt-working-copy-stale-detail = jj はディスク上のファイルを更新できませんでした。読み取り専用のフォルダーなどの原因を直してから、作業コピーを更新してください。
prompt-index-left-alone = 保存しましたが、git のインデックスはそのままです
prompt-index-left-alone-detail = git add や git merge --abort などで、triad の外で競合が変わりました。結果をステージするには git add を実行してください。
prompt-cannot-update-working-copy = 作業コピーを更新できません
prompt-update-working-copy = 作業コピーを更新
prompt-not-now = 後で
prompt-changed-on-disk = { $name } がディスク上で変更されました。
prompt-descendants-changed = 保存すると { $count } 個の子孫コミットの競合が変わります。
prompt-unresolved-detail = { $count } 件の競合がマーカーを残すため、マージは未解決のままです。
prompt-unresolved-detail-git = { $count } 件の競合がマーカーを残すため、マージは未解決のままです。その後 git mergetool がファイルを元に戻すので、もう一度実行するとこのセッションを復元できます。

## Counts

count-commits = { $count } 件のコミット
count-files = { $count } 個のファイル
count-versions = { $count } 個のバージョン
count-hunks = { $count } 個のハンク
changes-kept = { $count } 件中 { $kept } 件の変更を保持
count-differences = { $count } 件の差分
count-conflicts = { $count } 件の競合
count-inherited-conflicts = 継承した競合 { $count } 件
count-unchanged-lines = 変更のない { $count } 行
count-duplicated-blocks = { $count } 個の重複ブロック

## Conflicted commits (stack window)

no-paths = なし
stack-title = 競合のあるコミット
stack-empty = 競合のあるコミットはありません
refresh = 更新
stack-preview = 保存をプレビュー
preview-running = 保存をプレビュー中…
working-copy = 作業コピー
no-description = （説明なし）
commit-tooltip =
    変更 ID: { $change }
    コミット ID: { $commit }
    日付: { $date }
inherited = （継承）
inherited-from = （{ $origin } から継承）
origin-divergent = （分岐）
origin-hidden = （非表示）
stack-resolved = { $change } の { $path } を解決しました
stack-saved-conflicts = { $change } の { $path } を競合を残して保存しました
stack-error = { $change } の { $path } のマージはエラーで終了しました
stack-inherited = { $path } は { $origin } から競合を引き継いでいます: 先にそちらで解決してください
stack-inherited-hidden = { $path } は { $origin } から競合を引き継いでいます
preview-resolves = 保存すると { $change } のこのパスは解決します
preview-keeps = 保存しても { $change } に競合が残ります
preview-no-rebase = リベースされる子孫コミットはありません

## Status icons

status-added = 追加
status-modified = 変更
status-deleted = 削除
status-moved = 移動
status-copied = コピー
status-conflicted = 競合

## Changed files (directory window)

dirs-title = 変更されたファイル
dirs-empty = 異なるファイルはありません
dirs-against = { $files }（{ $rev } と比較）
file-added = 追加
file-deleted = 削除
file-modified = 変更
file-renamed = { $from } から名前変更
file-copied = { $from } からコピー
file-from = { $from } から
file-undecodable = デコード不可
file-binary = バイナリ
file-image = 画像
file-special = 特殊ファイル
file-label = { $path } { $change }
file-label-why = { $path } { $change }、{ $why }
at-operation = 操作 { $operation } 時点の @
no-file = { $name }（ファイルなし）

## History window

history-title = 「{ $path }」の履歴
history-empty = バージョンはありません
history-compare-current = 現在のファイルと比較
version-conflict = （競合）
evolog-title = { $change } のバージョン
interdiff-title = { $short } 以降の { $change }
dirs-since = { $files }（{ $short } 以降）
interdiff-rebased = { $short } 時点の { $change }（リベース済み）
interdiff-version = { $short } 時点の { $change }
evolog-no-difference = 現在のバージョンとの差分はありません
evolog-select-version = バージョンを選ぶと、それ以降の変更の編集を表示します
version-absent = （なし）
version-current = 現在
version-no-changes = （変更なし）
version-conflict-no-changes = （競合、変更なし）
version-other = （その他）

## Absorb window

absorb-title = 吸収
absorb-empty = 吸収するものはありません
absorb-done = 完了
absorb-whole-path-refused = 後のコミットがこのファイルを変更します: より新しいコミットか新しいコミットに送ってください
absorb-undo = 元に戻す
absorb-undone = 吸収を元に戻しました
absorb-send-to = { $change } に送る
absorb-dot-commit = ハンク { $number } は { $change } へ
absorb-dot-stays = ハンク { $number } は { $source } に残る
absorb-new-commit = 新しいコミット { $commit }
absorb-send-to-new = 新しいコミット { $commit } に送る
absorb-dot-new = ハンク { $number } は新しいコミット { $commit } に入ります
absorb-new-description = 新しいコミット { $commit } の説明
absorb-blocked-change = 新しいコミット { $commit } に変更がありません
absorb-blocked-description = 新しいコミット { $commit } に説明がありません
absorb-new-note = { $changes } を { $commits } に移動しました
count-new-commits = { $count } 個の新しいコミット
absorb-note = { $hunks } を { $commits } に吸収しました
absorb-kept = { $count } 個のハンクは { $source } に残ります
absorb-conflict = { $change } の { $paths } に競合が発生しました
absorb-conflict-gone = { $change } の { $paths } の競合はなくなりました
absorb-conflict-help = triad-merge stack で解決するか、jj undo で吸収を元に戻してください
absorb-conflict-short = { $changes } に新しい競合: 元に戻すか、triad-merge stack を実行してください
stays-in = { $source } に残ります
stays-no-commit = { $source } に残ります: その行を書いたコミットが 1 つに定まりません
stays-would-conflict = { $source } に残ります: { $change } で競合します
stays-whole-path = { $source } に残ります: ファイル全体は送った先にだけ移ります
working-copy-stale = 作業コピーが古くなっています: jj workspace update-stale
index-left-alone = triad の外で競合が変わりました: git のインデックスはそのままです
absorb-skipped = { $path } をスキップ: { $reason }

## Split window

count-changes = { $count } 件の変更
split-title = コミットに分割
split-write = 完了
split-add = コミットを追加
split-save = コミットを保存して続行
split-send-to = コミット { $commit } に送る
split-keep-in = { $change } に残す
id-menu = ID をコピー
copy-change-id = 変更 ID をコピー
copy-commit-id = コミット ID をコピー
copy-operation-id = 操作 ID をコピー
split-remove = コミットを削除
split-remove-title = コミット { $commit } を削除しますか？
absorb-remove-title = 新しいコミット { $commit } を削除しますか？
remove-commit-detail = { $source } に戻る変更: { $hunks }
remove-commit-answer = 削除
split-under = @ の下
split-parallel = 並列
split-commit = コミット { $number }
split-description = コミット { $number } の説明
split-note = { $changes } を { $commits } に分割しました
split-undone = 分割を元に戻しました
split-dot-commit = 変更 { $number } はコミット { $commit } へ
split-dot-stays = 変更 { $number } は { $change } に残る
route-dot-divided = 変更 { $number } は行ごとに分かれています
route-count = { $target }：{ $changes }
route-count-rest = { $changes }は他の{ $commits }へ
count-other-commits = { $count } 件のコミット
split-blocked-change = コミット { $commit } に変更がありません
split-blocked-description = コミット { $commit } に説明がありません
route-blocked-parallel = { $source } に子があります。「{ $parallel }」ではなく「{ $under }」を選択してください

## Converge window
converge-changes = 分岐した変更 { $count } 件
converge-copies = { $count } 個のコピー
converge-rebases = { $count } 個の子孫をリベース
converge-gains = { $count } 個に競合が発生
converge-title = 分岐した変更を収束
converge-write = 完了
converge-write-tip = { $count } 件の変更を 1 回の操作で収束します
converge-empty = 分岐した変更はありません
converge-parents = 親
converge-description = 説明
converge-author = 作者
converge-choose-one = { $a }を選択してください
converge-choose-two = { $a }と{ $b }を選択してください
converge-choose-three = { $a }、{ $b }、{ $c }を選択してください
converge-the-parents = 親
converge-the-description = 説明
converge-the-author = 作者
converge-descriptions-differ = 説明が異なります
converge-same-both = 両方のコピーで同じ
converge-same-all = すべてのコピーで同じ
converge-copies-heading = コピー
converge-reason = エージェントの理由: { $reason }
converge-no-result = 結果はまだありません
converge-files = マージしたコミット: { $count } 個のファイルを変更
converge-age-now = たった今
converge-age-minutes = { $count } 分前
converge-age-hours = { $count } 時間前
converge-age-days = { $count } 日前
converge-use-parents = 親を使用
converge-use-description = 説明を使用
converge-use-author = 作者を使用
converge-take-parents = マージしたコミットを { $copy } の親の上に置きます。ファイルが変わることがあります。
converge-take-description = { $copy } の説明だけを使います。ファイルは変わりません。
converge-take-author = { $copy } の作者だけを使います。ファイルは変わりません。
converge-parents-descend = このコピーは別のコピーの子孫なので、その親をマージしたコミットの親にできません
converge-parents-first = ファイルを表示するには親を選択してください
converge-field = マージしたコミットの説明
converge-field-prompt = 説明を選択または入力
converge-previewing = マージをプレビュー中…
converge-preview = プレビュー: { $effects }
converge-moved = 一覧の後にリポジトリが変わりました: 収束するには更新してください
converge-choice-gone = 選択したコピーがなくなりました: 親と作者を確認してください
converge-fix = { $count } 件の競合を解決してください: 赤いファイルをクリック
converge-fixes-gone = マージが変わりました: ファイルをもう一度修正してください
converge-clean = 競合なし、リベースする子孫なし
converge-immutable = 変更不可
converge-not-in-revset = revset の対象外
converge-no-difference = マージしたコミットはファイルを変更しません
converge-merged = マージ済み

## Open dialog

open-title-merge = マージを開く
open-title-diff = 比較を開く
mode-merge = マージ
mode-diff = 比較
start-merge = マージ
start-diff = 比較
slot-base = ベース
slot-left = 左
slot-right = 右
slot-output = 出力
choose-base = ベースファイルを選択
choose-left = 左のファイルを選択
choose-right = 右のファイルを選択
choose-output = 出力ファイルを選択
missing-slot = 「{ $slot }」のファイルを選択してください

## Menus

menu-settings = 設定…
menu-save = 保存
menu-save-and-exit = 保存して終了
menu-save-copy-as = コピーを別名で保存…
menu-cancel = キャンセル
menu-edit = 編集
menu-merge = マージ
menu-go = 移動
menu-view = 表示
menu-undo = 元に戻す
menu-redo = やり直す
menu-find = 検索…
menu-go-to-line = 行へ移動…
menu-copy-as-patch = パッチとしてコピー
menu-copy-difference-as-patch = 差分をパッチとしてコピー
menu-toggle-left = 左を切り替え
menu-toggle-base = ベースを切り替え
menu-toggle-right = 右を切り替え
menu-clear-choice = 選択を解除
menu-pick-selected-lines = 選択した行を採用
menu-take-base = ベースを採用
menu-take-left = 左を採用
menu-take-right = 右を採用
menu-take-left-then-right = 左、次に右を採用
menu-take-right-then-left = 右、次に左を採用
menu-take-sorted-union = ソートした和集合を採用
menu-take-left-all-unresolved = 未解決の競合すべてで左を採用
menu-take-right-all-unresolved = 未解決の競合すべてで右を採用
menu-take-whole-left = 左のファイル全体を採用
menu-take-whole-right = 右のファイル全体を採用
menu-executable = 実行ビットの変更を残す
menu-carry-moved-edit = 編集を移動先のブロックへ反映
menu-drop-duplicate = 重複を削除
menu-next-difference = 次の差分
menu-previous-difference = 前の差分
menu-next-conflict = 次の競合
menu-previous-conflict = 前の競合
menu-go-to-move-end = 移動元と移動先を切り替え
menu-go-to-file-list = ファイル一覧へ
menu-base-pane = ベースペイン
menu-blame = 行の由来
menu-syntax = シンタックスハイライト
menu-soft-wrap = ソフトラップ
menu-whitespace = 空白を表示
menu-collapse-unchanged = 変更のない行を折りたたむ
menu-unified = 統合表示
menu-scroll-sync = 結果のスクロールを同期

## Toolbar

tool-label-difference = 差分
tool-label-conflict = 競合
tool-label-left = 左
tool-label-right = 右
more = その他
more-menu = その他の選択
more-base = ベース
more-left-then-right = 左、次に右
more-right-then-left = 右、次に左
more-none = なし
tool-previous-difference = 前の差分
tool-next-difference = 次の差分
tool-previous-conflict = 前の競合
tool-next-conflict = 次の競合
tool-left = 現在の領域で左を切り替え
tool-base = 現在の領域でベースを切り替え
tool-right = 現在の領域で右を切り替え
tool-left-then-right = 現在の領域で左、次に右を採用
tool-right-then-left = 現在の領域で右、次に左を採用
tool-clear = 現在の領域の選択を解除
tool-undo = 元に戻す
tool-redo = やり直す
tool-base-pane = ベースペインの表示を切り替え
tool-find = 検索
tool-go-to-line = 結果の行へ移動
tool-syntax = 構文の色分けを切り替え
tool-soft-wrap = ソフトラップを切り替え
tool-whitespace = 空白の表示を切り替え
tool-executable = 実行ビットの変更を残す、または捨てる

## Conflict badge and pick targets

pick-label = { $title }、領域 { $region }/{ $regions }
pick-label-part = { $title }、領域 { $region }/{ $regions }、一部
pick-label-unresolved = { $title }、領域 { $region }/{ $regions }、未解決
pick-label-inherited = { $title }、領域 { $region }/{ $regions }、未解決、継承
inherited-pill = 継承
line-pick-label = { $title }、{ $line } 行目
badge-conflict = 競合 { $number }/{ $count }
badge-sides = { $kept }/{ $sides } 側
badge-all-resolved = すべて解決済み
badge-resolved-one = 競合を解決済み
badge-resolved-all = { $count } 件すべて解決済み
badge-unresolved-of = { $unresolved }/{ $count } 件未解決

## Panes

role-left = 左
role-right = 右
role-base = ベース
role-side = サイド { $number }
role-base-of = ベース { $number }
role-result = 結果
role-parent = 親
role-change = 変更
role-selected = 選択結果
selection-markers = このファイルには競合マーカーがあります: 競合は丸ごと残すか捨ててください
select-title = 変更を選択
select-title-stage = 変更をステージ
select-title-unstage = ステージを取り消す
select-title-discard = 変更を破棄
select-title-move = 変更を移動
select-title-restore = 変更を復元
select-note-stage = 残した変更はインデックスに入り、ファイルはそのままです
select-note-unstage = 捨てた変更はインデックスから外れ、ファイルはそのままです
select-note-discard = 捨てた変更はファイルから削除され、git にコピーは残りません
select-note-move = 残した変更は { $source } から { $destination } に移り、ほかの変更は { $source } に残ります
select-note-restore = 捨てた変更は { $source } から削除されます
side-index = インデックス
side-working-tree = 作業ツリー
left-out-conflict = { $path } は対象外です: 競合があり、triad-merge resolve で解決します
left-out-submodule = { $path } は対象外です: サブモジュールまたは別のリポジトリです
left-out-large = { $path } は対象外です: max-file-size-mib を超えています
left-out-link = { $path } は対象外です: シンボリックリンクで、core.symlinks がオフです
left-out-special = { $path } は対象外です: 通常のファイルではありません
files-list = 変更されたファイル
keep-all-files = すべてのファイルを残す
keep-file = { $path } を残す
file-kept = 残す
file-kept-part = 一部を残す
file-dropped = 捨てる
executable = 実行可能
not-executable = 実行不可
whole-absent = ファイルなし
whole-text = テキスト、{ $encoding }
whole-empty = 空のファイル
whole-binary = バイナリファイル
whole-large = サイズ上限を超えるファイル
whole-link = { $target } へのリンク
image-unknown = このウィンドウで表示できる画像ではありません
image-unreadable = この画像を読み込めません: { $reason }
image-too-large = { $width } × { $height } ピクセル: 一辺 { $max } ピクセルの上限を超えています
whole-bytes =
    { $count ->
       *[other] { $count } バイト
    }
cell-line = { $title }、{ $line } 行目: { $text }
cell-no-line = { $title }、行なし
cell-no-line-deleted = { $title }、行なし: { $deleted }
placeholder-nothing = 選択なし（{ $count } 行を破棄）
placeholder-deleted = { $count } 行削除（{ $roles }）
lines-deleted = { $count } 行削除
collapse-side = { $title } を折りたたむ
expand-side = { $title } を展開
previous-match = { $title } の前の一致
next-match = { $title } の次の一致
match-count = { $number }/{ $count }
go-to-line-prompt = 行へ移動（1–{ $last }）:
go-to-line-current = 現在の行 { $line }/{ $last }
go-to-line-target = { $line } 行目へ移動
temporary-copy-banner = { $tool } による読み取り専用の一時コピー: 作業コピーを編集するには triad-merge diff PATH を実行してください
snapshot-failed-banner = 保存しましたが、jj は保存を記録しませんでした: { $error }
conflict-markers-file = このファイルには競合マーカーがあります: 「解決」を押すと、各側をマージウィンドウで開きます
conflict-markers-side = { $title } には競合があり、ここではマーカーのまま表示しています
resolve-conflict = 解決
show-merge = マージとして表示
show-diff = 差分として表示
resolve-here = { $path } に競合があるため、ここで解決できるように開いています
stored-merge = 読み取り専用: { $title } の競合です
resolved-merge = 読み取り専用: { $conflicted } の競合を { $resolved } が解決したとおりに表示しています
resolved-merge-unmatched = 読み取り専用: { $conflicted } の競合を { $resolved } が解決したとおりに表示 (隣の行が変わった競合を除く)
read-failed-banner = { $name } を再読み込みできなかったため、ペインは現在のテキストを保持します: { $error }
output-changed-banner = { $name } はディスク上で変更されました: 保存して終了すると上書きします
copy-to-right = この差分を右へコピー
copy-to-left = この差分を左へコピー
initial-base = B
initial-left = L
initial-right = R
moved-to-base = 移動したブロック: もう一方の端、ベースの { $line } 行目へ
moved-to-left = 移動したブロック: もう一方の端、左の { $line } 行目へ
moved-to-right = 移動したブロック: もう一方の端、右の { $line } 行目へ
diff-pane-left = 左: { $name }
diff-pane-right = 右: { $name }
diff-pane-unified = 統合表示: { $left } と { $right }

## Status bar

repo-vcs = { $vcs } リポジトリ
repo-none = リポジトリなし
mode = { $vcs } マージ
mode-word = { $vcs } 単語単位マージ
encoding-utf8-bom = UTF-8 BOM 付き
encoding-utf16le-bom = UTF-16 LE BOM 付き
encoding-utf16be-bom = UTF-16 BE BOM 付き
encoding-utf8-as-windows-1252 = Windows-1252 として読んだ UTF-8
inputs-differ = { $encoding }（入力が異なる）
word-merged = { $count } 件を単語単位でマージ
unresolved = { $count } 件未解決
mixed-endings = 改行コード混在
lookalike-character = { $code } { $name }（ASCII の { $ascii } ではありません）
journal-off-shared = ジャーナルなし: このマージは別のウィンドウで開いています
journal-off-unlocked = ジャーナルなし: ロックできません
journal-off-kept = ジャーナルなし: 以前のセッションのジャーナルを復元用に残しています
journal-off-full = ジャーナルなし: { $mib } MiB を超えました
compare-whitespace = 空白を区別
compare-line-endings = 改行コードを無視
compare-trailing = 行末の空白を無視
compare-amount = 空白の量を無視
compare-all = すべての空白を無視
case-ignored = 大文字小文字を無視
patterns-ignored = パターンを無視
blank-lines-ignored = 空行を無視
diverge-whitespace-jj = 空白の比較が jj と異なる
diverge-case = 大文字小文字を無視（{ $vcs } と異なる）
diverge-patterns = パターンを無視（{ $vcs } と異なる）
diverge-same-change-git = 同じ変更を保持（git と異なる）
diverge-word-git = 単語単位でマージ（git と異なる）
diverge-deep = 競合を内部で分割（{ $vcs } と異なる）
diverge-syntax = 構文の境界を維持（{ $vcs } と異なる）
copy-saved =
    { $count ->
        [0] コピーを保存しました（解決済み）
       *[other] コピーを保存しました（競合 { $count } 件）
    }
saved-selection = 保存しました
copy-saved-selection = コピーを保存しました
saved =
    { $count ->
        [0] 保存しました（解決済み）
       *[other] 保存しました（競合 { $count } 件）
    }

## Result pane's right-click menu

choice-none = なし
choice-base = ベース
choice-left = 左
choice-right = 右
choice-left-then-right = 左 + 右
choice-right-then-left = 右 + 左
action-sorted-union = ソートした和集合
suggested = 提案: { $action }
suggested-carry = 提案: { $from } の編集を { $line } 行目へ反映
suggested-drop = 提案: { $line } 行目の重複を削除
edit-cut = カット
edit-copy = コピー
edit-paste = ペースト
edit-select-all = すべてを選択

## Error details

err-cannot-read = { $path } を読み込めません: { $detail }
err-cannot-read-plain = { $path } を読み込めません
err-cannot-write = { $path } に書き込めません: { $detail }
err-cannot-save = { $path } を保存できません: { $detail }
err-cannot-find = { $path } が見つかりません: { $detail }
err-in = { $path }: { $detail }
err-at-rev = { $rev } の { $path }: { $detail }
err-not-recorded = { $path } は書き込まれましたが、リポジトリは保存を記録しませんでした: { $detail }
err-save-writing = 保存がマージを書き込み中です
err-no-output = マージに書き込む出力がありません
err-save-running = 保存を実行中です
err-session-ended = マージは終了しました
err-read-only = このマージは読み取り専用です
err-encode = { $encoding } では { $line } 行目の { $character } (U+{ $code }) を表せません
err-binary = バイナリファイル: 先頭 { $bytes } バイト以内に NUL バイトがあります
err-invalid-utf8 = バイト { $offset } に不正な UTF-8 があります
err-invalid-utf16 = バイト { $offset } に対のない UTF-16 サロゲートがあります
err-odd-utf16 = バイト数が奇数の UTF-16 ファイルです
err-too-many-lines = テキストは { $lines } 行あり、上限の { $limit } 行 (max-file-size-mib) を超えています
err-not-a-repository = { $path } は git または jj のリポジトリ内にありません
err-not-utf8-path = { $path } は UTF-8 のパスではありません
err-no-working-copy = { $path } には作業コピーがありません
err-outside-repository = { $path } はリポジトリの外にあります
-run-update-stale = jj workspace update-stale を実行してからやり直してください
err-stale-file = ディスク上の { $path } は @ と一致しません。{ -run-update-stale }
err-stale-workspace = { $path } の作業コピーは古くなっています。{ -run-update-stale }
err-unknown-revision = 不明なリビジョン { $rev }
err-ambiguous-revision = リビジョン { $rev } はあいまいです
err-shallow-history = このシャロークローンにはコミット { $commit } より前の履歴がないため、{ $path } の最後の変更を見つけられません。git fetch --unshallow を実行してからやり直してください
err-conflicted-at = { $path } は { $rev } で競合しています
err-no-index = { $name } にはインデックスがありません
err-immutable = コミット { $rev } は変更できません
err-not-conflicted-at = { $path } は { $rev } で競合していません
err-bad-config = { $key } の値 { $value } は不明です
err-backend = { $context }: { $detail }
err-not-a-file-conflict = { $path } はファイルの競合ではありません
err-not-in-solution = { $path } はマージしたコミットのファイルではありません
err-crossed-changes = { $change } のコピーと別の分岐した変更のコピーが互いの子孫です。次の指定で 1 つだけ収束してください: -r 'change_id(CHANGE)'
err-unknown-operation = 操作 { $op } はありません: { $reason }
err-no-working-copy-at = 操作 { $op } の時点でワークスペースに @ がありません
err-not-a-destination = --into の { $rev } は @ の変更可能な祖先ではありません
err-whole-path-changed = 変更 { $change } は { $commit } で競合します。そのコミットが後でパスを変更します
err-lines-into-existing = 変更 { $change }: 行を選んだハンクは、残るか新しいコミットに入るかのどちらかです
err-not-a-hunk = 変更 { $change } はハンクではありません。行を持つのはハンクだけです
err-no-line = 変更 { $change } に{ $side ->
        [removed] 削除された
       *[added] 追加された
    }行 { $line } はありません
err-no-lines = 変更 { $change }: { $side ->
        [removed] 削除された
       *[added] 追加された
    }行の範囲が空です
err-no-change = 変更 { $change } はありません。変更は { $count } 件です
err-no-commit = コミット { $commit } はありません。コミットは { $count } 件です
err-empty-commit = コミット { $commit } に入る変更がありません
err-parallel-with-children = { $commit } に子があります。--parallel は子のないコミットだけを分割します
err-hidden-source = { $rev } は非表示のコミットを指しています: 後の操作が書き換えたか破棄しました
err-several-divergent = 分岐した変更が { $count } 件あります。-r 'change_id(CHANGE)' で 1 つを指定してください: { $changes }
err-not-a-copy = { $copy } は { $change } のコピーを 1 つに特定しません
err-copy-descends = { $copy } は別のコピーの子孫です。その親を解決結果の親にはできません
err-dragged-path = { $path } も変更されます。ファイルとそれを置き換えるディレクトリは一緒に移動してください
err-repository-moved = 操作 { $op } 以降にリポジトリが変更されました。ハンクを一覧し直してください
err-divergences-moved = 操作 { $op } 以降にリポジトリが変更されました。分岐した変更を一覧し直してください
err-not-listing-token = { $token } は一覧のトークンではありません。変更を一覧し直してください
err-listing-changed = 変更が一覧 { $token } と異なります。変更を一覧し直してください
err-git-in-progress = git { $command } が完了していません。先に完了するか中止してください
err-index-conflicted = インデックスに競合があります。先に解決してください
err-working-copy-moved = 一覧 { $id } 以降に作業コピーが変更されました。変更を一覧し直してください
err-cannot-sign = commit.gpgsign が有効ですが、triad はコミットに署名できません
err-git-no-identity = user.name と user.email が設定されていません。git はコミットにこれらを必要とします
err-git-staged-only = { $path } にはディスクにない変更がステージされています。先にステージかアンステージしてください
err-git-head-not-restored = HEAD はコミット { $commit } に移動しましたが、インデックスは書き込まれませんでした: { $index }。HEAD を元に戻せませんでした: { $restore }
err-sparse-index = triad はスパースインデックスを読めません。git sparse-checkout reapply --no-sparse-index を実行してください
-see-op-log = jj op log を参照してください
err-changed-since-absorb = 吸収のあとにリポジトリが変わったため、元に戻しません。{ -see-op-log }
err-changed-since-split = 分割のあとにリポジトリが変わったため、元に戻しません。{ -see-op-log }
err-changed-since-preview = 操作 { $op } でのプレビュー以降にリポジトリが変更されました。{ -nothing-written }
err-changed-during-write = 書き込み中にリポジトリが変更されました。{ -nothing-written }。もう一度お試しください
err-same-file = { $path } を保存できません: 両側がこのファイルで、編集内容が異なります
err-edited-while-stale = 作業コピーには古くなっている間に加えた編集があります。記録するには jj workspace update-stale を実行してください
-nothing-written = 何も書き込んでいません
err-conflict-changed = { $change } の { $path } は triad が読み込んだ後に変更されました。{ -nothing-written }
err-sides-changed = { $path }: jj は { $before } 面の競合を { $after } 面の競合として読み戻しました
err-jj-config-load = jj の設定 { $path } を読み込めません: { $detail }
err-jj-config-id = { $path }: jj の設定 ID ではありません
err-jj-config-value = jj の設定の { $key }: { $detail }
err-jj-config-value-in = { $path }: jj の設定の { $key }: { $detail }
err-jj-config-get = jj の設定値の読み込み
err-jj-config-set = jj の設定値の書き込み
err-jj-config-find = リポジトリまたはワークスペースの jj 設定の検索
err-auto-track = `snapshot.auto-track = { $text }` は fileset ではありません
err-git-ignores = git の除外ファイルの読み込み
err-jj-workspace = jj ワークスペースの読み込み
err-needs-jj = { $command } には jj リポジトリが必要です
err-commit-changes-moved = コミットの変更が変わっています。何も書き込みません
err-same-commit = 移動元と移動先が同じコミットです
err-never-changed = 作業コピーより前に { $path } を変更したコミットはありません
err-parallel-changes = 並行する複数のコミットが { $path } を最後に変更しています: { $changes }。いずれかの親を --rev で指定してください: { $example }
err-not-conflicted = { $path } は競合していません
err-still-conflicted = { $path } は後のバージョンでも競合しています
err-no-resolved-file = { $path } は後のバージョンでファイルではありません
err-term-binary = { $path } はバイナリファイルのため、triad ではマージできません
err-term-not-text = { $path }: { $term } はテキストではありません: { $detail }
err-term-not-a-file = { $path }: { $term } は{ $kind }です。解決できるのはテキストの競合だけです
err-kind-symlink = シンボリックリンク
err-kind-submodule = サブモジュール
err-kind-directory = ディレクトリ
err-deleted-everywhere = { $path } はすべての側で削除されています。マージするものはありません
err-empty-or-deleted = { $path } は一方の側では空で、別の側では削除されています。手動で残すか削除してください
err-conflict-moved = triad の外で競合が変わりました。ファイルはそのままです
err-unstored-file = ファイルにリポジトリが保存していない変更があります。破棄するにはファイルを手動で削除してください
err-resolved-in-tree = { $path } の作業ツリーには競合マーカーが残っていません。解決済みにするか、マーカーを戻してマージし直してください
err-tree-not-text = { $path }: 作業ツリーのファイルがテキストではありません ({ $detail })。競合マーカーを戻すか、手で解決してください
err-not-a-directory = { $path } はディレクトリではありません
err-mixed = diff には 2 つのファイルか 2 つのディレクトリを渡します: { $dir } はディレクトリで、{ $other } は違います
err-overlap = { $file } と { $below } の両方は残せません: { $file } がファイルとディレクトリの両方になります
err-index-changed = { $path } は triad が読み込んだ後に git のインデックスで変更されました。{ -nothing-written }
err-head-changed = { $path } は triad が読み込んだ後に git の HEAD で変更されました。{ -nothing-written }
err-file-changed = { $path } は triad が読み込んだ後にディスク上で変更されました。{ -nothing-written }
err-changed-in-save = { $path } は保存中にディスク上で変更されたため、書き込んでいません。それより前のファイルは書き込み済みです
err-behind-link = { $path } はシンボリックリンク { $link } の先にあります
err-needs-git = { $command } には git リポジトリが必要です。jj リポジトリでは { $instead } を使ってください
-resolve-with-jj = `jj resolve` で解決してください
err-git-in-jj = { $path } は jj リポジトリで、triad は jj の方式でのみマージします。{ -resolve-with-jj }
err-git-in-jj-resolve = { $path } は jj の解決用ディレクトリで、triad は jj の方式でのみマージします。{ -resolve-with-jj }
err-no-markers = 競合マーカーがありません
err-unclosed = { $line } 行目: 競合が閉じていません
err-nested = { $line } 行目: 競合が別の競合の中で始まっています
err-out-of-order = { $line } 行目: マーカーの順序が正しくありません
err-no-separator = { $line } 行目: 競合が ======= の前に終わっています
err-bad-diff-line = { $line } 行目: diff の行が ' '、'-'、'+' のいずれでも始まっていません
err-marker-shape = { $line } 行目: 競合には 2 つ以上の面と、それより 1 つ少ないベースが必要ですが、面が { $sides }、ベースが { $bases } です
err-mixed-arity = { $line } 行目: { $expected } 面の競合の後に { $found } 面の競合があります
err-too-many-sides = { $line } 行目: { $sides } 面の競合です。読み込めるのは最大 { $max } 面です
err-shape = マージには 2 つ以上の面と、それより 1 つ少ないベースが必要ですが、面が { $sides }、ベースが { $bases } です
err-journal-header = ジャーナルに完全なヘッダー行がありません
err-journal-line = ジャーナルの { $index } 行目を解析できません: { $detail }
err-journal-version = ジャーナルの形式は { $found } で、{ $expected } ではありません
err-journal-inputs = ジャーナルは別の入力用に書かれています
err-journal-alignment = ジャーナルはこれらの入力の別の配置用に書かれています (別のバージョンの triad によるものなど)
err-journal-command = ジャーナルのコマンド { $index } を適用できません: { $detail }
err-cannot-open-window = ウィンドウを開けません: { $detail }
err-io-not-found = そのようなファイルやディレクトリはありません
err-io-permission = アクセスが拒否されました
err-io-exists = ファイルは既に存在します
err-io-is-directory = ディレクトリです
err-io-not-directory = ディレクトリではありません
err-io-full = デバイスに空き容量がありません
err-io-read-only = ファイルシステムは読み取り専用です

## gpui-component's text

component-replace = 置換
component-replace-all = すべて置換
component-clear = クリア

err-content-limit = ファイルは { $actual } バイト以上あり、上限 { $mib } MiB (max-file-size-mib) を超えています
err-marker-limit = 幅 { $width } 文字の競合マーカーは { $actual } バイトになり、上限 { $mib } MiB (max-file-size-mib) を超えます
