//! The WebMCP badge in the address bar and its list of the page's tools.
//!
//! The page script says when its tools may have changed (`browser_webmcp.js`); the app then reads
//! the list the way `cozzle browser tools` does (`webmcp::tools`), so nothing polls. The list only
//! shows what the page offers to agents: it runs nothing and says nothing about how safe a site is.

use super::*;

/// Longest title or description shown, in characters.
const ABOUT_MAX: usize = 200;
/// Changes within this time after a read share the next read, so a page cannot keep the app busy.
const READ_GAP: Duration = Duration::from_millis(200);
const READ_TIMEOUT: Duration = Duration::from_secs(5);
/// Longest answer the page may hand over, in UTF-16 units, and longest one parsed, in bytes (the web
/// view quotes and escapes the text). A page over it gets no badge.
const MAX_ANSWER: usize = 512 * 1024;
const MAX_PARSED: usize = 4 * MAX_ANSWER;
/// Panes narrower than this show the badge as an icon only.
const FULL_BADGE_MIN: f32 = 480.;
const LIST_WIDTH: f32 = 320.;

/// What the page itself says a tool does.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Claim {
    ReadOnly,
    Consequential,
}

/// One tool as the list shows it, with page text already cleaned and cut.
#[derive(Debug, PartialEq)]
struct PageTool {
    name: String,
    about: String,
    claim: Option<Claim>,
}

pub(super) struct PageTools {
    list: Vec<PageTool>,
    /// Origin the list was read from.
    origin: String,
    /// The read under way and the pause after it. Dropping it drops the answer.
    read: Option<Task<()>>,
    /// Something changed during a read: read once more.
    stale: bool,
    open: bool,
    /// The list was open when this press began; the press outside closed it, so the click must not
    /// open it again.
    open_at_press: bool,
    focus: FocusHandle,
    /// Bottom left corner of the badge, where the list opens.
    anchor: Rc<Cell<Point<Pixels>>>,
}

impl PageTools {
    pub(super) fn new(focus: FocusHandle) -> Self {
        Self {
            list: Vec::new(),
            origin: String::new(),
            read: None,
            stale: false,
            open: false,
            open_at_press: false,
            focus,
            anchor: Rc::default(),
        }
    }

    /// Another document is shown: it has no tools until it says so, and an answer of the one before
    /// is dropped.
    pub(super) fn new_document(&mut self) {
        self.read = None;
        self.stale = false;
        self.set(Vec::new());
    }

    /// Drops the list when the tab shows another site. A page from the history cache may come back
    /// without a commit (see `DocMarks`).
    pub(super) fn keep_for(&mut self, url: &str) {
        if !self.list.is_empty() && crate::logins::origin_of(url).as_ref() != Some(&self.origin) {
            self.new_document();
        }
    }

    fn set(&mut self, list: Vec<PageTool>) {
        self.open &= !list.is_empty();
        self.list = list;
    }

    #[cfg(debug_assertions)]
    pub(super) fn dump(&self) -> serde_json::Value {
        let at = self.anchor.get();
        serde_json::json!({
            "names": self.list.iter().map(|t| &t.name).collect::<Vec<_>>(),
            "open": self.open,
            "at": [f32::from(at.x), f32::from(at.y)],
        })
    }
}

/// Script that answers the page's list as JSON text. The page can replace every function used here,
/// but not `typeof` or the length of a string, so nothing over `MAX_ANSWER` reaches the app.
fn read_script() -> String {
    format!(
        "(() => {{ const t = window.__cozzle ? JSON.stringify(window.__cozzle.tools(), \
         (k, v) => (k === 'inputSchema' ? undefined : v)) : ''; \
         return typeof t === 'string' && t.length <= {MAX_ANSWER} ? t : ''; }})()"
    )
}

/// The page's answer (JSON text inside a JSON string) as rows to show. Everything in it is page
/// data: a page can answer anything at all.
fn rows(answer: &str, origin: &str) -> Vec<PageTool> {
    if answer.len() > MAX_PARSED {
        return Vec::new();
    }
    let text: String = serde_json::from_str(answer).unwrap_or_default();
    let listed = serde_json::from_str(&text).unwrap_or_default();
    let (tools, _) = crate::webmcp::tools(&listed, origin);
    tools
        .iter()
        .map(|tool| {
            let text = |key: &str| crate::app::one_line(tool[key].as_str().unwrap_or_default(), ABOUT_MAX);
            let title = text("title");
            let claims = |key: &str| tool["annotations"][key] == true;
            PageTool {
                name: text("name"),
                about: if title.is_empty() { text("description") } else { title },
                // A tool that claims both gets the one the user should know about.
                claim: if claims("consequentialHint") {
                    Some(Claim::Consequential)
                } else {
                    claims("readOnlyHint").then_some(Claim::ReadOnly)
                },
            }
        })
        .collect()
}

