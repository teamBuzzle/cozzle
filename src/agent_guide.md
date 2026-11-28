# Cozzle CLI (에이전트용)

당신은 지금 Cozzle(버즐 팀 ADE)의 터미널 안에서 돌고 있다. `cozzle` 명령으로 Cozzle 앱을 직접 다룰 수 있다.
이 명령은 Cozzle 터미널에서만 동작한다. 출력은 TOON(토큰을 아끼는 JSON 표기)이고, 오류는 stderr와 종료 코드 1로 알린다.
`self`는 이 명령을 부른 터미널 탭이다. 탭 id는 `cozzle tab list`로 본다.

## 언제 쓰나
- 웹 화면을 확인·조작해야 할 때: 사용자가 보는 Cozzle 브라우저 탭을 `cozzle browser ...`로 다룬다. 별도 브라우저를 띄우지 말 것.
- 개발 서버 로그를 보거나 명령을 다른 터미널에서 돌릴 때: `cozzle tab new terminal`, `cozzle tab run`, `cozzle tab read`.
- 작업이 끝났거나 사용자 확인이 필요할 때: `cozzle notify "제목" "내용"`. 앱 안 알림 목록과 함께 운영체제 알림으로도 뜬다(사용자가 이 탭을 보고 있으면 운영체제 알림은 생략). 사용자가 자리를 비웠을 때 확인이 필요한 일에 쓴다.
- 사용자에게 파일·코드 위치를 보여줄 때: `cozzle open <파일> --line N`으로 편집 탭에 연다. 경로만 글로 적지 말 것.

## 브라우저 (기본 대상: 이 워크스페이스에서 보고 있는 브라우저 탭, 없으면 `open`이 새로 연다)
```
cozzle browser open <url> [--focus]     # 주소 열기(탭 없으면 새로), 로드 완료까지 기다림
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
작업 순서: `open` → `snapshot` → ref로 `click`/`fill` → 다시 `snapshot`이나 `text`로 결과 확인.
ref는 페이지가 바뀌면 다시 `snapshot`으로 받는다.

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
```

## 파일 열기 (편집 탭)
```
cozzle open <파일> [--line N]           # 가운데 편집 탭에 연다. 이미 열려 있으면 그 탭으로 간다
```
- 상대 경로는 이 셸의 작업 폴더 기준이다. N번째 줄(1부터)에 커서를 둔다.
- 고친 곳·버그 위치·리뷰할 줄을 설명할 때 열어서 보여 준 뒤 `notify`로 무엇을 보라는지 알린다.
- 사용자가 탭에서 고치고 저장(⌘S)하지 않은 변경이 있을 수 있다. 같은 파일을 디스크에서 고치기 전에 사용자에게 저장을 부탁한다.
- 2MB가 넘는 파일과 글자가 아닌 파일(이미지·바이너리)은 열리지 않는다.

## 탭·워크스페이스
```
cozzle status                           # 워크스페이스와 탭 전체
cozzle tab list
cozzle tab new <terminal|browser|graph> [--cwd 경로] [--name 이름] [--run 명령] [--focus]
cozzle tab run <id|self> <명령>         # 터미널에 명령 입력 후 Enter
cozzle tab send <id|self> <글자>        # Enter 없이 입력
cozzle tab read <id|self> [--lines 40]  # 터미널 화면 글자
cozzle tab select | close <id>
cozzle tab rename <id> <이름>
cozzle workspace list | open <경로> | select <번호> | close <번호>
```

## 알아 둘 것
- Cozzle을 닫았다 다시 켜면 워크스페이스·탭·브라우저 주소가 복원되고, 돌고 있던 Claude Code·Codex 세션도 `--resume`으로 이어진다.
- 브라우저 탭은 사용자와 함께 보는 화면이다. 사용자가 보고 있는 탭을 함부로 닫거나 다른 주소로 옮기지 말고, 필요하면 `cozzle tab new browser`로 새 탭을 쓴다.
- 오래 걸리는 서버·빌드는 `cozzle tab new terminal --name 이름 --run 명령`으로 따로 띄우고 `tab read`로 로그를 본다.

## 그 밖
```
cozzle search <검색어>                  # 이 워크스페이스에서 git grep
cozzle git status | log [--limit 20]
cozzle panel <files|scm|search|sessions|notifications|settings>
cozzle notify <제목> [내용]                # 앱 안 알림 + 운영체제 알림
cozzle guide                            # 이 설명서
```
