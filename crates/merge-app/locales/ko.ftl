# The windows' text in Korean. `en.ftl` is the reference: it says how counts and names work.
# Korean has one plural form, so counts need no selector.

## About window

about-title = triad 정보
about-description = 3방향 병합과 2방향 비교
about-vcs-support = Jujutsu용으로 만들었으며 Git을 완전히 지원
about-version = 버전 { $version }
about-build-commit = 커밋 { $commit }
about-build-commit-change = 커밋 { $commit }, 변경 { $change }

## Window parts

result-title = 결과
merge-toolbar = 병합 도구
diff-toolbar = 비교 도구
input-lines = 입력 줄
go-to-line-field = 줄 번호
no-matches = 일치 항목 없음
close = 닫기
copy-message = 메시지 복사
file-dialog-failed = 파일 대화 상자를 표시할 수 없습니다: { $error }
input-search-failed = 검색할 수 없습니다: { $error }
origins-failed = 줄의 출처를 읽을 수 없습니다: { $error }
watch-failed = 디스크의 변경을 감시할 수 없습니다: { $error }
settings-errors = 설정 파일에 오류가 있습니다: { $errors }

## Save, cancel and restore questions

prompt-save-unresolved = 해결되지 않은 충돌이 있는 채로 저장할까요?
prompt-save-with-conflicts = 충돌과 함께 저장
prompt-keep-editing = 계속 편집
prompt-discard-detail = 버리면 아무것도 쓰지 않으며, 병합은 git 또는 jj에서 해결되지 않은 상태로 남습니다.
prompt-discard = 버리기
prompt-cannot-write = 출력을 쓸 수 없습니다
prompt-cannot-record = 저장소가 저장을 기록하지 않았습니다
prompt-no-output = 이 창에는 출력 파일이 없습니다.
prompt-quit = 종료
prompt-try-again = 다시 시도
prompt-restore-session = 이전 세션을 복원할까요?
prompt-restore-detail = 이 파일들의 이전 세션이 해결되지 않은 채 끝났습니다. 선택과 편집 내용을 복원할 수 있습니다.
prompt-restore = 복원
prompt-start-over = 처음부터 시작
prompt-cannot-restore = 세션을 복원할 수 없습니다
prompt-save-changes = 변경 사항을 저장할까요?
prompt-close-choices = 선택을 쓰지 않고 닫을까요?
prompt-close-choices-detail = 버리기를 누르면 창을 닫고 아무것도 쓰지 않습니다.
prompt-drop-fixes = 파일에 한 수정을 버릴까요?
prompt-drop-fixes-detail = 파일이 다른 부모 위에서 다시 병합됩니다.
prompt-converge-conflicts = 충돌 { $count }개를 남기고 수렴할까요?
prompt-converge-conflicts-detail = 병합된 커밋에 충돌이 남습니다. 나중에 triad-merge stack으로 해결하세요.
prompt-refresh-choices = 변경 사항을 다시 나열할까요?
prompt-refresh-choices-detail = 새로 고침은 마지막 나열 이후의 선택을 버립니다.
prompt-cannot-save = 파일을 저장할 수 없습니다
prompt-cannot-open = 파일을 열 수 없습니다
prompt-ok = 확인
prompt-changed-detail = 다시 불러와 편집을 잃거나, 내 버전을 유지하고 나중에 덮어써 저장하세요.
prompt-reload = 다시 불러오기
prompt-output-changed-detail = 병합을 연 뒤 다른 프로그램이 변경했습니다. 저장 후 종료하면 그 변경을 덮어씁니다.
prompt-keep-mine = 내 버전 유지
prompt-working-copy-stale = 저장했지만 작업 사본이 오래되었습니다
prompt-working-copy-stale-detail = jj가 디스크의 파일을 업데이트하지 못했습니다. 읽기 전용 폴더 같은 원인을 고친 뒤 작업 사본을 업데이트하세요.
prompt-index-left-alone = 저장했지만 git 인덱스는 그대로입니다
prompt-index-left-alone-detail = git add나 git merge --abort 등으로 triad 밖에서 충돌이 바뀌었습니다. 결과를 스테이징하려면 git add를 실행하세요.
prompt-cannot-update-working-copy = 작업 사본을 업데이트할 수 없습니다
prompt-update-working-copy = 작업 사본 업데이트
prompt-not-now = 나중에
prompt-changed-on-disk = { $name } 파일이 디스크에서 변경되었습니다.
prompt-descendants-changed = 저장하면 하위 커밋 { $count }개의 충돌이 바뀝니다.
prompt-unresolved-detail = 충돌 { $count }개가 표시를 유지하므로 병합은 해결되지 않은 상태로 남습니다.
prompt-unresolved-detail-git = 충돌 { $count }개가 표시를 유지하므로 병합은 해결되지 않은 상태로 남습니다. 그 후 git mergetool이 파일을 되돌리니, 다시 실행하면 이 세션을 복원합니다.

## Counts

count-commits = 커밋 { $count }개
count-files = 파일 { $count }개
count-versions = 버전 { $count }개
count-hunks = 헝크 { $count }개
changes-kept = 변경 { $count }개 중 { $kept }개 유지
count-differences = 차이 { $count }개
count-conflicts = 충돌 { $count }개
count-inherited-conflicts = 상속된 충돌 { $count }개
count-unchanged-lines = 변경되지 않은 줄 { $count }개
count-duplicated-blocks = 중복 블록 { $count }개

## Conflicted commits (stack window)

