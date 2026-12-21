//! A picture next to an image path in a terminal while the pointer rests on it, and ⌘-click to open the
//! file in its viewer tab. Reading the path is in `image_path.rs`, decoding in `media.rs`.
//!
//! Nothing is read from disk until the pointer has rested on the path, and then off the UI thread. Text
//! from another computer or a container gets no picture: a file of the same name here is another file.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use gpui_cn::terminal::frame::TerminalFrame;

use super::image_path::{self, Reading};
use super::*;
use crate::media::{self, Picture};

const REST: Duration = Duration::from_millis(350);
/// How often a shown picture is checked against the screen, which output may have scrolled.
const CHECK: Duration = Duration::from_millis(100);
/// Checks in a row that miss the path before the picture goes. A program that draws its screen again
/// clears the path for a moment.
const MISSES: u32 = 2;
/// Checks between two looks at whether the file changed.
const FILE_CHECKS: u32 = 5;

const MAX_PICTURE: (f32, f32) = (320., 240.);
/// Less room than this beside the path shows no picture.
const MIN_PICTURE: f32 = 32.;
const MIN_WIDTH: f32 = 180.;
const PADDING: f32 = 8.;
const BORDER: f32 = 1.;
const LINE: f32 = 16.;
/// Between the card and the path, and the card and the window's edge.
const GAP: f32 = 6.;
const NAME_CHARS: usize = 60;
const FOLDER_CHARS: usize = 52;

/// Set while a picture is being decoded. One at a time, so a pointer that runs over many large pictures
/// does not take their memory all at once.
static DECODING: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
pub struct TermImages {
    hover: Option<Hover>,
    /// Number of the newest hover; the task of an older one ends itself.
    last: usize,
    elsewhere: HashMap<EntityId, Elsewhere>,
    /// The release that belongs to a ⌘-click taken here must not reach the program either.
    is_release_taken: bool,
}

struct Hover {
    number: usize,
    terminal: WeakEntity<TerminalState>,
    pointer: Point<Pixels>,
    /// The part of the window the card may use.
    area: Bounds<Pixels>,
    readings: Vec<Reading>,
    /// Moves start the wait again until it is over.
    moved: Instant,
    shown: Option<Shown>,
    /// The file changed and its new picture is being read.
    is_loading: bool,
}

struct Shown {
    text: String,
    /// Where the path is in the window.
    path: Bounds<Pixels>,
    found: Found,
}

struct Found {
    text: String,
    /// As the text names it; `file` is where its links lead.
    path: PathBuf,
    file: PathBuf,
    stamp: Stamp,
    picture: Picture,
}

type Stamp = (SystemTime, u64);

/// Which rows of a terminal a program on another computer or in a container printed.
#[derive(Default)]
struct Elsewhere {
    is_running: bool,
    /// It ended, but no look at the screen has said yet which rows it left.
    has_ended: bool,
    /// The frame a terminal that is not drawn still had then.
    old_frame: Option<u64>,
    /// Rows above this one, counted from the top of the scrollback.
    rows: usize,
    columns: u16,
    total: usize,
}

impl Elsewhere {
    /// Takes in what `frame` says about the rows. One whose place is unknown counts as from elsewhere.
    /// A terminal that is not drawn keeps an old frame, so that one is not `is_fresh`.
    fn follow(&mut self, frame: &TerminalFrame, is_running: bool, is_fresh: bool) {
        self.has_ended |= self.is_running && !is_running;
        self.is_running = is_running;
        if !is_fresh {
            self.old_frame = Some(frame.revision);
        }
        // The other screen has no scrollback and says nothing about the rows below it.
        if frame.modes.alternate_screen || self.old_frame == Some(frame.revision) {
            return;
        }
        let (columns, total) = (frame.viewport.columns(), frame.scroll.total_rows);
        let cursor = frame.scroll.offset + usize::from(frame.cursor.row) + 1;
        let so_far = if frame.scroll.at_bottom() { cursor } else { total };
        // Another width moves every row, and cleared rows leave no trace.
        let is_moved = self.rows > 0 && (columns != self.columns || total < self.total);
        if std::mem::take(&mut self.has_ended) || is_moved {
            self.rows = so_far;
        }
        (self.columns, self.total, self.old_frame) = (columns, total, None);
    }

    fn covers(&self, frame: &TerminalFrame, row: usize) -> bool {
        // A connection that broke leaves the other screen as it was.
        self.is_running || self.has_ended || !frame.modes.alternate_screen && frame.scroll.offset + row < self.rows
    }
}

impl TermImages {
    fn current(&mut self, number: usize) -> Option<&mut Hover> {
        self.hover.as_mut().filter(|h| h.number == number)
    }
}

