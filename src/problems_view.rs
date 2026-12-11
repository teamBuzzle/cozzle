//! Right panel Problems: what the language servers and linters report for the workspace's open
//! files, grouped by file. A row jumps to its place, and its button asks an agent to fix it
//! (the editor's "Fix with Agent"). `cozzle diagnostics` answers agents with the same list.

use std::path::{Path, PathBuf};

use gpui_kit::*;
use serde_json::{Value, json};

use super::{CozzleApp, icon, tip};
use crate::goto::Place;
use crate::i18n::tr;
use crate::lsp::{Problem, Severity};
use crate::theme;

const ROW: f32 = 22.;

/// The problems of one open file, worst first.
pub(super) struct FileProblems {
    pub path: PathBuf,
    pub problems: Vec<Problem>,
}

fn severity_icon(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "circle-x",
        Severity::Warning => "triangle-alert",
        Severity::Info | Severity::Hint => "info",
    }
}

/// `--severity error|warning`: the least severe level to list.
fn parse_severity(name: Option<&str>) -> Result<Severity, String> {
    match name {
        None => Ok(Severity::Hint),
        Some("error") => Ok(Severity::Error),
        Some("warning") => Ok(Severity::Warning),
        Some(other) => Err(format!("unknown --severity {other}; use error or warning")),
    }
}

/// Problems as rows for agents: paths relative to `root`, lines and columns from 1.
fn problems_json(files: &[FileProblems], root: &Path, worst: Severity) -> Value {
    let rows = files.iter().flat_map(|file| {
        let rel = file.path.strip_prefix(root).unwrap_or(&file.path).display().to_string();
        file.problems.iter().filter(move |p| p.severity <= worst).map(move |p| {
            json!({
                "file": rel,
                "line": p.line + 1,
                "column": p.column + 1,
                "severity": p.severity.name(),
                "source": p.source,
                "message": p.message,
            })
        })
    });
    Value::Array(rows.collect())
}

impl CozzleApp {
    /// Problems of workspace `w`'s open editor tabs: files with errors first, then by path.
    pub(super) fn workspace_problems(&self, w: usize, cx: &App) -> Vec<FileProblems> {
        let Some(ws) = self.workspaces.get(w) else {
            return Vec::new();
        };
        let mut files: Vec<FileProblems> = Vec::new();
        for tab in &ws.tabs {
            let (Some(path), Some(editor)) = (&tab.file, &tab.editor) else { continue };
            let mut problems = crate::lsp::problems(editor, cx);
            if problems.is_empty() || files.iter().any(|f| f.path == *path) {
                continue;
            }
            problems.sort_by_key(|p| (p.severity, p.line, p.column));
            files.push(FileProblems { path: path.clone(), problems });
        }
        files.sort_by(|a, b| (a.problems[0].severity, &a.path).cmp(&(b.problems[0].severity, &b.path)));
        files
    }

    /// `diagnostics [--file <path>] [--severity error|warning]` for the caller's workspace.
    pub(super) fn diagnostics_command(
        &self,
        file: Option<&str>,
        severity: Option<&str>,
        w: usize,
        cx: &App,
    ) -> Result<Value, String> {
        let worst = parse_severity(severity)?;
        let root = self.workspaces.get(w).map(|ws| ws.root.clone()).unwrap_or_default();
        let mut files = self.workspace_problems(w, cx);
        if let Some(file) = file {
            let canonical = |p: &Path| dunce::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
            let wanted = canonical(&root.join(file));
            let open = self.workspaces[w].tabs.iter().any(|t| t.file.as_deref().is_some_and(|f| canonical(f) == wanted));
            if !open {
                return Err(format!(
                    "{} is not open in an editor tab, so no server checks it; run `cozzle open {file}` first, wait a few seconds, then ask again",
                    wanted.display()
                ));
            }
            files.retain(|f| canonical(&f.path) == wanted);
        }
        Ok(problems_json(&files, &root, worst))
    }

    /// Opens the problem's place, then asks an agent to fix it.
    fn fix_problem(&mut self, path: PathBuf, problem: &Problem, window: &mut Window, cx: &mut Context<Self>) {
        let place = Place { path, line: problem.line, column: problem.column };
        self.go_to_place(&place, window, cx);
        self.fix_with_agent(problem.offset, window, cx);
    }

