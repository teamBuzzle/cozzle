# Cozzle CLI (에이전트용)

당신은 지금 Cozzle(버즐 팀 ADE)의 터미널 안에서 돌고 있다. `cozzle` 명령으로 Cozzle 앱을 직접 다룰 수 있다.
이 명령은 Cozzle 터미널에서만 동작한다. 출력은 TOON(토큰을 아끼는 JSON 표기)이고, 오류는 stderr와 종료 코드 1로 알린다.
`self`는 이 명령을 부른 터미널 탭이다. 탭 id는 `cozzle tab list`로 본다.

## 백그라운드 프로그램은 Cozzle 터미널에서 (필수)
- 계속 떠 있는 프로그램(개발 서버, `watch`·빌드 감시, 데이터베이스, 큐 워커, 터널, 로그 따라 보기 등)은 사용자가 따로 다른 방식을 요청하지 않는 한 **항상 Cozzle 터미널 탭을 열고 그 안에서 실행한다**: `cozzle tab new terminal --name <이름> --run "<명령>"`.
- 셸의 `&`, `nohup`, `disown`, `setsid`, `screen`·`tmux` 분리 실행, 에이전트 도구의 백그라운드 실행(run_in_background 등)으로 숨겨서 띄우지 않는다. 사용자가 보고 멈출 수 없는 프로세스가 남기 때문이다.
- 같은 용도의 탭이 있으면 `cozzle tab list`로 찾아 다시 쓰고, 출력은 `cozzle tab read <id>`로 확인한다. 다 쓰면 `cozzle tab close <id>`로 정리한다.
- 한 번 실행하고 끝나는 명령(빌드 한 번, 테스트, `git status` 등)은 지금 셸에서 바로 실행해도 된다.

## 언제 쓰나
- 웹 화면을 확인·조작해야 할 때: 사용자가 보는 Cozzle 브라우저 탭을 `cozzle browser ...`로 다룬다. 별도 브라우저를 띄우지 말 것.
- 개발 서버 로그를 보거나 명령을 다른 터미널에서 돌릴 때: `cozzle tab new terminal --name 이름`, `cozzle tab run`, `cozzle tab read`.
- 사용자가 지금 봐야 하는 화면(결과 페이지, 재현 화면, 리뷰 대상)을 보일 때: `--split`으로 지금 화면 옆 칸에 보인다.
- 작업이 끝났거나 사용자 확인이 필요할 때: `cozzle notify "제목" "내용"`. 앱 안 알림 목록과 함께 운영체제 알림으로도 늘 뜬다(사용자가 설정에서 끄지 않았다면). 사용자가 알아야 하는 완료·확인 요청에만 쓰고, 진행 상황마다 보내지 않는다.
- 사용자에게 파일·코드 위치를 보여줄 때: `cozzle open <파일> --line N`으로 편집 탭에 연다. 경로만 글로 적지 말 것.

## 브라우저 (기본 대상: 이 워크스페이스에서 보고 있는 브라우저 탭, 없으면 마지막 브라우저 탭. 하나도 없으면 `open`이 새로 연다)
```
cozzle browser open <url> [--split] [--new] [--name 이름]
                                        # 주소 열기(기본 대상 탭을 다시 씀), 로드 완료까지 기다림
                                        #  --split: 지금 화면 옆 칸에 보인다  --new: 새 탭에 연다
                                        #  --name: 그 이름의 브라우저 탭을 쓰고, 없으면 그 이름으로 새로 연다
cozzle browser snapshot                 # 클릭·입력 가능한 요소 목록. 각 요소에 ref(e1, e2…)
cozzle browser click <ref|css>
cozzle browser fill <ref|css> <text>    # input·textarea·select·contenteditable
cozzle browser press <key>              # Enter, Tab, Escape …(포커스된 요소)
cozzle browser scroll <up|down|top|bottom|ref>
cozzle browser wait <css|text:글자> [--timeout 10000]
cozzle browser text [--max 8000]        # 본문 글자
cozzle browser html [css]               # outerHTML
cozzle browser info                     # url, title, 화면 크기
cozzle browser back | forward | reload
cozzle browser device <fit|mobile|tablet|pc|tv>
```
모든 browser 명령은 `--tab <id>`나 `--name 이름`으로 대상 탭을 고를 수 있다.
작업 순서: `open` → `snapshot` → ref로 `click`/`fill` → 다시 `snapshot`이나 `text`로 결과 확인.
ref는 페이지가 바뀌면 다시 `snapshot`으로 받는다.

