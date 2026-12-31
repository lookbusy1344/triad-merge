# The windows' text in simplified Chinese. `en.ftl` is the reference: it says how counts and
# names work. Chinese has one plural form, so counts need no selector.

## About window

about-title = 关于 triad
about-description = 三方合并与双向对比
about-vcs-support = 为 Jujutsu 打造，全面支持 Git
about-version = 版本 { $version }
about-build-commit = 提交 { $commit }
about-build-commit-change = 提交 { $commit }，变更 { $change }

## Window parts

result-title = 结果
merge-toolbar = 合并工具
diff-toolbar = 对比工具
input-lines = 输入行
go-to-line-field = 行号
no-matches = 无匹配
close = 关闭
copy-message = 复制消息
file-dialog-failed = 无法显示文件对话框：{ $error }
input-search-failed = 无法搜索：{ $error }
origins-failed = 无法读取行来源：{ $error }
watch-failed = 无法监视磁盘上的更改：{ $error }
settings-errors = 配置文件有错误：{ $errors }

## Save, cancel and restore questions

prompt-save-unresolved = 带着未解决的冲突保存？
prompt-save-with-conflicts = 带冲突保存
prompt-keep-editing = 继续编辑
prompt-discard-detail = 放弃不会写入任何内容，合并在 git 或 jj 中仍未解决。
prompt-discard = 放弃
prompt-cannot-write = 无法写入输出
prompt-cannot-record = 仓库未记录此次保存
prompt-no-output = 此窗口没有输出文件。
prompt-quit = 退出
prompt-try-again = 重试
prompt-restore-session = 恢复上一个会话？
prompt-restore-detail = 上次处理这些文件的会话未解决就结束了。可以恢复当时的选择和编辑。
prompt-restore = 恢复
prompt-start-over = 重新开始
prompt-cannot-restore = 无法恢复会话
prompt-save-changes = 保存更改？
prompt-close-choices = 不写入选择就关闭吗？
prompt-close-choices-detail = 放弃会关闭窗口，不写入任何内容。
prompt-drop-fixes = 放弃对文件的修正？
prompt-drop-fixes-detail = 文件将在其他父提交之上重新合并。
prompt-converge-conflicts = 保留 { $count } 个冲突并收敛？
prompt-converge-conflicts-detail = 合并后的提交会保留冲突。之后可用 triad-merge stack 解决。
prompt-refresh-choices = 重新列出更改吗？
prompt-refresh-choices-detail = 刷新会放弃上次列出之后所做的选择。
prompt-cannot-save = 无法保存文件
prompt-cannot-open = 无法打开文件
prompt-ok = 好
prompt-changed-detail = 重新载入并丢弃你的编辑，或保留你的版本稍后覆盖保存。
prompt-reload = 重新载入
prompt-output-changed-detail = 合并打开后，另一个程序修改了它。保存并退出会覆盖这些修改。
prompt-keep-mine = 保留我的
prompt-working-copy-stale = 已保存，但工作副本已过时
prompt-working-copy-stale-detail = jj 无法更新磁盘上的文件。请先修复原因，例如只读文件夹，然后更新工作副本。
prompt-index-left-alone = 已保存，但 git 索引保持不变
prompt-index-left-alone-detail = 冲突在 triad 之外发生了变化，例如 git add 或 git merge --abort。请运行 git add 暂存结果。
prompt-cannot-update-working-copy = 无法更新工作副本
prompt-update-working-copy = 更新工作副本
prompt-not-now = 以后再说
prompt-changed-on-disk = { $name } 在磁盘上已更改。
prompt-descendants-changed = 保存会改变 { $count } 个后代的冲突。
prompt-unresolved-detail = { $count } 个冲突保留标记，因此合并仍未解决。
prompt-unresolved-detail-git = { $count } 个冲突保留标记，因此合并仍未解决。随后 git mergetool 会还原该文件；再次运行它即可恢复此会话。

## Counts

count-commits = { $count } 个提交
count-files = { $count } 个文件
count-versions = { $count } 个版本
count-hunks = { $count } 个差异块
changes-kept = 已保留 { $kept }/{ $count } 处更改
count-differences = { $count } 处差异
count-conflicts = { $count } 个冲突
count-inherited-conflicts = { $count } 个继承的冲突
count-unchanged-lines = { $count } 行未更改
count-duplicated-blocks = { $count } 个重复块

## Conflicted commits (stack window)

