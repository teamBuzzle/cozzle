//! 편집기에 꽂는 공급자: 완성(서버 + 스니펫 + 기본 완성), 호버, 정의 이동, 진단 변환.

use std::ops::Range;
use std::rc::Rc;
use std::str::FromStr;
use std::time::{Duration, Instant};

use anyhow::Result;
use gpui_kit::component::input::{
    CodeActionProvider, CompletionProvider, DefinitionProvider, EditorState, HoverProvider, Rope,
    highlight_characters,
};
use gpui_kit::{App, Entity, SharedString, Task, Window};
use lsp_types::{
    CompletionContext, CompletionItem, CompletionItemKind as Kind, CompletionResponse,
    CompletionTextEdit, CompletionTriggerKind, InsertTextFormat, TextEdit,
};
use serde_json::{Value, json};

use super::Doc;
use crate::i18n::tr;
use super::convert::{self, Encoding};
use super::fallback::{self, Candidate};

/// 서버 완성을 기다리는 시간. 넘으면 기본 완성을 먼저 보인다.
const COMPLETION_WAIT: Duration = Duration::from_millis(400);
/// 문서가 없는 앞쪽 후보의 설명을 더 받아 오는 데 쓰는 시간.
const RESOLVE_WAIT: Duration = Duration::from_millis(150);
const RESOLVE_COUNT: usize = 8;
const MAX_ITEMS: usize = 200;

pub struct Provider {
    doc: Rc<Doc>,
    /// 원래 편집기에 있던 완성 공급자(스니펫 등).
    inner: Option<Rc<dyn CompletionProvider>>,
    /// Hover answers go to this card instead of the editor's own popover.
    overlay: gpui_kit::WeakEntity<super::overlay::Overlay>,
}

impl Provider {
    pub fn new(
        doc: Rc<Doc>,
        inner: Option<Rc<dyn CompletionProvider>>,
        overlay: gpui_kit::WeakEntity<super::overlay::Overlay>,
    ) -> Self {
        Self {
            doc,
            inner,
            overlay,
        }
    }

    fn trigger_characters(&self) -> Vec<String> {
        let client = self.doc.client.borrow();
        let found: Option<Vec<String>> = client
            .as_ref()
            .and_then(|c| c.capabilities())
            .and_then(|caps| caps["completionProvider"]["triggerCharacters"].as_array())
            .map(|chars| {
                chars
                    .iter()
                    .filter_map(|c| c.as_str().map(str::to_owned))
                    .collect()
            });
        found.unwrap_or_else(|| vec![".".into()])
    }
}

/// `query`의 글자가 `label`에 차례로 들어 있으면 점수(낮을수록 앞). 대소문자는 가리지 않는다.
/// 0: 그대로 시작, 1: 대소문자만 달리 시작, 2: 띄엄띄엄 맞음.
pub fn fuzzy_score(label: &str, query: &str) -> Option<u8> {
    if query.is_empty() || label.starts_with(query) {
        return Some(0);
    }
    let lower = label.to_lowercase();
    let query_lower = query.to_lowercase();
    if lower.starts_with(&query_lower) {
        return Some(1);
    }
    let mut rest = lower.chars();
    query_lower
        .chars()
        .all(|q| rest.any(|c| c == q))
        .then_some(2)
}

/// 메뉴가 넘겨주는 질의는 목록을 연 자리부터라 `console.l`처럼 앞말이 붙는다.
/// 마지막 식별자만 칠한다.
pub fn highlight(query: &str, item: &CompletionItem) -> Vec<Range<usize>> {
    let word = &query[convert::word_start(query, query.len())..];
    highlight_characters(word, item)
}

fn kind_label(kind: Option<Kind>) -> &'static str {
    match kind {
        Some(Kind::FUNCTION) => tr("lsp.kind.function"),
        Some(Kind::METHOD) => tr("lsp.kind.method"),
        Some(Kind::CONSTRUCTOR) => tr("lsp.kind.constructor"),
        Some(Kind::VARIABLE) => tr("lsp.kind.variable"),
        Some(Kind::FIELD) => tr("lsp.kind.field"),
        Some(Kind::PROPERTY) => tr("lsp.kind.property"),
        Some(Kind::CLASS | Kind::STRUCT | Kind::INTERFACE | Kind::ENUM | Kind::TYPE_PARAMETER) => {
            tr("lsp.kind.type")
        }
        Some(Kind::MODULE) => tr("lsp.kind.module"),
        Some(Kind::KEYWORD) => tr("lsp.kind.keyword"),
        Some(Kind::SNIPPET) => tr("lsp.kind.snippet"),
        Some(Kind::CONSTANT | Kind::ENUM_MEMBER) => tr("lsp.kind.constant"),
        Some(Kind::VALUE | Kind::UNIT) => tr("lsp.kind.value"),
        Some(Kind::FILE | Kind::FOLDER) => tr("lsp.kind.file"),
        Some(Kind::TEXT) => tr("lsp.kind.word"),
        _ => tr("lsp.kind.other"),
    }
}

/// 목록 줄 앞의 종류 표시.
fn kind_icon(kind: Option<Kind>) -> &'static str {
    match kind {
        Some(Kind::FUNCTION | Kind::METHOD | Kind::CONSTRUCTOR) => "ƒ",
        Some(Kind::VARIABLE | Kind::VALUE | Kind::UNIT) => "◇",
        Some(Kind::FIELD | Kind::PROPERTY) => "▫",
        Some(Kind::CLASS | Kind::STRUCT | Kind::INTERFACE | Kind::ENUM | Kind::TYPE_PARAMETER) => {
            "◆"
        }
        Some(Kind::MODULE | Kind::FILE | Kind::FOLDER) => "▣",
        Some(Kind::KEYWORD) => "≡",
        Some(Kind::SNIPPET) => "✂",
        Some(Kind::CONSTANT | Kind::ENUM_MEMBER) => "●",
        Some(Kind::TEXT) => "·",
        _ => "•",
    }
}

