# Wiki to landing map

The landing site (https://cozzle.buzzle.tools) carries the same facts as the wiki in `docs/wiki`. This table says which landing pages to update when a wiki page changes, and the reverse (`.claude/rules/i18n-docs.md`).

Landing paths are the Korean page paths. "Home" is the landing home page; `/설치` is the top-level install page. A wiki page with no landing page says "none".

| Wiki page (EN) | Wiki page (KO) | Landing page(s) |
|---|---|---|
| `Home.md` | `Home-ko.md` | Home, `/문서/시작하기/10분-만에-첫-에이전트-띄우기`, `/문서/개념/ADE란`, `/문서/개념/화면-구성-알아보기` |
| `Getting-Started.md` | `Getting-Started-ko.md` | Home (install section), `/설치`, `/문서/시작하기/10분-만에-첫-에이전트-띄우기`, `/문서/시작하기/cozzle-설치하고-업데이트하기` |
| `Platform-Support.md` | `Platform-Support-ko.md` | `/설치`, `/문서/시작하기/cozzle-설치하고-업데이트하기`, `/문서/참조/지원-플랫폼` |
| `Workspaces-and-Tabs.md` | `Workspaces-and-Tabs-ko.md` | `/문서/개념/화면-구성-알아보기`, `/문서/사용-방법/워크스페이스와-탭-다루기` |
| `Side-Panels.md` | `Side-Panels-ko.md` | `/문서/개념/화면-구성-알아보기`, `/문서/사용-방법/바뀐-파일-되돌리기` |
| `Terminal.md` | `Terminal-ko.md` | `/문서/사용-방법/터미널-쓰기` |
| `AI-Agents.md` | `AI-Agents-ko.md` | `/문서/사용-방법/에이전트-실행하고-상태-보기`, `/문서/사용-방법/권한-요청과-질문에-답하기`, `/문서/사용-방법/서브에이전트와-에이전트-구성-보기` |
| `Cozzle-CLI.md` | `Cozzle-CLI-ko.md` | `/문서/사용-방법/여러-에이전트로-결과-비교하기`, `/문서/사용-방법/에이전트에게-브라우저-맡기기`, `/문서/참조/cozzle-명령` |
| `Browser.md` | `Browser-ko.md` | `/문서/사용-방법/브라우저로-화면-확인하기`, `/문서/사용-방법/에이전트에게-브라우저-맡기기` |
| `File-Editor.md` | `File-Editor-ko.md` | `/문서/사용-방법/파일-편집기-쓰기` |
| `Git-Graph.md` | `Git-Graph-ko.md` | `/문서/사용-방법/Git-그래프로-브랜치-다루기` |
| `GitHub.md` | `GitHub-ko.md` | `/문서/사용-방법/풀-리퀘스트와-체크-보기` |
| `Agent-Containers.md` | `Agent-Containers-ko.md` | `/문서/사용-방법/컨테이너에서-에이전트-돌리기` |
| `Computer-Use.md` | `Computer-Use-ko.md` | none yet (add a page when it is released) |
| `Settings.md` | `Settings-ko.md` | `/문서/참조/설정-항목` |
| `Keyboard-Shortcuts.md` | `Keyboard-Shortcuts-ko.md` | `/문서/참조/단축키` |
| `Security-and-Privacy.md` | `Security-and-Privacy-ko.md` | `/문서/참조/보안과-개인정보` |
| `For-Organizations.md` | `For-Organizations-ko.md` | `/문서/참조/조직에서-쓰기` |
| `Enterprise-and-Security-Review.md` | `Enterprise-and-Security-Review-ko.md` | `/문서/참조/조직에서-쓰기` |
| `Releases-and-Versioning.md` | `Releases-and-Versioning-ko.md` | `/문서/참조/릴리스와-공급망` |
| `Reliability-and-Supply-Chain.md` | `Reliability-and-Supply-Chain-ko.md` | `/문서/참조/릴리스와-공급망` |
| `FAQ.md` | `FAQ-ko.md` | `/문서/문제-해결/자주-묻는-질문`, `/문서/문제-해결/증상별-문제-해결` |
| `Feedback-and-Issues.md` | `Feedback-and-Issues-ko.md` | `/문서/문제-해결/버그·의견-보내기` |

`README*.md` also feeds `/문서/개념/ADE란` and `/문서/사용-방법/여러-에이전트로-결과-비교하기`.

The landing Home hero carries the same slogan as the README and wiki Home: "웹 개발자를 위한 ADE, cozzle" in Korean and "The ADE for web developers" in English. When the slogan or the sentence under it changes, change the hero too.

## How to update the landing

1. Open Buzzle editor project 24 (`app.buzzle.tools/?project=24`) in the cozzle browser and edit through its WebMCP tools.
2. Edit the Korean blocks; Korean is the base language. Then set the English text with `buzzle_set_translation` (blocks) and `buzzle_set_page_translation` (page title and metadata).
3. Publish the project.
4. Check the changed pages on PC and mobile widths, in Korean and English.
5. Never read the header menu block (`d5ab6a87-...`) with the tools.