no-paths = 无
stack-title = 有冲突的提交
stack-empty = 没有有冲突的提交
refresh = 刷新
stack-preview = 预览保存
preview-running = 正在预览保存…
working-copy = 工作副本
no-description = （未设置描述）
commit-tooltip =
    变更 ID：{ $change }
    提交 ID：{ $commit }
    日期：{ $date }
inherited = （继承）
inherited-from = （继承自 { $origin }）
origin-divergent = （分歧）
origin-hidden = （隐藏）
stack-resolved = 已在 { $change } 中解决 { $path }
stack-saved-conflicts = 已在 { $change } 中带冲突保存 { $path }
stack-error = { $change } 中 { $path } 的合并以错误结束
stack-inherited = { $path } 继承了 { $origin } 的冲突：请先在那里解决
stack-inherited-hidden = { $path } 继承了 { $origin } 的冲突
preview-resolves = 保存会解决 { $change } 中的该路径
preview-keeps = 保存后 { $change } 中仍有冲突
preview-no-rebase = 没有后代被变基

## Status icons

status-added = 已添加
status-modified = 已修改
status-deleted = 已删除
status-moved = 已移动
status-copied = 已复制
status-conflicted = 有冲突

## Changed files (directory window)

dirs-title = 已更改的文件
dirs-empty = 没有文件不同
dirs-against = { $files }，对比 { $rev }
file-added = 已添加
file-deleted = 已删除
file-modified = 已修改
file-renamed = 重命名自 { $from }
file-copied = 复制自 { $from }
file-from = 来自 { $from }
file-undecodable = 无法解码
file-binary = 二进制
file-image = 图像
file-special = 特殊文件
file-label = { $path } { $change }
file-label-why = { $path } { $change }，{ $why }
at-operation = 操作 { $operation } 时的 @
no-file = { $name }（无文件）

## History window

history-title = “{ $path }”的历史
history-empty = 没有版本
history-compare-current = 与当前文件比较
version-conflict = （冲突）
evolog-title = { $change } 的版本
interdiff-title = 自 { $short } 以来的 { $change }
dirs-since = { $files }，自 { $short } 以来
interdiff-rebased = { $short } 时的 { $change }（已变基）
interdiff-version = { $short } 时的 { $change }
evolog-no-difference = 与当前版本没有差异
evolog-select-version = 选择一个版本，查看此后该变更编辑了什么
version-absent = （不存在）
version-current = 当前
version-no-changes = （无更改）
version-conflict-no-changes = （冲突，无更改）
version-other = （其他）

## Absorb window

absorb-title = 吸收
absorb-empty = 没有可吸收的内容
absorb-done = 完成
absorb-whole-path-refused = 后面的提交会更改此文件：请把它发送到更新的提交或新提交
absorb-undo = 撤销
absorb-undone = 已撤销吸收
absorb-send-to = 发送到 { $change }
absorb-dot-commit = 差异块 { $number } 进入 { $change }
absorb-dot-stays = 差异块 { $number } 留在 { $source }
absorb-new-commit = 新提交 { $commit }
absorb-send-to-new = 发送到新提交 { $commit }
absorb-dot-new = 块 { $number } 进入新提交 { $commit }
absorb-new-description = 新提交 { $commit } 的描述
absorb-blocked-change = 新提交 { $commit } 没有变更
absorb-blocked-description = 新提交 { $commit } 没有描述
absorb-new-note = 已将 { $changes } 移入 { $commits }
count-new-commits = { $count } 个新提交
absorb-note = 已将 { $hunks } 吸收到 { $commits } 中
absorb-kept = { $count } 个差异块留在 { $source } 中
absorb-conflict = { $change } 现在在 { $paths } 中有冲突
absorb-conflict-gone = { $change } 在 { $paths } 中不再有冲突
absorb-conflict-help = 请用 triad-merge stack 解决，或用 jj undo 撤销吸收
absorb-conflict-short = { $changes } 有新冲突：请撤销，或运行 triad-merge stack
stays-in = 留在 { $source }
stays-no-commit = 留在 { $source }：没有单个提交写下它的全部行
stays-would-conflict = 留在 { $source }：会在 { $change } 中冲突
stays-whole-path = 留在 { $source }：整个文件只去你发送到的地方
working-copy-stale = 工作副本已过时：请运行 jj workspace update-stale
index-left-alone = 冲突在 triad 之外发生了变化：git 索引保持不变
absorb-skipped = 已跳过 { $path }：{ $reason }

## Split window