/// "This page offers 3 tools to agents".
fn summary(count: usize) -> String {
    let is_capped = count >= crate::webmcp::MAX_TOOLS;
    match count {
        1 => tr("browser.tools.one").to_owned(),
        n if is_capped => crate::i18n::tr_args("browser.tools.many", &[("n", &format!("{n}+"))]),
        n => crate::i18n::tr_args("browser.tools.many", &[("n", &n)]),
    }
}

impl Browser {
    /// How many WebMCP tools the page offers, as `cozzle browser tools` would list them.
    pub fn page_tool_count(&self) -> usize {
        self.page_tools.list.len()
    }

    pub fn page_tools_open(&self) -> bool {
        self.page_tools.open
    }

    pub fn close_page_tools(&mut self) {
        self.page_tools.open = false;
    }

    /// Notes a press in the address field before the open list sees it.
    pub(super) fn note_tools_press(&mut self) {
        self.page_tools.open_at_press = self.page_tools.open;
    }

    /// Reads the page's tools. The read runs cozzle's own runtime, so like `browser tools` it does
    /// not mark the document as scripted or used by an agent.
    pub(super) fn read_page_tools(&mut self, cx: &mut Context<Self>) {
        if self.page_tools.read.is_some() {
            self.page_tools.stale = true;
            return;
        }
        let Some(origin) = crate::logins::origin_of(&self.url(cx)) else {
            self.page_tools.set(Vec::new());
            return;
        };
        let answer = self.eval(&read_script(), cx);
        self.page_tools.read = Some(cx.spawn(async move |this, cx| {
            let timeout = cx.background_executor().timer(READ_TIMEOUT);
            let answer = smol::future::or(async { answer.recv().await.ok() }, async {
                timeout.await;
                None
            })
            .await
            .unwrap_or_default();
            // The page chooses the answer's size and shape, so it is read off the UI thread.
            let (list, origin) = cx
                .background_executor()
                .spawn(async move { (rows(&answer, &origin), origin) })
                .await;
            this.update(cx, |this, cx| {
                let is_same_site = crate::logins::origin_of(&this.url(cx)).as_ref() == Some(&origin);
                if is_same_site && this.page_tools.list != list {
                    this.page_tools.set(list);
                    this.page_tools.origin = origin;
                    cx.notify();
                }
            })
            .ok();
            cx.background_executor().timer(READ_GAP).await;
            this.update(cx, |this, cx| {
                this.page_tools.read = None;
                if std::mem::take(&mut this.page_tools.stale) {
                    this.read_page_tools(cx);
                }
            })
            .ok();
        }));
    }