/// An image path under the pointer and what is needed to look it up.
struct Spot {
    readings: Vec<Reading>,
    lookup: Lookup,
}

struct Lookup {
    texts: Vec<String>,
    cwd: PathBuf,
    /// The program in front, when the programs it started have to be checked too.
    program: Option<u32>,
}

impl Lookup {
    /// The first reading that is a file here. Slow work.
    fn file(&self) -> Option<(String, PathBuf, PathBuf)> {
        if self.program.is_some_and(image_path::is_group_elsewhere) {
            return None;
        }
        let home = crate::sessions::home_dir();
        self.texts.iter().find_map(|text| {
            let path = image_path::to_path(text, &self.cwd, home.as_deref())?;
            let file = image_path::local_file(&path).filter(|file| media::is_media(file))?;
            Some((text.clone(), path, file))
        })
    }

    fn picture(&self) -> Option<Found> {
        let (text, path, file) = self.file()?;
        let stamp = stamp(&file)?;
        let picture = media::load(&file).picture.ok()?;
        Some(Found { text, path, file, stamp, picture })
    }
}

fn stamp(file: &Path) -> Option<Stamp> {
    let info = std::fs::symlink_metadata(file).ok()?;
    info.is_file().then_some((info.modified().ok()?, info.len()))
}

/// The right to decode a picture, given back when dropped.
struct Turn;

impl Turn {
    async fn take(cx: &AsyncApp) -> Self {
        while DECODING.swap(true, Ordering::Acquire) {
            cx.background_executor().timer(CHECK).await;
        }
        Self
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        DECODING.store(false, Ordering::Release);
    }
}

impl CozzleApp {
    /// Another program came to the front of `terminal`.
    pub(super) fn image_program_changed(&mut self, terminal: &Entity<TerminalState>, cx: &App) {
        let (id, state) = (terminal.entity_id(), terminal.read(cx));
        let is_running = state.foreground().is_some_and(|program| image_path::is_elsewhere(program.name()));
        let is_drawn = self.is_terminal_shown(id) && cx.active_window().is_some();
        let elsewhere = &mut self.term_links.images.elsewhere;
        if is_running || elsewhere.contains_key(&id) {
            elsewhere.entry(id).or_default().follow(state.frame(), is_running, is_drawn);
        }
    }

    fn is_terminal_shown(&self, id: EntityId) -> bool {
        self.workspaces.iter().enumerate().any(|(w, ws)| {
            let mut tabs = ws.tabs.iter().enumerate();
            tabs.any(|(t, tab)| tab.terminal.as_ref().is_some_and(|t| t.entity_id() == id) && self.is_shown(w, t))
        })
    }

