---
name: pr-review-apply
description: Process the review comments on your own pull request. Decide for each comment whether to apply it or rebut it, fix the original commit with a fixup and autosquash rebase, reply, resolve, re-request review and enable auto-merge. Use when the user says "pr-review-apply", "apply review", "address review comments", "리뷰 반영", "리뷰 반영해".
---

# Apply review feedback

Handle the review comments on your own open pull request: re-read the code, then apply or rebut each comment, reply with evidence, and leave the PR ready to auto-merge.

## Principles

- Only your own PR. If the author is not you, stop.
- Decide every comment right away: apply (APPLY) or rebut (REBUT). There is no "hold". When you lack information, apply the safe reading.
- A rebuttal needs at least two pieces of evidence: a quoted `path:line`, an existing pattern elsewhere in the repository, a rule from `.claude/rules/`, an external document, or a trade-off comparison. With less, apply the comment.
- Fix the original commit with fixup and autosquash; do not pile "address review" commits on the branch.
- Never skip hooks, never `git push --force` (use `--force-with-lease`), never force-push `main`, never `git rebase --skip`.
- Write replies in English, calm and based on evidence.

## Steps

1. **Check the PR.**
   ```sh
   PR=${1:-$(gh pr view --json number --jq .number)}
   ME=$(gh api user --jq '.login')
   gh pr view $PR --json author,state,baseRefName,mergeStateStatus,isDraft
   ```
   Stop when the author is not `$ME` or the PR is `MERGED`/`CLOSED`. Check out the PR branch if you are on another one.
2. **Sync with the base.** If `mergeStateStatus` is `BEHIND`, `DIRTY` or `BLOCKED`, run `git fetch origin main` and `GIT_SEQUENCE_EDITOR=: git rebase origin/main`, then push with `--force-with-lease` (step 5).
   Resolve conflicts by reading both sides and keeping the intent of both:
   - `Cargo.lock`: take the base version, finish the rebase, then run `cargo build --release` so the lock file is regenerated.
   - Imports or lines added on both sides, or hunks that do not overlap: keep both.
   - Whitespace-only differences: take the base.
   - Anything else (same lines changed on both sides, a changed signature and its callers): work out what each side meant and write the merged code. In paths that handle credentials, permissions, process spawning, updates or CI, say in the final report exactly what you chose and why.
   After resolving, run `git diff --check` and search for leftover `<<<<<<<`, `=======` and `>>>>>>>` markers before `git rebase --continue`.
3. **Collect unresolved threads.**
   ```sh
   gh api graphql -f query='
     query($owner:String!, $repo:String!, $number:Int!) {
       repository(owner:$owner, name:$repo) {
         pullRequest(number:$number) {
           reviewThreads(first:100) { nodes {
             id isResolved isOutdated
             comments(first:50) { nodes { databaseId author { login } body path line originalLine diffHunk commit { oid } } }
           } }
         }
       }
     }' -F owner={owner} -F repo={repo} -F number=$PR
   ```
   Handle a thread when it is unresolved, the first comment is not yours, and the last comment is not yours (a new reply to you counts again). An outdated thread: check whether a later commit already fixed it. If yes, reply "Already addressed in `<sha>`" and resolve; if not, handle it normally.
4. **Classify each comment.**
   | Class | When | Action |
   |---|---|---|
   | APPLY | The point is right and the cost is reasonable, or it is unclear | Change the code, reply, react |
   | REBUT | The reasoning is wrong, the behavior is intended, or the trade-off is bad | Reply with evidence, react, leave open |

   P5 comments (praise, question, opinion) need a quick answer, no change:
   - Praise: one short thank-you naming the decision. Resolve.
   - Question: answer in one or two sentences (intent, trade-off). No code change. Resolve.
   - Opinion: if the change is small (about 20 lines), inside this PR and clear, treat it as APPLY. Otherwise explain briefly why it goes to a separate PR, and resolve.
5. **Apply by editing the original commit.**
   ```sh
   TARGET=$(git blame -L <line>,<line> <file> | awk '{print $1}')
   # edit the code
   git add <file>
   git commit --fixup=$TARGET
   GIT_SEQUENCE_EDITOR=: git rebase --autosquash --interactive origin/main
   ```
   - If the cause is a commit outside the PR (already on main), make a normal new commit `fix(<scope>): <what>` and mention that exception in the report.
   - Before pushing, run the checks from the `commit-push` skill that the change touches (`cargo build --release`, `cargo test --release`, clippy) and fix failures; if the review asked for user-visible changes, update wiki EN and KO, `docs/wiki/log.md`, locales and READMEs too.
   - Push: `git push --force-with-lease origin "$(git rev-parse --abbrev-ref HEAD)"`. Refuse to do this on `main`.
6. **Reply, react and resolve.**
   ```sh
   gh api repos/{owner}/{repo}/pulls/$PR/comments/<comment_id>/replies -X POST -f body="Applied: <what changed> (<short sha>)"
   gh api repos/{owner}/{repo}/pulls/comments/<comment_id>/reactions -X POST -f content="+1"
   gh api graphql -f query='mutation($t:ID!){resolveReviewThread(input:{threadId:$t}){thread{id isResolved}}}' -f t="$THREAD_ID"
   ```
   - APPLY: reply with the commit sha, react, resolve now. The reviewer can unresolve if the fix is wrong.
   - REBUT: reply in this form, react with `eyes`, and leave the thread open for the reviewer.
     ```
     <your position in one sentence>

     **Evidence**
     1. <quoted path:line or an existing pattern>
     2. <rule or document>

     <optional: trade-offs or alternatives>
     ```
   - Reactions: `+1`, `rocket`, `heart` for agreement, `eyes` for polite disagreement or "noted". At most two per comment. Never `confused` or `-1`.
7. **Close long disputes (round limit).** Count the comments per speaker in the thread. You reply at most twice and the reviewer speaks at most twice. If you already replied twice and the reviewer pushes back again:
   - New code, rule or document that is right: switch to APPLY.
   - The same point again: post one closing reply and resolve.
     ```
     I have nothing new to add to the evidence in my earlier replies, so this PR keeps the current implementation. A separate PR can continue the discussion.
     ```
   Security, data loss and CI concerns follow the same limit; list them in the final report so the user can review the decision.
8. **Re-request review.** With at least one APPLY, request the original reviewers again.
   ```sh
   for r in $(gh api repos/{owner}/{repo}/pulls/$PR/reviews --jq '[.[].user.login] | unique | .[]'); do
     [ "$r" = "$ME" ] || gh pr edit $PR --add-reviewer "$r"
   done
   ```
   With only rebuttals, skip this; the reviewer answers the replies first.
9. **Enable auto-merge** (once, unless it is already on, and not for a draft).
   ```sh
   gh pr merge $PR --auto --squash
   ```
   Never merge directly. If the repository does not allow auto-merge, report `AUTO_MERGE_SKIPPED (repo policy)`.
10. **Report.**
    ```
    | Thread | Class | Cause commit | Reply | Reaction | Resolved |
    PR #N | APPLY=n REBUT=n CLOSED=n | rebase: yes | force-push: yes | re-request: yes | auto-merge: yes/skipped(reason)
    ```
    Include merge-conflict choices, anything closed by the round limit, and checks you could not run.

## Rules

- Do not poll for the reviewer. Run once, report, and stop.
- Leave an open REBUT thread unresolved until the reviewer answers or the round limit closes it.
- Keep `main` untouched: no force-push, no direct commits.