no-paths = 없음
stack-title = 충돌이 있는 커밋
stack-empty = 충돌이 있는 커밋이 없습니다
refresh = 새로 고침
stack-preview = 저장 미리 보기
preview-running = 저장 미리 보는 중…
working-copy = 작업 사본
no-description = (설명 없음)
commit-tooltip =
    변경 ID: { $change }
    커밋 ID: { $commit }
    날짜: { $date }
inherited = (상속됨)
inherited-from = ({ $origin }에서 상속됨)
origin-divergent = (분기됨)
origin-hidden = (숨겨짐)
stack-resolved = { $change }에서 { $path }을(를) 해결했습니다
stack-saved-conflicts = { $change }에 { $path }을(를) 충돌과 함께 저장했습니다
stack-error = { $change }에서 { $path }의 병합이 오류로 끝났습니다
stack-inherited = { $path }은(는) { $origin }에서 충돌을 물려받았습니다: 먼저 그곳에서 해결하세요
stack-inherited-hidden = { $path }은(는) { $origin }에서 충돌을 물려받았습니다
preview-resolves = 저장하면 { $change }에서 이 경로가 해결됩니다
preview-keeps = 저장 후에도 { $change }에 충돌이 남습니다
preview-no-rebase = 리베이스되는 하위 커밋이 없습니다

## Status icons

status-added = 추가됨
status-modified = 수정됨
status-deleted = 삭제됨
status-moved = 이동됨
status-copied = 복사됨
status-conflicted = 충돌

## Changed files (directory window)

dirs-title = 변경된 파일
dirs-empty = 다른 파일이 없습니다
dirs-against = { $files }, { $rev }과(와) 비교
file-added = 추가됨
file-deleted = 삭제됨
file-modified = 수정됨
file-renamed = { $from }에서 이름 변경
file-copied = { $from }에서 복사
file-from = { $from }에서
file-undecodable = 디코딩 불가
file-binary = 바이너리
file-image = 이미지
file-special = 특수 파일
file-label = { $path } { $change }
file-label-why = { $path } { $change }, { $why }
at-operation = 작업 { $operation } 시점의 @
no-file = { $name } (파일 없음)

## History window

history-title = ‘{ $path }’ 기록
history-empty = 버전이 없습니다
history-compare-current = 현재 파일과 비교
version-conflict = (충돌)
evolog-title = { $change }의 버전
interdiff-title = { $short } 이후의 { $change }
dirs-since = { $files }, { $short } 이후
interdiff-rebased = { $short } 시점의 { $change } (리베이스됨)
interdiff-version = { $short } 시점의 { $change }
evolog-no-difference = 현재 버전과 차이가 없습니다
evolog-select-version = 버전을 선택하면 그 이후 변경이 편집한 내용을 봅니다
version-absent = (없음)
version-current = 현재
version-no-changes = (변경 없음)
version-conflict-no-changes = (충돌, 변경 없음)
version-other = (기타)

## Absorb window

absorb-title = 흡수
absorb-empty = 흡수할 것이 없습니다
absorb-done = 완료
absorb-whole-path-refused = 나중 커밋이 이 파일을 바꿉니다: 더 최근 커밋이나 새 커밋으로 보내세요
absorb-undo = 실행 취소
absorb-undone = 흡수를 되돌렸습니다
absorb-send-to = { $change }(으)로 보내기
absorb-dot-commit = 헝크 { $number }은(는) { $change }(으)로 이동
absorb-dot-stays = 헝크 { $number }은(는) { $source }에 남음
absorb-new-commit = 새 커밋 { $commit }
absorb-send-to-new = 새 커밋 { $commit }(으)로 보내기
absorb-dot-new = 헝크 { $number }은(는) 새 커밋 { $commit }(으)로 갑니다
absorb-new-description = 새 커밋 { $commit }의 설명
absorb-blocked-change = 새 커밋 { $commit }에 변경이 없습니다
absorb-blocked-description = 새 커밋 { $commit }에 설명이 없습니다
absorb-new-note = { $changes }을(를) { $commits }(으)로 옮겼습니다
count-new-commits = 새 커밋 { $count }개
absorb-note = { $hunks }을(를) { $commits }에 흡수했습니다
absorb-kept = 헝크 { $count }개는 { $source }에 남습니다
absorb-conflict = 이제 { $change }의 { $paths }에 충돌이 있습니다
absorb-conflict-gone = { $change }의 { $paths }에 더 이상 충돌이 없습니다
absorb-conflict-help = triad-merge stack으로 해결하거나 jj undo로 흡수를 되돌리세요
absorb-conflict-short = { $changes }에 새 충돌: 실행 취소하거나 triad-merge stack을 실행하세요
stays-in = { $source }에 남습니다
stays-no-commit = { $source }에 남습니다: 그 줄을 쓴 커밋이 하나로 정해지지 않습니다
stays-would-conflict = { $source }에 남습니다: { $change }에서 충돌합니다
stays-whole-path = { $source }에 남습니다: 파일 전체는 보낸 곳으로만 갑니다
working-copy-stale = 작업 사본이 오래되었습니다: jj workspace update-stale
index-left-alone = triad 밖에서 충돌이 바뀌었습니다: git 인덱스는 그대로입니다
absorb-skipped = { $path } 건너뜀: { $reason }

## Split window

