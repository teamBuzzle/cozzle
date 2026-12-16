//! The viewer of an image or video file tab: the picture with zoom and pan, or a player, and a bar
//! with the file's details.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{icon, tip};
use crate::browser::PageKey;
use crate::i18n::tr;
use crate::media::{self, Picture, Problem};
use crate::media_meta::Fields;
use crate::media_player::Player;
use crate::theme;

const ZOOM_STEP: f32 = 1.25;
const ZOOM_RANGE: (f32, f32) = (0.02, 64.);
/// Room left around a picture that fits the pane.
const FIT_MARGIN: f32 = 16.;
const PAN_STEP: f32 = 48.;
const CHECKER: f32 = 8.;
const LINE_HEIGHT: f32 = 20.;
const DETAILS_MAX_HEIGHT: f32 = 180.;
/// Details shown in the bar itself.
const SUMMARY: [&str; 5] = ["format", "dimensions", "duration", "size", "modified"];

/// Whether the details are unfolded, for every viewer until the app closes.
static DETAILS_OPEN: AtomicBool = AtomicBool::new(true);

enum State {
    Loading,
    Ready(Picture),
    Playing(Player),
    Failed(Problem),
}

pub struct MediaView {
    path: PathBuf,
    window: AnyWindowHandle,
    state: State,
    details: Fields,
    /// None fits the pane.
    zoom: Option<f32>,
    /// How far the picture's middle is from the pane's middle.
    pan: Point<f32>,
    drag: Option<Point<Pixels>>,
    /// Where the picture area was last drawn.
    area: Rc<Cell<Bounds<Pixels>>>,
    pub focus: FocusHandle,
    load: Option<Task<()>>,
    /// Reads what the player's page reports.
    reports: Option<Task<()>>,
    /// Whether the player covers the whole window.
    is_full: bool,
    /// Whether the window went full screen for the player.
    has_widened: bool,
}

/// Shortcuts pressed while the player's page has the keyboard.
impl EventEmitter<PageKey> for MediaView {}

