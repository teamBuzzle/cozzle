# Docs writing rules

Follow these when you write or edit user docs: the landing docs (https://cozzle.buzzle.tools), the wiki (`docs/wiki`) and the README. They summarize the Toss technical writing guide (https://technical-writing.dev/, CC BY-NC-SA 4.0). Read the guide when a case is not covered here.

## 1. One document type per page

| Type | The reader wants to | The page has |
|---|---|---|
| Tutorial / getting started | Try cozzle for the first time and see the flow | Goal, prerequisites, numbered steps with a screenshot or command each, the final result, FAQ at the end. Every step must work as written. |
| How-to / troubleshooting | Get one task done or fix one problem | The task or problem, prerequisites, numbered steps, how to check it worked, OS differences. Troubleshooting shows the exact message and separates cause from symptom. |
| Reference | Look up one fact | A short overview, then tables with the same columns throughout (name, default, description). Complete and current. |
| Explanation | Understand why or how something works | What it is, what problem it solves, how it works, a diagram or table for anything complex. |

Do not let a page drift between types. Link to another page instead.

## 2. Structure

- One page, one goal. A heading at H4 or deeper means the page should be split.
- Right under the title, say in one or two sentences what the reader can do after reading. Value first; options, history and internals later.
- Headings carry the keyword, stay under about 30 characters, are statements (no `?` or `!`), and use one style per level (Korean: all `~하기` or all nouns). Number steps.
- Same section names and order on pages of the same type. Put the explanation before the command or screenshot it explains.
- Explain a new term in one sentence where it first appears. Give conditions, defaults and units.
- Each how-to and tutorial step that touches the UI gets a screenshot (`shot`, English UI, demo project; see `testing.md`) with alt text that says what it shows.

## 3. Sentences

- The reader is the subject: "Click Run" / "실행을 누르세요", not "The button runs ...". A tool may be the subject only when you describe its own behavior.
- Active voice. Short sentences, one idea each. Split chains of clauses.
- Cut metadiscourse ("as mentioned above", "다음으로", "사실"), noun stacks ("설정 진행", "처리 수행") and vague hedges ("may", "일부 경우"); give the concrete condition, name or number.
- One term per concept, the UI's exact labels, official names and casing. Spell out an abbreviation on first use.
- Korean uses 해요체 and natural Korean (no translationese such as "~를 통해", "~에 대한"). English is written as English, not translated: second person, contractions, plain words (see `naming.md` and `i18n-docs.md`).

### Korean: do not join sentences

One predicate per sentence. End the sentence instead of joining two with a connective ending. This covers all Korean text: UI, docs, wiki, README. It does not apply to English.

| Ending | Not this | Write this |
|---|---|---|
| `~고`, `~며` (list) | 브랜치를 고르고, 실행을 누르세요. | 브랜치를 고르세요. 그다음 실행을 누르세요. |
| `~는데`, `~인데` (background) | 지금은 꺼져 있는데, 설정에서 켤 수 있어요. | 지금은 꺼져 있어요. 설정에서 켤 수 있어요. |
| `~지만` (contrast) | 저장은 됐지만 커밋은 안 됐어요. | 저장했어요. 아직 커밋하지 않았어요. |
| long `~어서`, `~니까`, `~므로` (reason) | 연결이 끊겨서 저장하지 못했으니 다시 누르세요. | 연결이 끊겨 저장하지 못했어요. 다시 누르세요. |
| `~면서` (at the same time) | 탭을 닫으면서 기록도 지워요. | 탭을 닫아요. 기록도 지워요. |

- Allowed: one predicate in two words (`만들고 있어요`, `보고 싶어요`, `눌러서 여세요`), one condition or purpose (`누르면 열려요`, `게시하려면`), a short reason (`용량이 커서 올릴 수 없어요`).
- Turn a long chain into a numbered list or a table. A run of short `~해요.` sentences is hard to read too.
- After splitting, delete sentences that repeat each other. Keep facts, numbers and conditions.

Find candidates, then read each one (the commands do not find `~어서`):

```sh
rg -nP '(?<![가-힣])(?!(그리|광|창|사|참|최|경|신|공|예|권|재|로)고)[가-힣]+(?<!라|다|냐|자|려)고,?(\s*$|\s+(?!있|싶|나[서면]|말았|계[세시신십]|가[요는]|와[요서])[^.\n]*(요|다|까)(?![가-힣]))' docs/wiki README.ko.md
rg -nP '(?<![가-힣])(?!하지만|그런데)[가-힣]+(며|데|지만|면서|으니|니까|므로)(?<!까지만|는지만|페이지만|이미지만|쪽지만|가운데|군데),?(\s*$|\s+[^.\n]*(요|다|까)(?![가-힣]))' docs/wiki README.ko.md
```

## 4. Checklist before publishing

- Is the type clear, and does the page follow its parts?
- Does the first paragraph say what the reader gets?
- Can the reader scan it: steps numbered, references in tables, no paragraph longer than three sentences?
- Does every UI step have a checked, sensitive-data-free screenshot?
- Are the facts the same as the mapped wiki or landing page (`docs/landing-map.md`)?