count-changes = 변경 { $count }개
split-title = 커밋으로 분할
split-write = 완료
split-add = 커밋 추가
split-save = 커밋을 저장하고 계속
split-send-to = 커밋 { $commit }(으)로 보내기
split-keep-in = { $change }에 유지
id-menu = ID 복사
copy-change-id = 변경 ID 복사
copy-commit-id = 커밋 ID 복사
copy-operation-id = 작업 ID 복사
split-remove = 커밋 제거
split-remove-title = 커밋 { $commit }을(를) 제거할까요?
absorb-remove-title = 새 커밋 { $commit }을(를) 제거할까요?
remove-commit-detail = { $source }(으)로 돌아가는 변경: { $hunks }
remove-commit-answer = 제거
split-under = @ 아래
split-parallel = 병렬
split-commit = 커밋 { $number }
split-description = 커밋 { $number } 설명
split-note = { $changes }을(를) { $commits }(으)로 분할했습니다
split-undone = 분할을 되돌렸습니다
split-dot-commit = 변경 { $number }은(는) 커밋 { $commit }(으)로 이동
split-dot-stays = 변경 { $number }은(는) { $change }에 남음
route-dot-divided = 변경 { $number }은(는) 줄 단위로 나뉘어 있습니다
route-count = { $target }: { $changes }
route-count-rest = { $changes }은(는) 다른 { $commits }로
count-other-commits = 커밋 { $count }개
split-blocked-change = 커밋 { $commit }에 변경이 없습니다
split-blocked-description = 커밋 { $commit }에 설명이 없습니다
route-blocked-parallel = { $source }에 자식이 있습니다. ‘{ $parallel }’ 대신 ‘{ $under }’를 선택하세요

## Converge window
converge-changes = 분기된 변경 { $count }개
converge-copies = 사본 { $count }개
converge-rebases = 자손 { $count }개 리베이스
converge-gains = { $count }개에 충돌 발생
converge-title = 분기된 변경 수렴
converge-write = 완료
converge-write-tip = 변경 { $count }개를 한 번의 작업으로 수렴합니다
converge-empty = 분기된 변경이 없습니다
converge-parents = 부모
converge-description = 설명
converge-author = 작성자
converge-choose-one = 선택하세요: { $a }
converge-choose-two = 선택하세요: { $a }, { $b }
converge-choose-three = 선택하세요: { $a }, { $b }, { $c }
converge-the-parents = 부모
converge-the-description = 설명
converge-the-author = 작성자
converge-descriptions-differ = 설명이 다름
converge-same-both = 두 사본에서 같음
converge-same-all = 모든 사본에서 같음
converge-copies-heading = 사본
converge-reason = 에이전트의 이유: { $reason }
converge-no-result = 아직 결과 없음
converge-files = 병합된 커밋: 변경된 파일 { $count }개
converge-age-now = 방금
converge-age-minutes = { $count }분 전
converge-age-hours = { $count }시간 전
converge-age-days = { $count }일 전
converge-use-parents = 부모 사용
converge-use-description = 설명 사용
converge-use-author = 작성자 사용
converge-take-parents = 병합된 커밋을 { $copy }의 부모 위에 놓습니다. 파일이 바뀔 수 있습니다.
converge-take-description = { $copy }의 설명만 가져옵니다. 파일은 바뀌지 않습니다.
converge-take-author = { $copy }의 작성자만 가져옵니다. 파일은 바뀌지 않습니다.
converge-parents-descend = 이 사본은 다른 사본의 자손이므로 그 부모는 병합된 커밋의 부모가 될 수 없습니다
converge-parents-first = 파일을 보려면 부모를 선택하세요
converge-field = 병합된 커밋의 설명
converge-field-prompt = 설명 선택 또는 입력
converge-previewing = 병합 미리 보는 중…
converge-preview = 미리 보기: { $effects }
converge-moved = 목록을 만든 뒤 저장소가 바뀌었습니다: 수렴하려면 새로 고치세요
converge-choice-gone = 선택한 사본이 없어졌습니다: 부모와 작성자를 확인하세요
converge-fix = 충돌 { $count }개를 해결하세요: 빨간색 파일을 클릭하세요
converge-fixes-gone = 병합이 바뀌었습니다: 파일을 다시 수정하세요
converge-clean = 충돌 없음, 리베이스할 자손 없음
converge-immutable = 변경 불가
converge-not-in-revset = revset에 없음
converge-no-difference = 병합된 커밋이 변경한 파일이 없습니다
converge-merged = 병합됨

## Open dialog

open-title-merge = 병합 열기
open-title-diff = 비교 열기
mode-merge = 병합
mode-diff = 비교
start-merge = 병합
start-diff = 비교
slot-base = 기준
slot-left = 왼쪽
slot-right = 오른쪽
slot-output = 출력
choose-base = 기준 파일 선택
choose-left = 왼쪽 파일 선택
choose-right = 오른쪽 파일 선택
choose-output = 출력 파일 선택
missing-slot = ‘{ $slot }’에 쓸 파일을 선택하세요

## Menus