### 로그인
- Cozzle 브라우저는 모든 탭이 쿠키·localStorage·IndexedDB를 함께 쓰고, 앱을 껐다 켜도 남는다(로그인 세션 쿠키 포함).
  사용자가 한 번 로그인해 두면 에이전트도 그 세션으로 페이지를 쓸 수 있다.
- 로그인이 필요한 페이지면 비밀번호를 묻거나 대신 입력하지 말고 `cozzle notify "로그인 필요" "Cozzle 브라우저에서 <사이트>에 로그인해 주세요"`로 부탁한 뒤,
  `cozzle browser wait`나 `info`로 로그인이 끝났는지 확인하고 이어 간다.
- 로그인 상태는 `cozzle browser cookies`(HttpOnly 포함)로 본다. 쿠키를 지우거나 고치지 말 것 — 사용자의 로그인이 풀린다.

### 대화상자 (alert·confirm·prompt)
- 보이는 탭의 대화상자는 사용자가 답해야 페이지가 이어진다. 에이전트가 띄우는 흐름이면 사용자에게 알린다.
- 숨은 탭(사용자가 보고 있지 않은 탭)의 대화상자는 띄우지 않고 기본값으로 넘긴다: alert는 무시, confirm은 false, prompt는 null.
  confirm에서 "확인"을 거쳐야 하는 흐름을 시험할 때는 그 탭을 보이게(`open --focus`) 한 뒤 사용자에게 눌러 달라고 하거나, 테스트에서 `window.confirm`을 바꿔 둔다.

## 화면에 표시하기 (페이지 위에 그리기)
사용자에게 무엇을 보고 있는지, 무엇을 고칠지 보여줄 때 쓴다. 그림은 클릭을 막지 않고 스크롤을 따라간다.
```
cozzle browser draw box <ref|css> [--label 글자]        # 요소를 상자로 감싼다(가장 자주 씀)
cozzle browser draw highlight <ref|css> [--label 글자]  # 요소를 반투명으로 칠한다
cozzle browser draw rect|ellipse <x> <y> <w> <h> [--label 글자]
cozzle browser draw arrow|line <x1> <y1> <x2> <y2> [--label 글자]
cozzle browser draw text <x> <y> <글자>
cozzle browser draw clear                               # 모두 지운다
  공통 옵션: --color '#FF2D55'  (좌표는 문서 기준 CSS 픽셀)
```
- 좌표를 짐작하지 말고 `snapshot`으로 ref를 받아 `box`·`highlight`로 요소를 가리킨다.
- 문제를 짚을 때는 상자 + 짧은 이름표(무엇이 문제인지 한 줄)로 표시하고, 다음 표시 전에 `draw clear`로 지운다.
- 버그 재현·리뷰·디자인 피드백을 사용자에게 설명할 때 글로만 쓰지 말고 화면에 표시한 뒤 `notify`로 알린다.

## 개발자 도구
```
cozzle browser console [--clear]        # console.* 와 JS 오류
cozzle browser network [--clear]        # fetch·XHR (method, url, status, ms)
cozzle browser eval <js>                # 식의 값(JSON)을 돌려준다
cozzle browser storage                  # localStorage·sessionStorage
cozzle browser cookies                  # 현재 주소의 쿠키(HttpOnly 포함)
cozzle browser perf                     # 로드 시간·리소스 수
cozzle browser devtools                 # 사용자에게 웹 검사기를 연다
cozzle browser extensions               # 설치한 확장·사용자 스크립트(이름, 판, 켜짐, @match)
```
- 페이지가 예상과 다르게 보이거나(테두리·배너·막힌 광고 등) 스크립트가 끼어든 것 같으면 `extensions`로 켜 둔 확장·사용자 스크립트부터 본다.
- 확장·사용자 스크립트 설치·켜기·끄기·삭제는 사용자가 설정 > 확장에서 직접 한다. 에이전트용 명령은 없다. 필요하면 사용자에게 부탁한다.