count-changes = { $count } 处更改
split-title = 拆分为多个提交
split-write = 完成
split-add = 添加提交
split-save = 保存提交并继续
split-send-to = 发送到提交 { $commit }
split-keep-in = 保留在 { $change }
id-menu = 复制 ID
copy-change-id = 复制变更 ID
copy-commit-id = 复制提交 ID
copy-operation-id = 复制操作 ID
split-remove = 移除提交
split-remove-title = 移除提交 { $commit }？
absorb-remove-title = 移除新提交 { $commit }？
remove-commit-detail = 回到 { $source } 的更改：{ $hunks }
remove-commit-answer = 移除
split-under = @ 之下
split-parallel = 并列
split-commit = 提交 { $number }
split-description = 提交 { $number } 的描述
split-note = 已将 { $changes } 拆分为 { $commits }
split-undone = 已撤销拆分
split-dot-commit = 更改 { $number } 进入提交 { $commit }
split-dot-stays = 更改 { $number } 留在 { $change }
route-dot-divided = 变更 { $number } 按行拆分
route-count = { $target }：{ $changes }
route-count-rest = { $changes }进入其他 { $commits }
count-other-commits = { $count } 个提交
split-blocked-change = 提交 { $commit } 没有更改
split-blocked-description = 提交 { $commit } 没有描述
route-blocked-parallel = { $source } 有子提交：请选择“{ $under }”，而不是“{ $parallel }”

## Converge window
converge-changes = { $count } 个分歧的变更
converge-copies = { $count } 个副本
converge-rebases = { $count } 个后代将变基
converge-gains = { $count } 个将出现冲突
converge-title = 收敛分歧的变更
converge-write = 完成
converge-write-tip = 在一次操作中收敛 { $count } 个变更
converge-empty = 没有分歧的变更
converge-parents = 父提交
converge-description = 描述
converge-author = 作者
converge-choose-one = 请选择{ $a }
converge-choose-two = 请选择{ $a }和{ $b }
converge-choose-three = 请选择{ $a }、{ $b }和{ $c }
converge-the-parents = 父提交
converge-the-description = 描述
converge-the-author = 作者
converge-descriptions-differ = 描述不同
converge-same-both = 两个副本相同
converge-same-all = 所有副本相同
converge-copies-heading = 副本
converge-reason = 代理的理由：{ $reason }
converge-no-result = 尚无结果
converge-files = 合并后的提交：更改了 { $count } 个文件
converge-age-now = 刚刚
converge-age-minutes = { $count } 分钟前
converge-age-hours = { $count } 小时前
converge-age-days = { $count } 天前
converge-use-parents = 使用父提交
converge-use-description = 使用描述
converge-use-author = 使用作者
converge-take-parents = 将合并后的提交放在 { $copy } 的父提交之上，文件可能会改变。
converge-take-description = 仅采用 { $copy } 的描述，文件保持不变。
converge-take-author = 仅采用 { $copy } 的作者，文件保持不变。
converge-parents-descend = 此副本是另一个副本的后代；它的父提交不能作为合并后的提交的父提交
converge-parents-first = 选择父提交以查看文件
converge-field = 合并后的提交的描述
converge-field-prompt = 选择或输入描述
converge-previewing = 正在预览合并…
converge-preview = 预览：{ $effects }
converge-moved = 列出之后仓库已更改：请刷新后再收敛
converge-choice-gone = 所选的副本已不存在：请检查父提交和作者
converge-fix = 请解决 { $count } 个冲突：点击红色文件
converge-fixes-gone = 合并已更改：请重新修正文件
converge-clean = 没有冲突，没有需要变基的后代
converge-immutable = 不可变
converge-not-in-revset = 不在 revset 中
converge-no-difference = 合并后的提交未更改任何文件
converge-merged = 已合并

## Open dialog

open-title-merge = 打开合并
open-title-diff = 打开对比
mode-merge = 合并
mode-diff = 对比
start-merge = 合并
start-diff = 对比
slot-base = 基准
slot-left = 左侧
slot-right = 右侧
slot-output = 输出
choose-base = 选择基准文件
choose-left = 选择左侧文件
choose-right = 选择右侧文件
choose-output = 选择输出文件
missing-slot = 请为“{ $slot }”选择文件

## Menus