impl MediaView {
    pub fn new(path: &Path, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Pictures stay on the graphics card until told otherwise. Wait until no window is drawing.
        cx.on_release(|this, cx| {
            if let State::Ready(picture) = &this.state {
                let image = picture.image.clone();
                cx.defer(move |cx| cx.drop_image(image, None));
            }
            if this.has_widened {
                let window = this.window;
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, _| {
                        if window.is_fullscreen() {
                            window.toggle_fullscreen();
                        }
                    });
                });
            }
        })
        .detach();
        let mut view = Self {
            path: path.to_path_buf(),
            window: window.window_handle(),
            state: State::Loading,
            details: Vec::new(),
            zoom: None,
            pan: point(0., 0.),
            drag: None,
            area: Rc::default(),
            focus: cx.focus_handle(),
            load: None,
            reports: None,
            is_full: false,
            has_widened: false,
        };
        view.reload(cx);
        view
    }

    /// Follows a file that was moved or renamed.
    pub fn set_path(&mut self, path: &Path) {
        self.path = path.to_path_buf();
        if let State::Playing(player) = &self.state {
            player.set_file(path);
        }
    }

    /// Reads the file again. The old picture stays until the new one is ready.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let path = self.path.clone();
        // None is a video, which the player opens by itself.
        let work = cx.background_spawn(async move {
            if media::is_video(&path) {
                let (details, read) = media::load_video(&path);
                return (details, read.map(|()| None));
            }
            let loaded = media::load(&path);
            (loaded.details, loaded.picture.map(Some))
        });
        let window = self.window;
        self.load = Some(cx.spawn(async move |this, cx| {
            let (details, picture) = work.await;
            let _ = window.update(cx, |_, window, cx| {
                this.update(cx, |this, cx| this.show(details, picture, window, cx))
            });
        }));
    }

    fn show(
        &mut self,
        details: Fields,
        picture: Result<Option<Picture>, Problem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.details = details;
        cx.notify();
        self.set_full(false, window);
        let state = match picture {
            Ok(Some(picture)) => State::Ready(picture),
            Err(problem) => State::Failed(problem),
            Ok(None) => {
                if let State::Playing(player) = &self.state {
                    player.reload(&self.path, cx);
                    return self.set_full(false, window);
                }
                self.open_player(window, cx).map_or_else(|e| State::Failed(Problem::Read(e.to_string())), State::Playing)
            }
        };
        if let State::Ready(old) = std::mem::replace(&mut self.state, state) {
            cx.drop_image(old.image, None);
        }
    }

    fn open_player(&mut self, window: &mut Window, cx: &mut Context<Self>) -> wry::Result<Player> {
        let (sender, reports) = smol::channel::unbounded::<String>();
        let handle = self.window;
        self.reports = Some(cx.spawn(async move |this, cx| {
            while let Ok(report) = reports.recv().await {
                let _ = handle.update(cx, |_, window, cx| this.update(cx, |this, cx| this.player_reported(&report, window, cx)));
            }
        }));
        let report = Box::new(move |text| {
            sender.try_send(text).ok();
        });
        Player::open(&self.path, report, window, cx)
    }

    fn player_reported(&mut self, report: &str, window: &mut Window, cx: &mut Context<Self>) {
        match report {
            // A file may hold sound alone.
            "no-picture" if self.details.iter().all(|(name, _)| *name != "codec") => return,
            "error" | "no-picture" => {
                // The headers were fine, so without a decoder or without the file.
                let problem = std::fs::metadata(&self.path).err().map_or(Problem::Unsupported, media::failed);
                self.state = State::Failed(problem);
                self.set_full(false, window);
                return cx.notify();
            }
            "full:true" | "full:false" => {
                self.set_full(report == "full:true", window);
                return cx.notify();
            }
            _ => {}
        }
        let key = serde_json::from_str(report).ok().and_then(|value| crate::browser::page_key(&value));
        // The page is the app's own.
        if let Some(key) = key {
            cx.emit(PageKey { trusted: true, ..key });
        }
    }

    fn set_full(&mut self, is_full: bool, window: &mut Window) {
        self.is_full = is_full;
        // A window that was full screen before stays so.
        let is_ours = is_full || self.has_widened;
        let must_switch = is_ours && is_full != window.is_fullscreen();
        if must_switch {
            window.toggle_fullscreen();
        }
        self.has_widened = is_full && (self.has_widened || must_switch);
    }

    /// The player is a window part of its own, above everything.
    pub fn set_shown(&self, is_in_view: bool, is_covered: bool, cx: &App) {
        if let State::Playing(player) = &self.state {
            player.set_shown(is_in_view, is_covered, cx);
        }
    }

    fn picture(&self) -> Option<&Picture> {
        match &self.state {
            State::Ready(picture) => Some(picture),
            _ => None,
        }
    }

    fn area_size(&self) -> (f32, f32) {
        let size = self.area.get().size;
        (size.width.into(), size.height.into())
    }

    pub fn scale(&self) -> f32 {
        let Some(picture) = self.picture() else { return 1. };
        self.zoom.unwrap_or_else(|| fit((picture.width, picture.height), self.area_size()))
    }

    fn set_zoom(&mut self, zoom: Option<f32>, cx: &mut Context<Self>) {
        self.zoom = zoom;
        self.pan = point(0., 0.);
        cx.notify();
    }

    /// Zooms around `at` (the pane's middle without one), so what is under the pointer stays there.
    fn zoom_by(&mut self, factor: f32, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let old = self.scale();
        let new = (old * factor).clamp(ZOOM_RANGE.0, ZOOM_RANGE.1);
        let middle = self.area.get().center();
        let anchor = at.map_or(point(0., 0.), |at| (at - middle).map(f32::from));
        self.zoom = Some(new);
        let moved = |anchor: f32, pan: f32| anchor - (anchor - pan) * new / old;
        self.pan_to(moved(anchor.x, self.pan.x), moved(anchor.y, self.pan.y), cx);
    }

    fn pan_by(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        self.pan_to(self.pan.x + x, self.pan.y + y, cx);
    }

    fn pan_to(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let Some(picture) = self.picture() else { return };
        let (scale, area) = (self.scale(), self.area_size());
        // A picture smaller than the pane stays in the middle; a larger one never leaves an edge free.
        let limit = |side: f32, room: f32| ((side * scale - room) / 2.).max(0.);
        let (across, down) = (limit(picture.width, area.0), limit(picture.height, area.1));
        self.pan = point(x.clamp(-across, across), y.clamp(-down, down));
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if keys.modifiers.platform || keys.modifiers.control || keys.modifiers.alt {
            return;
        }
        if let State::Playing(player) = &self.state {
            let key = match keys.key.as_str() {
                "space" => " ",
                "left" => "arrowleft",
                "right" => "arrowright",
                "up" => "arrowup",
                "down" => "arrowdown",
                "f" => "f",
                "escape" if self.is_full => "escape",
                _ => return,
            };
            player.press(key, cx);
            return cx.stop_propagation();
        }
        match keys.key_char.as_deref().unwrap_or(&keys.key) {
            "+" | "=" => self.zoom_by(ZOOM_STEP, None, cx),
            "-" => self.zoom_by(1. / ZOOM_STEP, None, cx),
            "0" => self.set_zoom(None, cx),
            "1" => self.set_zoom(Some(1.), cx),
            _ => match keys.key.as_str() {
                "left" => self.pan_by(PAN_STEP, 0., cx),
                "right" => self.pan_by(-PAN_STEP, 0., cx),
                "up" => self.pan_by(0., PAN_STEP, cx),
                "down" => self.pan_by(0., -PAN_STEP, cx),
                _ => return,
            },
        }
        cx.stop_propagation();
    }

    fn scrolled(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(px(LINE_HEIGHT));
        if event.modifiers.platform || event.modifiers.control {
            /// Scrolling this far doubles the size.
            const PER_DOUBLING: f32 = 200.;
            self.zoom_by((f32::from(delta.y) / PER_DOUBLING).exp2(), Some(event.position), cx);
        } else {
            self.pan_by(delta.x.into(), delta.y.into(), cx);
        }
    }

    fn render_picture(&self, picture: &Picture, cx: &Context<Self>) -> Stateful<Div> {
        let (scale, area) = (self.scale(), self.area_size());
        let (width, height) = (picture.width * scale, picture.height * scale);
        let place = Bounds {
            origin: point(
                px(((area.0 - width) / 2. + self.pan.x).round()),
                px(((area.1 - height) / 2. + self.pan.y).round()),
            ),
            size: size(px(width), px(height)),
        };
        let can_pan = width > area.0 || height > area.1;
        div()
            .id("media-picture")
            .size_full()
            .when(picture.is_transparent, |d| d.child(checkerboard(place)))
            .when(can_pan, |d| d.cursor(CursorStyle::OpenHand))
            .when(self.drag.is_some(), |d| d.cursor(CursorStyle::ClosedHand))
            .child(
                img(ImageSource::Render(picture.image.clone()))
                    .id("media-image")
                    .absolute()
                    .left(place.origin.x)
                    .top(place.origin.y)
                    .w(place.size.width)
                    .h(place.size.height)
                    .object_fit(ObjectFit::Fill),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.focus.focus(window, cx);
                    this.drag = Some(event.position);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let Some(from) = this.drag else { return };
                if event.pressed_button != Some(MouseButton::Left) {
                    this.drag = None;
                    return cx.notify();
                }
                this.drag = Some(event.position);
                let moved = event.position - from;
                this.pan_by(moved.x.into(), moved.y.into(), cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.drag = None;
                    cx.notify();
                }),
            )
            .on_scroll(cx.listener(|this, event, _, cx| this.scrolled(event, cx)))
            .on_pinch(cx.listener(|this, event: &PinchEvent, _, cx| {
                this.zoom_by(1. + event.delta, Some(event.position), cx)
            }))
    }

    fn render_problem(&self, problem: &Problem, cx: &Context<Self>) -> Div {
        div()
            .size_full()
            .p(px(16.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .text_color(theme::text_secondary())
            .child(div().text_center().child(problem.text()))
            .child(
                button("media-open-default", tr("common.open_default_app"))
                    .on_click(cx.listener(|this, _, _, cx| cx.open_with_system(&this.path))),
            )
    }

    fn render_zoom(&self, cx: &Context<Self>) -> Div {
        let percent = format!("{}%", (self.scale() * 100.).round().max(1.));
        let step = |id, name, label, factor: f32| {
            button(id, "")
                .w(px(theme::CONTROL_H))
                .px(px(0.))
                .justify_center()
                .child(icon(name, 12., theme::text_secondary()))
                .tooltip(tip(label))
                .on_click(cx.listener(move |this, _, _, cx| this.zoom_by(factor, None, cx)))
        };
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(4.))
            .child(step("media-zoom-out", "minus", tr("media.zoom_out"), 1. / ZOOM_STEP))
            .child(div().w(px(44.)).text_center().text_color(theme::text_secondary()).child(percent))
            .child(step("media-zoom-in", "plus", tr("media.zoom_in"), ZOOM_STEP))
            .child(
                button("media-fit", tr("media.fit"))
                    .when(self.zoom.is_none(), |b| b.bg(theme::selection()))
                    .on_click(cx.listener(|this, _, _, cx| this.set_zoom(None, cx))),
            )
            .child(
                button("media-actual", tr("media.actual_size"))
                    .when(self.zoom == Some(1.), |b| b.bg(theme::selection()))
                    .on_click(cx.listener(|this, _, _, cx| this.set_zoom(Some(1.), cx))),
            )
    }

    fn render_bar(&self, cx: &Context<Self>) -> Div {
        let name = self.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let (facts, more): (Vec<_>, Vec<_>) = self.details.iter().partition(|(n, _)| SUMMARY.contains(n));
        let facts = facts.iter().map(|(_, v)| v.as_str()).collect::<Vec<_>>().join(" · ");
        let is_open = !more.is_empty() && DETAILS_OPEN.load(Ordering::Relaxed);
        let chevron = if is_open { "chevron-down" } else { "chevron-right" };
        let summary = div()
            .id("media-details")
            .flex()
            .flex_1()
            .min_w(px(0.))
            .h(px(theme::CONTROL_H))
            .items_center()
            .gap(px(8.))
            .when(!more.is_empty(), |d| {
                d.child(icon(chevron, 10., theme::text_muted()))
                    .cursor_pointer()
                    .tooltip(tip(tr("media.details")))
                    .on_click(cx.listener(|_, _, _, cx| {
                        DETAILS_OPEN.fetch_xor(true, Ordering::Relaxed);
                        cx.notify();
                    }))
            })
            .child(div().flex_shrink_0().max_w(relative(0.5)).truncate().child(name))
            .child(div().min_w(px(0.)).truncate().text_color(theme::text_muted()).child(facts));
        div()
            .flex_shrink_0()
            .border_t_1()
            .border_color(theme::border())
            .bg(theme::sidebar())
            .text_size(px(theme::TEXT_SMALL))
            .text_color(theme::text())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(theme::ROW_H))
                    .px(px(10.))
                    .child(summary)
                    .when(self.picture().is_some(), |d| d.child(self.render_zoom(cx))),
            )
            .when(is_open, |d| d.child(render_details(&more)))
    }
}