/// 서버 후보를 편집기가 그대로 넣을 수 있게 바꾼다.
///
/// 편집기는 `insert_text`를 커서에 덧붙이기만 하고 스니펫 문법을 모르므로,
/// 넣을 글과 바꿀 범위를 언제나 `text_edit`(편집기 위치)로 정해 둔다.
/// 범위는 서버가 준 것을 그대로 쓰고, 없으면 커서 앞 식별자를 바꾼다.
fn normalize(
    mut item: CompletionItem,
    text: &str,
    word: Range<usize>,
    encoding: Encoding,
) -> CompletionItem {
    let (range, new_text) = match item.text_edit.take() {
        Some(CompletionTextEdit::Edit(edit)) => (
            convert::to_offset(text, &edit.range.start, encoding)
                ..convert::to_offset(text, &edit.range.end, encoding),
            edit.new_text,
        ),
        Some(CompletionTextEdit::InsertAndReplace(edit)) => (
            convert::to_offset(text, &edit.replace.start, encoding)
                ..convert::to_offset(text, &edit.replace.end, encoding),
            edit.new_text,
        ),
        None => (
            word,
            item.insert_text
                .clone()
                .unwrap_or_else(|| item.label.clone()),
        ),
    };
    let new_text = if item.insert_text_format == Some(InsertTextFormat::SNIPPET) {
        convert::strip_snippet(&new_text)
    } else {
        new_text
    };
    item.text_edit = Some(CompletionTextEdit::Edit(TextEdit::new(
        lsp_types::Range::new(
            convert::to_position(text, range.start, Encoding::Utf32),
            convert::to_position(text, range.end, Encoding::Utf32),
        ),
        new_text,
    )));
    item.insert_text = None;
    item.insert_text_format = Some(InsertTextFormat::PLAIN_TEXT);
    item
}

/// 오른쪽 작은 글: 종류와 시그니처.
fn describe(item: &mut CompletionItem) {
    let signature = item
        .detail
        .clone()
        .or_else(|| item.label_details.as_ref().and_then(|d| d.detail.clone()))
        .or_else(|| {
            item.label_details
                .as_ref()
                .and_then(|d| d.description.clone())
        })
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty() && *s != item.label);
    let kind = kind_label(item.kind);
    item.detail = Some(match signature {
        Some(sig) if sig.chars().count() > 48 => {
            format!("{kind} · {}…", sig.chars().take(47).collect::<String>())
        }
        Some(sig) => format!("{kind} · {sig}"),
        None => kind.to_owned(),
    });
}

/// 서버 후보, 스니펫, 기본 완성을 하나로 모은다.
///
/// 질의에 맞는 것만 남기고 (맞은 정도, 출처, 서버 정렬) 순으로 세운다.
/// 기본 완성은 서버 답이 없거나 비었을 때만 섞는다.
pub fn merge(
    text: &str,
    offset: usize,
    encoding: Encoding,
    lsp: Option<Vec<CompletionItem>>,
    snippets: Vec<CompletionItem>,
    fallback: Vec<Candidate>,
) -> Vec<CompletionItem> {
    let start = convert::word_start(text, offset);
    let query = &text[start..offset];
    let mut ranked: Vec<(u8, u8, String, CompletionItem)> = Vec::new();
    let use_fallback = lsp.as_ref().is_none_or(Vec::is_empty);
    for item in lsp.unwrap_or_default() {
        let key = item.filter_text.as_deref().unwrap_or(&item.label);
        let Some(score) = fuzzy_score(key, query) else {
            continue;
        };
        let sort = item.sort_text.clone().unwrap_or_else(|| item.label.clone());
        let mut item = normalize(item, text, start..offset, encoding);
        describe(&mut item);
        ranked.push((score, 0, sort, item));
    }
    for mut item in snippets {
        let score = fuzzy_score(&item.label, query).unwrap_or(2);
        if item.kind.is_none() {
            item.kind = Some(Kind::SNIPPET);
        }
        describe(&mut item);
        let sort = item.label.clone();
        ranked.push((score, 1, sort, item));
    }
    if use_fallback {
        for candidate in fallback {
            if ranked.iter().any(|(.., i)| i.label == candidate.label) {
                continue;
            }
            let score = fuzzy_score(&candidate.label, query).unwrap_or(2);
            let mut item = normalize(
                CompletionItem {
                    label: candidate.label.clone(),
                    kind: Some(candidate.kind),
                    ..Default::default()
                },
                text,
                start..offset,
                encoding,
            );
            describe(&mut item);
            ranked.push((score, 2, candidate.label, item));
        }
    }
    ranked.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
    ranked
        .into_iter()
        .take(MAX_ITEMS)
        .map(|(.., mut item)| {
            // 메뉴는 이름 글만 그려서 종류 표시를 이름 앞에 붙인다. 넣는 글은 text_edit라 바뀌지 않는다.
            item.label = format!("{} {}", kind_icon(item.kind), item.label);
            item
        })
        .collect()
}

fn parse_items(result: Value) -> Option<Vec<CompletionItem>> {
    match serde_json::from_value::<CompletionResponse>(result).ok()? {
        CompletionResponse::Array(items) => Some(items),
        CompletionResponse::List(list) => Some(list.items),
    }
}

