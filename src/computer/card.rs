//! The words of the confirmation, the same on every system.

use super::engine::Question;
use super::rules::Level;
use crate::i18n::{tr, tr_args};

/// The texts of the confirmation: its title, its lines and what "yes" is called.
pub fn card_texts(question: &Question) -> (String, Vec<String>, &'static str) {
    match question {
        Question::Use { agent, app, id, level, reason, for_all } => {
            let uses = *level == Level::Control;
            let title = tr_args(
                if uses { "computer.card.control" } else { "computer.card.see" },
                &[("agent", agent), ("app", app)],
            );
            let lines = vec![
                tr_args("computer.card.reason", &[("reason", reason)]),
                tr(if uses { "computer.card.control_detail" } else { "computer.card.see_detail" }).to_owned(),
                tr(if *for_all { "computer.card.end_all" } else { "computer.card.end" }).to_owned(),
                id.clone(),
            ];
            (title, lines, tr("computer.card.allow"))
        }
        Question::Setting => {
            let title = format!("{}: {}", tr("computer.set.title"), tr("computer.set.ask"));
            (title, vec![tr("computer.set.detail").to_owned(), tr("computer.set.ask_detail").to_owned()], tr("computer.card.allow"))
        }
        Question::Step { agent, app, what } => {
            let title = tr_args("computer.card.step", &[("agent", agent), ("app", app), ("what", what)]);
            (title, vec![tr("computer.card.step_detail").to_owned()], tr("computer.card.allow_once"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The confirmation says who, what and why in every language, and what "yes" is.
    #[test]
    fn the_card_names_the_agent_the_app_and_the_reason() {
        for language in ["en", "ko", "ja", "zh-CN", "es", "pt-BR", "de", "fr"] {
            crate::i18n::set(language);
            for level in [Level::See, Level::Control] {
                let question = Question::Use { agent: "Claude Code".into(), app: "Notes".into(), id: "com.example.notes".into(), level, reason: "To fix the title".into(), for_all: false };
                let (title, lines, yes) = card_texts(&question);
                assert!(title.contains("Claude Code") && title.contains("Notes"), "{language}: {title}");
                assert!(lines[0].contains("To fix the title") && lines.contains(&"com.example.notes".to_owned()), "{language}");
                assert!(!yes.is_empty());
            }
            let step = Question::Step { agent: "Claude Code".into(), app: "Notes".into(), what: "File › Send".into() };
            let (title, ..) = card_texts(&step);
            for part in ["Claude Code", "Notes", "File › Send"] {
                assert!(title.contains(part), "{language}: {title}");
            }
        }
        crate::i18n::set("en");
    }
}