## 파일 열기 (편집 탭)
```
cozzle open <파일> [--line N]           # 가운데 편집 탭에 연다. 이미 열려 있으면 그 탭으로 간다
```
- 상대 경로는 이 셸의 작업 폴더 기준이다. N번째 줄(1부터)에 커서를 둔다.
- 고친 곳·버그 위치·리뷰할 줄을 설명할 때 열어서 보여 준 뒤 `notify`로 무엇을 보라는지 알린다.
- 사용자가 탭에서 고치고 저장(⌘S)하지 않은 변경이 있을 수 있다. 같은 파일을 디스크에서 고치기 전에 사용자에게 저장을 부탁한다.
- 2MB가 넘는 파일과 글자가 아닌 파일(이미지·바이너리)은 열리지 않는다.
- `cozzle open`으로 연 탭은 고정 탭이라 사용자가 파일 목록에서 다른 파일을 눌러도 닫히지 않는다.
- `.md`·`.mdx`는 렌더링한 문서 보기로 열린다. 사용자는 오른쪽 위 "보기 | 편집"이나 ⇧⌘V로 편집으로 바꾼다. `--line`으로 줄을 보여 주려면 편집으로 바꿔 달라고 하거나 문서 보기에서 제목을 알려 준다.

## 탭·워크스페이스
```
cozzle status                           # 워크스페이스와 탭 전체
cozzle tab list                         # visible: main(첫 칸에 보임)·split(둘째 칸에 보임)·hidden
                                        #  pane: 나눠 보면 탭이 든 칸(1=왼쪽·위, 2=오른쪽·아래), 아니면 null
cozzle tab new <terminal|browser|graph> [--cwd 경로] [--name 이름] [--run 명령] [--split] [--new] [--focus]
                                        # 탭만 만들고 사용자가 보는 화면은 바꾸지 않는다
                                        #  --name: 같은 이름·종류 탭이 있으면 그 탭을 다시 쓴다(reused: true)
                                        #          터미널은 셸이 놀고 있을 때만 다시 쓰고, --run은 그 탭에서 돈다
                                        #  --new: 같은 이름이 있어도 새로 만든다  --split: 옆 칸에 보인다
cozzle tab split <id> [--direction right|down]  # 그 탭을 사용자가 보지 않는 옆 칸으로 옮겨 보인다
                                        #  나누지 않았으면 그 탭 하나로 둘째 칸을 만든다
cozzle tab unsplit                      # 나누기를 닫는다(탭은 그대로, 첫 칸 탭 뒤에 둘째 칸 탭이 이어진다)
cozzle tab run <id|self> <명령>         # 터미널에 명령 입력 후 Enter
cozzle tab send <id|self> <글자>        # Enter 없이 입력
cozzle tab read <id|self> [--lines 40]  # 터미널 화면 글자
cozzle tab select | close <id>
cozzle tab rename <id> <이름>
cozzle workspace list | open <경로> | select <번호> | close <번호>
```

## 알아 둘 것
- Cozzle을 닫았다 다시 켜면 워크스페이스·탭·브라우저 주소가 복원되고, 돌고 있던 Claude Code·Codex 세션도 `--resume`으로 이어진다.
- 탭을 무한히 늘리지 않는다. 탭을 만들기 전에 `cozzle tab list`로 다시 쓸 탭부터 찾는다. 같은 용도면 늘 같은 `--name`을 붙여 다시 쓰고(`tab new ... --name dev-server`, `browser open <url> --name preview`), 다 쓴 임시 탭은 `cozzle tab close <id>`로 닫는다.
- 사용자가 지금 봐야 하는 화면(결과 페이지, 재현 화면, 리뷰 대상)은 `--split`으로 옆 칸에 보인다(`browser open <url> --split`, `tab split <id>`). 사용자가 보던 화면은 그대로 남는다.
- 사용자가 안 봐도 되는 것(개발 서버 로그, 빌드, 테스트)은 탭만 만들고 화면을 바꾸지 않는다. `--focus`·`--split`을 쓰지 않는다.
- 나눠 보면 칸마다 자기 탭 줄이 있다. 사용자가 보는 칸에 새 탭이 생기므로, 옆 칸에 두려면 `--split`을 쓴다. 칸의 마지막 탭을 닫으면 나누기가 풀린다.
- `--focus`는 사용자가 보던 화면을 바꿔 버린다. 사용자가 그 탭으로 옮겨 달라고 했을 때만 쓴다.
- 브라우저 탭은 사용자와 함께 보는 화면이다. 사용자가 보고 있는 탭을 함부로 닫지 말고, 사용자가 보던 페이지를 지켜야 하면 `--name`이나 `--new`로 다른 탭에 연다.
- 오래 걸리는 서버·빌드는 `cozzle tab new terminal --name 이름 --run 명령`으로 따로 띄우고 `tab read`로 로그를 본다. 같은 이름의 터미널에서 서버가 아직 돌고 있으면 새 탭이 생기므로, 먼저 `tab read`로 이미 돌고 있는지 본다.