    pub(super) fn render_problems(&self, cx: &Context<Self>) -> impl IntoElement {
        let files = self.workspace_problems(self.active_workspace, cx);
        let root = self.workspaces.get(self.active_workspace).map(|ws| ws.root.clone());
        if files.is_empty() {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(theme::TEXT_SMALL))
                .text_color(theme::text_muted())
                .child(tr("problems.empty"));
        }
        let mut list = div()
            .id("problems-list")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .px(px(4.));
        for (f, file) in files.into_iter().enumerate() {
            list = list.child(self.problem_file_row(f, &file, root.as_deref()));
            for (p, problem) in file.problems.into_iter().enumerate() {
                list = list.child(self.problem_row(f, p, file.path.clone(), problem, cx));
            }
        }
        div().size_full().flex().flex_col().pt(px(8.)).child(list)
    }

    fn problem_file_row(&self, f: usize, file: &FileProblems, root: Option<&Path>) -> Div {
        let rel = root
            .and_then(|r| file.path.strip_prefix(r).ok())
            .unwrap_or(&file.path)
            .display()
            .to_string();
        let (dir, name) = rel.rsplit_once(['/', '\\']).map_or((String::new(), rel.clone()), |(d, n)| (d.to_owned(), n.to_owned()));
        let (icon_name, tint) = crate::icons::file(&name);
        div()
            .h(px(ROW))
            .mt(px(if f == 0 { 0. } else { 6. }))
            .px(px(4.))
            .flex()
            .items_center()
            .gap(px(4.))
            .text_size(px(theme::TEXT_SMALL))
            .child(icon(icon_name, 14., rgb(tint)))
            .child(div().flex_shrink_0().max_w(px(180.)).truncate().text_color(theme::text()).child(name))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_size(px(theme::TEXT_CAPTION))
                    .text_color(theme::text_muted())
                    .child(dir),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(theme::TEXT_CAPTION))
                    .text_color(theme::text_muted())
                    .child(file.problems.len().to_string()),
            )
    }

    fn problem_row(&self, f: usize, p: usize, path: PathBuf, problem: Problem, cx: &Context<Self>) -> Stateful<Div> {
        let group: SharedString = format!("problem-{f}-{p}").into();
        let place = Place { path: path.clone(), line: problem.line, column: problem.column };
        let (severity, message) = (problem.severity, problem.message.clone());
        let detail = if problem.source.is_empty() {
            format!("{}:{}", problem.line + 1, problem.column + 1)
        } else {
            format!("{} · {}:{}", problem.source, problem.line + 1, problem.column + 1)
        };
        let fix = div()
            .id(("problem-fix", f * 10_000 + p))
            .flex_shrink_0()
            .size(px(20.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .invisible()
            .group_hover(group.clone(), |s| s.visible())
            .hover(|s| s.bg(theme::row_hover()))
            .tooltip(tip(tr("editor.agent.fix")))
            .child(icon("sparkles", 13., theme::text_secondary()))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.fix_problem(path.clone(), &problem, window, cx);
            }));
        div()
            .id(("problem", f * 10_000 + p))
            .group(group)
            .min_h(px(ROW))
            .pl(px(20.))
            .pr(px(2.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(6.))
            .text_size(px(theme::TEXT_SMALL))
            .cursor_pointer()
            .hover(|s| s.bg(theme::row_hover()))
            .on_click(cx.listener(move |this, _, window, cx| this.go_to_place(&place, window, cx)))
            .child(icon(severity_icon(severity), 13., severity.color()))
            .child(div().flex_1().min_w(px(0.)).truncate().text_color(theme::text()).child(message))
            .child(
                div()
                    .flex_shrink_0()
                    .max_w(px(160.))
                    .truncate()
                    .text_size(px(theme::TEXT_CAPTION))
                    .text_color(theme::text_muted())
                    .child(detail),
            )
            .child(fix)
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: gpui's `test` attribute would shadow the standard one.
    use super::{FileProblems, Path, PathBuf, Problem, Severity, json, parse_severity, problems_json};

    fn problem(line: u32, severity: Severity, source: &str) -> Problem {
        Problem { line, column: 2, offset: 0, severity, message: "m".into(), source: source.into() }
    }

    #[test]
    fn agents_get_relative_paths_and_lines_from_one() {
        let files = [FileProblems {
            path: PathBuf::from("/w/src/a.ts"),
            problems: vec![problem(0, Severity::Error, "eslint no-undef"), problem(4, Severity::Warning, "")],
        }];
        let all = problems_json(&files, Path::new("/w"), Severity::Hint);
        assert_eq!(
            all[0],
            json!({"file": "src/a.ts", "line": 1, "column": 3, "severity": "error", "source": "eslint no-undef", "message": "m"})
        );
        assert_eq!(all.as_array().map(Vec::len), Some(2));
        let errors = problems_json(&files, Path::new("/w"), Severity::Error);
        assert_eq!(errors.as_array().map(Vec::len), Some(1));
        assert_eq!(problems_json(&[], Path::new("/w"), Severity::Error), json!([]));
    }

    #[test]
    fn severity_flag_names_the_least_severe_level() {
        assert_eq!(parse_severity(None), Ok(Severity::Hint));
        assert_eq!(parse_severity(Some("warning")), Ok(Severity::Warning));
        assert!(parse_severity(Some("fatal")).is_err());
    }
}
