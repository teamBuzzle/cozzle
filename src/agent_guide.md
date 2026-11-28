# Cozzle CLI (에이전트용)

당신은 지금 Cozzle(버즐 팀 ADE)의 터미널 안에서 돌고 있다. `cozzle` 명령으로 Cozzle 앱을 직접 다룰 수 있다.
이 명령은 Cozzle 터미널에서만 동작한다. 출력은 TOON(토큰을 아끼는 JSON 표기)이고, 오류는 stderr와 종료 코드 1로 알린다.
`self`는 이 명령을 부른 터미널 탭이다. 탭 id는 `cozzle tab list`로 본다.

## 언제 쓰나
- 웹 화면을 확인·조작해야 할 때: 사용자가 보는 Cozzle 브라우저 탭을 `cozzle browser ...`로 다룬다. 별도 브라우저를 띄우지 말 것.
- 개발 서버 로그를 보거나 명령을 다른 터미널에서 돌릴 때: `cozzle tab new terminal`, `cozzle tab run`, `cozzle tab read`.
- 작업이 끝났거나 사용자 확인이 필요할 때: `cozzle notify "제목" "내용"`.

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

## 그 밖
```
cozzle search <검색어>                  # 이 워크스페이스에서 git grep
cozzle git status | log [--limit 20]
cozzle panel <files|scm|search|sessions|notifications|settings>
cozzle notify <제목> [내용]
cozzle guide                            # 이 설명서
```
