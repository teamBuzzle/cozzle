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
모든 browser 명령은 `--tab <id>`나 `--name 이름`으로 대상 탭을 고를 수 있다. 시간이 걸리는 명령은 `--timeout ms`(기본 15000).

### 작업 흐름: 관찰 → 행동 → 확인
1. 관찰: `snapshot`으로 누를 수 있는 요소와 ref(e1, e2…)를 받는다. 모양·배치를 봐야 하면 `screenshot`을 찍어 그 PNG를 읽는다.
2. 행동: ref로 `click`·`fill`·`select`·`check`… 한다. 좌표나 긴 CSS를 짐작하지 말고 ref나 `text:글자`를 쓴다.
3. 확인: 페이지가 바뀌는 행동 뒤에는 `wait`(요소·주소·네트워크)로 기다린 다음 `snapshot`·`text`로 결과를 본다. 결과를 추측해 보고하지 말 것.
- ref는 페이지를 옮기면 사라진다. "ref를 찾지 못했습니다"가 나오면 `snapshot`을 다시 받는다. 같은 페이지에서 요소를 새로 그린 정도면 ref가 이어진다.
- 명령이 실패하면 오류 문구가 무엇을 찾았는지와 다음 명령을 알려 준다. 그대로 따른다.

```
# 열기·이동
cozzle browser open <url> [--split] [--new] [--name 이름] [--focus]
                                        # 주소 열기(기본 대상 탭을 다시 씀), 다 읽을 때까지 기다림
                                        #  --split: 지금 화면 옆 칸에 보인다  --new: 새 탭에 연다
                                        #  --name: 그 이름의 브라우저 탭을 쓰고, 없으면 그 이름으로 새로 연다
cozzle browser info | back | forward | reload
cozzle browser tabs                     # 브라우저 탭 목록(id, url, title, visible, opener=팝업을 연 탭)
cozzle browser device <fit|mobile|tablet|pc|tv>

# 관찰
cozzle browser snapshot [--max 300]     # 보이는 요소 먼저, 스크롤해야 보이는 것은 offscreen. 같은 origin iframe 안도 포함(frame 번호)
                                        #  비밀번호·인증 코드 칸은 값 대신 filled만
                                        #  select는 options, 체크된 것은 checked. 넘치면 more, 다른 origin iframe은 crossOriginFrames
cozzle browser screenshot [--full] [--selector <ref|css>]
                                        # PNG 경로를 돌려준다. 그 파일을 이미지로 읽어 화면을 본다
                                        #  --full: 문서 전체(한 화면씩 스크롤해 이음, 최대 16000px)  --selector: 그 요소만
cozzle browser text [--max 8000]        # 본문 글자(같은 origin iframe 포함)
cozzle browser html [css]               # outerHTML

# 행동 (대상: ref, text:글자(그 이름의 요소), CSS 선택자)
cozzle browser click <대상>             # 누른 뒤 새 창이 열렸으면 popup: {tab, url}을 함께 돌려준다
cozzle browser hover <대상>             # 마우스를 올린다(올려야 펼쳐지는 메뉴)
cozzle browser fill <대상> <글자>        # 입력 칸 값을 한 번에 바꾼다
cozzle browser type <글자>              # 포커스된 칸에 한 글자씩 키를 친다(키 이벤트가 필요한 입력·자동완성). 먼저 click
cozzle browser press <키>               # Enter, Tab, Escape, ArrowDown, Ctrl+A …(포커스된 요소)
cozzle browser select <대상> <값|보이는 이름>
cozzle browser check <대상> | uncheck <대상>
cozzle browser drag <끌 대상> <놓을 대상>
cozzle browser upload <파일 칸 대상> <파일>…   # 파일 칸에 넣는다. 파일 칸이 아니면 그 요소에 끌어다 놓는다(합 25MB까지)
cozzle browser scroll <up|down|top|bottom|대상>  # y·height·atBottom을 돌려준다

# 기다리기 (조건이 맞으면 url·title을 돌려준다)
cozzle browser wait <대상|text:글자>    # 요소나 글이 보일 때까지
cozzle browser wait --gone <대상>       # 사라질 때까지(로딩 표시 등)
cozzle browser wait --url <패턴>        # 주소가 바뀔 때까지. *가 있으면 전체 맞춤(*/done), 없으면 들어 있기만
cozzle browser wait --network-idle      # 문서를 다 읽고 fetch·XHR이 0.5초 멈출 때까지(SPA 화면 바뀜 뒤)

# 대화상자·내려받기
cozzle browser dialog                   # 지금 떠 있는 것(open)과 지난 대화상자 기록
cozzle browser dialog accept|dismiss [--text 글자]
                                        # 떠 있으면 바로 답하고, 없으면 이 탭에 다음에 뜨는 하나에 답해 둔다
cozzle browser downloads                # 내려받은 파일(url, 저장 경로, 상태). 운영체제 내려받기 폴더에 저장
```

