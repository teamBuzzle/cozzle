# Code quality rules

These add to the "Code" section of `CLAUDE.md`. Reviewers use them as a checklist.

## Readability

- Name a complex condition. Bind `let is_visible_tab = ...` instead of chaining `&&` and `||` across several lines.
- Name magic numbers and strings: `const REDRAW_DELAY_MS: u64 = 300;` next to the code that uses them, so the two change together.
- Keep code that never runs together in separate functions. A function with branches that share nothing is two functions.
- Hide implementation detail behind a function when the reader must hold more than 6-7 things at once (a long `match` arm, nested closures).
- Read top to bottom: put the main flow first and helpers below it, and prefer early `return` or `?` over deep nesting. Write ranges like math: `lo <= x && x < hi`.
- Replace a nested `if`/`else` chain with a `match` or early returns.

## Cohesion

- Keep files that change together in the same module: a view, its actions and its tests live side by side (`src/*_view.rs`), not in one folder per kind.
- When a constant or a rule must change together with some code, put them in the same module.

## Coupling

- One function, type or module handles one responsibility. Wide structs and "manager" functions that touch settings, UI and processes make every change risky.
- Accept repeated code when the copies may diverge. Extract a shared helper only when the behavior, the user-facing text and the expected future changes are the same.
- Pass what a function needs, not the whole `App` or a settings struct. Avoid threading a value through many layers; if three layers only forward it, give the owner direct access instead.

## Predictability

- Same name, same behavior. A wrapper that adds behavior (a check, a retry, a log) gets a different name from the function it wraps (`read_file` and `read_file_trusted`).
- Functions of one kind return one kind of result: if two validators exist, both return `Result<(), Error>`, not one `bool` and one `Option`.
- Do not hide side effects in a function whose name does not say so. A `fn load_settings()` does not write files; do the write in the caller or name it for what it does.

## Process

- Do not commit unused code, commented-out code or debug prints (`println!`, `dbg!`, `eprintln!` for debugging). Use the existing logging.
- Every commit builds. Run `cargo build --release` before committing.
- Do not use `unwrap()` or `expect()` on user data, files, processes or the network; return or show the error. In tests and for invariants that cannot fail, `expect("why it cannot fail")` is fine.
- Fix the root cause. Do not add a special case for one test or one input.