menu-settings = 설정…
menu-save = 저장
menu-save-and-exit = 저장 후 종료
menu-save-copy-as = 다른 이름으로 사본 저장…
menu-cancel = 취소
menu-edit = 편집
menu-merge = 병합
menu-go = 이동
menu-view = 보기
menu-undo = 실행 취소
menu-redo = 다시 실행
menu-find = 찾기…
menu-go-to-line = 줄로 이동…
menu-copy-as-patch = 패치로 복사
menu-copy-difference-as-patch = 차이를 패치로 복사
menu-toggle-left = 왼쪽 전환
menu-toggle-base = 기준 전환
menu-toggle-right = 오른쪽 전환
menu-clear-choice = 선택 지우기
menu-pick-selected-lines = 선택한 줄 고르기
menu-take-base = 기준 채택
menu-take-left = 왼쪽 채택
menu-take-right = 오른쪽 채택
menu-take-left-then-right = 왼쪽 다음 오른쪽 채택
menu-take-right-then-left = 오른쪽 다음 왼쪽 채택
menu-take-sorted-union = 정렬된 합집합 채택
menu-take-left-all-unresolved = 해결되지 않은 모든 충돌에 왼쪽 채택
menu-take-right-all-unresolved = 해결되지 않은 모든 충돌에 오른쪽 채택
menu-take-whole-left = 왼쪽 파일 전체 채택
menu-take-whole-right = 오른쪽 파일 전체 채택
menu-executable = 실행 비트 변경 유지
menu-carry-moved-edit = 편집을 이동된 블록으로 옮기기
menu-drop-duplicate = 중복 제거
menu-next-difference = 다음 차이
menu-previous-difference = 이전 차이
menu-next-conflict = 다음 충돌
menu-previous-conflict = 이전 충돌
menu-go-to-move-end = 이동의 다른 끝으로
menu-go-to-file-list = 파일 목록으로
menu-base-pane = 기준 창
menu-blame = 출처
menu-syntax = 구문 강조
menu-soft-wrap = 자동 줄 바꿈
menu-whitespace = 공백 표시
menu-collapse-unchanged = 변경되지 않은 부분 접기
menu-unified = 통합 보기
menu-scroll-sync = 결과 스크롤 동기화

## Toolbar

tool-label-difference = 차이
tool-label-conflict = 충돌
tool-label-left = 왼쪽
tool-label-right = 오른쪽
more = 더 보기
more-menu = 다른 선택
more-base = 기준
more-left-then-right = 왼쪽 다음 오른쪽
more-right-then-left = 오른쪽 다음 왼쪽
more-none = 없음
tool-previous-difference = 이전 차이
tool-next-difference = 다음 차이
tool-previous-conflict = 이전 충돌
tool-next-conflict = 다음 충돌
tool-left = 현재 영역에서 왼쪽 전환
tool-base = 현재 영역에서 기준 전환
tool-right = 현재 영역에서 오른쪽 전환
tool-left-then-right = 현재 영역에서 왼쪽 다음 오른쪽 채택
tool-right-then-left = 현재 영역에서 오른쪽 다음 왼쪽 채택
tool-clear = 현재 영역의 선택 지우기
tool-undo = 실행 취소
tool-redo = 다시 실행
tool-base-pane = 기준 창 표시 또는 숨기기
tool-find = 찾기
tool-go-to-line = 결과의 줄로 이동
tool-syntax = 구문 색상 켜기 또는 끄기
tool-soft-wrap = 자동 줄 바꿈 켜기 또는 끄기
tool-whitespace = 공백 표시 또는 숨기기
tool-executable = 실행 비트 변경을 유지하거나 버리기

## Conflict badge and pick targets

pick-label = { $title }, 영역 { $region }/{ $regions }
pick-label-part = { $title }, 영역 { $region }/{ $regions }, 일부
pick-label-unresolved = { $title }, 영역 { $region }/{ $regions }, 해결되지 않음
pick-label-inherited = { $title }, 영역 { $region }/{ $regions }, 해결되지 않음, 상속됨
inherited-pill = 상속됨
line-pick-label = { $title }, { $line }번째 줄
badge-conflict = 충돌 { $number }/{ $count }
badge-sides = { $kept }/{ $sides }개 쪽
badge-all-resolved = 모두 해결됨
badge-resolved-one = 충돌 해결됨
badge-resolved-all = { $count }개 모두 해결됨
badge-unresolved-of = { $unresolved }/{ $count }개 해결되지 않음

## Panes

role-left = 왼쪽
role-right = 오른쪽
role-base = 기준
role-side = 쪽 { $number }
role-base-of = 기준 { $number }
role-result = 결과
role-parent = 부모
role-change = 변경
role-selected = 선택 결과
selection-markers = 이 파일에는 충돌 표식이 있습니다: 각 충돌을 통째로 유지하거나 버리세요
select-title = 변경 사항 선택
select-title-stage = 변경 사항 스테이징
select-title-unstage = 스테이징 취소
select-title-discard = 변경 사항 버리기
select-title-move = 변경 사항 이동
select-title-restore = 변경 사항 복원
select-note-stage = 유지한 변경은 인덱스에 들어가고 파일은 그대로입니다
select-note-unstage = 버린 변경은 인덱스에서 빠지고 파일은 그대로입니다
select-note-discard = 버린 변경은 파일에서 제거되며 git에 사본이 남지 않습니다
select-note-move = 유지한 변경은 { $source }에서 { $destination }(으)로 이동하고 나머지는 { $source }에 남습니다
select-note-restore = 버린 변경은 { $source }에서 제거됩니다
side-index = 인덱스
side-working-tree = 작업 트리
left-out-conflict = { $path } 제외: 충돌이 있어 triad-merge resolve로 해결합니다
left-out-submodule = { $path } 제외: 서브모듈이거나 다른 저장소입니다
left-out-large = { $path } 제외: max-file-size-mib를 넘습니다
left-out-link = { $path } 제외: 심볼릭 링크이며 core.symlinks가 꺼져 있습니다
left-out-special = { $path } 제외: 일반 파일이 아닙니다
files-list = 변경된 파일
keep-all-files = 모든 파일 유지
keep-file = { $path } 유지
file-kept = 유지됨
file-kept-part = 일부 유지됨
file-dropped = 버림
executable = 실행 가능
not-executable = 실행 불가
whole-absent = 파일 없음
whole-text = 텍스트, { $encoding }
whole-empty = 빈 파일
whole-binary = 바이너리 파일
whole-large = 크기 제한을 넘는 파일
whole-link = { $target } 링크
image-unknown = 이 창에서 표시할 수 있는 이미지가 아닙니다
image-unreadable = 이 이미지를 읽을 수 없습니다: { $reason }
image-too-large = { $width } × { $height } 픽셀: 한 변 { $max } 픽셀 제한을 넘습니다
whole-bytes =
    { $count ->
       *[other] { $count }바이트
    }