### 자주 하는 일
- 검색 결과 모으기: `open` → `fill`로 검색어 → `press Enter` → `wait --network-idle` → `snapshot`(링크 href)이나 `text`.
- 무한 스크롤: `scroll bottom` → `wait --network-idle`을 되풀이하다 `atBottom: true`이고 height가 그대로면 끝.
- SPA 화면 바뀜: `click` 뒤 `wait --url <패턴>`이나 `wait <새 화면 요소>`. 로딩 표시가 있으면 `wait --gone <로딩>`.
- 여러 탭: `open --new --name 이름`으로 열고 `--name`·`--tab`으로 고른다. `tabs`로 목록을 본다.
- 새 창·팝업: 페이지가 새 창을 열면 같은 워크스페이스의 새 브라우저 탭이 된다(`click` 결과의 popup, `tabs`의 opener). 그 탭은 `--tab <id>`로 다룬다.
  설정에서 "새 창 링크를 기본 브라우저로 열기"를 켰으면 운영체제 브라우저로 가서 다룰 수 없다. 새 탭은 원래 창(opener)과 이어지지 않으므로 opener에 결과를 돌려주는 팝업 로그인은 안 될 수 있다 — 그때는 사용자에게 부탁한다.
- iframe: 같은 origin iframe 안 요소는 snapshot에 frame 번호와 함께 나오고 그대로 click·fill한다. 다른 origin iframe은 들여다볼 수 없다. 그 iframe 주소를 `open --new`로 따로 연다.
- 파일 올리기: `upload <파일 칸 ref> <파일>`. 내려받기: 링크를 `click`한 뒤 `downloads`로 저장 경로를 보고 그 파일을 읽는다.
- 스크린샷: 레이아웃·색·겹침처럼 글로 안 보이는 것을 확인할 때, 사용자에게 결과를 보이기 전에 직접 확인할 때 찍는다. 파일은 Cozzle 캐시 폴더에 하루 동안 남는다.

### 대화상자 (alert·confirm·prompt)
- 대화상자가 뜨면 페이지 스크립트가 멈춘다. 명령 결과에 `dialog`가 오면 `dialog accept|dismiss [--text 글자]`로 답한다.
- 대화상자를 띄울 행동 전에 `dialog accept`(prompt는 `--text`)를 걸어 두면 띄우지 않고 그 답으로 넘긴다. 한 번만 적용된다.
- 사용자가 보는 탭에서 직접 띄운 대화상자는 사용자 몫이다. 에이전트가 띄우는 흐름에서만 답한다.
- 숨은 탭(사용자가 보고 있지 않은 탭)의 대화상자는 띄우지 않고 기본값으로 넘긴다: alert는 무시, confirm은 false, prompt는 null. 미리 `dialog accept`를 걸어 두면 그 답이 앞선다.

### 로그인
- Cozzle 브라우저는 모든 탭이 쿠키·localStorage·IndexedDB를 함께 쓰고, 앱을 껐다 켜도 남는다. 사용자가 한 번 로그인해 두면 그 세션을 그대로 쓴다.
- 로그인 화면이 나오면 먼저 `cozzle browser logins`로 저장된 계정이 있는지 본다(사이트·아이디만 나온다. matchesTab은 지금 탭 사이트와 같은지).
  있으면 `cozzle browser login [--account 아이디] [--submit]`. 앱이 키체인에서 꺼내 아이디·비밀번호 칸을 직접 채운다. 아이디만 먼저 받는 폼이면 다음 단추를 누른 뒤 한 번 더 부른다.
  2단계 인증 코드 화면이면 `cozzle browser otp [--submit]`. 앱이 코드를 만들어 칸에 직접 채운다.