menu-settings = 设置…
menu-save = 保存
menu-save-and-exit = 保存并退出
menu-save-copy-as = 副本另存为…
menu-cancel = 取消
menu-edit = 编辑
menu-merge = 合并
menu-go = 前往
menu-view = 视图
menu-undo = 撤销
menu-redo = 重做
menu-find = 查找…
menu-go-to-line = 前往行…
menu-copy-as-patch = 复制为补丁
menu-copy-difference-as-patch = 将差异复制为补丁
menu-toggle-left = 切换左侧
menu-toggle-base = 切换基准
menu-toggle-right = 切换右侧
menu-clear-choice = 清除选择
menu-pick-selected-lines = 选取所选行
menu-take-base = 采用基准
menu-take-left = 采用左侧
menu-take-right = 采用右侧
menu-take-left-then-right = 先左后右
menu-take-right-then-left = 先右后左
menu-take-sorted-union = 采用排序并集
menu-take-left-all-unresolved = 在所有未解决的冲突中采用左侧
menu-take-right-all-unresolved = 在所有未解决的冲突中采用右侧
menu-take-whole-left = 采用整个左侧文件
menu-take-whole-right = 采用整个右侧文件
menu-executable = 保留可执行位更改
menu-carry-moved-edit = 将编辑带到移动的块
menu-drop-duplicate = 删除重复
menu-next-difference = 下一处差异
menu-previous-difference = 上一处差异
menu-next-conflict = 下一个冲突
menu-previous-conflict = 上一个冲突
menu-go-to-move-end = 前往移动的另一端
menu-go-to-file-list = 前往文件列表
menu-base-pane = 基准窗格
menu-blame = 追溯
menu-syntax = 语法高亮
menu-soft-wrap = 自动换行
menu-whitespace = 显示空白字符
menu-collapse-unchanged = 折叠未更改的行
menu-unified = 统一差异视图
menu-scroll-sync = 同步结果滚动

## Toolbar

tool-label-difference = 差异
tool-label-conflict = 冲突
tool-label-left = 左侧
tool-label-right = 右侧
more = 更多
more-menu = 更多选择
more-base = 基准
more-left-then-right = 先左后右
more-right-then-left = 先右后左
more-none = 无
tool-previous-difference = 上一处差异
tool-next-difference = 下一处差异
tool-previous-conflict = 上一个冲突
tool-next-conflict = 下一个冲突
tool-left = 在当前区域切换左侧
tool-base = 在当前区域切换基准
tool-right = 在当前区域切换右侧
tool-left-then-right = 在当前区域采用先左后右
tool-right-then-left = 在当前区域采用先右后左
tool-clear = 清除当前区域的选择
tool-undo = 撤销
tool-redo = 重做
tool-base-pane = 显示或隐藏基准窗格
tool-find = 查找
tool-go-to-line = 前往结果中的某一行
tool-syntax = 打开或关闭语法颜色
tool-soft-wrap = 打开或关闭自动换行
tool-whitespace = 显示或隐藏空白字符
tool-executable = 保留或放弃可执行位更改

## Conflict badge and pick targets

pick-label = { $title }，第 { $region }/{ $regions } 个区域
pick-label-part = { $title }，第 { $region }/{ $regions } 个区域，部分
pick-label-unresolved = { $title }，第 { $region }/{ $regions } 个区域，未解决
pick-label-inherited = { $title }，第 { $region }/{ $regions } 个区域，未解决，继承
inherited-pill = 继承
line-pick-label = { $title }，第 { $line } 行
badge-conflict = 冲突 { $number }/{ $count }
badge-sides = { $kept }/{ $sides } 方
badge-all-resolved = 全部已解决
badge-resolved-one = 冲突已解决
badge-resolved-all = { $count } 个全部已解决
badge-unresolved-of = { $unresolved }/{ $count } 未解决

## Panes