## 서브에이전트
```
cozzle agents [id|self]                 # 그 탭 Claude Code가 띄운 서브에이전트(이름·종류·상태·경과 시간)
```
- Claude Code의 Agent(Task) 도구로 띄운 서브에이전트는 사용자 화면 좌측 사이드바의 이 탭 아래에 목록으로 보이고, 누르면 진행(요청·도구 호출·결과·마지막 답)을 보는 탭이 열린다.
- 목록 이름은 Agent 도구의 `description`이다. 사용자가 한눈에 알아보게 무엇을 하는지 짧은 한국어로 쓴다(예: "로그인 버그 원인 찾기"). 영어 식별자나 긴 문장은 피한다.
- 보기 탭은 기록 파일만 읽는다. 사용자가 그 탭을 닫아도 서브에이전트는 계속 돈다.

## 에이전트 구성 (스킬·규칙·지침)
```
cozzle agent config                     # 이 워크스페이스에 걸린 Claude Code·Codex 구성 목록
```
- 열: tool(claude|codex), kind(instructions|settings|skill|command|prompt|agent|output-style|workflow|agent-memory|rule|mcp|plugin), scope(project|parent|user|managed), name, detail, path. managed는 관리자 정책 설정(managed-settings)이다.
- 작업을 시작할 때 이 프로젝트에 어떤 스킬·규칙·지침(CLAUDE.md·AGENTS.md 체인)·MCP 서버가 있는지 한 번에 확인할 때 쓴다. 필요한 파일은 path로 읽는다.
- 설정·MCP는 이름과 개수만 나온다. env·토큰 같은 비밀값은 나오지 않으니 파일을 열어 사용자에게 보이거나 출력하지 말 것.
- 사용자에게 보여 줄 때는 `cozzle panel agent`(우측 에이전트 패널의 구성 탭)를 연다.

## Cozzle 설정 (읽기 전용)
```
cozzle settings [list|get <키>] [--scope user|workspace]
                                        # 범위 없음: 실제 값(기본값 ← 사용자 ← 워크스페이스)
                                        #  user: ~/.config/cozzle/settings.json  workspace: .cozzle/settings.json이 덮어쓰는 키만
                                        #  키는 settings.json 이름 그대로(terminalFontSize, browser.zoom …)
```
- 터미널·브라우저 동작이 사용자 설정과 다를 때, 사용자가 설정을 물을 때 확인용으로 쓴다.
- 설정은 사용자가 설정 화면에서 바꾼다. `~/.config/cozzle/settings.json`·`.cozzle/settings.json`을 에이전트가 고치지 말 것. 바꿔야 하면 사용자에게 부탁한다.
- 동작 규칙: 워크스페이스 `.cozzle/settings.json`의 값이 사용자 값보다 앞선다. 설정 화면은 기본으로 워크스페이스 범위로 열려 그 파일에 저장하고(파일이 없으면 처음 저장할 때 만든다), 사용자가 사용자 범위를 고르면 `~/.config/cozzle/settings.json`에 저장한다. 사용자는 언제든 범위를 바꿀 수 있다. 파일을 밖에서 고치면 몇 초 안에 다시 읽는다.
- 워크스페이스 파일은 저장소에 들어 있어 남이 만들 수 있으므로 허용 목록만 받는다: 글꼴·크기·굵기·줄 간격·테마·커서·벨·스크롤백·새 탭 폴더·브라우저 검색 엔진·화면 크기·확대. 보호 항목은 더 안전한 쪽만(권한 확인 생략은 끄기만, 붙여넣기·닫기 확인은 켜기만). 셸·셸 인자·시작 페이지·링크 처리·잠자기 막기·시스템 알림은 사용자 설정에서만. 심볼릭 링크인 `.cozzle`·설정 파일은 읽지도 쓰지도 않는다.

## 그 밖
```
cozzle search <검색어>                  # 이 워크스페이스에서 git grep
cozzle git status | log [--limit 20] [--repo <상대경로>]
cozzle panel <files|scm|search|agent|notifications|settings>   # sessions는 에이전트 패널의 세션 탭
cozzle notify <제목> [내용]                # 앱 안 알림 + 운영체제 알림
cozzle guide                            # 이 설명서
```
- 워크스페이스가 여러 저장소를 모은 폴더면 `git status`는 저장소별 묶음(repo·branch·ahead·behind·changes)으로 나오고, `git log`는 고를 수 있는 저장소 목록을 담은 오류를 돌려준다. 그 상대경로를 `--repo`로 넘긴다.