    /// Follows the pointer over a terminal.
    pub(super) fn with_images(body: Div, terminal: &Entity<TerminalState>, cx: &Context<Self>) -> Div {
        let (app, moving, down) = (cx.entity().downgrade(), terminal.clone(), terminal.clone());
        let follow = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                let left = app.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    // A page drawn by the system covers the app's own drawing where it cannot be on top.
                    let window_area = Bounds { origin: point(px(0.), px(0.)), size: window.viewport_size() };
                    let area = if OVERLAYS_ABOVE_PAGE { window_area } else { hitbox.bounds };
                    let at = (hitbox.is_hovered(window) && event.pressed_button.is_none()).then_some(event.position);
                    let _ = app.update(cx, |this, cx| this.image_pointer(&moving, at, area, cx));
                });
                window.on_mouse_event(move |_: &MouseExitEvent, _, _, cx| {
                    let _ = left.update(cx, |this, cx| this.hide_image(cx));
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        body.child(follow)
            .capture_any_mouse_down(cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                this.hide_image(cx);
                this.term_links.images.is_release_taken = false;
                let is_mouse_read = down.read(cx).frame().modes.mouse_reporting;
                let is_open = term_link::opens_directly(event.modifiers, is_mouse_read, cfg!(target_os = "macos"));
                if event.button != MouseButton::Left || !is_open {
                    return;
                }
                if let Some(spot) = this.image_spot(&down, event.position, cx) {
                    cx.stop_propagation();
                    this.term_links.images.is_release_taken = true;
                    this.open_image(spot.lookup, window, cx);
                }
            }))
            .capture_any_mouse_up(cx.listener(|this, event: &MouseUpEvent, _, cx| {
                if event.button == MouseButton::Left && std::mem::take(&mut this.term_links.images.is_release_taken) {
                    cx.stop_propagation();
                }
            }))
    }

    /// The image path at `at` of the window. Looks at the screen only, and answers None for a terminal
    /// or a row that shows another computer or a container.
    fn image_spot(&mut self, terminal: &Entity<TerminalState>, at: Point<Pixels>, cx: &App) -> Option<Spot> {
        let id = terminal.entity_id();
        let (row, column, ..) = self.term_links.spot(id, at)?;
        let is_here = self.workspaces.iter().any(|ws| {
            let is_local = |t: &crate::workspace::Tab| !t.shows_server(ws.remote.is_some()) && t.container.is_none();
            ws.tabs.iter().any(|t| t.terminal.as_ref() == Some(terminal) && is_local(t))
        });
        let state = terminal.read(cx);
        let (frame, program) = (state.frame(), state.foreground()?);
        if !is_here || image_path::is_elsewhere(program.name()) || image_path::is_multiplexer(program.name()) {
            return None;
        }
        if let Some(elsewhere) = self.term_links.images.elsewhere.get_mut(&id) {
            elsewhere.follow(frame, false, true);
            if elsewhere.covers(frame, row) {
                return None;
            }
        }
        let readings = image_path::at(&frame.rows, row, column, frame.viewport.columns());
        if readings.is_empty() {
            return None;
        }
        // What an agent starts next to itself (its tool servers) prints nothing on the screen.
        let is_agent = crate::agent_cli::detect(program.name(), program.argv()).is_some();
        let lookup = Lookup {
            texts: readings.iter().map(|r| r.text.clone()).collect(),
            // From the system, not `state.cwd()`: output can set that one. Without it only absolute paths work.
            cwd: program.cwd().unwrap_or(Path::new("")).to_path_buf(),
            program: (!is_agent).then(|| program.pid()),
        };
        Some(Spot { readings, lookup })
    }

    /// The pointer moved to `at`, or somewhere off `terminal`.
    fn image_pointer(
        &mut self,
        terminal: &Entity<TerminalState>,
        at: Option<Point<Pixels>>,
        area: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let is_own =
            self.term_links.images.hover.as_ref().is_some_and(|h| h.terminal.entity_id() == terminal.entity_id());
        let is_covered = self.menu.is_some() || self.palette.is_some();
        let spot = at.filter(|_| !is_covered).and_then(|at| Some((at, self.image_spot(terminal, at, cx)?)));
        let Some((at, spot)) = spot else {
            if is_own {
                self.hide_image(cx);
            }
            return;
        };
        if let Some(hover) = self.term_links.images.hover.as_mut().filter(|_| is_own) {
            let is_same = match &hover.shown {
                Some(shown) => spot.readings.iter().any(|r| r.text == shown.text),
                None => spot.readings == hover.readings,
            };
            if is_same {
                (hover.pointer, hover.area, hover.moved) = (at, area, Instant::now());
                return;
            }
        }
        self.hide_image(cx);
        let images = &mut self.term_links.images;
        images.last += 1;
        let number = images.last;
        let (terminal, readings) = (terminal.downgrade(), spot.readings);
        images.hover = Some(Hover {
            number,
            terminal,
            pointer: at,
            area,
            readings,
            moved: Instant::now(),
            shown: None,
            is_loading: false,
        });
        cx.spawn(async move |this, cx| Self::preview(this, number, cx).await).detach();
    }

    /// Waits for the pointer to rest, shows the picture and keeps it right until the hover ends. A path
    /// without a picture ends it quietly; the hover stays, so the file is not read again at every move.
    async fn preview(this: WeakEntity<Self>, number: usize, cx: &mut AsyncApp) -> Option<()> {
        loop {
            let left = this.update(cx, |this, _| {
                Some(REST.saturating_sub(this.term_links.images.current(number)?.moved.elapsed()))
            });
            match left.ok()?? {
                Duration::ZERO => break,
                left => cx.background_executor().timer(left).await,
            }
        }
        let found = Self::load_image(&this, number, cx).await?;
        this.update(cx, |this, cx| this.show_image(number, found, cx)).ok()?;
        let (mut misses, mut checks) = (0, 0);
        loop {
            cx.background_executor().timer(CHECK).await;
            let is_there = this.update(cx, |this, cx| this.follow_image(number, cx)).ok()??;
            misses = if is_there { 0 } else { misses + 1 };
            if misses >= MISSES {
                return this.update(cx, |this, cx| this.hide_image(cx)).ok();
            }
            checks += 1;
            if checks % FILE_CHECKS != 0 || !is_there {
                continue;
            }
            let shown = this.update(cx, |this, _| {
                let hover = this.term_links.images.current(number)?;
                let found = &hover.shown.as_ref()?.found;
                Some((hover.is_loading, found.path.clone(), (found.file.clone(), found.stamp)))
            });
            let (is_loading, path, old) = shown.ok()??;
            if is_loading {
                continue;
            }
            let look = async move {
                let file = image_path::local_file(&path)?;
                let stamp = stamp(&file)?;
                Some((file, stamp))
            };
            match cx.background_spawn(look).await {
                Some(new) if new == old => {}
                Some(_) => this.update(cx, |this, cx| this.reload_image(number, cx)).ok()?,
                None => return this.update(cx, |this, cx| this.hide_image(cx)).ok(),
            }
        }
    }

    /// Reads the picture when its turn comes, unless the pointer has left by then.
    async fn load_image(this: &WeakEntity<Self>, number: usize, cx: &mut AsyncApp) -> Option<Found> {
        let turn = Turn::take(cx).await;
        let lookup = this.update(cx, |this, cx| this.image_lookup(number, cx)).ok()??;
        let work = async move {
            let _turn = turn;
            lookup.picture()
        };
        cx.background_spawn(work).await
    }

    /// Reads a changed file while the old picture stays. A half written file has no picture yet; the
    /// next check tries again.
    fn reload_image(&mut self, number: usize, cx: &mut Context<Self>) {
        let Some(hover) = self.term_links.images.current(number) else { return };
        hover.is_loading = true;
        cx.spawn(async move |this, cx| {
            let found = Self::load_image(&this, number, cx).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(hover) = this.term_links.images.current(number) {
                    hover.is_loading = false;
                }
                if let Some(found) = found {
                    this.show_image(number, found, cx);
                }
            });
        })
        .detach();
    }

    fn image_lookup(&mut self, number: usize, cx: &App) -> Option<Lookup> {
        let hover = self.term_links.images.current(number)?;
        let (terminal, at) = (hover.terminal.upgrade()?, hover.pointer);
        Some(self.image_spot(&terminal, at, cx)?.lookup)
    }

    fn show_image(&mut self, number: usize, found: Found, cx: &mut Context<Self>) {
        let image = found.picture.image.clone();
        let drop_later = |image, cx: &mut Context<Self>| cx.defer(move |cx| cx.drop_image(image, None));
        let Some(hover) = self.term_links.images.current(number) else {
            return drop_later(image, cx);
        };
        let text = found.text.clone();
        let old = hover.shown.replace(Shown { text, path: Bounds::default(), found });
        let is_first = old.is_none();
        if let Some(old) = old {
            drop_later(old.found.picture.image, cx);
        }
        // Output may have moved the path while the file was read. Later the checks see to that.
        if self.follow_image(number, cx) != Some(true) && is_first {
            self.hide_image(cx);
        }
        cx.notify();
    }

    /// Whether the path of the picture is still under the pointer; moves the card along with it. None
    /// when the hover has ended.
    fn follow_image(&mut self, number: usize, cx: &mut Context<Self>) -> Option<bool> {
        let hover = self.term_links.images.current(number)?;
        let at = hover.pointer;
        let Some(terminal) = hover.terminal.upgrade() else { return Some(false) };
        let text = hover.shown.as_ref()?.text.clone();
        let is_shown = self.is_terminal_shown(terminal.entity_id());
        if !is_shown || self.menu.is_some() || self.palette.is_some() {
            return Some(false);
        }
        let (_, _, cell, grid) = self.term_links.spot(terminal.entity_id(), at)?;
        let Some(spot) = self.image_spot(&terminal, at, cx) else {
            return Some(false);
        };
        let Some(reading) = spot.readings.iter().find(|r| r.text == text) else {
            return Some(false);
        };
        let path = reading
            .parts
            .iter()
            .map(|&(row, start, end)| Bounds {
                origin: grid + point(cell.width * f32::from(start), cell.height * row as f32),
                size: size(cell.width * f32::from(end - start), cell.height),
            })
            .reduce(|a, b| a.union(&b))?;
        let shown = self.term_links.images.current(number)?.shown.as_mut()?;
        if std::mem::replace(&mut shown.path, path) != path {
            cx.notify();
        }
        Some(true)
    }

    fn hide_image(&mut self, cx: &mut Context<Self>) {
        let Some(hover) = self.term_links.images.hover.take() else {
            return;
        };
        if let Some(shown) = hover.shown {
            // Not while a window draws.
            cx.defer(move |cx| cx.drop_image(shown.found.picture.image, None));
            cx.notify();
        }
    }

    fn open_image(&self, lookup: Lookup, window: &mut Window, cx: &mut Context<Self>) {
        let found = cx.background_spawn(async move { lookup.file() });
        cx.spawn_in(window, async move |this, cx| {
            let Some((.., file)) = found.await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                if let Err(error) = this.open_file(&file, None, true, window, cx) {
                    let text = format!("{} · {error}", display_path(&file));
                    this.alert_at(Some(crate::notify::Target::File(file)), tr("common.open_file_failed"), text, true);
                }
            });
        })
        .detach();
    }

    /// The card with the picture, in the colors of the terminal. It takes no part in the pointer's events.
    pub(super) fn render_image_preview(&self, cx: &App) -> Option<AnyElement> {
        let hover = self.term_links.images.hover.as_ref()?;
        let Shown { path, found, .. } = hover.shown.as_ref()?;
        let picture = &found.picture;
        let (card, image) = place(*path, (picture.width, picture.height), hover.area)?;
        let name = tab_control::one_line(&found.file.file_name()?.to_string_lossy(), NAME_CHARS);
        let folder = shorten(&tab_control::one_line(&display_path(found.file.parent()?), usize::MAX), FOLDER_CHARS);
        let terminal = hover.terminal.upgrade()?;
        let colors = terminal.read(cx).colors();
        let color = |c: gpui_cn::terminal::frame::Rgb, alpha: u8| rgba(u32::from_be_bytes([c.0, c.1, c.2, alpha]));
        let ink = |alpha: u8| color(colors.foreground(), alpha);
        let line = || div().h(px(LINE)).line_height(px(LINE)).truncate();
        let frame = Bounds { origin: point(px(0.), px(0.)), size: image };
        let shown = div()
            .relative()
            .w(image.width)
            .h(image.height)
            .when(picture.is_transparent, |d| d.bg(theme::background()).child(crate::media_view::checkerboard(frame)))
            .child(
                img(ImageSource::Render(picture.image.clone()))
                    .id(("terminal-image", hover.number))
                    .absolute()
                    .size_full()
                    .object_fit(ObjectFit::Fill),
            );
        let card = div()
            .absolute()
            .left(card.origin.x)
            .top(card.origin.y)
            .w(card.size.width)
            .h(card.size.height)
            .p(px(PADDING))
            .flex()
            .flex_col()
            .gap(px(PADDING))
            .rounded(px(theme::RADIUS_MENU))
            .bg(color(colors.background(), 0xff))
            .border(px(BORDER))
            .border_color(ink(0x40))
            .shadow_lg()
            .text_size(px(theme::TEXT_CAPTION))
            .child(div().flex().justify_center().child(shown))
            .child(
                div().child(line().text_color(ink(0xff)).child(name)).child(line().text_color(ink(0xb0)).child(folder)),
            );
        Some(deferred(card).with_priority(1).into_any_element())
    }

    /// For checks in a debug build: the card (x, y, width, height), the path under the pointer and the file.
    #[cfg(debug_assertions)]
    pub(super) fn dump_image_preview(&self) -> serde_json::Value {
        let hover = self.term_links.images.hover.as_ref();
        let shown = hover.and_then(|h| Some((h, h.shown.as_ref()?)));
        serde_json::json!(shown.map(|(hover, shown)| {
            let picture = &shown.found.picture;
            let card = place(shown.path, (picture.width, picture.height), hover.area);
            let numbers = |b: Bounds<Pixels>| [b.origin.x, b.origin.y, b.size.width, b.size.height].map(f32::from);
            serde_json::json!({"card": card.map(|(c, _)| numbers(c)), "path": numbers(shown.path), "file": shown.found.file})
        }))
    }
}