fn render_details(fields: &[&(&'static str, String)]) -> Stateful<Div> {
    div()
        .id("media-fields")
        .max_h(px(DETAILS_MAX_HEIGHT))
        .overflow_y_scroll()
        .px(px(10.))
        .pb(px(8.))
        .flex()
        .flex_wrap()
        .gap_x(px(24.))
        .gap_y(px(4.))
        .children(fields.iter().map(|(name, value)| {
            let label = label(name);
            div()
                .flex()
                .gap(px(8.))
                .w(px(300.))
                .max_w_full()
                .child(
                    div()
                        .w(px(88.))
                        .flex_shrink_0()
                        .text_color(theme::text_muted())
                        .child(label),
                )
                .child(div().flex_1().min_w(px(0.)).child(value.clone()))
        }))
}

fn label(field: &str) -> &'static str {
    tr(match field {
        "title" => "media.field.title",
        "description" => "media.field.description",
        "author" => "media.field.author",
        "copyright" => "media.field.copyright",
        "keywords" => "media.field.keywords",
        "date_taken" => "media.field.date_taken",
        "location" => "media.field.location",
        "camera" => "media.field.camera",
        "lens" => "media.field.lens",
        "exposure" => "media.field.exposure",
        "codec" => "media.field.codec",
        "frame_rate" => "media.field.frame_rate",
        "bit_rate" => "media.field.bit_rate",
        "color" => "media.field.color",
        _ => "media.field.profile",
    })
}

fn button(id: &'static str, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(theme::CONTROL_H))
        .px(px(8.))
        .flex()
        .flex_shrink_0()
        .items_center()
        .rounded(px(theme::RADIUS_CONTROL))
        .bg(theme::control())
        .hover(|s| s.bg(theme::control_hover()))
        .text_size(px(theme::TEXT_SMALL))
        .text_color(theme::text())
        .cursor_pointer()
        .child(label)
}

/// The scale at which a picture fits the pane. Small pictures keep their own size.
fn fit(picture: (f32, f32), area: (f32, f32)) -> f32 {
    let side = |length: f32, room: f32| (room - FIT_MARGIN * 2.).max(1.) / length.max(1.);
    side(picture.0, area.0).min(side(picture.1, area.1)).min(1.)
}

/// Gray squares behind the see-through parts of a picture at `place`, only where the pane shows them.
pub fn checkerboard(place: Bounds<Pixels>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |pane, _, window, _| {
            let picture = Bounds { origin: pane.origin + place.origin, size: place.size };
            let shown = picture.intersect(&pane);
            window.paint_quad(fill(shown, theme::control()));
            let cell = px(CHECKER);
            let first = |from: Pixels, start: Pixels| ((from - start) / cell).floor() as i32;
            for row in first(shown.top(), picture.top())..=first(shown.bottom(), picture.top()) {
                for column in first(shown.left(), picture.left())..=first(shown.right(), picture.left()) {
                    if (row + column) % 2 == 0 {
                        continue;
                    }
                    let corner = picture.origin + point(cell * column as f32, cell * row as f32);
                    let square = Bounds { origin: corner, size: size(cell, cell) }.intersect(&shown);
                    if !square.is_empty() {
                        window.paint_quad(fill(square, theme::control_hover()));
                    }
                }
            }
        },
    )
    .absolute()
    .size_full()
}