cell-line = { $title }, { $line }번째 줄: { $text }
cell-no-line = { $title }, 줄 없음
cell-no-line-deleted = { $title }, 줄 없음: { $deleted }
placeholder-nothing = 선택 없음({ $count }줄 버림)
placeholder-deleted = { $count }줄 삭제됨({ $roles })
lines-deleted = { $count }줄 삭제됨
collapse-side = { $title } 접기
expand-side = { $title } 펼치기
previous-match = { $title }의 이전 일치 항목
next-match = { $title }의 다음 일치 항목
match-count = { $number }/{ $count }
go-to-line-prompt = 줄로 이동(1–{ $last }):
go-to-line-current = 현재 줄 { $line }/{ $last }
go-to-line-target = { $line }번째 줄로 이동
temporary-copy-banner = { $tool }의 읽기 전용 임시 사본: 작업 사본을 편집하려면 triad-merge diff PATH를 실행하세요
snapshot-failed-banner = 저장했지만 jj가 저장을 기록하지 않았습니다: { $error }
conflict-markers-file = 이 파일에는 충돌 표식이 있습니다: 해결을 누르면 병합 창에서 각 쪽을 엽니다
conflict-markers-side = { $title }에 충돌이 있어 여기에 표식 그대로 표시합니다
resolve-conflict = 해결
show-merge = 병합으로 보기
show-diff = 차이로 보기
resolve-here = { $path }에 충돌이 있어 여기서 해결하도록 열었습니다
stored-merge = 읽기 전용: { $title }의 충돌입니다
resolved-merge = 읽기 전용: { $conflicted }의 충돌을 { $resolved }에서 해결한 대로 보여 줍니다
resolved-merge-unmatched = 읽기 전용: { $conflicted }의 충돌을 { $resolved }에서 해결한 대로 표시 (옆 줄이 바뀐 충돌 제외)
read-failed-banner = { $name }을(를) 다시 불러올 수 없어 창이 현재 텍스트를 유지합니다: { $error }
output-changed-banner = 디스크에서 { $name }이(가) 변경되었습니다: 저장 후 종료하면 덮어씁니다
copy-to-right = 이 차이를 오른쪽으로 복사
copy-to-left = 이 차이를 왼쪽으로 복사
initial-base = B
initial-left = L
initial-right = R
moved-to-base = 이동된 블록: 다른 끝, 기준 { $line }번째 줄로
moved-to-left = 이동된 블록: 다른 끝, 왼쪽 { $line }번째 줄로
moved-to-right = 이동된 블록: 다른 끝, 오른쪽 { $line }번째 줄로
diff-pane-left = 왼쪽: { $name }
diff-pane-right = 오른쪽: { $name }
diff-pane-unified = 통합 보기: { $left } 대 { $right }

## Status bar

repo-vcs = { $vcs } 저장소
repo-none = 저장소 없음
mode = { $vcs } 병합
mode-word = { $vcs } 단어 단위 병합
encoding-utf8-bom = UTF-8 BOM 포함
encoding-utf16le-bom = UTF-16 LE BOM 포함
encoding-utf16be-bom = UTF-16 BE BOM 포함
encoding-utf8-as-windows-1252 = Windows-1252로 읽은 UTF-8
inputs-differ = { $encoding }(입력이 다름)
word-merged = { $count }개 단어 단위로 병합
unresolved = { $count }개 해결되지 않음
mixed-endings = 줄 끝 혼용
lookalike-character = { $code } { $name } (ASCII { $ascii } 아님)
journal-off-shared = 저널 없음: 이 병합은 다른 창에서 열려 있습니다
journal-off-unlocked = 저널 없음: 잠글 수 없습니다
journal-off-kept = 저널 없음: 이전 세션의 저널을 복원용으로 남겨 둡니다
journal-off-full = 저널 없음: { $mib } MiB를 넘었습니다
compare-whitespace = 공백 구분
compare-line-endings = 줄 끝 무시
compare-trailing = 줄 끝 공백 무시
compare-amount = 공백 양 무시
compare-all = 모든 공백 무시
case-ignored = 대소문자 무시
patterns-ignored = 패턴 무시
blank-lines-ignored = 빈 줄 무시
diverge-whitespace-jj = 공백 비교가 jj와 다름
diverge-case = 대소문자 무시, { $vcs }{ $vcs ->
        [git] 과
       *[other] 와
    } 다름
diverge-patterns = 패턴 무시, { $vcs }{ $vcs ->
        [git] 과
       *[other] 와
    } 다름
diverge-same-change-git = 같은 변경 유지, git과 다름
diverge-word-git = 단어 단위 병합, git과 다름
diverge-deep = 충돌 내부 분할, { $vcs }{ $vcs ->
        [git] 과
       *[other] 와
    } 다름
