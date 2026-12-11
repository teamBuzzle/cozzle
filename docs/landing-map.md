# Wiki to landing map

The landing site (https://cozzle.buzzle.tools) carries the same facts as the wiki in `docs/wiki`. This table says which landing pages to update when a wiki page changes, and the reverse (`.claude/rules/i18n-docs.md`).

Landing paths are the Korean page paths. "Home" is the landing home page; `/설치` is the top-level install page. A wiki page with no landing page says "none".

| Wiki page (EN) | Wiki page (KO) | Landing page(s) |
|---|---|---|
| `Home.md` | `Home-ko.md` | Home, `/문서/시작하기/시작하기`, `/문서/개념/ade란`, `/문서/개념/화면-구성` |
| `Getting-Started.md` | `Getting-Started-ko.md` | `/설치`, `/문서/시작하기/시작하기`, `/문서/시작하기/설치` |
| `Platform-Support.md` | `Platform-Support-ko.md` | `/설치`, `/문서/시작하기/설치`, `/문서/참조/지원-플랫폼` |
| `Workspaces-and-Tabs.md` | `Workspaces-and-Tabs-ko.md` | `/문서/개념/화면-구성`, `/문서/사용-방법/워크스페이스와-탭` |
| `Side-Panels.md` | `Side-Panels-ko.md` | `/문서/개념/화면-구성`, `/문서/사용-방법/되돌리기` |
| `Terminal.md` | `Terminal-ko.md` | `/문서/사용-방법/터미널` |
| `AI-Agents.md` | `AI-Agents-ko.md` | `/문서/사용-방법/에이전트-실행`, `/문서/사용-방법/권한-요청`, `/문서/사용-방법/서브에이전트` |
| `Cozzle-CLI.md` | `Cozzle-CLI-ko.md` | `/문서/사용-방법/결과-비교`, `/문서/사용-방법/브라우저-맡기기`, `/문서/참조/cli` |
| `Browser.md` | `Browser-ko.md` | `/문서/사용-방법/브라우저`, `/문서/사용-방법/브라우저-맡기기` |
| `File-Editor.md` | `File-Editor-ko.md` | `/문서/사용-방법/파일-편집기` |
| `Git-Graph.md` | `Git-Graph-ko.md` | `/문서/사용-방법/git-그래프` |
| `GitHub.md` | `GitHub-ko.md` | `/문서/사용-방법/github` |
| `Agent-Containers.md` | `Agent-Containers-ko.md` | `/문서/사용-방법/컨테이너` |
| `Settings.md` | `Settings-ko.md` | `/문서/참조/설정` |
| `Keyboard-Shortcuts.md` | `Keyboard-Shortcuts-ko.md` | `/문서/참조/단축키` |
| `Security-and-Privacy.md` | `Security-and-Privacy-ko.md` | `/문서/참조/보안` |
| `For-Organizations.md` | `For-Organizations-ko.md` | `/문서/참조/조직` |
| `Enterprise-and-Security-Review.md` | `Enterprise-and-Security-Review-ko.md` | `/문서/참조/조직` |
| `Releases-and-Versioning.md` | `Releases-and-Versioning-ko.md` | `/문서/참조/릴리스` |
| `Reliability-and-Supply-Chain.md` | `Reliability-and-Supply-Chain-ko.md` | `/문서/참조/릴리스` |
| `FAQ.md` | `FAQ-ko.md` | `/문서/문제-해결/자주-묻는-질문`, `/문서/문제-해결/문제-해결` |
| `Feedback-and-Issues.md` | `Feedback-and-Issues-ko.md` | `/문서/문제-해결/의견-보내기` |

`README*.md` also feeds `/문서/개념/ade란` and `/문서/사용-방법/결과-비교`.

The landing Home hero carries the same slogan as the README and wiki Home: "웹 개발자를 위한 ADE, cozzle" in Korean and "The ADE for web developers" in English. When the slogan or the sentence under it changes, change the hero too.

## How to update the landing

1. Open Buzzle editor project 24 (`app.buzzle.tools/?project=24`) in the cozzle browser and edit through its WebMCP tools.
2. Edit the Korean blocks; Korean is the base language. Then set the English text with `buzzle_set_translation` (blocks) and `buzzle_set_page_translation` (page title and metadata).
3. Publish the project.
4. Check the changed pages on PC and mobile widths, in Korean and English.
5. Never read the header menu block (`d5ab6a87-...`) with the tools.