impl CompletionProvider for Provider {
    fn completions(
        &self,
        rope: &Rope,
        offset: usize,
        trigger: CompletionContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<CompletionResponse>> {
        let text = rope.to_string();
        self.doc.sync(&text);
        let start = convert::word_start(&text, offset);
        let query = text[start..offset].to_owned();
        let encoding = self.doc.encoding();

        let snippets = self
            .inner
            .as_ref()
            .map(|p| p.completions(rope, offset, trigger.clone(), window, cx));
        let texts = self.doc.open_texts();
        // Word completion scans text on every key: in a big file only the part around the cursor.
        let near = fallback::around(&text, offset);
        let others = texts.iter().skip(1).map(|t| &**t).filter(|t| t.len() <= fallback::WORD_SCAN_BYTES);
        let fallback = fallback::candidates(self.doc.language, &query, std::iter::once(near).chain(others));

        let client = self.doc.client().filter(|c| c.is_ready());
        let request = client.as_ref().map(|client| {
            let before = text[..offset].chars().last().map(String::from);
            let context = match before {
                Some(ch)
                    if trigger.trigger_kind == CompletionTriggerKind::TRIGGER_CHARACTER
                        && self.trigger_characters().contains(&ch) =>
                {
                    json!({"triggerKind": 2, "triggerCharacter": ch})
                }
                _ => json!({"triggerKind": 1}),
            };
            client.request(
                "textDocument/completion",
                json!({
                    "textDocument": {"uri": self.doc.uri},
                    "position": convert::to_position(&text, offset, encoding),
                    "context": context,
                }),
            )
        });
        let resolvable = client.as_ref().is_some_and(|c| {
            c.capabilities()
                .is_some_and(|caps| caps["completionProvider"]["resolveProvider"] == true)
        });

        cx.spawn(async move |_| {
            let mut items = match request {
                Some(pending) => smol::future::or(async { pending.wait().await.ok() }, async {
                    smol::Timer::after(COMPLETION_WAIT).await;
                    None
                })
                .await
                .and_then(parse_items),
                None => None,
            };
            // 앞쪽 후보 중 설명이 없는 것은 completionItem/resolve로 채운다.
            if let (Some(items), Some(client), true) = (items.as_mut(), &client, resolvable) {
                let deadline = Instant::now() + RESOLVE_WAIT;
                let pending: Vec<_> = items
                    .iter()
                    .enumerate()
                    .filter(|(_, i)| fuzzy_score(&i.label, &query).is_some())
                    .filter(|(_, i)| i.documentation.is_none())
                    .take(RESOLVE_COUNT)
                    .map(|(ix, i)| (ix, client.request("completionItem/resolve", json!(i))))
                    .collect();
                for (ix, request) in pending {
                    let left = deadline.saturating_duration_since(Instant::now());
                    let resolved = smol::future::or(async { request.wait().await.ok() }, async {
                        smol::Timer::after(left).await;
                        None
                    })
                    .await
                    .and_then(|v| serde_json::from_value::<CompletionItem>(v).ok());
                    if let Some(resolved) = resolved {
                        let item = &mut items[ix];
                        item.documentation = resolved.documentation.or(item.documentation.take());
                        item.detail = item.detail.take().or(resolved.detail);
                    }
                }
            }
            let snippets = match snippets {
                Some(task) => match task.await {
                    Ok(CompletionResponse::Array(items)) => items,
                    Ok(CompletionResponse::List(list)) => list.items,
                    Err(_) => vec![],
                },
                None => vec![],
            };
            Ok(CompletionResponse::Array(merge(
                &text, offset, encoding, items, snippets, fallback,
            )))
        })
    }

    fn is_completion_trigger(&self, offset: usize, new_text: &str, cx: &mut App) -> bool {
        let mut chars = new_text.chars();
        let (Some(ch), None) = (chars.next(), chars.next()) else {
            return self
                .inner
                .as_ref()
                .is_some_and(|p| p.is_completion_trigger(offset, new_text, cx));
        };
        convert::is_word_char(ch)
            || self.trigger_characters().contains(&ch.to_string())
            || self
                .inner
                .as_ref()
                .is_some_and(|p| p.is_completion_trigger(offset, new_text, cx))
    }
}

/// 서버 답을 기다리는 동안 화면을 막지 않는다. 늦으면 아무것도 보이지 않는다.
fn ask(
    doc: &Doc,
    rope: &Rope,
    offset: usize,
    method: &str,
    cx: &mut App,
) -> Option<(Task<Option<Value>>, String, Encoding)> {
    let text = rope.to_string();
    doc.sync(&text);
    let client = doc.client().filter(|c| c.is_ready())?;
    let encoding = doc.encoding();
    let pending = client.request(
        method,
        json!({
            "textDocument": {"uri": doc.uri},
            "position": convert::to_position(&text, offset, encoding),
        }),
    );
    let task = cx.spawn(async move |_| {
        smol::future::or(async { pending.wait().await.ok() }, async {
            smol::Timer::after(Duration::from_secs(5)).await;
            None
        })
        .await
        .filter(|v| !v.is_null())
    });
    Some((task, text, encoding))
}

impl HoverProvider for Provider {
    /// Waits a little longer than the editor, asks the server, and hands the answer (or none) to
    /// the overlay's card. Returns nothing so the editor's own popover never opens.
    fn hover(
        &self,
        rope: &Rope,
        offset: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Option<lsp_types::Hover>>> {
        let (doc, overlay, rope) = (self.doc.clone(), self.overlay.clone(), rope.clone());
        cx.spawn(async move |cx| {
            cx.background_executor().timer(super::overlay::HOVER_DELAY).await;
            let task = cx.update(|cx| ask(&doc, &rope, offset, "textDocument/hover", cx));
            let markdown = match task {
                Some((task, ..)) => task
                    .await
                    .and_then(|v| serde_json::from_value::<lsp_types::Hover>(v).ok())
                    .map(|h| hover_markdown(&h.contents)),
                None => None,
            };
            let _ = overlay.update(cx, |o, cx| o.hovered(offset, markdown, cx));
            Ok(None)
        })
    }
}

/// Hover contents as one markdown text.
pub fn hover_markdown(contents: &lsp_types::HoverContents) -> String {
    use lsp_types::{HoverContents, MarkedString};
    let marked = |m: &MarkedString| match m {
        MarkedString::String(s) => s.clone(),
        MarkedString::LanguageString(l) => format!("```{}\n{}\n```", l.language, l.value),
    };
    match contents {
        HoverContents::Scalar(m) => marked(m),
        HoverContents::Array(list) => list.iter().map(marked).collect::<Vec<_>>().join("\n\n"),
        HoverContents::Markup(m) => m.value.clone(),
    }
}

impl DefinitionProvider for Provider {
    fn definitions(
        &self,
        rope: &Rope,
        offset: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Vec<lsp_types::LocationLink>>> {
        let Some((task, text, encoding)) =
            ask(&self.doc, rope, offset, "textDocument/definition", cx)
        else {
            return Task::ready(Ok(vec![]));
        };
        let uri = self.doc.uri.clone();
        cx.spawn(async move |_| {
            let Some(value) = task.await else {
                return Ok(vec![]);
            };
            Ok(same_file_links(&value, &uri, &text, encoding))
        })
    }
}

/// Definition answers (Location, Location[] or LocationLink[]) as links. Ranges in this file
/// become editor positions; links to other files keep server positions, and the editor hands
/// them to the `show_document` handler, which opens that file.
fn same_file_links(
    value: &Value,
    uri: &str,
    text: &str,
    encoding: Encoding,
) -> Vec<lsp_types::LocationLink> {
    let list = match value {
        Value::Array(list) => list.clone(),
        other => vec![other.clone()],
    };
    let range = |v: &Value, here: bool| -> Option<lsp_types::Range> {
        let r: lsp_types::Range = serde_json::from_value(v.clone()).ok()?;
        if !here {
            return Some(r);
        }
        Some(lsp_types::Range::new(
            convert::to_editor(text, &r.start, encoding),
            convert::to_editor(text, &r.end, encoding),
        ))
    };
    list.iter()
        .filter_map(|loc| {
            let target = loc["targetUri"].as_str().or(loc["uri"].as_str())?;
            let here = target == uri;
            let full = range(&loc["targetRange"], here).or_else(|| range(&loc["range"], here))?;
            let selection = range(&loc["targetSelectionRange"], here).unwrap_or(full);
            Some(lsp_types::LocationLink {
                origin_selection_range: None,
                target_uri: lsp_types::Uri::from_str(target).ok()?,
                target_range: full,
                target_selection_range: selection,
            })
        })
        .collect()
}

/// publishDiagnostics의 진단을 편집기 위치로 바꾼다.
/// Server diagnostics as problems in editor byte offsets. Empty ranges cover one character so
/// they can be underlined and hovered.
pub fn diags(text: &str, value: &Value, encoding: Encoding) -> Vec<super::overlay::Diag> {
    use super::overlay::{Diag, Severity};
    use lsp_types::{DiagnosticSeverity as S, NumberOrString};
    serde_json::from_value::<Vec<lsp_types::Diagnostic>>(value.clone())
        .unwrap_or_default()
        .into_iter()
        .map(|d| {
            let start = convert::to_offset(text, &d.range.start, encoding);
            let mut end = convert::to_offset(text, &d.range.end, encoding).max(start);
            if end == start {
                end = text[start..]
                    .chars()
                    .next()
                    .filter(|c| *c != '\n')
                    .map_or(start, |c| start + c.len_utf8());
            }
            let code = d.code.as_ref().map(|c| match c {
                NumberOrString::Number(n) => n.to_string(),
                NumberOrString::String(s) => s.clone(),
            });
            Diag {
                range: start..end,
                severity: match d.severity {
                    Some(S::WARNING) => Severity::Warning,
                    Some(S::INFORMATION) => Severity::Info,
                    Some(S::HINT) => Severity::Hint,
                    _ => Severity::Error,
                },
                message: d.message,
                origin: d.source.into_iter().chain(code).collect::<Vec<_>>().join(" "),
            }
        })
        .collect()
}

/// The edits of `action` for the document `uri`, in either `changes` or `documentChanges` form.
pub fn edits_for(action: &lsp_types::CodeAction, uri: &str) -> Vec<TextEdit> {
    let Some(edit) = &action.edit else {
        return Vec::new();
    };
    let value = serde_json::to_value(edit).unwrap_or_default();
    let mut found: Vec<TextEdit> = Vec::new();
    if let Some(list) = value["changes"][uri].as_array() {
        found.extend(list.iter().filter_map(|e| serde_json::from_value(e.clone()).ok()));
    }
    for change in value["documentChanges"].as_array().into_iter().flatten() {
        if change["textDocument"]["uri"] == uri {
            for e in change["edits"].as_array().into_iter().flatten() {
                found.extend(serde_json::from_value::<TextEdit>(e.clone()).ok());
            }
        }
    }
    found
}

/// Applies byte-range edits (not overlapping) and returns one range of `text` to replace and its
/// new text, so the whole fix is a single undo step.
pub fn merge_edits(text: &str, mut edits: Vec<(Range<usize>, String)>) -> Option<(Range<usize>, String)> {
    edits.sort_by_key(|(r, _)| r.start);
    let start = edits.first()?.0.start;
    let end = edits.iter().map(|(r, _)| r.end).max()?;
    let mut out = String::new();
    let mut at = start;
    for (range, new) in &edits {
        if range.start < at || range.end > text.len() {
            return None;
        }
        out.push_str(text.get(at..range.start)?);
        out.push_str(new);
        at = range.end;
    }
    out.push_str(text.get(at..end)?);
    Some((start..end, out))
}

/// Only fixes that edit this file: commands would need the server to edit files on its own.
fn file_actions(value: Value, uri: &str) -> Vec<lsp_types::CodeAction> {
    serde_json::from_value::<Vec<lsp_types::CodeActionOrCommand>>(value)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|a| match a {
            lsp_types::CodeActionOrCommand::CodeAction(a) => Some(a),
            lsp_types::CodeActionOrCommand::Command(_) => None,
        })
        .filter(|a| !edits_for(a, uri).is_empty())
        .collect()
}

/// Asks `client` for the fixes of `range`, passing the diagnostics it sent on those lines.
fn request_actions(
    client: &std::sync::Arc<super::rpc::Client>,
    encoding: Encoding,
    uri: &str,
    sent: &Value,
    text: &str,
    range: Range<usize>,
    cx: &mut App,
) -> Task<Result<Vec<lsp_types::CodeAction>>> {
    let start = convert::to_position(text, range.start, encoding);
    let end = convert::to_position(text, range.end, encoding);
    let diagnostics: Vec<Value> = sent
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| {
            let line = |p: &str| d["range"][p]["line"].as_u64().unwrap_or(0) as u32;
            line("start") <= end.line && line("end") >= start.line
        })
        .cloned()
        .collect();
    let pending = client.request(
        "textDocument/codeAction",
        json!({
            "textDocument": {"uri": uri},
            "range": {"start": start, "end": end},
            "context": {"diagnostics": diagnostics},
        }),
    );
    let uri = uri.to_owned();
    cx.spawn(async move |_| {
        let value = smol::future::or(async { pending.wait().await.ok() }, async {
            smol::Timer::after(Duration::from_secs(3)).await;
            None
        })
        .await
        .unwrap_or_default();
        Ok(file_actions(value, &uri))
    })
}

/// Applies a fix's edits to this file as one undo step.
fn apply_action(
    state: Entity<EditorState>,
    action: &lsp_types::CodeAction,
    uri: &str,
    encoding: Encoding,
    window: &mut Window,
    cx: &mut App,
) -> Task<Result<()>> {
    let edits = edits_for(action, uri);
    // The editor calls this while it is being updated, so edit it right after.
    window.defer(cx, move |window, cx| {
        state.update(cx, |state, cx| {
            let text = state.text().to_string();
            let ranges = edits
                .into_iter()
                .map(|e| {
                    let a = convert::to_offset(&text, &e.range.start, encoding);
                    let b = convert::to_offset(&text, &e.range.end, encoding);
                    (a..b, e.new_text)
                })
                .collect();
            if let Some((range, new)) = merge_edits(&text, ranges) {
                let cursor = range.start + new.len();
                state.set_selected_range(range, cx);
                state.replace(new, window, cx);
                state.set_selected_range(cursor..cursor, cx);
            }
        });
    });
    Task::ready(Ok(()))
}

impl CodeActionProvider for Provider {
    fn id(&self) -> SharedString {
        "lsp".into()
    }