diverge-syntax = 구문 경계 유지, { $vcs }{ $vcs ->
        [git] 과
       *[other] 와
    } 다름
copy-saved =
    { $count ->
        [0] 사본 저장됨, 해결됨
       *[other] 사본 저장됨, 충돌 { $count }개
    }
saved-selection = 저장됨
copy-saved-selection = 사본 저장됨
saved =
    { $count ->
        [0] 저장됨, 해결됨
       *[other] 저장됨, 충돌 { $count }개
    }

## Result pane's right-click menu

choice-none = 없음
choice-base = 기준
choice-left = 왼쪽
choice-right = 오른쪽
choice-left-then-right = 왼쪽 + 오른쪽
choice-right-then-left = 오른쪽 + 왼쪽
action-sorted-union = 정렬된 합집합
suggested = 제안: { $action }
suggested-carry = 제안: { $from }의 편집을 { $line }번째 줄로 옮기기
suggested-drop = 제안: { $line }번째 줄의 중복 제거
edit-cut = 잘라내기
edit-copy = 복사
edit-paste = 붙여넣기
edit-select-all = 모두 선택

## Error details

err-cannot-read = { $path }을(를) 읽을 수 없습니다: { $detail }
err-cannot-read-plain = { $path }을(를) 읽을 수 없습니다
err-cannot-write = { $path }에 쓸 수 없습니다: { $detail }
err-cannot-save = { $path }을(를) 저장할 수 없습니다: { $detail }
err-cannot-find = { $path }을(를) 찾을 수 없습니다: { $detail }
err-in = { $path }: { $detail }
err-at-rev = { $rev }의 { $path }: { $detail }
err-not-recorded = { $path }은(는) 기록되었지만 저장소가 저장을 기록하지 않았습니다: { $detail }
err-save-writing = 저장이 병합을 쓰는 중입니다
err-no-output = 병합에 쓸 출력이 없습니다
err-save-running = 저장이 진행 중입니다
err-session-ended = 병합이 끝났습니다
err-read-only = 이 병합은 읽기 전용입니다
err-encode = { $encoding }은(는) { $line }번째 줄의 { $character } (U+{ $code })을(를) 담을 수 없습니다
err-binary = 바이너리 파일: 처음 { $bytes }바이트 안에 NUL 바이트가 있습니다
err-invalid-utf8 = 바이트 오프셋 { $offset }에서 잘못된 UTF-8을 발견했습니다
err-invalid-utf16 = 바이트 { $offset }에 짝이 없는 UTF-16 서로게이트가 있습니다
err-odd-utf16 = 바이트 수가 홀수인 UTF-16 파일입니다
err-too-many-lines = 텍스트가 { $lines }줄로 한도 { $limit }줄(max-file-size-mib)을 넘습니다
err-not-a-repository = { $path }은(는) git 또는 jj 저장소 안에 있지 않습니다
err-not-utf8-path = { $path }은(는) UTF-8 경로가 아닙니다
err-no-working-copy = { $path }에 작업 사본이 없습니다
err-outside-repository = { $path }은(는) 저장소 밖에 있습니다
-run-update-stale = jj workspace update-stale을 실행한 뒤 다시 시도하세요
err-stale-file = 디스크의 { $path }은(는) @와 일치하지 않습니다. { -run-update-stale }
err-stale-workspace = { $path }의 작업 사본이 오래되었습니다. { -run-update-stale }
err-unknown-revision = 알 수 없는 리비전 { $rev }
err-ambiguous-revision = 리비전 { $rev }이(가) 모호합니다
err-shallow-history = 얕은 클론에 커밋 { $commit } 이전의 기록이 없어 { $path }의 마지막 변경을 찾을 수 없습니다. git fetch --unshallow를 실행한 뒤 다시 시도하세요
err-conflicted-at = { $path }은(는) { $rev }에서 충돌합니다
err-no-index = { $name }에 인덱스가 없습니다
err-immutable = 커밋 { $rev }은(는) 변경할 수 없습니다
err-not-conflicted-at = { $path }은(는) { $rev }에서 충돌하지 않습니다
err-bad-config = { $key }의 값 { $value }을(를) 알 수 없습니다
err-backend = { $context }: { $detail }
err-not-a-file-conflict = { $path }은(는) 파일 간 충돌이 아닙니다
err-not-in-solution = { $path }은(는) 병합된 커밋의 파일이 아닙니다
err-crossed-changes = { $change }의 사본과 다른 분기된 변경의 사본이 서로의 자손입니다. 다음으로 하나만 수렴하세요: -r 'change_id(CHANGE)'
err-unknown-operation = 작업 { $op }이(가) 없습니다: { $reason }
err-no-working-copy-at = 작업 { $op } 시점에 작업 공간에 @이(가) 없습니다
err-not-a-destination = --into의 { $rev }은(는) @의 변경 가능한 조상이 아닙니다
err-whole-path-changed = 변경 { $change }은(는) { $commit }에서 충돌합니다. 그 커밋이 나중에 경로를 바꿉니다
err-lines-into-existing = 변경 { $change }: 줄을 고른 헝크는 남거나 새 커밋으로만 갈 수 있습니다
err-not-a-hunk = 변경 { $change }은(는) 헝크가 아닙니다. 헝크만 줄을 가집니다
err-no-line = 변경 { $change }에 { $side ->
        [removed] 제거된
       *[added] 추가된
    } 줄 { $line }이(가) 없습니다
err-no-lines = 변경 { $change }: { $side ->
        [removed] 제거된
       *[added] 추가된
    } 줄의 범위가 비어 있습니다