role-left = 左侧
role-right = 右侧
role-base = 基准
role-side = 第 { $number } 方
role-base-of = 基准 { $number }
role-result = 结果
role-parent = 父版本
role-change = 更改
role-selected = 所选
selection-markers = 此文件含有冲突标记：请整体保留或放弃每个冲突
select-title = 选择更改
select-title-stage = 暂存更改
select-title-unstage = 取消暂存更改
select-title-discard = 丢弃更改
select-title-move = 移动更改
select-title-restore = 还原更改
select-note-stage = 保留的更改会进入索引，你的文件保持不变
select-note-unstage = 放弃的更改会移出索引，你的文件保持不变
select-note-discard = 放弃的更改会从文件中删除，git 不保留副本
select-note-move = 保留的更改会从 { $source } 移到 { $destination }，其余的留在 { $source }
select-note-restore = 放弃的更改会从 { $source } 中删除
side-index = 索引
side-working-tree = 工作树
left-out-conflict = 已略过 { $path }：它有冲突，请使用 triad-merge resolve
left-out-submodule = 已略过 { $path }：它是子模块或另一个仓库
left-out-large = 已略过 { $path }：它超过 max-file-size-mib
left-out-link = 已略过 { $path }：它是符号链接，而 core.symlinks 已关闭
left-out-special = 已略过 { $path }：它不是普通文件
files-list = 已更改的文件
keep-all-files = 保留所有文件
keep-file = 保留 { $path }
file-kept = 已保留
file-kept-part = 部分保留
file-dropped = 已放弃
executable = 可执行
not-executable = 不可执行
whole-absent = 无文件
whole-text = 文本，{ $encoding }
whole-empty = 空文件
whole-binary = 二进制文件
whole-large = 超出大小限制的文件
whole-link = 指向 { $target } 的链接
image-unknown = 不是此窗口能显示的图像
image-unreadable = 无法读取此图像：{ $reason }
image-too-large = { $width } × { $height } 像素：超过每边 { $max } 像素的上限
whole-bytes =
    { $count ->
       *[other] { $count } 字节
    }
cell-line = { $title }，第 { $line } 行：{ $text }
cell-no-line = { $title }，无此行
cell-no-line-deleted = { $title }，无此行：{ $deleted }
placeholder-nothing = 未选择（丢弃 { $count } 行）
placeholder-deleted = 已删除 { $count } 行（{ $roles }）
lines-deleted = 已删除 { $count } 行
collapse-side = 折叠 { $title }
expand-side = 展开 { $title }
previous-match = { $title } 中的上一个匹配
next-match = { $title } 中的下一个匹配
match-count = { $number }/{ $count }
go-to-line-prompt = 前往行（1–{ $last }）：
go-to-line-current = 当前第 { $line } 行，共 { $last } 行
go-to-line-target = 前往第 { $line } 行
temporary-copy-banner = 来自 { $tool } 的只读临时副本：要编辑工作副本，请运行 triad-merge diff PATH
snapshot-failed-banner = 已保存，但 jj 未记录此次保存：{ $error }
conflict-markers-file = 此文件含有冲突标记：点击“解决”可在合并窗口中打开其各方内容
conflict-markers-side = { $title } 含有冲突，此处以标记形式显示
resolve-conflict = 解决
show-merge = 以合并显示
show-diff = 以差异显示
resolve-here = { $path } 含有冲突，因此在此处打开以解决
stored-merge = 只读：{ $title } 中的冲突
resolved-merge = 只读：{ $conflicted } 中的冲突，按 { $resolved } 的解决方式显示
resolved-merge-unmatched = 只读：{ $conflicted } 中的冲突，按 { $resolved } 的解决方式显示（相邻行被修改的冲突除外）
read-failed-banner = 无法重新加载 { $name }，窗格保留其文本：{ $error }
output-changed-banner = { $name } 在磁盘上被修改：保存并退出会覆盖它
copy-to-right = 将此差异复制到右侧
copy-to-left = 将此差异复制到左侧
initial-base = 基
initial-left = 左
initial-right = 右
moved-to-base = 移动的块：前往其另一端，基准第 { $line } 行
moved-to-left = 移动的块：前往其另一端，左侧第 { $line } 行
moved-to-right = 移动的块：前往其另一端，右侧第 { $line } 行
diff-pane-left = 左侧：{ $name }
diff-pane-right = 右侧：{ $name }
diff-pane-unified = 统一差异视图：{ $left } 对比 { $right }

## Status bar

repo-vcs = { $vcs } 仓库
repo-none = 无仓库
mode = { $vcs } 合并
mode-word = { $vcs } 按词合并
encoding-utf8-bom = UTF-8 带 BOM
encoding-utf16le-bom = UTF-16 LE 带 BOM
encoding-utf16be-bom = UTF-16 BE 带 BOM
encoding-utf8-as-windows-1252 = 按 Windows-1252 读取的 UTF-8
inputs-differ = { $encoding }（输入不同）
word-merged = { $count } 处按词合并
unresolved = { $count } 个未解决
mixed-endings = 换行符混用
lookalike-character = { $code } { $name }（不是 ASCII { $ascii }）
journal-off-shared = 无日志：此合并已在另一个窗口中打开
journal-off-unlocked = 无日志：无法锁定日志
journal-off-kept = 无日志：保留先前会话的日志以供恢复
journal-off-full = 无日志：日志超过了 { $mib } MiB
compare-whitespace = 空白有意义
compare-line-endings = 忽略换行符
compare-trailing = 忽略行尾空白
compare-amount = 忽略空白数量
compare-all = 忽略所有空白
case-ignored = 忽略大小写
patterns-ignored = 忽略模式
blank-lines-ignored = 忽略空行
diverge-whitespace-jj = 空白比较方式与 jj 不同
diverge-case = 忽略大小写，与 { $vcs } 不同
diverge-patterns = 忽略模式，与 { $vcs } 不同
diverge-same-change-git = 保留相同更改，与 git 不同
diverge-word-git = 按词合并，与 git 不同
diverge-deep = 冲突内部拆分，与 { $vcs } 不同
diverge-syntax = 保留语法边界，与 { $vcs } 不同
copy-saved =
    { $count ->
        [0] 副本已保存，已解决
       *[other] 副本已保存，含 { $count } 个冲突
    }