- 에이전트는 비밀번호·인증 코드를 받지 못한다. 앱은 페이지 스크립트와 떨어진 스크립트 세계에서 채우고, 결과에는 채운 칸 종류만 돌려준다.
  로그인 정보를 채운 페이지에서는 새 페이지로 옮길 때까지 `eval`·`html`·`storage`·`console`·`network`가 막히고, `snapshot`은 칸 값을 숨긴다(filled만 보인다).
  `eval`을 쓴 페이지와 사용자 스크립트·확장 스크립트가 들어가는 주소에는 채우지 않는다(`reload`로 다시 연 뒤 `login`, 확장 때문이면 사용자에게 부탁).
  페이지가 열리는 중이면 채우지 않으니 `wait`로 다 열린 뒤 부른다.
  사용자에게 비밀번호를 묻거나, 화면·`eval`·`html`로 비밀번호 칸 값을 읽거나, 직접 `fill`·`type`으로 넣으려 하지 말 것.
- `snapshot`은 비밀번호·인증 코드 칸의 값을 언제나 숨기고 filled로만 알린다.
- 저장된 계정이 없거나 `login`이 실패하면 `cozzle notify "로그인 필요" "Cozzle 브라우저에서 <사이트>에 로그인해 주세요"`로 부탁하고 `wait`로 로그인이 끝나길 기다린다.
- 지금 탭 주소의 origin(스킴·호스트·포트)이 저장한 사이트와 정확히 같을 때만 채운다. 하위 도메인·http/https가 다르면 다른 사이트로 보고 채우지 않는다(피싱 방지). 다른 origin iframe 안의 로그인 폼에도 채우지 않는다.
- 채운 사실은 앱 알림 목록에 남는다. 사용자가 설정에서 "에이전트가 로그인 정보를 쓸 때 묻기"를 켰으면 Cozzle을 켠 뒤 계정마다 처음 한 번 사용자 허락을 기다린다.
- 로그인 상태는 `cozzle browser cookies`(HttpOnly 포함)로 본다. 쿠키를 지우거나 고치지 말 것 — 사용자의 로그인이 풀린다.
- 로그인 정보 추가·수정·삭제는 사용자가 설정 > 브라우저 > 로그인 정보에서 한다. 에이전트용 명령은 없다.
- 패스키(WebAuthn)는 사용자 몫이다. 패스키 단추를 `click`하거나 `eval`로 `navigator.credentials`를 부르지 말고, 사용자에게 직접 하라고 `cozzle notify`로 부탁한다.
  Cozzle은 에이전트가 누르거나 입력했거나 스크립트를 돌린 페이지의 패스키 요청을 NotAllowedError로 막는다. 스크립트를 돌린 페이지는 새로 고칠 때까지 사용자도 못 쓰므로, 로그인 페이지에는 `eval`을 쓰지 않는다.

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
- 동작 규칙: 워크스페이스 `.cozzle/settings.json`의 값이 사용자 값보다 앞선다. 설정 화면은 두 범위를 "이 프로젝트"(= `--scope workspace`, `.cozzle/settings.json`)와 "모든 프로젝트"(= `--scope user`, `~/.config/cozzle/settings.json`)라고 부른다. 사용자에게 말할 때도 이 두 말을 쓴다. 설정 화면의 각 줄은 실제로 쓰이는 값을 보이고, 이 프로젝트 값이 있는 줄에는 파란 점과 "이 프로젝트"가 붙는다("모든 프로젝트 값으로"를 누르면 지운다). 바꾼 값을 어디에 쓸지는 맨 위 "변경 사항 저장" 단추로 고르며, 프로젝트가 열려 있으면 기본은 "이 프로젝트"다. `.cozzle/settings.json`은 이 프로젝트 값이 처음 생길 때 만들어진다(범위를 고르기만 해서는 만들지 않는다). 자물쇠와 "모든 프로젝트"가 붙은 줄은 늘 사용자 파일에 쓴다. 보호 항목을 "이 프로젝트"에서 느슨하게 바꾸면 사용자 파일에 쓰고 프로젝트 값을 지운다. 파일을 밖에서 고치면 몇 초 안에 다시 읽는다.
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