    fn code_actions(
        &self,
        state: Entity<EditorState>,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Vec<lsp_types::CodeAction>>> {
        let text = state.read(cx).text().to_string();
        self.doc.sync(&text);
        let Some(client) = self.doc.client().filter(|c| c.is_ready()) else {
            return Task::ready(Ok(vec![]));
        };
        let Some((server, _)) = self.doc.server.as_ref().filter(|_| self.doc.has_code_actions()) else {
            return Task::ready(Ok(vec![]));
        };
        let sent = self.doc.diagnostics_of(server.id);
        request_actions(&client, self.doc.encoding(), &self.doc.uri, &sent, &text, range, cx)
    }

    fn perform_code_action(
        &self,
        state: Entity<EditorState>,
        action: lsp_types::CodeAction,
        _push_to_history: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<()>> {
        apply_action(state, &action, &self.doc.uri, self.doc.encoding(), window, cx)
    }
}

/// Quick fixes of one linter (`Doc::linters`), listed beside the main server's.
pub struct LinterActions {
    doc: Rc<Doc>,
    index: usize,
}

impl LinterActions {
    pub fn new(doc: Rc<Doc>, index: usize) -> Self {
        Self { doc, index }
    }

    fn server(&self) -> &'static str {
        self.doc.linters.get(self.index).map_or("", |l| l.server.id)
    }
}

impl CodeActionProvider for LinterActions {
    fn id(&self) -> SharedString {
        format!("lsp-{}", self.server()).into()
    }