    /// The badge at the start of the address field, or nothing when the page offers no tools.
    pub(super) fn page_tools_badge(&self, pane_width: f32, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let tools = &self.page_tools;
        if tools.list.is_empty() {
            return None;
        }
        let label = SharedString::from(summary(tools.list.len()));
        let is_full = pane_width >= FULL_BADGE_MIN;
        let anchor = tools.anchor.clone();
        Some(
            div()
                .id("browser-webmcp")
                .role(Role::Button)
                .aria_label(format!("WebMCP. {label}"))
                .aria_expanded(tools.open)
                .track_focus(&tools.focus)
                .tab_index(0)
                .relative()
                .h(px(20.))
                .px(px(5.))
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(4.))
                .rounded(px(5.))
                .border_1()
                .border_color(theme::border())
                .focus_visible(|s| s.border_color(theme::accent()))
                .text_size(px(11.))
                .text_color(theme::text_secondary())
                .cursor_pointer()
                .when(tools.open, |b| b.bg(theme::selection()))
                .hover(|s| s.bg(theme::selection()))
                .when(!tools.open, |b| {
                    b.tooltip(move |_, cx| cx.new(|_| crate::app::Tip(label.clone())).into())
                })
                .child(
                    svg()
                        .path("icons/wrench.svg")
                        .size(px(12.))
                        .text_color(theme::text_secondary()),
                )
                .when(is_full, |b| b.child("WebMCP"))
                .child(
                    canvas(
                        move |bounds, _, _| anchor.set(bounds.bottom_left() + point(px(0.), px(8.))),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                // The address field must not take the press as its own and select the address.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    let closed_by_press = pointer_click(event) && this.page_tools.open_at_press;
                    this.page_tools.open = !this.page_tools.open && !closed_by_press;
                    // Esc must reach the app, not the page.
                    this.view.read(cx).raw().focus_parent().ok();
                    this.page_tools.focus.focus(window, cx);
                    cx.stop_propagation();
                    cx.notify();
                })),
        )
    }

    /// The list under the badge, in the look of the app's menus. It only shows; nothing runs a tool.
    pub(super) fn page_tools_list(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tools = &self.page_tools;
        if !tools.open {
            return None;
        }
        let heading = SharedString::from(summary(tools.list.len()));
        let rows = tools.list.iter().enumerate().map(tool_row);
        let panel = div()
            .id("webmcp-tools")
            .role(Role::List)
            .aria_label(heading.clone())
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.close_page_tools();
                cx.notify();
            }))
            .w(px(LIST_WIDTH))
            .max_h(px(360.))
            .overflow_y_scroll()
            .p(px(4.))
            .flex()
            .flex_col()
            .rounded(px(theme::RADIUS_MENU))
            .bg(theme::popover())
            .border_1()
            .border_color(theme::border())
            .shadow_lg()
            .text_size(px(theme::TEXT))
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(10.))
                    .py(px(5.))
                    .text_size(px(12.))
                    .text_color(theme::text_secondary())
                    .child(heading),
            )
            .children(rows);
        Some(
            deferred(
                anchored()
                    .position(tools.anchor.get())
                    .snap_to_window()
                    .child(crate::motion::drop_in(panel, "webmcp-tools-in")),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

fn tool_row((i, tool): (usize, &PageTool)) -> Stateful<Div> {
    // Quoted, because these are the page's words and not cozzle's.
    let quoted = match tool.about.as_str() {
        "" => String::new(),
        about => format!("\u{201c}{about}\u{201d}"),
    };
    let claim = tool.claim.map(|claim| match claim {
        Claim::ReadOnly => tr("browser.tools.read_only"),
        Claim::Consequential => tr("browser.tools.consequential"),
    });
    div()
        .id(("webmcp-tool", i))
        .role(Role::ListItem)
        .aria_label(format!("{}. {}. {}", tool.name, quoted, claim.unwrap_or_default()))
        .px(px(10.))
        .py(px(5.))
        .flex()
        .flex_col()
        .flex_shrink_0()
        .gap(px(1.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .min_w(px(0.))
                        .truncate()
                        .text_color(theme::text())
                        .font_weight(FontWeight::MEDIUM)
                        .child(tool.name.clone()),
                )
                .children(claim.map(|claim| {
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.))
                        .text_color(theme::text_secondary())
                        .child(claim)
                })),
        )
        .when(!quoted.is_empty(), |row| {
            row.child(
                div()
                    .text_size(px(12.))
                    .text_color(theme::text_secondary())
                    .line_clamp(2)
                    .text_ellipsis()
                    .child(quoted),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::{ABOUT_MAX, Claim, PageTool, PageTools, rows};
    use serde_json::json;

    const SITE: &str = "https://shop.test";

    /// As the web view hands it over: the page's JSON text as a JSON string.
    fn wrapped(listed: &serde_json::Value) -> String {
        json!(listed.to_string()).to_string()
    }

    fn answer(tools: serde_json::Value) -> String {
        wrapped(&json!({ "ready": true, "tools": tools, "forms": [], "issues": [] }))
    }

    #[test]
    fn rows_show_the_title_or_description_and_what_the_page_claims() {
        let both = json!({ "readOnlyHint": true, "consequentialHint": true });
        let list = rows(
            &answer(json!([
                { "name": "find", "title": "Find flights", "description": "x", "origin": SITE, "annotations": { "readOnlyHint": true } },
                { "name": "pay", "description": "Pays", "origin": SITE, "annotations": both },
                { "name": "plain", "description": "Plain", "origin": SITE },
                { "name": "ad", "description": "From an ad frame", "origin": "https://ads.test" },
            ])),
            SITE,
        );
        let row = |name: &str, about: &str, claim| PageTool { name: name.into(), about: about.into(), claim };
        assert_eq!(
            list,
            [
                row("find", "Find flights", Some(Claim::ReadOnly)),
                row("pay", "Pays", Some(Claim::Consequential)),
                row("plain", "Plain", None),
            ]
        );
    }

    #[test]
    fn hostile_text_is_cleaned_cut_and_capped() {
        let many: Vec<_> = (0..200)
            .map(|i| json!({ "name": format!("t{i}"), "description": "d", "origin": SITE }))
            .collect();
        assert_eq!(rows(&answer(json!(many)), SITE).len(), crate::webmcp::MAX_TOOLS);
        let list = rows(
            &answer(json!([
                { "name": "safe\u{202e}", "description": "name breaks the rules", "origin": SITE },
                { "name": "a", "title": "\u{202e}\u{200b}\n\t ", "description": "Pay\u{202e}\u{2066}\u{0007}\n\nnow", "origin": SITE },
                { "name": "b", "description": "x".repeat(1500), "origin": SITE },
            ])),
            SITE,
        );
        assert_eq!(list.len(), 2);
        // A title with nothing visible falls back to the description.
        assert_eq!(list[0].about, "Pay now");
        assert_eq!(list[1].about.chars().count(), ABOUT_MAX + 1);
    }

    #[test]
    fn a_page_cannot_flood_or_confuse_the_app() {
        // An answer over the limit is not parsed, though it holds a fine tool.
        let mut listed = json!({ "tools": [{ "name": "a", "description": "d", "origin": SITE }], "pad": "" });
        assert_eq!(rows(&wrapped(&listed), SITE).len(), 1);
        listed["pad"] = json!("x".repeat(super::MAX_PARSED));
        assert!(rows(&wrapped(&listed), SITE).is_empty());
        // Form tools count towards the same cap.
        let form = |i| json!({ "name": format!("f{i}"), "description": "d", "origin": SITE, "controls": [] });
        let forms: Vec<_> = (0..5000).map(form).collect();
        assert!(rows(&wrapped(&json!({ "forms": forms })), SITE).len() <= crate::webmcp::MAX_TOOLS);
        // No runtime on the page, or an answer of any other shape.
        for broken in ["", "null", "5", "[]", "{\"tools\":[]}", "\"\"", "\"x\"", "\"{\\\"tools\\\":5}\"", "\"[[[[\""] {
            assert!(rows(broken, SITE).is_empty(), "{broken}");
        }
        let odd = json!([null, 5, "x", [], {}, { "name": 5 }, { "name": "a", "origin": 5 },
            { "name": "b", "title": {}, "description": [], "annotations": "yes", "origin": SITE }]);
        let list = rows(&answer(odd), SITE);
        assert_eq!(list, [PageTool { name: "b".into(), about: String::new(), claim: None }]);
        // A list nested deeper than the parser allows is refused, not followed.
        let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
        assert!(rows(&json!(deep).to_string(), SITE).is_empty());
    }

    /// The limit holds when the page has replaced everything it can.
    #[test]
    fn the_read_script_never_answers_more_than_the_limit() {
        let Ok(node) = std::process::Command::new("node").arg("--version").output() else {
            return;
        };
        if !node.status.success() {
            return;
        }
        let script = format!(
            "const vm = require('vm');
             const run = (setup) => {{ const w = vm.createContext({{}}); vm.runInContext('var window = globalThis;' + setup, w); return vm.runInContext({js}, w); }};
             const ok = run('window.__cozzle = {{ tools: () => ({{ tools: [{{ name: \"a\", inputSchema: \"big\" }}] }}) }}');
             if (ok !== '{{\"tools\":[{{\"name\":\"a\"}}]}}') throw ok;
             if (run('') !== '') throw 'no runtime';
             if (run('window.__cozzle = {{ tools: () => \"x\".repeat(9e6) }}') !== '') throw 'long text';
             if (run('window.__cozzle = {{ tools: () => 1 }}; JSON.stringify = () => \"x\".repeat(9e6)') !== '') throw 'replaced stringify';
             if (run('window.__cozzle = {{ tools: () => 1 }}; JSON.stringify = () => ({{ length: 1 }})') !== '') throw 'not a string';",
            js = json!(super::read_script()),
        );
        let out = std::process::Command::new("node").args(["-e", &script]).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }

    #[gpui_kit::test]
    fn a_new_page_clears_the_badge_at_once(cx: &mut gpui_kit::TestAppContext) {
        let mut tools = PageTools::new(cx.update(|cx| cx.focus_handle()));
        let show = |tools: &mut PageTools| {
            tools.set(rows(&answer(json!([{ "name": "a", "description": "d", "origin": SITE }])), SITE));
            tools.origin = SITE.into();
            tools.open = true;
        };
        show(&mut tools);
        tools.read = Some(gpui_kit::Task::ready(()));
        tools.stale = true;
        tools.new_document();
        assert!(tools.list.is_empty() && !tools.open && tools.read.is_none() && !tools.stale);
        // A route change inside the site keeps the tools; another site drops them.
        show(&mut tools);
        tools.keep_for("https://shop.test/cart#x");
        assert!(tools.open && tools.list.len() == 1);
        tools.keep_for("http://shop.test/cart");
        assert!(tools.list.is_empty() && !tools.open);
        // The last tool going away closes the list.
        show(&mut tools);
        tools.set(Vec::new());
        assert!(!tools.open);
    }
}