impl Render for MediaView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (area, view) = (self.area.clone(), cx.entity().downgrade());
        // The picture's place depends on the pane's size, which is known only after a layout.
        let probe = canvas(
            |_, _, _| {},
            move |bounds, _, _, cx| {
                if area.replace(bounds) != bounds {
                    let _ = view.update(cx, |_, cx| cx.notify());
                }
            },
        )
        .absolute()
        .size_full();
        let body = match &self.state {
            State::Loading => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme::text_muted())
                .child(tr("media.loading"))
                .into_any_element(),
            State::Ready(picture) => self.render_picture(picture, cx).into_any_element(),
            State::Playing(player) if self.is_full => {
                let room = window.viewport_size();
                let all = div().w(room.width).h(room.height).child(player.view.clone());
                deferred(anchored().position(point(px(0.), px(0.))).child(all)).into_any_element()
            }
            State::Playing(player) => div().size_full().child(player.view.clone()).into_any_element(),
            State::Failed(problem) => self.render_problem(problem, cx).into_any_element(),
        };
        div()
            .track_focus(&self.focus)
            .key_context("MediaView")
            .on_key_down(cx.listener(|this, event, _, cx| this.key(event, cx)))
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .relative()
                    .overflow_hidden()
                    .bg(theme::background())
                    .child(probe)
                    .child(body),
            )
            .child(self.render_bar(cx))
    }
}

#[cfg(test)]
impl MediaView {
    pub fn is_ready(&self) -> bool {
        self.picture().is_some()
    }

    pub fn problem(&self) -> Option<&Problem> {
        match &self.state {
            State::Failed(problem) => Some(problem),
            _ => None,
        }
    }

    pub fn detail(&self, name: &str) -> Option<&str> {
        self.details.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn large_pictures_shrink_to_fit_and_small_ones_do_not_grow() {
        assert_eq!(fit((2000., 500.), (1032., 800.)), 0.5);
        assert_eq!(fit((500., 2000.), (1032., 532.)), 0.25);
        assert_eq!(fit((16., 16.), (1032., 800.)), 1.);
        assert!(fit((16., 16.), (0., 0.)) > 0.);
    }
}