saved-selection = 已保存
copy-saved-selection = 已保存副本
saved =
    { $count ->
        [0] 已保存，已解决
       *[other] 已保存，含 { $count } 个冲突
    }

## Result pane's right-click menu

choice-none = 无
choice-base = 基准
choice-left = 左侧
choice-right = 右侧
choice-left-then-right = 左侧 + 右侧
choice-right-then-left = 右侧 + 左侧
action-sorted-union = 排序并集
suggested = 建议：{ $action }
suggested-carry = 建议：将{ $from }的编辑带到第 { $line } 行
suggested-drop = 建议：删除第 { $line } 行的重复
edit-cut = 剪切
edit-copy = 复制
edit-paste = 粘贴
edit-select-all = 全选

## Error details

err-cannot-read = 无法读取 { $path }：{ $detail }
err-cannot-read-plain = 无法读取 { $path }
err-cannot-write = 无法写入 { $path }：{ $detail }
err-cannot-save = 无法保存 { $path }：{ $detail }
err-cannot-find = 找不到 { $path }：{ $detail }
err-in = { $path }：{ $detail }
err-at-rev = { $rev } 中的 { $path }：{ $detail }
err-not-recorded = { $path } 已写入，但仓库未记录此次保存：{ $detail }
err-save-writing = 正在保存合并
err-no-output = 合并没有可写入的输出
err-save-running = 正在保存
err-session-ended = 合并已结束
err-read-only = 此合并为只读
err-encode = { $encoding } 无法容纳第 { $line } 行的 { $character }（U+{ $code }）
err-binary = 二进制文件：前 { $bytes } 个字节中有 NUL 字节
err-invalid-utf8 = 字节偏移量 { $offset } 处的 UTF-8 无效
err-invalid-utf16 = 第 { $offset } 字节处有未配对的 UTF-16 代理项
err-odd-utf16 = 字节数为奇数的 UTF-16 文件
err-too-many-lines = 文本有 { $lines } 行，超过 { $limit } 行上限（max-file-size-mib）
err-not-a-repository = { $path } 不在 git 或 jj 仓库中
err-not-utf8-path = { $path } 不是 UTF-8 路径
err-no-working-copy = { $path } 没有工作副本
err-outside-repository = { $path } 在仓库之外
-run-update-stale = 请运行 jj workspace update-stale 后重试
err-stale-file = 磁盘上的 { $path } 与 @ 不一致；{ -run-update-stale }
err-stale-workspace = { $path } 中的工作副本已过时；{ -run-update-stale }
err-unknown-revision = 未知修订 { $rev }
err-ambiguous-revision = 修订 { $rev } 有歧义
err-shallow-history = 浅克隆没有提交 { $commit } 之前的历史，无法找到 { $path } 的最后更改；请运行 git fetch --unshallow 后重试
err-conflicted-at = { $path } 在 { $rev } 中有冲突
err-no-index = { $name } 没有索引
err-immutable = 提交 { $rev } 不可变
err-not-conflicted-at = { $path } 在 { $rev } 中没有冲突
err-bad-config = { $key } 的值 { $value } 未知
err-backend = { $context }：{ $detail }
err-not-a-file-conflict = { $path } 不是文件之间的冲突
err-not-in-solution = { $path } 不是合并后的提交中的文件
err-crossed-changes = { $change } 的副本与另一个分歧更改的副本互为后代；请单独收敛其中一个：-r 'change_id(CHANGE)'
err-unknown-operation = 没有操作 { $op }：{ $reason }
err-no-working-copy-at = 工作区在操作 { $op } 时没有 @
err-not-a-destination = --into 中的 { $rev } 不是 @ 的可变祖先
err-whole-path-changed = 变更 { $change } 会在 { $commit } 中冲突，该提交之后更改了它的路径
err-lines-into-existing = 变更 { $change }：选了行的差异块只能留下或进入新提交
err-not-a-hunk = 变更 { $change } 不是差异块；只有差异块有行
err-no-line = 变更 { $change } 没有{ $side ->
        [removed] 删除的
       *[added] 添加的
    }第 { $line } 行