err-no-change = 변경 { $change }이(가) 없습니다. 변경은 { $count }개입니다
err-no-commit = 커밋 { $commit }이(가) 없습니다. 커밋은 { $count }개입니다
err-empty-commit = 커밋 { $commit }에 들어가는 변경이 없습니다
err-parallel-with-children = { $commit }에 자식이 있습니다. --parallel은 자식이 없는 커밋만 나눕니다
err-hidden-source = { $rev }는 숨겨진 커밋을 가리킵니다: 이후 작업이 다시 쓰거나 버렸습니다
err-several-divergent = 분기된 변경이 { $count }개 있습니다. -r 'change_id(CHANGE)'로 하나를 지정하세요: { $changes }
err-not-a-copy = { $copy }은(는) { $change }의 사본 하나를 가리키지 않습니다
err-copy-descends = { $copy }은(는) 다른 사본의 자손이므로 그 부모를 해결 결과의 부모로 쓸 수 없습니다
err-dragged-path = { $path }도 변경됩니다. 파일과 그 파일을 대체하는 디렉터리를 함께 옮기세요
err-repository-moved = 작업 { $op } 이후 저장소가 바뀌었습니다. 헝크를 다시 나열하세요
err-divergences-moved = 작업 { $op } 이후 저장소가 바뀌었습니다. 분기된 변경을 다시 나열하세요
err-not-listing-token = { $token }은(는) 목록의 토큰이 아닙니다. 변경을 다시 나열하세요
err-listing-changed = 변경이 목록 { $token }과(와) 다릅니다. 변경을 다시 나열하세요
err-git-in-progress = git { $command }이(가) 끝나지 않았습니다. 먼저 끝내거나 중단하세요
err-index-conflicted = 인덱스에 충돌이 있습니다. 먼저 해결하세요
err-working-copy-moved = 목록 { $id } 이후 작업 사본이 바뀌었습니다. 변경을 다시 나열하세요
err-cannot-sign = commit.gpgsign이 켜져 있지만 triad는 커밋에 서명할 수 없습니다
err-git-no-identity = user.name과 user.email이 설정되지 않았습니다. git은 커밋에 이 값이 필요합니다
err-git-staged-only = { $path }에 디스크에 없는 스테이징된 변경이 있습니다. 먼저 스테이징하거나 언스테이징하세요
err-git-head-not-restored = HEAD가 커밋 { $commit }(으)로 이동했지만 인덱스를 쓰지 못했습니다: { $index }. HEAD를 되돌리지 못했습니다: { $restore }
err-sparse-index = triad는 스파스 인덱스를 읽을 수 없습니다. git sparse-checkout reapply --no-sparse-index를 실행하세요
-see-op-log = jj op log를 확인하세요
err-changed-since-absorb = 흡수 이후 저장소가 바뀌어 되돌리지 않습니다. { -see-op-log }
err-changed-since-split = 분할 이후 저장소가 바뀌어 되돌리지 않습니다. { -see-op-log }
err-changed-since-preview = 작업 { $op }에서 미리 본 이후 저장소가 바뀌었습니다. { -nothing-written }
err-changed-during-write = 쓰는 동안 저장소가 바뀌었습니다. { -nothing-written }. 다시 시도하세요
err-same-file = { $path }을(를) 저장할 수 없습니다: 양쪽이 이 파일이며 편집 내용이 다릅니다
err-edited-while-stale = 작업 사본에 오래된 동안 만든 편집이 있습니다. 기록하려면 jj workspace update-stale을 실행하세요
-nothing-written = 아무것도 쓰지 않았습니다
err-conflict-changed = { $change }의 { $path }이(가) triad가 읽은 뒤 바뀌었습니다. { -nothing-written }
err-sides-changed = { $path }: 쪽이 { $before }개인 충돌을 jj가 다시 읽었더니 쪽이 { $after }개였습니다
err-jj-config-load = jj 설정 { $path }을(를) 읽을 수 없습니다: { $detail }
err-jj-config-id = { $path }: jj 설정 ID가 아닙니다
err-jj-config-value = jj 설정의 { $key }: { $detail }
err-jj-config-value-in = { $path }: jj 설정의 { $key }: { $detail }
err-jj-config-get = jj 설정 값 읽기
err-jj-config-set = jj 설정 값 쓰기
err-jj-config-find = 저장소 또는 작업 공간의 jj 설정 찾기
err-auto-track = `snapshot.auto-track = { $text }`은(는) fileset이 아닙니다
err-git-ignores = git 무시 파일 읽기
err-jj-workspace = jj 작업 공간 불러오기
err-needs-jj = { $command }에는 jj 저장소가 필요합니다
err-commit-changes-moved = 커밋의 변경 사항이 달라졌습니다. 아무것도 쓰지 않습니다
err-same-commit = 원본과 대상이 같은 커밋입니다
err-never-changed = 작업 사본 이전에 { $path }을(를) 변경한 커밋이 없습니다
err-parallel-changes = 병렬 커밋 여러 개가 { $path }을(를) 마지막으로 변경했습니다: { $changes }. 그중 하나의 부모를 --rev로 지정하세요: { $example }
err-not-conflicted = { $path }은(는) 충돌하지 않습니다
err-still-conflicted = { $path }은(는) 이후 버전에서도 충돌합니다
err-no-resolved-file = { $path }은(는) 이후 버전에서 파일이 아닙니다
err-term-binary = { $path }은(는) 바이너리 파일이므로 triad가 병합할 수 없습니다
err-term-not-text = { $path }: { $term }은(는) 텍스트가 아닙니다: { $detail }
err-term-not-a-file = { $path }: { $term }은(는) { $kind }입니다. 텍스트 충돌만 해결할 수 있습니다
err-kind-symlink = 심볼릭 링크
err-kind-submodule = 서브모듈
err-kind-directory = 디렉터리
err-deleted-everywhere = { $path }은(는) 모든 쪽에서 삭제되었습니다. 병합할 것이 없습니다
err-empty-or-deleted = { $path }은(는) 한쪽에서는 비어 있고 다른 쪽에서는 삭제되었습니다. 직접 유지하거나 삭제하세요
err-conflict-moved = triad 밖에서 충돌이 바뀌었습니다. 파일은 그대로입니다
err-unstored-file = 파일에 저장소가 저장하지 않은 변경 사항이 있습니다. 버리려면 파일을 직접 삭제하세요
err-resolved-in-tree = { $path }의 작업 트리에 충돌 표시가 남아 있지 않습니다. 해결됨으로 표시하거나, 표시를 되돌려 다시 병합하세요
err-tree-not-text = { $path }: 작업 트리의 파일이 텍스트가 아닙니다({ $detail }). 충돌 표시를 되돌리거나 직접 해결하세요
err-not-a-directory = { $path }은(는) 디렉터리가 아닙니다
err-mixed = diff는 파일 두 개 또는 디렉터리 두 개를 받습니다: { $dir }은(는) 디렉터리이고 { $other }은(는) 아닙니다
err-overlap = { $file }과(와) { $below }을(를) 둘 다 유지할 수 없습니다: { $file }이(가) 파일이면서 디렉터리가 됩니다
err-index-changed = triad가 읽은 뒤 git 인덱스에서 변경됨: { $path }. { -nothing-written }
err-head-changed = triad가 읽은 뒤 git HEAD에서 변경됨: { $path }. { -nothing-written }
err-file-changed = triad가 읽은 뒤 디스크에서 변경됨: { $path }. { -nothing-written }
err-changed-in-save = 저장하는 동안 디스크에서 변경되어 쓰지 않음: { $path }. 그 앞의 파일은 썼습니다
err-behind-link = 심볼릭 링크 { $link } 너머에 있음: { $path }
err-needs-git = { $command }에는 git 저장소가 필요합니다. jj 저장소에서는 { $instead } 명령을 사용하세요
-resolve-with-jj = `jj resolve`로 해결하세요
err-git-in-jj = { $path }은(는) jj 저장소이며, triad는 여기서 jj 방식으로만 병합합니다. { -resolve-with-jj }
err-git-in-jj-resolve = { $path }은(는) jj의 해결용 디렉터리이며, triad는 여기서 jj 방식으로만 병합합니다. { -resolve-with-jj }
err-no-markers = 충돌 표시가 없습니다
err-unclosed = { $line }번째 줄: 충돌이 닫히지 않았습니다
err-nested = { $line }번째 줄: 충돌이 다른 충돌 안에서 시작합니다
err-out-of-order = { $line }번째 줄: 표시의 순서가 맞지 않습니다
err-no-separator = { $line }번째 줄: 충돌이 ======= 앞에서 끝납니다
err-bad-diff-line = { $line }번째 줄: diff 줄이 ' ', '-', '+' 중 어느 것으로도 시작하지 않습니다
err-marker-shape = { $line }번째 줄: 충돌에는 둘 이상의 쪽과 그보다 하나 적은 기준이 필요하지만 쪽 { $sides }개, 기준 { $bases }개입니다
err-mixed-arity = { $line }번째 줄: { $expected }쪽 충돌 뒤에 { $found }쪽 충돌이 있습니다
err-too-many-sides = { $line }번째 줄: { $sides }쪽 충돌입니다. 최대 { $max }쪽까지 읽습니다
err-shape = 병합에는 둘 이상의 쪽과 그보다 하나 적은 기준이 필요하지만 쪽 { $sides }개, 기준 { $bases }개입니다
err-journal-header = 저널에 온전한 헤더 줄이 없습니다
err-journal-line = 저널의 { $index }번째 줄을 해석할 수 없습니다: { $detail }
err-journal-version = 저널 형식이 { $expected }이(가) 아니라 { $found }입니다
err-journal-inputs = 저널은 다른 입력용으로 기록되었습니다
err-journal-alignment = 저널은 이 입력의 다른 정렬용으로 기록되었습니다(예: 다른 버전의 triad)
err-journal-command = 저널의 명령 { $index }을(를) 적용할 수 없습니다: { $detail }
err-cannot-open-window = 창을 열 수 없습니다: { $detail }
err-io-not-found = 그런 파일이나 디렉터리가 없습니다
err-io-permission = 권한이 거부되었습니다
err-io-exists = 파일이 이미 있습니다
err-io-is-directory = 디렉터리입니다
err-io-not-directory = 디렉터리가 아닙니다
err-io-full = 장치에 남은 공간이 없습니다
err-io-read-only = 파일 시스템이 읽기 전용입니다

## gpui-component's text

component-replace = 바꾸기
component-replace-all = 모두 바꾸기
component-clear = 지우기

err-content-limit = 파일이 { $actual }바이트 이상으로 한도 { $mib }MiB(max-file-size-mib)를 넘습니다
err-marker-limit = 너비 { $width }자의 충돌 표시가 { $actual }바이트를 차지해 한도 { $mib }MiB(max-file-size-mib)를 넘습니다