    fn code_actions(
        &self,
        state: Entity<EditorState>,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Vec<lsp_types::CodeAction>>> {
        let text = state.read(cx).text().to_string();
        self.doc.sync(&text);
        let Some((client, encoding)) = self.doc.linter_client(self.index) else {
            return Task::ready(Ok(vec![]));
        };
        let sent = self.doc.diagnostics_of(self.server());
        request_actions(&client, encoding, &self.doc.uri, &sent, &text, range, cx)
    }

    fn perform_code_action(
        &self,
        state: Entity<EditorState>,
        action: lsp_types::CodeAction,
        _push_to_history: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<()>> {
        let Some((_, encoding)) = self.doc.linter_client(self.index) else {
            return Task::ready(Ok(()));
        };
        apply_action(state, &action, &self.doc.uri, encoding, window, cx)
    }
}

/// 이 항목을 편집기에 넣으면 나오는 글. 테스트와 문서 설명에 쓴다.
#[cfg(test)]
pub fn apply(text: &str, item: &CompletionItem) -> String {
    let Some(CompletionTextEdit::Edit(edit)) = &item.text_edit else {
        panic!("text_edit가 없습니다");
    };
    let start = convert::to_offset(text, &edit.range.start, Encoding::Utf32);
    let end = convert::to_offset(text, &edit.range.end, Encoding::Utf32);
    format!("{}{}{}", &text[..start], edit.new_text, &text[end..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsp_types::Position;

    fn item(label: &str) -> CompletionItem {
        CompletionItem {
            label: label.into(),
            ..Default::default()
        }
    }

    #[test]
    fn diagnostics_become_problems_in_bytes() {
        use super::super::overlay::Severity;
        let text = "let é = \"x\";\n";
        let value = json!([
            {"range": {"start": {"line": 0, "character": 8}, "end": {"line": 0, "character": 11}},
             "severity": 2, "source": "rustc", "code": "E0308", "message": "mismatched\nmore"},
            {"range": {"start": {"line": 0, "character": 4}, "end": {"line": 0, "character": 4}},
             "message": "empty"}
        ]);
        let got = diags(text, &value, Encoding::Utf16);
        assert_eq!(got[0].range, 9..12);
        assert_eq!(got[0].severity, Severity::Warning);
        assert_eq!(got[0].origin, "rustc E0308");
        assert_eq!(got[0].message, "mismatched\nmore");
        // An empty range covers the character at it (é is two bytes).
        assert_eq!(got[1].range, 4..6);
        assert_eq!(got[1].severity, Severity::Error);
        assert_eq!(got[1].origin, "");
    }

    #[test]
    fn hover_contents_join_as_markdown() {
        use lsp_types::{HoverContents, LanguageString, MarkedString};
        let c = HoverContents::Array(vec![
            MarkedString::LanguageString(LanguageString {
                language: "rust".into(),
                value: "fn a()".into(),
            }),
            MarkedString::String("Docs.".into()),
        ]);
        assert_eq!(hover_markdown(&c), "```rust\nfn a()\n```\n\nDocs.");
    }

    #[test]
    fn quick_fix_edits_merge_into_one_replace() {
        let text = "let a = 1;\nlet b = 2;\n";
        let merged = merge_edits(text, vec![(15..16, "x".into()), (4..5, "y".into())]).unwrap();
        assert_eq!(merged, (4..16, "y = 1;\nlet x".into()));
        let mut out = text.to_owned();
        out.replace_range(merged.0, &merged.1);
        assert_eq!(out, "let y = 1;\nlet x = 2;\n");
        // Overlapping edits are refused.
        assert!(merge_edits(text, vec![(0..5, "a".into()), (3..6, "b".into())]).is_none());
        // Edits for other files and commands are dropped.
        let actions = json!([
            {"title": "fix", "edit": {"changes": {"file:///a.rs": [
                {"range": {"start": {"line": 0, "character": 4}, "end": {"line": 0, "character": 5}}, "newText": "y"}
            ]}}},
            {"title": "other", "edit": {"changes": {"file:///b.rs": []}}},
            {"title": "cmd", "command": "x"}
        ]);
        let got = file_actions(actions, "file:///a.rs");
        assert_eq!(got.len(), 1);
        assert_eq!(edits_for(&got[0], "file:///a.rs")[0].new_text, "y");
    }

    #[test]
    fn server_range_is_used_as_is() {
        // `console.l`에서 서버가 `l`만 바꾸라고 하면 `console.log`가 된다.
        let text = "console.l";
        let mut log = item("log");
        log.text_edit = Some(CompletionTextEdit::Edit(TextEdit::new(
            lsp_types::Range::new(Position::new(0, 8), Position::new(0, 9)),
            "log".into(),
        )));
        let got = merge(text, 9, Encoding::Utf16, Some(vec![log]), vec![], vec![]);
        assert_eq!(apply(text, &got[0]), "console.log");

        // 범위 없이 insert_text만 주면 커서 앞 식별자를 바꾼다.
        let mut log = item("log");
        log.insert_text = Some("log".into());
        let got = merge(text, 9, Encoding::Utf16, Some(vec![log]), vec![], vec![]);
        assert_eq!(apply(text, &got[0]), "console.log");
    }

    #[test]
    fn snippet_text_drops_placeholders_and_utf16_ranges_convert() {
        // 앞에 UTF-16 두 단위짜리 글자가 있다.
        let text = "😀 v.pu";
        let mut push = item("push");
        push.insert_text_format = Some(InsertTextFormat::SNIPPET);
        push.text_edit = Some(CompletionTextEdit::Edit(TextEdit::new(
            lsp_types::Range::new(Position::new(0, 5), Position::new(0, 7)),
            "push(${1:value})$0".into(),
        )));
        push.kind = Some(Kind::METHOD);
        push.detail = Some("fn(&mut self, value: T)".into());
        let got = merge(
            text,
            text.len(),
            Encoding::Utf16,
            Some(vec![push]),
            vec![],
            vec![],
        );
        assert_eq!(apply(text, &got[0]), "😀 v.push(value)");
        assert_eq!(
            got[0].detail.as_deref(),
            Some("메서드 · fn(&mut self, value: T)")
        );
    }

    #[test]
    fn filters_orders_and_falls_back() {
        let text = "fo";
        let lsp = vec![item("bar"), item("Format"), item("foo"), item("xfxo")];
        let got = merge(
            text,
            2,
            Encoding::Utf16,
            Some(lsp),
            vec![item("for-loop")],
            vec![],
        );
        let labels: Vec<&str> = got
            .iter()
            .map(|i| i.label.split_once(' ').unwrap().1)
            .collect();
        // 그대로 시작 → 대소문자만 다름 → 띄엄띄엄. 같은 정도면 서버가 스니펫보다 앞.
        assert_eq!(labels, ["foo", "for-loop", "Format", "xfxo"]);
        // 스니펫은 종류 표시로 구분하고, 넣는 글(text_edit)은 스니펫 공급자 것을 그대로 둔다.
        assert_eq!(got[1].label, "✂ for-loop");
        assert_eq!(got[1].detail.as_deref(), Some(crate::i18n::tr("lsp.kind.snippet")));

        let fallback = vec![Candidate {
            label: "format".into(),
            kind: Kind::FUNCTION,
        }];
        let got = merge(text, 2, Encoding::Utf16, None, vec![], fallback);
        assert_eq!(apply(text, &got[0]), "format");
        assert_eq!(got[0].detail.as_deref(), Some(crate::i18n::tr("lsp.kind.function")));
    }

    #[test]
    fn every_kind_has_its_own_mark() {
        for (kinds, mark) in [
            (&[Kind::FUNCTION, Kind::METHOD, Kind::CONSTRUCTOR][..], "ƒ"),
            (&[Kind::VARIABLE, Kind::VALUE, Kind::UNIT], "◇"),
            (&[Kind::FIELD, Kind::PROPERTY], "▫"),
            (
                &[Kind::CLASS, Kind::STRUCT, Kind::INTERFACE, Kind::ENUM, Kind::TYPE_PARAMETER],
                "◆",
            ),
            (&[Kind::MODULE, Kind::FILE, Kind::FOLDER], "▣"),
            (&[Kind::KEYWORD], "≡"),
            (&[Kind::SNIPPET], "✂"),
            (&[Kind::CONSTANT, Kind::ENUM_MEMBER], "●"),
            (&[Kind::TEXT], "·"),
            (&[Kind::COLOR, Kind::EVENT, Kind::OPERATOR, Kind::REFERENCE], "•"),
        ] {
            for &kind in kinds {
                assert_eq!(kind_icon(Some(kind)), mark, "{kind:?}");
            }
        }
        assert_eq!(kind_icon(None), "•");
    }

    #[test]
    fn kinds_share_a_label_by_group() {
        let label = |k| kind_label(Some(k));
        for (key, kinds) in [
            ("lsp.kind.function", &[Kind::FUNCTION][..]),
            ("lsp.kind.method", &[Kind::METHOD]),
            ("lsp.kind.constructor", &[Kind::CONSTRUCTOR]),
            ("lsp.kind.variable", &[Kind::VARIABLE]),
            ("lsp.kind.field", &[Kind::FIELD]),
            ("lsp.kind.property", &[Kind::PROPERTY]),
            (
                "lsp.kind.type",
                &[Kind::CLASS, Kind::STRUCT, Kind::INTERFACE, Kind::ENUM, Kind::TYPE_PARAMETER],
            ),
            ("lsp.kind.module", &[Kind::MODULE]),
            ("lsp.kind.keyword", &[Kind::KEYWORD]),
            ("lsp.kind.snippet", &[Kind::SNIPPET]),
            ("lsp.kind.constant", &[Kind::CONSTANT, Kind::ENUM_MEMBER]),
            ("lsp.kind.value", &[Kind::VALUE, Kind::UNIT]),
            ("lsp.kind.file", &[Kind::FILE, Kind::FOLDER]),
            ("lsp.kind.word", &[Kind::TEXT]),
            ("lsp.kind.other", &[Kind::COLOR, Kind::OPERATOR]),
        ] {
            for &kind in kinds {
                assert_eq!(label(kind), tr(key), "{kind:?}");
            }
        }
        assert_eq!(kind_label(None), tr("lsp.kind.other"));
    }

    #[test]
    fn detail_shows_a_short_one_line_signature() {
        let kind = tr("lsp.kind.function");
        let described = |f: fn(&mut CompletionItem)| {
            let mut i = item("add");
            i.kind = Some(Kind::FUNCTION);
            f(&mut i);
            describe(&mut i);
            i.detail.expect("describe always sets a detail")
        };
        assert_eq!(described(|i| i.detail = Some("fn add(\n  a: i32)".into())), format!("{kind} · fn add( a: i32)"));
        // A signature that only repeats the name says nothing.
        assert_eq!(described(|i| i.detail = Some("add".into())), kind);
        assert_eq!(
            described(|i| {
                i.label_details = Some(lsp_types::CompletionItemLabelDetails {
                    detail: None,
                    description: Some("module".into()),
                })
            }),
            format!("{kind} · module")
        );
        let long = described(|i| i.detail = Some("x".repeat(60)));
        assert_eq!(long, format!("{kind} · {}…", "x".repeat(47)));
    }

    #[test]
    fn completion_answers_parse_as_array_or_list() {
        assert_eq!(parse_items(json!([{"label": "a"}])).map(|v| v.len()), Some(1));
        let list = json!({"isIncomplete": false, "items": [{"label": "a"}, {"label": "b"}]});
        assert_eq!(parse_items(list).map(|v| v.len()), Some(2));
        assert!(parse_items(json!("nonsense")).is_none());
    }

    #[test]
    fn insert_and_replace_edits_use_the_replace_range() {
        let text = "pri";
        let mut print = item("print");
        print.text_edit = Some(CompletionTextEdit::InsertAndReplace(lsp_types::InsertReplaceEdit {
            new_text: "print".into(),
            insert: lsp_types::Range::new(Position::new(0, 0), Position::new(0, 2)),
            replace: lsp_types::Range::new(Position::new(0, 0), Position::new(0, 3)),
        }));
        let got = merge(text, 3, Encoding::Utf16, Some(vec![print]), vec![], vec![]);
        assert_eq!(apply(text, &got[0]), "print");
    }

    #[test]
    fn word_fallback_only_without_server_items() {
        let fallback = || vec![Candidate { label: "format".into(), kind: Kind::TEXT }];
        let got = merge("fo", 2, Encoding::Utf16, Some(vec![item("foo")]), vec![], fallback());
        assert_eq!(got.len(), 1);
        // An empty server answer counts as none; a snippet of the same name wins over the word.
        let got = merge("fo", 2, Encoding::Utf16, Some(vec![]), vec![item("format")], fallback());
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].kind, Some(Kind::SNIPPET));
    }

    #[test]
    fn diagnostic_severities_and_numeric_codes() {
        use super::super::overlay::Severity;
        let at = json!({"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}});
        let value = json!([
            {"range": at, "severity": 3, "code": 7, "message": "i"},
            {"range": at, "severity": 4, "message": "h"},
            {"range": at, "severity": 1, "source": "tsc", "message": "e"},
        ]);
        let got = diags("ab\n", &value, Encoding::Utf16);
        let found: Vec<_> = got.iter().map(|d| (d.severity, d.origin.as_str())).collect();
        assert_eq!(
            found,
            [(Severity::Info, "7"), (Severity::Hint, ""), (Severity::Error, "tsc")]
        );
        // An empty range at a line end stays empty instead of covering the newline.
        let eol = json!([{"range": {"start": {"line": 0, "character": 2}, "end": {"line": 0, "character": 2}}, "message": "x"}]);
        assert_eq!(diags("ab\n", &eol, Encoding::Utf16)[0].range, 2..2);
        assert!(diags("ab", &json!("bad"), Encoding::Utf16).is_empty());
    }

    #[test]
    fn hover_scalar_and_markup() {
        use lsp_types::{HoverContents, MarkedString, MarkupContent, MarkupKind};
        assert_eq!(hover_markdown(&HoverContents::Scalar(MarkedString::String("s".into()))), "s");
        let markup = HoverContents::Markup(MarkupContent { kind: MarkupKind::Markdown, value: "**m**".into() });
        assert_eq!(hover_markdown(&markup), "**m**");
    }

    #[test]
    fn document_changes_edits_are_found_by_uri() {
        let action: lsp_types::CodeAction = serde_json::from_value(json!({
            "title": "fix",
            "edit": {"documentChanges": [
                {"textDocument": {"uri": "file:///a.rs", "version": 1}, "edits": [
                    {"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}}, "newText": "z"}
                ]},
                {"textDocument": {"uri": "file:///b.rs", "version": 1}, "edits": [
                    {"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}}, "newText": "q"}
                ]}
            ]}
        }))
        .expect("a valid code action literal");
        let edits = edits_for(&action, "file:///a.rs");
        assert_eq!(edits.iter().map(|e| e.new_text.as_str()).collect::<Vec<_>>(), ["z"]);
        let bare = lsp_types::CodeAction { title: "x".into(), ..Default::default() };
        assert!(edits_for(&bare, "file:///a.rs").is_empty());
    }

    #[test]
    fn merge_edits_refuses_empty_and_out_of_range() {
        assert!(merge_edits("abc", vec![]).is_none());
        assert!(merge_edits("abc", vec![(2..9, "x".into())]).is_none());
        assert_eq!(merge_edits("abc", vec![(1..1, "x".into())]), Some((1..1, "x".into())));
    }

    #[test]
    fn a_single_location_link_keeps_its_selection() {
        let uri = "file:///a.rs";
        let at = |a: u32, b: u32| json!({"start": {"line": 1, "character": a}, "end": {"line": 1, "character": b}});
        let value = json!({
            "targetUri": uri,
            "targetRange": at(0, 9),
            "targetSelectionRange": at(3, 4),
        });
        let links = same_file_links(&value, uri, "x\nfn abc() {}\n", Encoding::Utf16);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].target_range.end, Position::new(1, 9));
        assert_eq!(links[0].target_selection_range.start, Position::new(1, 3));
        // No uri or no range: dropped.
        assert!(same_file_links(&json!([{"range": at(0, 1)}, {"uri": uri}]), uri, "", Encoding::Utf16).is_empty());
    }

    #[test]
    fn highlight_uses_last_word() {
        assert_eq!(highlight("console.lg", &item("log")), vec![0..1, 2..3]);
    }

    #[test]
    fn definition_links_convert_only_this_file() {
        let uri = "file:///a.rs";
        let text = "fn 가() {}\n";
        let at = |line: u32, a: u32, b: u32| json!({"start": {"line": line, "character": a}, "end": {"line": line, "character": b}});
        let value = json!([
            {"uri": uri, "range": at(0, 3, 4)},
            {"uri": "file:///b.rs", "range": at(0, 0, 1)},
        ]);
        let links = same_file_links(&value, uri, text, Encoding::Utf16);
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].target_selection_range.start, Position::new(0, 3));
        assert_eq!(links[1].target_uri.as_str(), "file:///b.rs");
        assert_eq!(links[1].target_selection_range.end, Position::new(0, 1));
    }
}
