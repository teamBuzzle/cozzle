---
type: Reference
title: "단축키"
description: "macOS·Windows·Linux의 cozzle 단축키 전체와 macOS 메뉴 막대를 정리해요."
tags: [shortcuts]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T07:30:00Z" }
sources:
  - id: shortcuts
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/shortcuts.rs
    title: "src/shortcuts.rs"
  - id: menubar
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/menubar.rs
    title: "src/menubar.rs"
---

[English](Keyboard-Shortcuts.md) | 한국어

# 단축키

cozzle의 모든 단축키를 운영체제별로 정리한 표예요. 모든 버튼과 동작의 키는 레포의 표 하나(`src/shortcuts.rs`)에 있어요. 설정 패널, 명령 팔레트, 버튼 위 이름표, macOS 메뉴 막대가 모두 이 표를 읽어요.[^shortcuts]

- **키 이름표**: `⌘`(macOS 밖 `Ctrl`)나 `⌥`(`Alt`)만 **0.3초** 누르고 있으면 그 키를 쓰는 버튼과 탭 위에 단축키가 떠요. 키를 떼거나, 누른 채 다른 키를 누르거나 클릭·끌기·스크롤을 하거나 창을 옮기면 사라져요. 다시 보려면 키를 뗐다가 다시 누르고 있으세요.
- **명령 팔레트**: `⇧⌘P`. 아래 표의 모든 동작을 이름으로 찾아 실행해요.
- **목록 보기**: [설정](Settings-ko.md) → 단축키, 또는 메뉴 막대 도움말 → **단축키 보기**.

## macOS 밖의 키

macOS 밖에서는 `⌘`를 `Ctrl`로 바꿔요. 글자·기호 키의 `Ctrl` 조합은 셸이 쓰니까(`Ctrl+W` 낱말 지우기, `Ctrl+L` 화면 지우기 등) 아래처럼 나눠 서로 겹치지 않게 해요.

| macOS | Windows·Linux |
|---|---|
| `⌘X` | `Ctrl+Shift+X` |
| `⇧⌘X` | `Ctrl+Alt+Shift+X` |
| `⌥⌘X` | `Ctrl+Alt+X` |

숫자 키(`⌘1`→`Ctrl+1`)와 `⌘↩`(`Ctrl+Enter`)는 `Ctrl`로만 바꿔요.

## 전체 표