err-no-lines = 变更 { $change }：{ $side ->
        [removed] 删除的
       *[added] 添加的
    }行的范围为空
err-no-change = 没有变更 { $change }；共有 { $count } 个
err-no-commit = 没有提交 { $commit }；共有 { $count } 个
err-empty-commit = 提交 { $commit } 没有分到任何变更
err-parallel-with-children = { $commit } 有子提交；--parallel 只拆分没有子提交的提交
err-hidden-source = { $rev } 指向隐藏的提交：后来的操作已重写或放弃了它
err-several-divergent = 有 { $count } 个分歧的变更；请用 -r 'change_id(CHANGE)' 指定一个：{ $changes }
err-not-a-copy = { $copy } 未指定 { $change } 的唯一副本
err-copy-descends = { $copy } 是另一个副本的后代；其父提交不能作为解决结果的父提交
err-dragged-path = { $path } 也会改变：请将文件和替换它的目录一起移动
err-repository-moved = 自操作 { $op } 以来仓库已变更；请重新列出差异块
err-divergences-moved = 自操作 { $op } 以来仓库已变更；请重新列出分歧的变更
err-not-listing-token = { $token } 不是列表的令牌；请重新列出更改
err-listing-changed = 更改与列表 { $token } 不同；请重新列出更改
err-git-in-progress = git { $command } 尚未完成；请先完成或中止它
err-index-conflicted = 索引中有冲突；请先解决
err-working-copy-moved = 自列表 { $id } 以来工作副本已变更；请重新列出更改
err-cannot-sign = commit.gpgsign 已开启，而 triad 无法为提交签名
err-git-no-identity = 未设置 user.name 和 user.email；git 提交需要它们
err-git-staged-only = { $path } 有不在磁盘上的已暂存更改；请先暂存或取消暂存
err-git-head-not-restored = HEAD 已移动到提交 { $commit }，但索引未写入：{ $index }；HEAD 无法恢复：{ $restore }
err-sparse-index = triad 无法读取稀疏索引；请运行 git sparse-checkout reapply --no-sparse-index
-see-op-log = 请查看 jj op log
err-changed-since-absorb = 吸收之后仓库已更改，因此未撤销；{ -see-op-log }
err-changed-since-split = 拆分之后仓库已更改，因此未撤销；{ -see-op-log }
err-changed-since-preview = 自操作 { $op } 的预览以来仓库已变更；{ -nothing-written }
err-changed-during-write = 写入期间仓库已更改；{ -nothing-written }；请重试
err-same-file = 无法保存 { $path }：两侧是同一个文件，且编辑不同
err-edited-while-stale = 工作副本含有在过时期间所做的编辑；请运行 jj workspace update-stale 以记录它们
-nothing-written = 未写入任何内容
err-conflict-changed = { $change } 中的 { $path } 在 triad 读取后已变更；{ -nothing-written }
err-sides-changed = { $path }：原本有 { $before } 方的冲突，经 jj 重新读取后变成了 { $after } 方
err-jj-config-load = 无法读取 jj 配置 { $path }：{ $detail }
err-jj-config-id = { $path }：不是 jj 配置 ID
err-jj-config-value = jj 配置中的 { $key }：{ $detail }
err-jj-config-value-in = { $path }：jj 配置中的 { $key }：{ $detail }
err-jj-config-get = 读取 jj 配置值
err-jj-config-set = 设置 jj 配置值
err-jj-config-find = 查找仓库或工作区的 jj 配置
err-auto-track = `snapshot.auto-track = { $text }` 不是 fileset
err-git-ignores = 读取 git 的忽略文件
err-jj-workspace = 加载 jj 工作区
err-needs-jj = { $command } 需要 jj 仓库
err-commit-changes-moved = 提交的更改已不同；未写入任何内容
err-same-commit = 来源和目标是同一个提交
err-never-changed = 工作副本之前没有提交更改过 { $path }
err-parallel-changes = 多个并行提交最后更改了 { $path }：{ $changes }。请用 --rev 指定其中一个的父提交：{ $example }
err-not-conflicted = { $path } 没有冲突
err-still-conflicted = { $path } 在较新的版本中仍有冲突
err-no-resolved-file = { $path } 在较新的版本中不是文件
err-term-binary = { $path } 是二进制文件，triad 无法合并
err-term-not-text = { $path }：{ $term } 不是文本：{ $detail }
err-term-not-a-file = { $path }：{ $term } 是{ $kind }；只能解决文本冲突
err-kind-symlink = 符号链接
err-kind-submodule = 子模块
err-kind-directory = 目录
err-deleted-everywhere = { $path } 在每一方都已删除；没有可合并的内容
err-empty-or-deleted = { $path } 在一方为空，在另一方已删除；请手动保留或删除该文件
err-conflict-moved = 冲突在 triad 之外发生了变化；文件保持不变
err-unstored-file = 文件含有仓库尚未存储的更改；如要丢弃，请手动删除该文件
err-resolved-in-tree = { $path } 在工作树中已没有冲突标记；请将其标记为已解决，或放回标记以重新合并
err-tree-not-text = { $path }：工作树中的文件不是文本（{ $detail }）；请放回冲突标记，或手动解决
err-not-a-directory = { $path } 不是目录
err-mixed = diff 需要两个文件或两个目录：{ $dir } 是目录，{ $other } 不是
err-overlap = 无法同时保留 { $file } 和 { $below }：{ $file } 会既是文件又是目录
err-index-changed = triad 读取后，{ $path } 在 git 索引中已更改；{ -nothing-written }
err-head-changed = triad 读取后，{ $path } 在 git 的 HEAD 中已更改；{ -nothing-written }
err-file-changed = triad 读取后，{ $path } 在磁盘上已更改；{ -nothing-written }
err-changed-in-save = { $path } 在保存期间于磁盘上已更改，未写入；其之前的文件已写入
err-behind-link = { $path } 位于符号链接 { $link } 之后
err-needs-git = { $command } 需要 git 仓库；在 jj 仓库中请使用 { $instead }
-resolve-with-jj = 请用 `jj resolve` 解决
err-git-in-jj = { $path } 是 jj 仓库，triad 在此只按 jj 的语义合并；{ -resolve-with-jj }
err-git-in-jj-resolve = { $path } 是 jj 的解决目录，triad 在此只按 jj 的语义合并；{ -resolve-with-jj }
err-no-markers = 没有冲突标记
err-unclosed = 第 { $line } 行：冲突未闭合
err-nested = 第 { $line } 行：冲突在另一个冲突内部开始
err-out-of-order = 第 { $line } 行：标记顺序错误
err-no-separator = 第 { $line } 行：冲突在其 ======= 之前结束
err-bad-diff-line = 第 { $line } 行：diff 行不以 ' '、'-' 或 '+' 开头
err-marker-shape = 第 { $line } 行：冲突至少需要两方，且基准比方数少一个，实际为 { $sides } 方、{ $bases } 个基准
err-mixed-arity = 第 { $line } 行：在 { $expected } 方的冲突之后出现 { $found } 方的冲突
err-too-many-sides = 第 { $line } 行：冲突有 { $sides } 方；最多读取 { $max } 方
err-shape = 合并至少需要两方，且基准比方数少一个，实际为 { $sides } 方、{ $bases } 个基准
err-journal-header = 日志没有完整的标头行
err-journal-line = 无法解析日志第 { $index } 行：{ $detail }
err-journal-version = 日志格式为 { $found }，而不是 { $expected }
err-journal-inputs = 日志是为其他输入写的
err-journal-alignment = 日志是为这些输入的另一种对齐写的，例如来自另一个版本的 triad
err-journal-command = 无法应用日志中的命令 { $index }：{ $detail }
err-cannot-open-window = 无法打开窗口：{ $detail }
err-io-not-found = 没有那个文件或目录
err-io-permission = 权限被拒绝
err-io-exists = 文件已存在
err-io-is-directory = 这是一个目录
err-io-not-directory = 不是目录
err-io-full = 设备上没有剩余空间
err-io-read-only = 文件系统为只读

## gpui-component's text

component-replace = 替换
component-replace-all = 全部替换
component-clear = 清除

err-content-limit = 文件有 { $actual } 字节或更多，超过 { $mib } MiB 上限（max-file-size-mib）
err-marker-limit = 宽 { $width } 个字符的冲突标记将占用 { $actual } 字节，超过 { $mib } MiB 上限（max-file-size-mib）
