---
name: pr-review
description: Review GitHub pull requests line by line with P1-P5 grades, then approve or request changes. Use when the user says "pr-review", "review", "review this PR", "code review", "리뷰", "코드 리뷰", "PR 리뷰".
---

# Pull request review

Raise only real problems; when nothing is wrong, approve.

## Grades

| Grade | Meaning | Reviewer intent |
|---|---|---|
| P1 | Please apply this | Must be fixed before merge |
| P2 | Please consider this strongly | Recommended; may be skipped with a good reason |
| P3 | Please consider this | Opinion; may be ignored |
| P4 | Nit | Typos, naming, style |
| P5 | Praise, question or opinion | Credit, a light question, or a non-binding idea |

Use only P1-P5. Do not use CRITICAL, HIGH, MEDIUM or LOW.

## Steps

1. **Pick the PRs.**
   ```sh
   gh pr list --state open --json number,title,author,headRefName,reviewRequests
   gh api user --jq '.login'
   ```
   - Number given: review that PR. Otherwise: open PRs that request you as a reviewer.
   - Skip a PR that does not request you as a reviewer (`SKIPPED (not a reviewer)`).
   - Skip your own PR, even when the user names it (`SKIPPED (own PR)`). Approving your own PR is self-approval and is not allowed.
2. **Skip what you already reviewed.** Compare the `commit_id` of your latest review (`gh api repos/{owner}/{repo}/pulls/<n>/reviews`) with `gh pr view <n> --json headRefOid`. Match: `SKIPPED (no change)`.
3. **Check the PR against the `pr` skill:** exactly one `type:` label, exactly one `mode:` label, assignee, requested reviewers, body with Summary, Impact, Checks and Review Focus, English Conventional Commit title. Something missing: leave one general comment (not a line comment) asking the author to fix it, unless the same comment exists.
4. **Load the rules.** Read `CLAUDE.md` and every file in `.claude/rules/`, judge against them. Name the rule you cite (`[P2] code-quality.md: ...`). A rule break that should block the merge is P1, a recommendation P2, an opinion P3.
5. **Read the diff.**
   ```sh
   gh pr view <n> --json headRefOid --jq .headRefOid
   gh pr diff <n> --name-only
   gh pr diff <n>
   ```
   Understand what changed and why, whether it matches existing patterns, what could break. Check that the checks in the PR body were really run. Author is an agent: look hard for invented APIs, wrong crate versions and ignored existing helpers.
6. **Decide the grades.** Do not invent problems.
   - Real bug or regression: P1.
   - Rule violation: P1 or P2. Pattern mismatch or recommended improvement: P2 or P3.
   - Duplication, refactoring idea: P3. Typo, naming, style: P4.
   - Well-written code or good design choice: P5 praise. Always include at least one P5 comment: praise, a light question ("Did you consider X here?") or a non-binding idea. If the tone asks for a change, it is not P5; raise it to P3.
7. **Pick the verdict.**
   - Any P1, P2 or P3: `REQUEST_CHANGES`.
   - Only P4 and P5, or nothing: `APPROVE`.
8. **Post one review with line comments.**
   ```sh
   gh api repos/{owner}/{repo}/pulls/{number}/reviews --method POST \
     -f commit_id="<sha>" -f body="<summary>" -f event="<REQUEST_CHANGES|APPROVE>" \
     -f 'comments[0][path]=<file>' -f 'comments[0][line]=<line>' \
     -f 'comments[0][side]=RIGHT' -f 'comments[0][body]=[P2] ...'
   ```
   - `line` is the line number in the new file. From the `@@ -a,b +c,d @@` header, start at `c` and count context and `+` lines down to the target (do not count `-` lines).
   - Every Pn comment, praise included, is a line comment. The body holds only a short summary (praise first, then issues). A line not in the diff cannot take a comment; use the nearest changed line and say "see also line N".
   - Range: `start_line`, `line`, `start_side=RIGHT`, `side=RIGHT`.
9. **React** to the PR body (not to your own comments): `+1` and `rocket` on approval, `eyes` on request-changes.
10. **Continue discussions on your threads.** Fetch review threads with GraphQL (`reviewThreads` with `isResolved`, `isOutdated`, comment authors). Handle each thread you started that is unresolved and not outdated, where the author spoke last with a question or objection:
    - Re-read the code, then judge. Author is right: say so, withdraw your comment, resolve the thread. Otherwise answer with concrete evidence (line numbers, code, a rule). Do not just restate the same point.
    - Reply with `gh api repos/{owner}/{repo}/pulls/<n>/comments/<comment_id>/replies --method POST -f body=...`. No `[Pn]` prefix in discussion replies.
    - Limit: you speak at most twice per thread. Then write one closing reply ("The reasoning is in my earlier replies. I respect the author's decision and close this thread; a separate PR can continue the discussion.") and resolve the thread. A security or CI concern follows the same limit; mention it in your report.
11. **Resolve only your own threads**, and only when they are outdated (the line changed), withdrawn, or closed by the limit above. If an author resolved your thread but the fix is wrong or missing, unresolve it and reply. Never touch other people's threads.
12. **Report** a table:
    ```
    | PR | Verdict | pr-skill | P1 | P5 | Replied | Resolved | Link |
    ```
    `pr-skill` is `OK` or `WARN(n missing)`.

## Comment format

```
[P1] What is wrong, why it matters, how to fix it.
[P5] Praise: what exactly is good.
[P5] Question: a context question; no answer required.
[P5] Idea: a non-binding suggestion that can be ignored.
```

- English, calm, specific. Praise names the exact good decision and includes one emoji.
- A P1, P2 or P3 comment that proposes a logic change shows **Before** and **After** code blocks. Quote Before exactly from the PR. After must compile and match the project's patterns. A single-line replacement may use a GitHub `suggestion` block instead. P4 and P5 need no code.

````markdown
[P2] `unwrap()` panics when the file is gone. The caller can already show an error.

**Before**
```rust
let text = std::fs::read_to_string(&path).unwrap();
```

**After**
```rust
let text = std::fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
```
````

## Merging

The reviewer does not merge. The author enables auto-merge (`pr` skill); GitHub merges when your approval, resolved threads and green CI are all in place. Never approve with open P1-P3 comments, and never approve your own PR.

## Rules

- No issue found: P5 comments and `APPROVE`.
- P1 only when there is a real reason the PR must not merge.
- Comments in English. Never react to your own comments.
- Do not poll. Review once per request.