/// Keeps both ends of a long folder, so neither where it is nor its own name is hidden.
fn shorten(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        return text.to_owned();
    }
    let (head, tail) = (max / 3, max - max / 3 - 1);
    chars[..head].iter().chain(&['…']).chain(&chars[chars.len() - tail..]).collect()
}

/// The card for a picture next to `path`, and the size of the picture in it: below the path, above it
/// when that has more room, never over it and inside `area`. None when neither side has room.
fn place(path: Bounds<Pixels>, picture: (f32, f32), area: Bounds<Pixels>) -> Option<(Bounds<Pixels>, Size<Pixels>)> {
    let number = |p: Pixels| f32::from(p);
    let around = 2. * (PADDING + BORDER);
    let below = number(area.bottom() - path.bottom()) - 2. * GAP;
    let above = number(path.top() - area.top()) - 2. * GAP;
    let texts = around + PADDING + 2. * LINE;
    let is_below = below >= MAX_PICTURE.1.min(picture.1) + texts || below >= above;
    let room = (number(area.size.width) - 2. * GAP - around, below.max(above).min(MAX_PICTURE.1 + texts) - texts);
    if room.0 < MIN_WIDTH - around || room.1 < MIN_PICTURE {
        return None;
    }
    let scale = (room.0.min(MAX_PICTURE.0) / picture.0.max(1.)).min(room.1 / picture.1.max(1.)).min(1.);
    let image = (picture.0 * scale, picture.1 * scale);
    let card = ((image.0 + around).max(MIN_WIDTH), image.1 + texts);
    let x = number(path.left()).min(number(area.right()) - GAP - card.0).max(number(area.left()) + GAP);
    let y = if is_below { number(path.bottom()) + GAP } else { number(path.top()) - GAP - card.1 };
    let card = Bounds { origin: point(px(x), px(y)), size: size(px(card.0), px(card.1)) };
    Some((card, size(px(image.0.max(1.)), px(image.1.max(1.)))))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

    use gpui_cn::terminal::TerminalState;
    use gpui_cn::terminal::frame::{ScrollMetrics, TerminalFrame, Viewport};
    use gpui_kit::{
        AppContext as _, Bounds, Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
        PlatformInput, Point, TestAppContext, point, px, size,
    };

    use super::super::test_ui::{self, AppWindow, shell_runs_in, shell_says, wait_until};
    use super::{Elsewhere, MAX_PICTURE, place, shorten};

    fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds { origin: point(px(x), px(y)), size: size(px(width), px(height)) }
    }

    #[test]
    fn the_card_stays_in_the_window_and_off_the_path() {
        let window = bounds(0., 0., 800., 600.);
        for picture in [(1., 1.), (64., 48.), (4000., 3000.), (20_000., 10.), (10., 20_000.)] {
            for (x, y) in [(0., 0.), (700., 0.), (0., 584.), (700., 584.), (300., 300.), (700., 200.)] {
                let path = bounds(x, y, 100., 16.);
                let (card, image) = place(path, picture, window).expect("there is room");
                assert!(!card.intersects(&path), "{picture:?} at {x},{y}: {card:?}");
                let is_inside = card.left() >= window.left()
                    && card.right() <= window.right()
                    && card.top() >= window.top()
                    && card.bottom() <= window.bottom();
                assert!(is_inside, "{picture:?} at {x},{y}: {card:?}");
                assert!(image.width <= px(MAX_PICTURE.0) && image.height <= px(MAX_PICTURE.1));
            }
        }
        // Little room makes it smaller, and none shows nothing.
        let (card, _) = place(bounds(0., 60., 90., 16.), (400., 400.), bounds(0., 0., 400., 230.)).expect("fits");
        assert!(card.bottom() <= px(230.) && card.top() >= px(76.));
        assert!(place(bounds(0., 40., 90., 16.), (400., 400.), bounds(0., 0., 400., 100.)).is_none());
    }

    #[test]
    fn a_long_folder_keeps_both_ends() {
        assert_eq!(shorten("/a/b", 10), "/a/b");
        assert_eq!(shorten("/tmp/가나다라마바사/end", 12), "/tmp…마바사/end");
    }

    #[test]
    fn rows_from_elsewhere_stay_marked() {
        let frame = |total: usize, columns: u16, cursor: u16| {
            let mut frame = TerminalFrame::default();
            frame.viewport = Viewport::new(columns, 10, 8, 16).expect("a valid size");
            frame.scroll = ScrollMetrics::new(total, total - 10, 10);
            frame.cursor.row = cursor;
            frame.revision = total as u64;
            frame
        };
        let mut rows = Elsewhere::default();
        rows.follow(&frame(10, 80, 2), true, true);
        assert!(rows.covers(&frame(10, 80, 2), 9), "all while it runs");
        rows.follow(&frame(30, 80, 4), false, true);
        let later = frame(40, 80, 9);
        assert!(!rows.covers(&later, 0), "row 30 came later");
        assert!(rows.covers(&frame(30, 80, 4), 4) && !rows.covers(&frame(30, 80, 4), 5));
        // Narrower lines take more rows: everything so far is marked.
        rows.follow(&frame(60, 40, 9), false, true);
        assert!(rows.covers(&frame(60, 40, 9), 9) && !rows.covers(&frame(70, 40, 9), 0));
        // After a clear new output counts again.
        rows.follow(&frame(10, 40, 0), false, true);
        assert!(!rows.covers(&frame(10, 40, 3), 2));
        // The screen of a full-screen program says nothing about the rows below it.
        let mut full = frame(10, 40, 0);
        rows.follow(&frame(50, 40, 9), true, true);
        rows.follow(&frame(50, 40, 9), false, true);
        full.modes.alternate_screen = true;
        rows.follow(&full, false, true);
        assert!(!rows.covers(&full, 0) && rows.covers(&frame(50, 40, 9), 0));
        // A connection that broke inside a full-screen program, seen again only on the main screen.
        rows.follow(&full, true, true);
        rows.follow(&full, false, true);
        assert!(rows.covers(&full, 0), "its last screen is still there");
        rows.follow(&frame(90, 40, 9), false, true);
        assert!(!rows.covers(&full, 0) && rows.covers(&frame(90, 40, 9), 9));
        // A tab that was not drawn: what came after its old frame is marked at the next look.
        rows.follow(&frame(90, 40, 9), true, true);
        rows.follow(&frame(90, 40, 9), false, false);
        rows.follow(&frame(90, 40, 9), false, true);
        assert!(rows.covers(&frame(90, 40, 9), 9), "still the old frame");
        rows.follow(&frame(120, 40, 9), false, true);
        assert!(rows.covers(&frame(120, 40, 9), 9) && !rows.covers(&frame(130, 40, 9), 0));
    }

    struct Case {
        app: AppWindow,
        repo: test_ui::Repo,
        tab: usize,
        terminal: Entity<TerminalState>,
    }

    impl Case {
        /// A window whose terminal runs `program` and shows `text` at its top.
        fn new(cx: &mut TestAppContext, name: &str, program: &str, text: &str) -> Self {
            let repo = test_ui::Repo::new(name);
            let picture = image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 40, 10, 255]));
            picture.save(repo.work.join("그림.png")).expect("the folder is writable");
            std::fs::write(repo.work.join("broken.png"), "no picture").expect("the folder is writable");
            let app = test_ui::open_app(cx, &[&repo.work]);
            let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
            app.started(cx, tab);
            shell_says(tab, text);
            let terminal = app.read(cx, |a, _| a.workspaces[0].tabs[0].terminal.clone().expect("started"));
            let case = Self { app, repo, tab, terminal };
            case.runs(cx, program);
            let key = case.terminal.entity_id();
            let text = case.terminal.clone();
            wait_until(cx, case.app.window, |cx| {
                let is_measured =
                    case.app.read(cx, |a, _| a.term_links.spot(key, point(px(5000.), px(5000.))).is_some());
                is_measured && cx.update(|cx| text.read(cx).frame().rows[0].text.contains(".png"))
            });
            case
        }

        fn runs(&self, cx: &mut TestAppContext, program: &str) {
            shell_runs_in(self.tab, u32::MAX >> 2, program, &self.repo.work);
            let terminal = self.terminal.clone();
            wait_until(cx, self.app.window, |cx| {
                cx.update(|cx| terminal.read(cx).foreground().is_some_and(|p| p.name() == program))
            });
        }

        fn at(&self, cx: &mut TestAppContext, column: f32) -> Point<Pixels> {
            let key = self.terminal.entity_id();
            let (.., cell, grid) =
                self.app.read(cx, |a, _| a.term_links.spot(key, point(px(5000.), px(5000.))).expect("measured"));
            // The newest line with a path.
            let terminal = self.terminal.clone();
            let row = cx.update(|cx| terminal.read(cx).frame().rows.iter().rposition(|r| r.text.contains(".png")));
            grid + point(cell.width * column, cell.height * (row.expect("a path is shown") as f32 + 0.5))
        }

        fn point_at(&self, cx: &mut TestAppContext, column: f32) {
            let position = self.at(cx, column);
            self.input(cx, PlatformInput::MouseMove(MouseMoveEvent { position, ..Default::default() }));
        }

        fn input(&self, cx: &mut TestAppContext, event: PlatformInput) {
            cx.update_window(self.app.window, |_, window, cx| {
                window.dispatch_event(event, cx);
            })
            .expect("the window is open");
            test_ui::settle(cx, self.app.window);
        }

        fn shown(&self, cx: &mut TestAppContext) -> Option<PathBuf> {
            self.app.read(cx, |a, _| Some(a.term_links.images.hover.as_ref()?.shown.as_ref()?.found.file.clone()))
        }

        /// Time for the pointer to rest and the file to be read.
        fn rest(&self, cx: &mut TestAppContext) {
            for _ in 0..12 {
                std::thread::sleep(Duration::from_millis(50));
                cx.executor().advance_clock(Duration::from_millis(50));
                test_ui::settle(cx, self.app.window);
            }
        }
    }

    #[gpui_kit::test]
    fn a_resting_pointer_shows_the_picture_until_it_leaves(cx: &mut TestAppContext) {
        let case = Case::new(cx, "timage-rest", "claude", "see 그림.png and broken.png\r\n");
        case.point_at(cx, 6.);
        assert_eq!(case.shown(cx), None, "not before the pointer rests");
        case.rest(cx);
        let file = dunce::canonicalize(case.repo.work.join("그림.png")).expect("exists");
        assert_eq!(case.shown(cx), Some(file));
        // Output that scrolls the path away takes the picture along.
        shell_says(case.tab, &"\r\n".repeat(200));
        case.rest(cx);
        assert_eq!(case.shown(cx), None);
    }

    #[gpui_kit::test]
    fn leaving_and_files_without_a_picture_show_nothing(cx: &mut TestAppContext) {
        let case = Case::new(cx, "timage-none", "claude", "see 그림.png and broken.png gone.png\r\n");
        for column in [1., 22., 31.] {
            case.point_at(cx, 1.);
            case.point_at(cx, column);
            case.rest(cx);
            assert_eq!(case.shown(cx), None, "column {column}");
        }
        case.point_at(cx, 6.);
        case.rest(cx);
        assert!(case.shown(cx).is_some());
        case.point_at(cx, 1.);
        assert_eq!(case.shown(cx), None);
        // From a name without a file straight to the one beside it.
        shell_says(case.tab, "\r\nsee gone.png 그림.png\r\n");
        case.rest(cx);
        for (column, is_shown) in [(6., false), (15., true)] {
            case.point_at(cx, column);
            case.rest(cx);
            assert_eq!(case.shown(cx).is_some(), is_shown, "column {column}");
        }
    }

    #[gpui_kit::test]
    fn a_changed_file_shows_its_new_picture(cx: &mut TestAppContext) {
        let case = Case::new(cx, "timage-changed", "claude", "see 그림.png\r\n");
        case.point_at(cx, 6.);
        case.rest(cx);
        let width = |cx: &mut TestAppContext| {
            case.app.read(cx, |a, _| Some(a.term_links.images.hover.as_ref()?.shown.as_ref()?.found.picture.width))
        };
        assert_eq!(width(cx), Some(40.));
        let file = case.repo.work.join("그림.png");
        image::RgbaImage::new(90, 20).save(&file).expect("the folder is writable");
        case.rest(cx);
        case.rest(cx);
        assert_eq!(width(cx), Some(90.));
        std::fs::remove_file(&file).expect("it exists");
        case.rest(cx);
        case.rest(cx);
        assert_eq!(width(cx), None);
    }

    #[gpui_kit::test]
    fn a_path_from_another_computer_shows_no_file_of_this_one(cx: &mut TestAppContext) {
        let case = Case::new(cx, "timage-ssh", "ssh", "see 그림.png\r\n");
        case.point_at(cx, 6.);
        case.rest(cx);
        assert_eq!(case.shown(cx), None);
        // The rows it left stay its own.
        case.runs(cx, "claude");
        case.point_at(cx, 1.);
        case.point_at(cx, 6.);
        case.rest(cx);
        assert_eq!(case.shown(cx), None);
        // What a program here prints after them is a file here.
        shell_says(case.tab, "\r\n\r\nsee 그림.png\r\n");
        case.rest(cx);
        case.point_at(cx, 6.);
        case.rest(cx);
        assert!(case.shown(cx).is_some());
        case.runs(cx, "tmux");
        shell_says(case.tab, "\x1b[H\x1b[2J\x1b[3Jsee 그림.png\r\n");
        case.rest(cx);
        case.point_at(cx, 6.);
        case.rest(cx);
        assert_eq!(case.shown(cx), None, "a multiplexer may show anything");
    }

    #[gpui_kit::test]
    fn a_program_that_uses_the_mouse_keeps_its_clicks(cx: &mut TestAppContext) {
        let case = Case::new(cx, "timage-mouse", "claude", "\x1b[?1000h\x1b[?1006hsee 그림.png\r\n");
        let position = case.at(cx, 6.);
        let click = |cx: &mut TestAppContext, modifiers: Modifiers| {
            let button = MouseButton::Left;
            let down = MouseDownEvent { button, position, modifiers, click_count: 1, first_mouse: false };
            case.input(cx, PlatformInput::MouseDown(down));
            case.input(cx, PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count: 1 }));
        };
        case.point_at(cx, 6.);
        case.rest(cx);
        assert!(case.shown(cx).is_some(), "the picture shows while the program uses the mouse");
        let before = test_ui::typed(case.tab);
        click(cx, Modifiers::default());
        wait_until(cx, case.app.window, |_| test_ui::typed(case.tab).len() > before.len());
        assert_eq!(case.app.read(cx, |a, _| a.workspaces[0].tabs.len()), 1, "a plain click opens nothing");
        let reports = test_ui::typed(case.tab);
        click(cx, Modifiers { platform: true, ..Default::default() });
        wait_until(cx, case.app.window, |cx| case.app.read(cx, |a, _| a.workspaces[0].tabs.len() == 2));
        assert!(case.app.read(cx, |a, _| a.workspaces[0].tabs[1].media.is_some()), "the viewer is open");
        assert_eq!(test_ui::typed(case.tab), reports, "and the program heard nothing of it");
    }
}