| 동작 | macOS | Windows·Linux |
|---|---|---|
| 명령 팔레트 | `⇧⌘P` | `Ctrl+Alt+Shift+P` |
| 파일로 이동 | `⌘P` | `Ctrl+Shift+P` |
| 새 탭 (터미널) | `⌘T` | `Ctrl+Shift+T` |
| 새 브라우저 탭 | `⇧⌘B` | `Ctrl+Alt+Shift+B` |
| 새 Git 그래프 탭 | `⇧⌘H` | `Ctrl+Alt+Shift+H` |
| 탭 닫기 | `⌘W` | `Ctrl+Shift+W` |
| 탭 복제 | 명령 팔레트 | 명령 팔레트 |
| 탭 이름 바꾸기 | `F2` | `F2` |
| 다음 탭 | `⇧⌘]` (또는 `⌃Tab`) | `Ctrl+Alt+Shift+]` (또는 `Ctrl+Tab`) |
| 이전 탭 | `⇧⌘[` (또는 `⌃⇧Tab`) | `Ctrl+Alt+Shift+[` (또는 `Ctrl+Shift+Tab`) |
| 1~10번째 탭 | `⌘1` … `⌘9`, `⌘0` | `Ctrl+1` … `Ctrl+9`, `Ctrl+0` |
| 화면 나누기·합치기 | `⌘\` | `Ctrl+Shift+\` |
| 오른쪽에 새 터미널 | `⌘D` | `Ctrl+Shift+D` |
| 아래에 새 터미널 | `⇧⌘D` | `Ctrl+Alt+Shift+D` |
| 이전·다음 칸으로 | `⌥⌘←`, `⌥⌘→` | `Ctrl+Alt+Left`, `Ctrl+Alt+Right` |
| 새 워크스페이스 | `⌘N` | `Ctrl+Shift+N` |
| 워크스페이스 닫기 | `⇧⌘W` | `Ctrl+Alt+Shift+W` |
| 워크스페이스 접기·펴기 | `⌥⌘[` | `Ctrl+Alt+[` |
| 1~10번째 워크스페이스 | `⌥1` … `⌥9`, `⌥0` | `Alt+1` … `Alt+9`, `Alt+0` |
| 왼쪽 사이드바 접기·펴기 | `⌘B` | `Ctrl+Shift+B` |
| 오른쪽 패널 접기·펴기 | `⌥⌘B` | `Ctrl+Alt+B` |
| 파일 | `⇧⌘E` | `Ctrl+Alt+Shift+E` |
| 변경 사항 | `⇧⌘G` | `Ctrl+Alt+Shift+G` |
| 검색 | `⇧⌘F` | `Ctrl+Alt+Shift+F` |
| 다음·이전 검색 결과(터미널 밖) | `F4`, `⇧F4` | `F4`, `Shift+F4` |
| 에이전트 | `⇧⌘S` | `Ctrl+Alt+Shift+S` |
| 알림 | `⇧⌘N` | `Ctrl+Alt+Shift+N` |
| 알림 모두 지우기 | `⌥⌘K` | `Ctrl+Alt+K` |
| 설정 | `⌘,` | `Ctrl+Shift+,` |
| 커밋 | `⌘↩` | `Ctrl+Enter` |
| 올리기 (push) | `⌥⌘P` | `Ctrl+Alt+P` |
| 브라우저 주소 칸 | `⌘L` | `Ctrl+Shift+L` |
| 브라우저 새로 고침 | `⌘R` | `Ctrl+Shift+R` |
| 브라우저 뒤로 | `⌘[` | `Ctrl+Shift+[` |
| 브라우저 앞으로 | `⌘]` | `Ctrl+Shift+]` |
| 브라우저 화면 크기 바꾸기 | `⇧⌘M` | `Ctrl+Alt+Shift+M` |
| 파일 저장 | `⌘S` | `Ctrl+Shift+S` |
| 터미널에서 찾기 | `⌘F` | `Ctrl+Shift+F` |

## macOS 앱·창 키

macOS에서만 표에 들어 있어요. 다른 운영체제는 창 관리자가 맡아요.

| 동작 | 키 |
|---|---|
| cozzle 종료 | `⌘Q` |
| cozzle 가리기 | `⌘H`, 창 닫기 버튼 |
| 기타 가리기 | `⌥⌘H` |
| 창 최소화 | `⌘M` |
| 전체 화면 | `⌃⌘F` |

## 터미널 찾기 줄에서

찾기 줄에 포커스가 있을 때만 걸려요. [터미널](Terminal-ko.md#터미널에서-찾기)

| 동작 | macOS | Windows·Linux |
|---|---|---|
| 다음 찾기 | `⌘G` 또는 Enter | `Ctrl+Shift+G` 또는 Enter |
| 이전 찾기 | `⇧⌘G` 또는 `⇧Enter` | `Ctrl+Alt+Shift+G` 또는 `Shift+Enter` |
| 대소문자 구분 | `⌥⌘C` | `Ctrl+Alt+C` |
| 닫기 | Esc | Esc |

## 터미널에서만 쓰는 키

[터미널](Terminal-ko.md#줄-편집-키-macos) 페이지에 있어요: 줄 편집(`⌘←`, `⌘→`, `⌘⌫`, `⌥←`, `⌥→`, `⌥⌫`), 복사·붙여넣기, 화면 지우기(`⌘K`), 글자 크기(`⌘=`·`⌘-`), 스크롤(`Shift+PageUp` 등).

## 파일 편집기에서

편집기 탭에 초점이 있을 때 동작해요. 편집기에서 `F2`는 탭이 아니라 기호 이름을 바꿔요. [파일 편집기](File-Editor-ko.md)를 보세요.

| 동작 | macOS | Windows·Linux |
|---|---|---|
| 정의로 가기 | `F12` 또는 `⌘`-클릭 | `F12` |
| 구현으로 이동 | `⌘F12` | `Ctrl+F12` |
| 참조 찾기 | `⇧F12` | `Shift+F12` |
| 기호 이름 바꾸기 | `F2` | `F2` |
| 문서 서식 정리 | `⇧⌥F` | `Shift+Alt+F` |
| 워크스페이스 기호로 이동 | `⌥⌘O` | `Ctrl+Alt+O` |
| 파일에서 찾기 | `⌘F` | `Ctrl+F` |
| 다음 찾기(찾기 줄이 열려 있을 때) | `⌘G` 또는 Enter | `Ctrl+Shift+G` 또는 Enter |
| 이전 찾기(찾기 줄이 열려 있을 때) | `⇧⌘G` 또는 `⇧Enter` | `Ctrl+Alt+Shift+G` 또는 `Shift+Enter` |
| 찾아 바꾸기 | `⌥⌘F` | `Ctrl+H` |
| 다음 일치 항목 추가 | `⌘D` | `Ctrl+D` |
| 위·아래에 커서 추가 | `⌥⌘↑`, `⌥⌘↓` | `Ctrl+Alt+↑`, `Ctrl+Alt+↓` |
| 선택 넓히기·좁히기 | `⌃⇧→`, `⌃⇧←` | `Ctrl+Alt+Shift+→`, `Ctrl+Alt+Shift+←` |
| 자동 줄 바꿈 켜고 끄기 | `⌥Z` | `Alt+Z` |
| 파일 안 기호로 이동 | `⇧⌘O` | `Ctrl+Shift+O` |
| 뒤로·앞으로 이동 | `⌃-`, `⌃⇧-` | `Alt+←`, `Alt+→` |
| 완성 목록 열기 | `⌃Space` | `Ctrl+Space` |
| 다음·이전 문제 | `F8`, `⇧F8` | `F8`, `Shift+F8` |
| 중단점 켜기·끄기 | `F9` | `F9` |
| 디버깅 시작·계속 | `F5` | `F5` |
| 디버깅 중지, 다시 시작 | `⇧F5`, `⇧⌘F5` | `Shift+F5`, `Ctrl+Shift+F5` |
| 일시 정지 | `F6` | `F6` |
| 한 줄 실행, 함수 안으로, 밖으로 | `F10`, `F11`, `⇧F11` | `F10`, `F11`, `Shift+F11` |
| 커서 자리의 빠른 수정 | `⌘.` | `Ctrl+.` |
| 에이전트에게 묻기 | `⇧⌘I` | `Ctrl+Shift+I` |

## 브라우저에서

페이지가 키보드를 쥐고 있을 때도 위 표의 단축키가 동작해요. 페이지 안 복사·붙여넣기·잘라내기·모두 선택·되돌리기(`⌘C`·`⌘V`·`⌘X`·`⌘A`·`⌘Z`)는 페이지가 그대로 받아요.

## macOS 메뉴 막대

화면 맨 위 메뉴 막대에 cozzle 메뉴가 있어요. 항목 옆에 위 표의 단축키가 보여요.[^menubar]

| 메뉴 | 항목 |
|---|---|
| cozzle | cozzle에 관하여, 설정…, 서비스, cozzle 가리기, 기타 가리기, 모두 보기, cozzle 종료 |
| 파일 | 새 터미널 탭, 새 브라우저 탭, 새 Git 그래프 탭, 워크스페이스 열기…, 워크스페이스 닫기, 저장, 탭 닫기 |
| 편집 | 실행 취소, 다시 실행, 잘라내기, 복사, 붙여넣기, 모두 선택, 찾기 |
| 보기 | 명령 팔레트, 사이드바·패널·워크스페이스 접기, 화면 나누기·합치기, 오른쪽 패널 구역, 터미널 글자 크게·작게 |
| 이동 | 다음·이전 탭, 탭으로 가기(1~9번째), 탭 복제, 탭 이름 바꾸기, 브라우저 뒤로·앞으로·새로 고침·주소 칸·화면 크기 |
| 창 | 최소화, 확대/축소, 모두 앞으로 가져오기 |
| 도움말 | cozzle 위키, 문제 제보…, 단축키 보기 |

**cozzle에 관하여**는 이름, 버전, 저장소 링크, MIT 라이선스를 담은 정보 창을 열어요. 다른 운영체제에는 아직 정보 창이 없어요.

[^shortcuts]: [src/shortcuts.rs](../../src/shortcuts.rs)
[^menubar]: [src/menubar.rs](../../src/menubar.rs)
